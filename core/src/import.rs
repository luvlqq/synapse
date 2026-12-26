//! A scan suggests changes to a working copy. Nothing here writes files.
use crate::{
    Catalog, Contract, Kind, Link, Metadata, Repository, Scan, Service, storage::git_command,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::SystemTime,
};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    New,
    Changed,
    Existing,
    Stale,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub status: Status,
    contract: Contract,
    link: Option<Link>,
    external: Option<Service>,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub items: Vec<Item>,
    base: Catalog,
}

impl Plan {
    pub fn merge(&self, accepted: &BTreeSet<usize>) -> Result<Catalog, String> {
        let mut catalog = self.base.clone();
        let today = chrono::DateTime::<chrono::Utc>::from(SystemTime::now())
            .date_naive()
            .to_string();
        for index in accepted {
            let item = self
                .items
                .get(*index)
                .ok_or("Изменения устарели. Повторите анализ.")?;
            if !matches!(item.status, Status::New | Status::Changed) {
                continue;
            }
            if let Some(s) = &item.external
                && !catalog.services.iter().any(|e| e.id == s.id)
            {
                catalog.services.push(s.clone())
            }
            if let Some(c) = catalog
                .contracts
                .iter_mut()
                .find(|c| c.id == item.contract.id)
            {
                if item.link.is_none() {
                    c.source.clone_from(&item.contract.source)
                }
            } else {
                catalog.contracts.push(item.contract.clone())
            }
            if let Some(link) = &item.link {
                let mut next = link.clone();
                next.verified = today.clone();
                if let Some(l) = catalog
                    .links
                    .iter_mut()
                    .find(|l| l.contract == link.contract && l.consumer == link.consumer)
                {
                    *l = next;
                } else {
                    catalog.links.push(next)
                }
            }
        }
        catalog.validate()?;
        Ok(catalog)
    }
}

fn origin(repo: &Repository) -> Option<String> {
    let out = git_command(&repo.root)
        .args([
            "config",
            "--local",
            "--no-includes",
            "--get",
            "remote.origin.url",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = std::str::from_utf8(&out.stdout).ok()?.trim();
    let remote = if raw.contains("://") {
        Url::parse(raw).ok()?
    } else {
        let (host, path) = raw.strip_prefix("git@")?.split_once(':')?;
        Url::parse(&format!("ssh://{host}/{path}")).ok()?
    };
    if !matches!(remote.scheme(), "http" | "https" | "ssh") {
        return None;
    }
    let path = remote.path().trim_end_matches('/').trim_end_matches(".git");
    if path.split('/').count() < 3
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b))
    {
        return None;
    }
    let mut url = Url::parse(&format!("https://{}", remote.host_str()?)).ok()?;
    if remote.scheme() != "ssh" {
        url.set_port(remote.port()).ok()?;
    }
    url.set_path(path);
    Some(url.into())
}

fn source(repo: &Repository, base: &str, location: &str) -> Result<String, String> {
    let invalid = "Некорректный путь или номер строки в результатах анализа";
    let (path, line) = location.rsplit_once(':').ok_or(invalid)?;
    if !line.parse::<u32>().is_ok_and(|v| v > 0)
        || path.split('/').any(|p| matches!(p, "" | "." | ".."))
        || !path
            .chars()
            .all(|c| c.is_alphanumeric() || "/_-.@+ []()$".contains(c))
    {
        return Err(invalid.into());
    }
    if base.starts_with("repo://") {
        // shortcut: the local reference format only permits portable ASCII paths.
        if !path.is_ascii() || path.contains([' ', '[', ']', '(', ')', '$']) {
            return Ok(base.into());
        }
        return Ok(format!("{base}/{path}#L{line}"));
    }
    if repo.revision.is_empty() || !repo.revision.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Не указан коммит репозитория".into());
    }
    let path = url::form_urlencoded::byte_serialize(path.as_bytes())
        .collect::<String>()
        .replace("%2F", "/")
        .replace('+', "%20");
    let prefix = if base.starts_with("https://github.com/") {
        "blob"
    } else {
        "-/blob"
    };
    Ok(format!("{base}/{prefix}/{}/{path}#L{line}", repo.revision))
}

fn id_for(ids: &mut BTreeSet<String>, value: &str) -> String {
    let mut slug = value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    slug.truncate(110);
    if slug.is_empty() {
        slug = "service".into()
    }
    let mut id = slug.clone();
    let mut i = 1;
    while !ids.insert(id.clone()) {
        i += 1;
        id = format!("{slug}-{i}");
    }
    id
}

pub fn propose(
    scan: &Scan,
    chosen: &BTreeSet<String>,
    base: Option<&Catalog>,
    project_id: &str,
    project_name: &str,
) -> Result<Plan, String> {
    let mut catalog = base.cloned().unwrap_or_else(|| Catalog {
        project: Metadata {
            id: project_id.into(),
            name: project_name.into(),
            format: 1,
        },
        services: vec![],
        contracts: vec![],
        links: vec![],
        checks: vec![],
        decisions: vec![],
    });
    let mut ids: BTreeSet<_> = catalog
        .services
        .iter()
        .map(|s| s.id.clone())
        .chain(catalog.contracts.iter().map(|c| c.id.clone()))
        .chain(catalog.decisions.iter().map(|d| d.id.clone()))
        .collect();
    if catalog.project.id != project_id {
        return Err("ID проекта отличается от открытого каталога".into());
    }
    let mut repos = BTreeMap::new();
    let mut selected = BTreeSet::new();
    for repo in scan.repos.iter().filter(|r| chosen.contains(&r.name)) {
        let remote = origin(repo);
        let services = base.map_or(&[][..], |b| b.services.as_slice());
        let mut matching: Vec<_> = services
            .iter()
            .filter(|s| {
                remote.as_deref() == Some(s.repo.trim_end_matches('/').trim_end_matches(".git"))
                    || std::iter::once(&s.name)
                        .chain(&s.aliases)
                        .any(|s| s.eq_ignore_ascii_case(&repo.name))
            })
            .collect();
        if matching.is_empty() {
            matching.extend(
                services
                    .iter()
                    .filter(|s| s.id.eq_ignore_ascii_case(&repo.name)),
            );
        }
        let id = match matching.as_slice() {
            [s] => s.id.clone(),
            [] => {
                let id = id_for(&mut ids, &repo.name);
                catalog.services.push(Service {
                    id: id.clone(),
                    name: repo.name.clone(),
                    owner: "Не указан".into(),
                    purpose: "Не указано".into(),
                    repo: remote.clone().unwrap_or_else(|| format!("repo://{id}")),
                    system: None,
                    lifecycle: None,
                    docs: None,
                    runbook: None,
                    aliases: vec![],
                });
                id
            }
            _ => {
                return Err(format!(
                    "Несколько сервисов совпадают с {}. Уточните псевдонимы.",
                    repo.name
                ));
            }
        };
        if !selected.insert(id.clone()) {
            return Err(format!("Несколько репозиториев для {id}. Выберите один."));
        }
        let repo_url = remote.unwrap_or_else(|| format!("repo://{id}"));
        repos.insert(&repo.name, (id, repo, repo_url));
    }
    if repos.is_empty() {
        return Err("Выберите хотя бы один репозиторий".into());
    }
    let mut definitions = BTreeMap::new();
    let key = |id: &String, kind, service: &Option<String>, name: &String| {
        (
            id.clone(),
            kind,
            match service {
                Some(s) if kind == Kind::Grpc => format!("{s}/{name}"),
                _ => name.clone(),
            },
        )
    };
    for d in &scan.declarations {
        let Some((provider, p, p_url)) = repos.get(&d.provider) else {
            continue;
        };
        definitions
            .entry(key(provider, d.kind, &d.service, &d.name))
            .or_insert(Evidence {
                source: source(p, p_url, &d.definition)?,
                registered: d.registered,
                calls: BTreeMap::new(),
            });
    }
    for e in &scan.edges {
        let Some((provider, p, p_url)) = repos.get(&e.provider) else {
            continue;
        };
        let Some((consumer, c, c_url)) = repos.get(&e.consumer) else {
            continue;
        };
        let evidence = definitions
            .entry(key(provider, e.kind, &e.service, &e.name))
            .or_insert(Evidence {
                source: source(p, p_url, &e.definition)?,
                registered: true,
                calls: BTreeMap::new(),
            });
        evidence
            .calls
            .entry(consumer.clone())
            .or_insert(source(c, c_url, &e.usage)?);
    }
    // A shared driver name cannot establish that two clients use the same instance.
    let mut external = BTreeMap::new();
    for e in &scan.external {
        let Some((consumer, c, c_url)) = repos.get(&e.consumer) else {
            continue;
        };
        let name = format!("{} · {consumer}", e.name);
        let provider = external.entry(name.clone()).or_insert_with(|| {
            if let Some(s) = catalog
                .services
                .iter()
                .find(|s| s.name == name || s.aliases.contains(&name))
            {
                return s.clone();
            }
            let id = id_for(&mut ids, &format!("ext-{consumer}-{}", e.name));
            Service {
                repo: format!("repo://{id}"),
                id,
                name,
                owner: "Не указан".into(),
                purpose: format!("Внешняя зависимость · {}. Уточните экземпляр.", e.category),
                system: None,
                lifecycle: None,
                docs: None,
                runbook: None,
                aliases: vec![],
            }
        });
        let usage = source(c, c_url, &e.usage)?;
        definitions
            .entry((
                provider.id.clone(),
                Kind::External,
                format!("{} · {}", e.name, e.evidence),
            ))
            .or_insert(Evidence {
                source: usage.clone(),
                registered: true,
                calls: BTreeMap::from([(consumer.clone(), usage)]),
            });
    }
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    let mut found = BTreeSet::new();
    for ((provider, kind, name), e) in &definitions {
        let compatible = |c: &Contract| {
            let names = || std::iter::once(&c.name).chain(&c.aliases);
            if names().any(|s| s == name) {
                return true;
            }
            if *kind != Kind::Grpc {
                return false;
            }
            let Some((service, method)) = name.rsplit_once('/') else {
                return false;
            };
            let dotted = format!("{service}.{method}");
            if names().any(|s| s.trim_start_matches('/') == name || *s == dotted) {
                return true;
            }
            // A qualified RPC in the catalog takes precedence over the bare method.
            c.name == method
                && !c
                    .aliases
                    .iter()
                    .any(|a| a.contains('/') || a.ends_with(&format!(".{method}")))
                && definitions
                    .keys()
                    .filter(|(p, k, n)| {
                        p == provider && k == kind && n.rsplit('/').next() == Some(method)
                    })
                    .take(2)
                    .count()
                    == 1
        };
        let matches: Vec<_> = catalog
            .contracts
            .iter()
            .filter(|c| c.provider == *provider && c.kind == *kind && compatible(c))
            .collect();
        let (contract, status) = match matches.as_slice() {
            [c] => {
                if !found.insert(c.id.clone()) {
                    return Err(format!(
                        "Несколько определений соответствуют {}. Уточните псевдонимы.",
                        c.id
                    ));
                }
                let mut next = (*c).clone();
                let status = if next.source == e.source {
                    Status::Existing
                } else {
                    Status::Changed
                };
                next.source.clone_from(&e.source);
                (next, status)
            }
            [] => (
                Contract {
                    id: id_for(&mut ids, &format!("{provider}-{name}")),
                    provider: provider.clone(),
                    name: name.clone(),
                    kind: *kind,
                    schema: None,
                    aliases: vec![],
                    source: e.source.clone(),
                },
                Status::New,
            ),
            _ => {
                return Err(format!(
                    "Несколько контрактов соответствуют {provider} · {name}. Уточните псевдонимы."
                ));
            }
        };
        let title = format!("{kind:?} · {provider} · {name}");
        let ext = external.values().find(|s| s.id == *provider).cloned();
        if e.calls.is_empty() || status == Status::Changed {
            let note = if status == Status::Changed {
                format!("{} → {}", matches[0].source, e.source)
            } else if !e.registered {
                format!("Регистрация не найдена · {}", e.source)
            } else {
                format!("Без известного клиента в выборке · {}", e.source)
            };
            items.push(Item {
                title: title.clone(),
                detail: note,
                contract: contract.clone(),
                link: None,
                status,
                external: ext.clone(),
            });
        }
        for (consumer, usage) in &e.calls {
            let pair = (contract.id.clone(), consumer.clone());
            seen.insert(pair.clone());
            let prior = catalog
                .links
                .iter()
                .find(|l| l.contract == pair.0 && l.consumer == pair.1);
            let (status, detail) = match prior {
                Some(l) if l.source == *usage => (Status::Existing, usage.clone()),
                Some(l) => (Status::Changed, format!("{} → {usage}", l.source)),
                None => (Status::New, format!("{} · {usage}", e.source)),
            };
            let link = Link {
                contract: pair.0,
                consumer: pair.1,
                source: usage.clone(),
                verified: String::new(),
            };
            items.push(Item {
                title: format!("{title} · клиент {consumer}"),
                detail,
                contract: contract.clone(),
                link: Some(link),
                status,
                external: ext.clone(),
            });
        }
    }
    for c in &catalog.contracts {
        if selected.contains(&c.provider)
            && !found.contains(&c.id)
            && !catalog.links.iter().any(|l| l.contract == c.id)
        {
            items.push(Item {
                title: format!("{} · {}", c.provider, c.name),
                detail: format!(
                    "Определение не найдено. Сохраняем до ручной проверки · {}",
                    c.source
                ),
                contract: c.clone(),
                link: None,
                status: Status::Stale,
                external: None,
            });
        }
    }
    for l in &catalog.links {
        if !selected.contains(&l.consumer)
            || seen.contains(&(l.contract.clone(), l.consumer.clone()))
        {
            continue;
        }
        if let Some(c) = catalog.contracts.iter().find(|c| c.id == l.contract)
            && (selected.contains(&c.provider) || c.kind == Kind::External)
        {
            items.push(Item {
                title: format!("{} · {} · клиент {}", c.provider, c.name, l.consumer),
                detail: format!(
                    "Связь не найдена. Сохраняем до ручной проверки · {}",
                    l.source
                ),
                contract: c.clone(),
                link: None,
                status: Status::Stale,
                external: None,
            });
        }
    }
    Ok(Plan {
        base: catalog,
        items,
    })
}

struct Evidence {
    source: String,
    registered: bool,
    calls: BTreeMap<String, String>,
}
