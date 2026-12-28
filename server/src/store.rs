use crate::{
    project::{Incident, Policy, Sample},
    releases::Release,
    templates::valid_id,
    work::Work,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
use synapse_core::{
    Catalog, Check, Contract, Decision, Link, Metadata, Project, Service, Snapshot,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Editor,
    Admin,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub role: Role,
    pub hash: [u8; 32],
}

pub fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

impl Account {
    pub fn issue(role: Role) -> io::Result<(Self, String)> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| io::Error::other("Не удалось создать ключ."))?;
        let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        Ok((
            Self {
                role,
                hash: digest(&token),
            },
            token,
        ))
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Audit {
    at: String,
    actor: String,
    action: String,
    target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<Role>,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Source {
    Demo,
    New,
    Git {
        root: PathBuf,
        branch: String,
        project_id: String,
    },
}

impl Source {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::New => "new",
            Self::Git { .. } => "git",
        }
    }

    pub fn read_git(&self) -> Result<Snapshot, &'static str> {
        let Self::Git {
            root,
            branch,
            project_id,
        } = self
        else {
            return Err("Для проекта не настроен Git.");
        };
        let snapshot = Project::open(root, branch)
            .and_then(|mut p| p.refresh())
            .map_err(|_| "Проверьте локальную ветку и формат каталога в последнем коммите.")?;
        if snapshot.catalog.project.id != *project_id {
            return Err("ID проекта в ветке отличается от настроенного.");
        }
        Ok(snapshot)
    }
}

// Git YAML loads decisions from separate files. The private snapshot must persist them together.
#[derive(Serialize, Deserialize)]
#[serde(remote = "Catalog")]
struct StoredCatalog {
    project: Metadata,
    services: Vec<Service>,
    contracts: Vec<Contract>,
    links: Vec<Link>,
    checks: Vec<Check>,
    decisions: Vec<Decision>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Data {
    pub source: Source,
    pub version: String,
    pub revision: u64,
    pub access_revision: u64,
    #[serde(with = "StoredCatalog")]
    pub catalog: Catalog,
    pub editable: BTreeSet<String>,
    pub templates: BTreeMap<String, String>,
    pub users: BTreeMap<String, Account>,
    pub audit: Vec<Audit>,
    #[serde(default)]
    pub work: Work,
    #[serde(default)]
    pub history: Vec<Sample>,
    #[serde(default)]
    pub releases: Vec<Release>,
    #[serde(default)]
    pub policies: Vec<Policy>,
    #[serde(default)]
    pub incidents: Vec<Incident>,
}

impl Data {
    fn record(&mut self, actor: &str, action: &str, target: &str) {
        self.audit.insert(
            0,
            Audit {
                at: Utc::now().to_rfc3339(),
                actor: actor.into(),
                action: action.into(),
                target: target.into(),
                role: self
                    .users
                    .get(target)
                    .filter(|_| action.starts_with("user."))
                    .map(|u| u.role),
            },
        );
        self.audit.truncate(200);
    }

    pub fn sync(&mut self, snapshot: Snapshot) -> Result<(), String> {
        let mut next = snapshot.catalog;
        for service in &self.catalog.services {
            if !self.editable.contains(&service.id) {
                continue;
            }
            if let Some(git) = next.services.iter().find(|s| s.id == service.id) {
                if git != service {
                    return Err(format!(
                        "В Git и на сервере разные описания сервиса {}. Согласуйте их перед синхронизацией.",
                        service.id
                    ));
                }
                self.editable.remove(&service.id);
            } else {
                next.services.push(service.clone());
                if self.templates.contains_key(&service.id) {
                    next.contracts.push(crate::templates::health(&service.id));
                }
            }
        }
        next.validate()
            .map_err(|_| "Записи портала конфликтуют с каталогом Git.")?;
        self.templates
            .retain(|id, _| next.services.iter().any(|s| s.id == *id));
        self.catalog = next;
        self.work.reconcile(&self.catalog);
        self.version = snapshot.version;
        self.revision += 1;
        Ok(())
    }
}

pub struct Store {
    pub data: Data,
    dir: PathBuf,
    _lock: File,
}

impl Store {
    pub fn initialize(dir: &Path, args: &[String], admin: Account) -> Result<(), String> {
        let (source, catalog, version) = match args {
            [flag] if flag == "--demo" => {
                let demo = Snapshot::demo()?;
                (Source::Demo, demo.catalog, demo.version)
            }
            [flag, id, name] if flag == "--new" && valid_id(id) && !name.trim().is_empty() => {
                let catalog = Catalog {
                    project: Metadata {
                        id: id.clone(),
                        name: name.trim().into(),
                        format: 1,
                    },
                    services: vec![],
                    contracts: vec![],
                    links: vec![],
                    checks: vec![],
                    decisions: vec![],
                };
                (Source::New, catalog, "local".into())
            }
            [flag, path, branch, id] if flag == "--git" => {
                let root = fs::canonicalize(path).map_err(|_| "Проверьте путь к клону.")?;
                let source = Source::Git {
                    root,
                    branch: branch.clone(),
                    project_id: id.clone(),
                };
                let snapshot = source.read_git()?;
                (source, snapshot.catalog, snapshot.version)
            }
            _ => return Err(crate::USAGE.into()),
        };
        let mut data = Data {
            source,
            catalog,
            version,
            revision: 1,
            access_revision: 1,
            editable: BTreeSet::new(),
            templates: BTreeMap::new(),
            users: BTreeMap::from([("admin".into(), admin)]),
            audit: vec![],
            work: Work::default(),
            history: vec![],
            releases: vec![],
            incidents: vec![],
            policies: vec![],
        };
        data.sample();
        data.record("admin", "init", &data.catalog.project.id.clone());
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(dir)
            .map_err(|_| "Укажите новую папку в доступном каталоге.")?;
        save(dir, &data).map_err(|_| "Не удалось записать состояние.")?;
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let info = dir
                .symlink_metadata()
                .map_err(|_| "Сначала выполните init.")?;
            if !info.is_dir() || info.permissions().mode() & 0o077 != 0 {
                return Err(
                    "Папка состояния должна быть закрыта для других пользователей (0700).".into(),
                );
            }
        }
        let lock = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join("server.lock"))
            .map_err(|_| "Нет доступа к папке состояния.")?;
        lock.try_lock()
            .map_err(|_| "Папка занята. Проверьте, запущен ли сервер.")?;
        let bytes = fs::read(dir.join("state.json"))
            .map_err(|_| "Не удалось открыть состояние сервера.")?;
        let mut data: Data =
            serde_json::from_slice(&bytes).map_err(|_| "Повреждён файл состояния сервера.")?;
        if !matches!(data.source, Source::New) || !data.catalog.services.is_empty() {
            data.catalog
                .validate()
                .map_err(|_| "Повреждён каталог на сервере.")?;
        }
        if data.history.is_empty() {
            data.sample();
        }
        Ok(Self {
            dir: dir.into(),
            data,
            _lock: lock,
        })
    }

    pub fn commit(
        &mut self,
        mut next: Data,
        actor: &str,
        action: &str,
        target: &str,
    ) -> io::Result<()> {
        next.record(actor, action, target);
        if next.revision != self.data.revision {
            next.sample();
        }
        save(&self.dir, &next)?;
        self.data = next;
        Ok(())
    }

    pub fn rotate(&mut self) -> io::Result<String> {
        let (admin, token) = Account::issue(Role::Admin)?;
        let mut next = self.data.clone();
        next.users.insert("admin".into(), admin);
        next.access_revision += 1;
        self.commit(next, "local", "rotate-admin", "admin")?;
        Ok(token)
    }
}

fn save(dir: &Path, data: &Data) -> io::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&serde_json::to_vec(data)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join("state.json"))?;
    Ok(())
}
