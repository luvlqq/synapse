use crate::{
    integrations, project, releases,
    store::{Account, Data, Role, Store, digest},
    templates, work,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path, Request},
    http::{StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post, put},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use subtle::ConstantTimeEq;
use synapse_core::Service;

type Shared = Arc<Mutex<Store>>;
type Result<T> = std::result::Result<T, Error>;
struct Error(StatusCode, String);

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        internal()
    }
}
fn internal() -> Error {
    Error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Не удалось обработать запрос. Проверьте состояние сервера.".into(),
    )
}
fn bad(reason: impl Into<String>) -> Error {
    Error(StatusCode::BAD_REQUEST, reason.into())
}
fn conflict(reason: impl Into<String>) -> Error {
    Error(StatusCode::CONFLICT, reason.into())
}
fn missing() -> Error {
    Error(StatusCode::NOT_FOUND, "Запись не найдена.".into())
}
fn unauthorized() -> Error {
    Error(
        StatusCode::UNAUTHORIZED,
        "Ключ доступа недействителен.".into(),
    )
}

struct Input<T>(T);
impl<T: DeserializeOwned> FromRequest<Shared> for Input<T> {
    type Rejection = Error;
    async fn from_request(req: Request, state: &Shared) -> Result<Self> {
        Json::<T>::from_request(req, state)
            .await
            .map(|Json(body)| Self(body))
            .map_err(|e| {
                Error(
                    e.status(),
                    "Проверьте размер и формат полей запроса.".into(),
                )
            })
    }
}

struct Session {
    store: Shared,
    hash: [u8; 32],
}

impl FromRequestParts<Shared> for Session {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, store: &Shared) -> Result<Self> {
        let mut values = parts.headers.get_all(header::AUTHORIZATION).iter();
        let token = values
            .next()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|s| s.len() == 64 && values.next().is_none())
            .ok_or_else(unauthorized)?;
        Ok(Self {
            store: store.clone(),
            hash: digest(token),
        })
    }
}

impl Session {
    // Check the current role under the same lock as the write, including after a provider call.
    async fn run<T: Send + 'static>(
        &self,
        minimum: Role,
        f: impl FnOnce(&mut Store, &str, Role) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = self.store.clone();
        let hash = self.hash;
        tokio::task::spawn_blocking(move || {
            let mut store = store.lock().map_err(|_| internal())?;
            let (actor, user) = store
                .data
                .users
                .iter()
                .find(|(_, u)| bool::from(u.hash.ct_eq(&hash)))
                .ok_or_else(unauthorized)?;
            let (name, role) = (actor.clone(), user.role);
            if role < minimum {
                return Err(Error(
                    StatusCode::FORBIDDEN,
                    "Недостаточно прав для этого действия.".into(),
                ));
            }
            f(&mut store, &name, role)
        })
        .await
        .map_err(|_| internal())?
    }
}

pub fn router(store: Store) -> Router {
    let mut router = Router::new();
    for (path, body) in [
        ("/app.js", include_str!("../web/app.js")),
        ("/project.js", include_str!("../web/project.js")),
        ("/work.js", include_str!("../web/work.js")),
        ("/releases.js", include_str!("../web/releases.js")),
        ("/style.css", include_str!("../web/style.css")),
        ("/work.css", include_str!("../web/work.css")),
        ("/releases.css", include_str!("../web/releases.css")),
    ] {
        let mime = if path.ends_with(".js") {
            "text/javascript; charset=utf-8"
        } else {
            "text/css; charset=utf-8"
        };
        router = router.route(
            path,
            get(async move || ([(header::CONTENT_TYPE, mime)], body)),
        );
    }
    router
        .route("/", get(async || Html(include_str!("../web/index.html"))))
        .route(
            "/icon.svg",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "image/svg+xml")],
                    include_str!("../../desktop/icon.svg"),
                )
            }),
        )
        .route("/api/work", post(change_work))
        .route("/api/project", post(change_project))
        .route("/api/releases", post(release))
        .route("/api/releases/{id}/check", post(check))
        .route("/api/work/{id}/issue", post(issue))
        .route("/api/catalog", get(catalog))
        .route("/api/export", get(export))
        .route("/api/services", post(create))
        .route("/api/services/{id}", put(update).delete(cancel))
        .route("/api/services/{id}/archive", get(archive))
        .route("/api/integrations/preview", post(preview))
        .route("/api/sync", post(sync))
        .route("/api/users", get(users).post(invite))
        .route("/api/users/{name}", put(change_role).delete(revoke))
        .route("/api/audit", get(audit))
        .fallback(|| async { missing() })
        .layer(DefaultBodyLimit::max(32 * 1024))
        .layer(middleware::from_fn(headers))
        .with_state(Arc::new(Mutex::new(store)))
}

async fn headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    h.insert(header::CONTENT_SECURITY_POLICY,"default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'".parse().unwrap());
    response
}

async fn catalog(s: Session) -> Result<Json<Value>> {
    s.run(Role::Viewer, |store, name, role| {
        let d = &store.data;
        Ok(Json(json!({
            "user": {"name": name, "role": role},
            "catalog": d.catalog,
            "quality": d.catalog.quality(),
            "work":d.work,
            "history":d.history,
            "releases":d.releases,
            "repositories":releases::repositories(),
            "incidents":d.incidents,
            "policies":d.policies,
            "editable": d.editable,
            "templates": d.templates,
            "source": d.source.name(),
            "version": d.version,
            "revision": d.revision
        })))
    })
    .await
}

async fn export(s: Session) -> Result<Response> {
    s.run(Role::Viewer, |store, _, _| {
        let yaml = store.data.catalog.to_yaml().map_err(bad)?;
        Ok((
            [
                (header::CONTENT_TYPE, "application/yaml"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=catalog.yaml",
                ),
            ],
            yaml,
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    service: Service,
    template: Option<String>,
    revision: u64,
}

async fn create(s: Session, Input(body): Input<Registration>) -> Result<(StatusCode, Json<Value>)> {
    Ok((StatusCode::CREATED, register(s, None, body).await?))
}
async fn update(
    s: Session,
    Path(id): Path<String>,
    Input(body): Input<Registration>,
) -> Result<Json<Value>> {
    register(s, Some(id), body).await
}

fn check_revision(store: &Store, revision: u64) -> Result<()> {
    if revision != store.data.revision {
        return Err(conflict(
            "Каталог изменился. Сохраните введённые данные и нажмите «Обновить каталог».",
        ));
    }
    Ok(())
}

async fn register(s: Session, existing: Option<String>, body: Registration) -> Result<Json<Value>> {
    s.run(Role::Editor, move |store, actor, _| {
        let Registration {service, template, revision} = body;
        check_revision(store, revision)?;
        let id = service.id.clone();
        if !templates::valid_id(&id) {
            return Err(bad("Проверьте ID сервиса. Используйте до 63 знаков, первую букву a–z и дефисы только внутри ID."));
        }
        let mut next = store.data.clone();
        let action = if let Some(original) = existing {
            if id != original || !next.editable.contains(&id) || next.templates.get(&id) != template.as_ref() {
                return Err(conflict("Нельзя менять ID, шаблон или запись из Git."));
            }
            *next.catalog.services.iter_mut().find(|s|s.id == id).ok_or_else(missing)? = service;
            "service.update"
        } else {
            if next.catalog.services.iter().any(|s|s.id == id) {
                return Err(conflict("Сервис с таким ID уже есть."));
            }
            next.editable.insert(id.clone());
            if let Some(template) = template {
                if !templates::TEMPLATES.contains(&template.as_str()) {
                    return Err(bad("Неизвестный шаблон."));
                }
                next.templates.insert(id.clone(), template);
                next.catalog.contracts.push(templates::health(&id));
            }
            next.catalog.services.push(service);
            "service.create"
        };
        next.catalog.validate().map_err(bad)?;
        next.revision += 1;
        store.commit(next, actor, action, &id)?;
        Ok(Json(json!({"id": id, "revision": store.data.revision})))
    }).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    revision: u64,
}

async fn cancel(
    s: Session,
    Path(id): Path<String>,
    Input(body): Input<Revision>,
) -> Result<Json<Value>> {
    s.run(Role::Admin, move |store, actor, _| {
        check_revision(store, body.revision)?;
        let mut next = store.data.clone();
        if !next.editable.remove(&id) {
            return Err(conflict("Можно отменить только регистрацию из портала."));
        }
        next.catalog.services.retain(|s| s.id != id);
        if next.templates.remove(&id).is_some() {
            next.catalog.contracts.retain(|c| c.provider != id);
        }
        if !next.catalog.services.is_empty() {
            next.catalog.validate().map_err(conflict)?;
        }
        next.revision += 1;
        store.commit(next, actor, "service.delete", &id)?;
        Ok(Json(json!({"ok":true,"revision":store.data.revision})))
    })
    .await
}

async fn archive(s: Session, Path(id): Path<String>) -> Result<Response> {
    s.run(Role::Editor, move |store, _, _| {
        let template = store.data.templates.get(&id).ok_or_else(missing)?;
        let service = store
            .data
            .catalog
            .services
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(missing)?;
        let bytes = templates::archive(template, service).map_err(bad)?;
        Ok((
            [
                (header::CONTENT_TYPE, "application/zip".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename={id}-{template}.zip"),
                ),
            ],
            bytes,
        )
            .into_response())
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    provider: String,
    repository: String,
}

async fn preview(s: Session, Input(body): Input<Preview>) -> Result<Json<Value>> {
    s.run(Role::Admin, |_, _, _| Ok(())).await?;
    let result = integrations::preview(&body.provider, &body.repository)
        .await
        .map_err(bad)?;
    s.run(Role::Admin, move |store, actor, _| {
        let target = format!("{}/{}", body.provider, body.repository);
        store.commit(store.data.clone(), actor, "integration.preview", &target)?;
        Ok(Json(result))
    })
    .await
}

async fn sync(s: Session) -> Result<Json<Value>> {
    let (source, revision) = s
        .run(Role::Admin, |store, _, _| {
            Ok((store.data.source.clone(), store.data.revision))
        })
        .await?;
    let snapshot = tokio::task::spawn_blocking(move || source.read_git())
        .await
        .map_err(|_| internal())?
        .map_err(bad)?;
    s.run(Role::Admin, move |store, actor, _| {
        if store.data.revision != revision {
            return Err(conflict("Каталог изменился. Повторите синхронизацию."));
        }
        if snapshot.version == store.data.version {
            return Ok(Json(json!({"ok":true,"revision":revision})));
        }
        let mut next = store.data.clone();
        next.sync(snapshot).map_err(conflict)?;
        let version = next.version.clone();
        store.commit(next, actor, "git.sync", &version)?;
        Ok(Json(json!({"ok":true,"revision":store.data.revision})))
    })
    .await
}

async fn users(s: Session) -> Result<Json<Value>> {
    s.run(Role::Admin, |store, _, _| {
        let users = store
            .data
            .users
            .iter()
            .map(|(name, u)| json!({"name":name,"role":u.role,"revision":store.data.access_revision}))
            .collect();
        Ok(Json(Value::Array(users)))
    })
    .await
}
async fn audit(s: Session) -> Result<Json<Value>> {
    s.run(Role::Admin, |store, _, _| Ok(Json(json!(store.data.audit))))
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invite {
    name: String,
    role: Role,
}
async fn invite(s: Session, Input(body): Input<Invite>) -> Result<(StatusCode, Json<Value>)> {
    s.run(Role::Admin, move |store, actor, _| {
        let Invite { name, role } = body;
        if !templates::valid_id(&name) {
            return Err(bad("Проверьте имя пользователя."));
        }
        if store.data.users.contains_key(&name) {
            return Err(conflict("Такое имя уже занято."));
        }
        let (account, token) = Account::issue(role)?;
        let mut next = store.data.clone();
        next.users.insert(name.clone(), account);
        next.access_revision += 1;
        store.commit(next, actor, "user.create", &name)?;
        Ok((
            StatusCode::CREATED,
            Json(json!({"name":name,"role":role,"token":token})),
        ))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeRole {
    role: Role,
    revision: u64,
}

async fn change_role(
    s: Session,
    Path(name): Path<String>,
    Input(body): Input<ChangeRole>,
) -> Result<Json<Value>> {
    manage(s, name, Some(body.role), body.revision).await
}
async fn revoke(
    s: Session,
    Path(name): Path<String>,
    Input(body): Input<Revision>,
) -> Result<Json<Value>> {
    manage(s, name, None, body.revision).await
}
async fn manage(
    s: Session,
    name: String,
    role: Option<Role>,
    revision: u64,
) -> Result<Json<Value>> {
    s.run(Role::Admin, move |store, actor, _| {
        if actor == name || name == "admin" {
            return Err(conflict(
                "Нельзя менять свой доступ или основную учётную запись.",
            ));
        }
        let mut next = store.data.clone();
        if revision != next.access_revision {
            return Err(conflict(
                "Список участников изменился. Откройте раздел «Доступ» повторно.",
            ));
        }
        next.access_revision += 1;
        let account = next.users.get_mut(&name).ok_or_else(missing)?;
        let action = if let Some(role) = role {
            account.role = role;
            "user.role"
        } else {
            next.users.remove(&name);
            "user.delete"
        };
        store.commit(next, actor, action, &name)?;
        Ok(Json(json!({"ok":true})))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit<T> {
    revision: u64,
    change: T,
}

impl Session {
    async fn edit(
        &self,
        minimum: Role,
        revision: u64,
        change: impl FnOnce(&mut Data, &str) -> Result<(&'static str, String)> + Send + 'static,
    ) -> Result<Json<Value>> {
        self.run(minimum, move |store, actor, _| {
            check_revision(store, revision)?;
            let mut next = store.data.clone();
            let (action, target) = change(&mut next, actor)?;
            next.revision += 1;
            store.commit(next, actor, action, &target)?;
            Ok(Json(
                json!({"id":target.parse::<u64>().ok(),"revision":store.data.revision}),
            ))
        })
        .await
    }
}

async fn change_work(s: Session, Input(body): Input<Edit<work::Action>>) -> Result<Json<Value>> {
    s.edit(Role::Editor, body.revision, move |data, actor| {
        let ids: Vec<_> = data.releases.iter().map(|r| r.id).collect();
        let (action, id) = data
            .work
            .apply(body.change, actor, &data.catalog, &ids)
            .map_err(bad)?;
        Ok((action, id.to_string()))
    })
    .await
}

async fn change_project(
    s: Session,
    Input(body): Input<Edit<project::Change>>,
) -> Result<Json<Value>> {
    let role = if matches!(body.change, project::Change::Incident { .. }) {
        Role::Editor
    } else {
        Role::Admin
    };
    s.edit(role, body.revision, move |data, _| {
        body.change.apply(data).map_err(bad)
    })
    .await
}

async fn release(s: Session, Input(body): Input<releases::Input>) -> Result<Json<Value>> {
    let revision = body.revision;
    let (catalog, version) = s
        .run(Role::Editor, move |store, _, _| {
            check_revision(store, revision)?;
            if store.data.releases.len() >= 100 {
                return Err(bad("Достигнут предел в 100 релизов."));
            }
            Ok((store.data.catalog.clone(), store.data.version.clone()))
        })
        .await?;
    let mut release =
        tokio::task::spawn_blocking(move || releases::prepare(body, &catalog, &version))
            .await
            .map_err(|_| internal())?
            .map_err(bad)?;
    s.edit(Role::Editor, revision, move |data, _| {
        let id = data.releases.len() as u64 + 1;
        release.id = id;
        data.releases.push(release);
        Ok(("release.create", id.to_string()))
    })
    .await
}

async fn check(
    s: Session,
    Path(id): Path<u64>,
    Input(body): Input<releases::Check>,
) -> Result<Json<Value>> {
    s.edit(Role::Editor, body.revision, move |data, actor| {
        let release = data
            .releases
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(missing)?;
        release.check(body, actor).map_err(bad)?;
        Ok(("release.check", id.to_string()))
    })
    .await
}

async fn issue(
    s: Session,
    Path(id): Path<u64>,
    Input(body): Input<Revision>,
) -> Result<Json<Value>> {
    let revision = body.revision;
    let url = s
        .run(Role::Admin, move |store, _, _| {
            check_revision(store, revision)?;
            let item = store
                .data
                .work
                .items
                .iter()
                .find(|i| i.id == id)
                .ok_or_else(missing)?;
            Ok(item.fields.external.clone())
        })
        .await?;
    let state = integrations::issue(&url).await.map_err(bad)?;
    s.run(Role::Admin, move |store, actor, _| {
        check_revision(store, revision)?;
        store.commit(
            store.data.clone(),
            actor,
            "integration.issue",
            &id.to_string(),
        )?;
        Ok(Json(json!({"state":state})))
    })
    .await
}
