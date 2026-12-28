use reqwest::{Client, RequestBuilder, header::HeaderValue};
use serde_json::{Value, json};
use std::time::Duration;

const BAD_RESPONSE: &str = "Сервер вернул некорректные данные репозитория.";
const UNAVAILABLE: &str = "Не удалось получить данные. Проверьте подключение и повторите запрос.";
const BAD_TOKEN: &str = "Проверьте токен интеграции на сервере.";

pub async fn preview(provider: &str, repository: &str) -> Result<Value, &'static str> {
    let data = fetch(request(
        provider,
        repository,
        token(provider)?.as_deref(),
        None,
    )?)
    .await?;
    metadata(provider, repository, &data)
}

fn token(provider: &str) -> Result<Option<String>, &'static str> {
    let key = match provider {
        "github" => "SYNAPSE_GITHUB_TOKEN",
        "gitlab" => "SYNAPSE_GITLAB_TOKEN",
        _ => return Err("Выберите GitHub или GitLab."),
    };
    let token = match std::env::var(key) {
        Ok(token) => Some(token),
        Err(std::env::VarError::NotPresent) => None,
        Err(_) => return Err(BAD_TOKEN),
    };
    Ok(token)
}

fn parse_issue(url: &str) -> Result<(&str, &str, u64), &'static str> {
    let invalid = "Нужна ссылка на задачу GitHub или GitLab.com без параметров.";
    let (path, number) = url
        .strip_suffix('/')
        .unwrap_or(url)
        .rsplit_once('/')
        .ok_or(invalid)?;
    let number = number
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(invalid)?;
    let (provider, repository) = if let Some(path) = path.strip_prefix("https://github.com/") {
        ("github", path.strip_suffix("/issues").ok_or(invalid)?)
    } else {
        let path = path.strip_prefix("https://gitlab.com/").ok_or(invalid)?;
        (
            "gitlab",
            path.strip_suffix("/-/issues")
                .or_else(|| path.strip_suffix("/-/work_items"))
                .ok_or(invalid)?,
        )
    };
    endpoint(provider, repository)?;
    Ok((provider, repository, number))
}

fn issue_state(provider: &str, number: u64, data: &Value) -> Result<&'static str, &'static str> {
    let key = if provider == "github" {
        "number"
    } else {
        "iid"
    };
    if data[key] != number || data.get("pull_request").is_some() {
        return Err(BAD_RESPONSE);
    }
    match data["state"].as_str() {
        Some("open" | "opened") => Ok("open"),
        Some("closed") => Ok("closed"),
        _ => Err(BAD_RESPONSE),
    }
}

pub async fn issue(url: &str) -> Result<&'static str, &'static str> {
    let (provider, repository, number) = parse_issue(url)?;
    let data = fetch(request(
        provider,
        repository,
        token(provider)?.as_deref(),
        Some(number),
    )?)
    .await?;
    issue_state(provider, number, &data)
}

fn endpoint(provider: &str, repository: &str) -> Result<String, &'static str> {
    if repository.len() > 512
        || !repository.contains('/')
        || repository.to_ascii_lowercase().ends_with(".git")
        || repository.split('/').any(|part| {
            matches!(part, "" | "." | "..")
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        return Err("Укажите путь группы и репозитория без адреса сервера и суффикса .git.");
    }
    match provider {
        "github" if repository.split('/').count() != 2 => {
            Err("Укажите владельца и репозиторий в формате owner/name.")
        }
        "github" => Ok(format!("https://api.github.com/repos/{repository}")),
        "gitlab" => Ok(format!(
            "https://gitlab.com/api/v4/projects/{}",
            repository.replace('/', "%2F")
        )),
        _ => Err("Выберите GitHub или GitLab."),
    }
}

fn request(
    provider: &str,
    repository: &str,
    token: Option<&str>,
    issue: Option<u64>,
) -> Result<RequestBuilder, &'static str> {
    let mut url = endpoint(provider, repository)?;
    if let Some(id) = issue {
        url.push_str(&format!("/issues/{id}"));
    }
    let client = Client::builder()
        .user_agent("Synapse")
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| UNAVAILABLE)?;
    let mut req = client.get(url);
    if provider == "github" {
        req = req
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2026-03-10");
    }
    if let Some(token) = token.filter(|s| !s.is_empty()) {
        if provider == "github" {
            req = req.bearer_auth(token);
        } else {
            let mut value = HeaderValue::from_str(token).map_err(|_| BAD_TOKEN)?;
            value.set_sensitive(true);
            req = req.header("private-token", value);
        }
    }
    Ok(req)
}

async fn fetch(request: RequestBuilder) -> Result<Value, &'static str> {
    let mut response = request.send().await.map_err(|_| UNAVAILABLE)?;
    match response.status().as_u16() {
        200 => {}
        300..=399 => {
            return Err("Проверьте актуальный путь репозитория. Перенаправления отключены.");
        }
        401 | 403 => return Err("Проверьте права токена и лимит запросов."),
        404 => return Err("Репозиторий не найден или недоступен для этого токена."),
        429 => return Err("Лимит запросов исчерпан. Повторите позже."),
        _ => return Err(UNAVAILABLE),
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if body.len() + chunk.len() > 256 * 1024 {
            return Err("Ответ сервера превышает 256 КиБ.");
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| BAD_RESPONSE)
}

fn metadata(provider: &str, repository: &str, data: &Value) -> Result<Value, &'static str> {
    let (path, link, host) = match provider {
        "github" => ("full_name", "html_url", "github.com"),
        "gitlab" => ("path_with_namespace", "web_url", "gitlab.com"),
        _ => return Err(BAD_RESPONSE),
    };
    let canonical = data[path]
        .as_str()
        .filter(|s| s.eq_ignore_ascii_case(repository))
        .ok_or(BAD_RESPONSE)?;
    let repo = format!("https://{host}/{canonical}");
    if data[link] != repo {
        return Err(BAD_RESPONSE);
    }
    let (_, name) = canonical.rsplit_once('/').ok_or(BAD_RESPONSE)?;
    let text = |field: &str, limit| {
        data[field]
            .as_str()
            .unwrap_or_default()
            .trim()
            .chars()
            .take(limit)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
    };
    Ok(json!({
        "name": name, "repo": repo,
        "purpose": text("description", 1024),
        "default_branch": text("default_branch", 255),
        "language": text("language", 64),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, extract::Request, http::StatusCode};

    async fn mock(
        provider: &str,
        path: &str,
        token: Option<&str>,
        status: StatusCode,
        body: String,
    ) -> (Result<Value, &'static str>, Request) {
        respond(request(provider, path, token, None).unwrap(), status, body).await
    }

    async fn respond(
        req: RequestBuilder,
        status: StatusCode,
        body: String,
    ) -> (Result<Value, &'static str>, Request) {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (client, request) = req.build_split();
        let mut req = request.unwrap();
        *req.url_mut() = format!(
            "http://{}{}",
            socket.local_addr().unwrap(),
            req.url().path()
        )
        .parse()
        .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let app = Router::new().fallback(move |req: Request| {
            tx.send(req).unwrap();
            let body = body.clone();
            async move { (status, [("location", "/elsewhere")], body) }
        });
        let task = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let result = fetch(reqwest::RequestBuilder::from_parts(client, req)).await;
        task.abort();
        let sent = rx.try_recv().unwrap();
        assert!(rx.try_recv().is_err(), "unexpected second request");
        (result, sent)
    }

    #[tokio::test]
    async fn reads_issue_status_through_provider_specific_endpoints() {
        for (provider, path, body) in [
            (
                "github",
                "/repos/owner/repo/issues/9",
                json!({"state":"closed","number":9}),
            ),
            (
                "gitlab",
                "/api/v4/projects/owner%2Frepo/issues/9",
                json!({"state":"closed","iid":9}),
            ),
        ] {
            let req = request(provider, "owner/repo", None, Some(9)).unwrap();
            let (response, received) = respond(req, StatusCode::OK, body.to_string()).await;
            assert_eq!(received.uri(), path);
            assert_eq!(received.method(), "GET");
            assert_eq!(
                issue_state(provider, 9, &response.unwrap()).unwrap(),
                "closed"
            );
        }
    }

    #[tokio::test]
    async fn sends_only_provider_specific_headers_and_returns_public_fields() {
        let body = json!({
            "full_name":"Team/API", "html_url":"https://github.com/Team/API",
            "description":" API\nservice ", "language":"Go", "default_branch":"main",
            "temp_clone_token":"private-marker"
        });
        let (data, github) = mock(
            "github",
            "team/api",
            Some("fixture"),
            StatusCode::OK,
            body.to_string(),
        )
        .await;
        assert_eq!(github.method(), "GET");
        assert_eq!(github.uri(), "/repos/team/api");
        assert_eq!(github.headers()["authorization"], "Bearer fixture");
        assert_eq!(github.headers()["accept"], "application/vnd.github+json");
        assert!(!github.headers().contains_key("private-token"));
        assert_eq!(
            metadata("github", "team/api", &data.unwrap()).unwrap(),
            json!({
                "name":"API","repo":"https://github.com/Team/API","language":"Go",
                "purpose":"API service","default_branch":"main"
            })
        );
        let (result, gitlab) = mock(
            "gitlab",
            "team/sub/api",
            Some("fixture"),
            StatusCode::NOT_FOUND,
            "private-marker".into(),
        )
        .await;
        assert_eq!(gitlab.uri(), "/api/v4/projects/team%2Fsub%2Fapi");
        assert_eq!(gitlab.headers()["private-token"], "fixture");
        assert!(!gitlab.headers().contains_key("authorization"));
        assert!(!result.unwrap_err().contains("private-marker"));
    }

    #[tokio::test]
    async fn anonymous_lookup_refuses_redirects_and_oversized_responses() {
        let (result, req) = mock(
            "github",
            "team/api",
            None,
            StatusCode::MOVED_PERMANENTLY,
            "{}".into(),
        )
        .await;
        assert!(result.is_err());
        assert!(!req.headers().contains_key("authorization"));
        let at_limit = json!("x".repeat(256 * 1024 - 2)).to_string();
        assert!(
            mock("gitlab", "team/api", None, StatusCode::OK, at_limit.clone())
                .await
                .0
                .is_ok()
        );
        assert!(
            mock("gitlab", "team/api", None, StatusCode::OK, at_limit + " ")
                .await
                .0
                .is_err()
        );
    }

    #[test]
    fn preview_rejects_mismatched_paths_and_untrusted_links() {
        let project = json!({
            "path_with_namespace":"group/sub/api", "web_url":"https://gitlab.com/group/sub/api",
            "name":"A display name", "description":null, "default_branch":null,
            "unknown":"private-marker"
        });
        assert_eq!(
            metadata("gitlab", "group/sub/api", &project).unwrap(),
            json!({"name":"api","repo":"https://gitlab.com/group/sub/api","purpose":"","language":"","default_branch":""})
        );
        assert!(metadata("gitlab", "group/other/api", &project).is_err());
        let mut repo = json!({"full_name":"Team/API"});
        for url in [
            "http://github.com/Team/API",
            "https://github.com@other.example/Team/API",
            "https://github.com/Team/API?query=value",
            "https://github.com/Team/Other",
        ] {
            repo["html_url"] = json!(url);
            assert!(metadata("github", "team/api", &repo).is_err());
        }
    }

    #[tokio::test]
    async fn only_known_providers_and_plain_repository_paths_are_accepted() {
        assert!(preview("other", "team/project").await.is_err());
        assert_eq!(
            endpoint("github", "Team/.github").unwrap(),
            "https://api.github.com/repos/Team/.github"
        );
        assert_eq!(
            endpoint("gitlab", "team/sub-team/api_v2").unwrap(),
            "https://gitlab.com/api/v4/projects/team%2Fsub-team%2Fapi_v2"
        );
        assert!(endpoint("other", "team/project").is_err());
        assert!(endpoint("github", "team/sub/project").is_err());
        for path in [
            "project",
            "../repo",
            "/team/repo",
            "team//repo",
            "team/.",
            "team/%2F",
            "team/repo?x",
            "team/repo#tag",
            "team/repo.git",
            "https://example.org/repo",
        ] {
            assert!(endpoint("github", path).is_err());
            assert!(endpoint("gitlab", path).is_err());
        }
    }
}

#[test]
fn issue_links_only_target_known_public_providers() {
    assert_eq!(
        parse_issue("https://github.com/owner/name/issues/541").unwrap(),
        ("github", "owner/name", 541)
    );
    assert_eq!(
        parse_issue("https://gitlab.com/group/sub/repo/-/work_items/2/").unwrap(),
        ("gitlab", "group/sub/repo", 2)
    );
    for url in [
        "https://github.com/user/repo/issues/1?x=y",
        "https://github.com.evil.org/u/r/issues/3",
        "http://gitlab.com/a/b/-/issues/1",
        "https://github.com/a/../issues/1",
        "https://github.com/x/y/issues/0",
    ] {
        assert!(parse_issue(url).is_err());
    }
    assert!(issue_state("github", 541, &json!({"state":"closed","number":542})).is_err());
    assert!(
        issue_state(
            "github",
            541,
            &json!({"state":"closed","number":541,"pull_request":{}})
        )
        .is_err()
    );
    assert_eq!(
        issue_state("gitlab", 2, &json!({"state":"opened","iid":2})).unwrap(),
        "open"
    );
    assert_eq!(
        issue_state("github", 541, &json!({"state":"closed","number":541})).unwrap(),
        "closed"
    );
}
