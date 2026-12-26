use crate::{
    Kind,
    matcher::{Fact, extract, go},
    storage::git_command,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
};

#[derive(Serialize, Default)]
pub struct Scan {
    pub repos: Vec<Repository>,
    pub edges: Vec<Candidate>,
    pub declarations: Vec<Declaration>,
    pub unresolved: Vec<Unresolved>,
    pub external: Vec<External>,
    pub tests: Vec<TestHint>,
    pub warnings: Vec<String>,
}

#[derive(Serialize)]
pub struct TestHint {
    pub repo: String,
    pub kind: Kind,
    pub name: String,
    pub source: String,
}

#[derive(Serialize)]
pub struct Repository {
    pub name: String,
    pub branch: String,
    pub revision: String,
    pub files: usize,
    #[serde(skip)]
    pub root: PathBuf,
}

#[derive(Serialize)]
pub struct Candidate {
    pub kind: Kind,
    pub name: String,
    pub provider: String,
    pub definition: String,
    pub consumer: String,
    pub usage: String,
    pub also: Vec<String>,
    pub service: Option<String>,
}

#[derive(Serialize)]
pub struct Declaration {
    pub kind: Kind,
    pub name: String,
    pub service: Option<String>,
    pub provider: String,
    pub definition: String,
    pub registered: bool,
}

#[derive(Serialize)]
pub struct Unresolved {
    pub kind: Kind,
    pub name: String,
    pub consumer: String,
    pub usage: String,
    pub reason: &'static str,
}

#[derive(Serialize)]
pub struct External {
    pub category: &'static str,
    pub name: String,
    pub evidence: String,
    pub consumer: String,
    pub usage: String,
}

fn allowed(name: &str) -> bool {
    allowed_component(name, "")
}

fn allowed_component(name: &str, extra: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "-_. ".contains(c) || extra.contains(c))
        && !matches!(
            name,
            "node_modules"
                | "vendor"
                | "dist"
                | "build"
                | "target"
                | "coverage"
                | "__tests__"
                | "testdata"
                | "generated"
                | "gen"
        )
}

fn find_repos(
    dir: &Path,
    depth: usize,
    paths: &mut Vec<PathBuf>,
    budget: &mut usize,
) -> Result<(), String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("Слишком много папок. Выберите меньшую область.")?;
    if let Ok(meta) = dir.join(".git").symlink_metadata() {
        if meta.is_dir() {
            if paths.len() >= 32 {
                return Err(
                    "Найдено больше 32 репозиториев. Выберите папку одного проекта.".into(),
                );
            }
            paths.push(dir.to_owned());
        }
        return Ok(());
    }
    if depth == 0 {
        return Ok(());
    }
    for e in
        fs::read_dir(dir).map_err(|_| "Не удалось прочитать папку. Проверьте права доступа.")?
    {
        let e = e.map_err(|_| "Ошибка чтения папки")?;
        if e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name().to_str().is_some_and(allowed) {
            find_repos(&e.path(), depth - 1, paths, budget)?;
        }
    }
    Ok(())
}

const GIT: &str = "Не удалось прочитать локальный Git.";
fn revision(root: &Path) -> Result<(String, String), String> {
    for (branch, reference) in [
        ("origin/main", "refs/remotes/origin/main"),
        ("main", "refs/heads/main"),
        ("origin/master", "refs/remotes/origin/master"),
        ("master", "refs/heads/master"),
        ("HEAD", "HEAD"),
    ] {
        let out = git_command(root)
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{reference}^{{commit}}"),
            ])
            .output()
            .map_err(|_| GIT)?;
        if out.status.success() {
            return Ok((
                branch.into(),
                String::from_utf8_lossy(&out.stdout).trim().into(),
            ));
        }
    }
    Err("Нет коммитов для анализа.".into())
}

struct Finding {
    fact: Fact,
    repo: String,
    source: String,
    registered: bool,
}

fn read_repo(
    repo: &mut Repository,
    remaining: &mut usize,
    external: &mut Vec<External>,
    tests: &mut Vec<TestHint>,
) -> Result<Vec<Finding>, String> {
    let out = git_command(&repo.root)
        .args(["ls-tree", "-rlz", &repo.revision])
        .output()
        .map_err(|_| GIT)?;
    if !out.status.success() {
        return Err(GIT.into());
    }
    let mut blobs = Vec::new();
    for entry in out.stdout.split(|b| *b == 0) {
        let Ok(line) = std::str::from_utf8(entry) else {
            continue;
        };
        let Some((info, path)) = line.split_once('\t') else {
            continue;
        };
        let generated = path.ends_with("_grpc.pb.go");
        if !info.starts_with("100")
            || !path.split('/').all(|c| {
                allowed_component(c, "[]()$") || (generated && matches!(c, "gen" | "generated"))
            })
            || (![
                ".go", ".proto", ".ts", ".tsx", ".js", ".jsx", ".graphql", ".gql", ".sql",
            ]
            .iter()
            .any(|e| path.ends_with(e))
                && !crate::matcher::is_spec(path))
            || (!generated
                && [".pb.go", ".min.", ".d.ts"]
                    .iter()
                    .any(|s| path.contains(s)))
        {
            continue;
        }
        let mut fields = info.split_whitespace();
        let oid = fields.nth(2).ok_or(GIT)?;
        let size = fields
            .next()
            .and_then(|v| v.parse::<usize>().ok())
            .ok_or(GIT)?;
        if size > 512 * 1024 {
            continue;
        }
        *remaining = remaining
            .checked_sub(size)
            .ok_or("Объём исходников больше 64 МиБ. Выберите меньшую папку.")?;
        blobs.push((oid, path, size));
        if blobs.len() > 5000 {
            return Err("Больше 5000 файлов в репозитории.".into());
        }
    }
    let mut child = git_command(&repo.root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| GIT)?;
    let result = (|| -> std::io::Result<_> {
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut findings = Vec::new();
        let mut registrations = BTreeSet::new();
        let mut integrations = BTreeSet::new();
        let first = external.len();
        let mut sources = Vec::new();
        let mut packages = BTreeMap::<_, go::Package>::new();
        let dir = |path: &str| Path::new(path).parent().unwrap().to_path_buf();
        for (oid, path, size) in blobs {
            writeln!(stdin, "{oid}")?;
            let mut header = String::new();
            stdout.read_line(&mut header)?;
            if header != format!("{oid} blob {size}\n") {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            let mut data = vec![0; size + 1];
            stdout.read_exact(&mut data)?;
            let Ok(text) = std::str::from_utf8(&data[..size]) else {
                continue;
            };
            repo.files += 1;
            if path.ends_with("_test.go") || path.contains(".test.") || path.contains(".spec.") {
                tests.extend(extract(path, text).into_iter().map(|f| TestHint {
                    repo: repo.name.clone(),
                    kind: f.kind,
                    name: match f.service {
                        Some(service) => format!("{service}/{}", f.name),
                        None => f.name,
                    },
                    source: format!("{path}:{}", f.line),
                }));
                if tests.len() > 10000 {
                    return Err(std::io::ErrorKind::InvalidData.into());
                }
                continue;
            }
            if path.ends_with(".go") && !path.ends_with("_grpc.pb.go") {
                registrations.extend(crate::matcher::registrations(text));
                packages.entry(dir(path)).or_default().collect(text);
            }
            sources.push((path, text.to_owned()));
        }
        sources.sort_by_key(|(path, _)| {
            crate::matcher::is_spec(path) || path.ends_with("_grpc.pb.go")
        });
        let mut definitions = BTreeSet::new();
        for (path, text) in &sources {
            let (facts, deps) = if path.ends_with(".go") && !path.ends_with("_grpc.pb.go") {
                go::analyze(text, &packages[&dir(path)])
            } else {
                (extract(path, text), vec![])
            };
            for dep in crate::external::extract(path, text).into_iter().chain(deps) {
                if integrations.insert((dep.name.clone(), dep.evidence.clone())) {
                    if integrations.len() > 10000 {
                        return Err(std::io::ErrorKind::InvalidData.into());
                    }
                    external.push(External {
                        category: dep.category,
                        name: dep.name,
                        evidence: dep.evidence,
                        consumer: repo.name.clone(),
                        usage: format!("{path}:{}", dep.line),
                    });
                }
            }
            for fact in facts {
                if fact.provider
                    && !definitions.insert((fact.kind, fact.service.clone(), fact.name.clone()))
                {
                    continue;
                }
                findings.push(Finding {
                    repo: repo.name.clone(),
                    source: format!("{path}:{}", fact.line),
                    fact,
                    registered: false,
                });
                if findings.len() > 10000 {
                    return Err(std::io::ErrorKind::InvalidData.into());
                }
            }
        }
        let deps = &mut external[first..];
        let driver = |name: &str| deps.iter().any(|d| d.name == name);
        if let Some(single) = match (driver("PostgreSQL"), driver("MySQL")) {
            (true, false) => Some("PostgreSQL"),
            (false, true) => Some("MySQL"),
            _ => None,
        } {
            for dep in deps.iter_mut().filter(|d| d.name == "SQL") {
                dep.name = single.into();
            }
        }
        for f in &mut findings {
            f.registered = f.fact.kind != Kind::Grpc
                || f.fact
                    .service
                    .as_deref()
                    .and_then(|s| s.rsplit('.').next())
                    .is_some_and(|s| registrations.contains(s));
        }
        Ok(findings)
    })();
    let status = child.wait().map_err(|_| GIT)?;
    if !status.success() {
        return Err(GIT.into());
    }
    result.map_err(|_| GIT.into())
}

fn same_service(full: &str, short: &str) -> bool {
    full == short || (!short.contains('.') && full.rsplit('.').next() == Some(short))
}

fn pair(facts: &[Finding], scan: &mut Scan) {
    // A client often vendors a copy of the server's .proto. Only registered
    // services take part in pairing. Keep other unique declarations for review.
    let mut providers = BTreeMap::new();
    let mut defined = BTreeSet::new();
    let mut schemas = BTreeMap::new();
    let definitions = || facts.iter().filter(|f| f.fact.provider);
    for f in definitions().filter(|f| f.registered) {
        providers
            .entry((f.fact.kind, f.fact.name.as_str()))
            .or_insert_with(Vec::new)
            .push(f);
        defined.insert((&f.fact.service, &f.fact.name));
    }
    for f in definitions() {
        if let Some(service) = f.fact.service.as_ref() {
            schemas
                .entry((&f.repo, &f.fact.name))
                .or_insert_with(BTreeSet::new)
                .insert(service);
        }
        if !f.registered && !defined.insert((&f.fact.service, &f.fact.name)) {
            continue;
        }
        scan.declarations.push(Declaration {
            kind: f.fact.kind,
            name: f.fact.name.clone(),
            service: f.fact.service.clone(),
            provider: f.repo.clone(),
            definition: f.source.clone(),
            registered: f.registered,
        });
    }
    let mut seen = BTreeMap::new();
    let mut missing = BTreeSet::new();
    scan.tests.retain_mut(|test| {
        if test.kind != Kind::Grpc {
            return true;
        }
        let (service, name) = test.name.split_once('/').unwrap_or(("", &test.name));
        let mut matches = providers
            .get(&(Kind::Grpc, name))
            .into_iter()
            .flatten()
            .filter_map(|p| p.fact.service.as_deref())
            .filter(|s| service.is_empty() || same_service(s, service));
        let Some(full) = matches.next() else {
            return false;
        };
        if matches.any(|s| s != full) {
            return false;
        }
        test.name = format!("{full}/{name}");
        true
    });
    let services = definitions()
        .filter_map(|f| f.fact.service.as_deref()?.rsplit('.').next())
        .collect::<BTreeSet<_>>();
    for client in facts.iter().filter(|f| !f.fact.provider) {
        let key = (client.fact.kind, client.fact.name.as_str());
        let mut options = providers.get(&key).cloned().unwrap_or_default();
        if key.0 == Kind::Grpc
            && let Some(service) = &client.fact.service
        {
            // A *Client type alone is also common in non-gRPC SDKs.
            if !service.contains('.') && !services.contains(service.as_str()) {
                continue;
            }
            options.retain(|p| {
                p.fact
                    .service
                    .as_ref()
                    .is_some_and(|s| same_service(s, service))
            });
        }
        if key.0 == Kind::Grpc
            && let Some(local) = schemas.get(&(&client.repo, &client.fact.name))
        {
            options.retain(|p| p.fact.service.as_ref().is_some_and(|s| local.contains(s)));
        }
        if client.fact.api_fetch
            && let Some((method, path)) = key.1.split_once(' ')
        {
            let prefixed = format!("{method} /api{path}");
            if let Some(extra) = providers.get(&(Kind::Http, prefixed.as_str())) {
                options.extend(extra);
            }
        }
        let [p] = options.as_slice() else {
            if missing.insert((&client.repo, key)) {
                scan.unresolved.push(Unresolved {
                    kind: key.0,
                    name: key.1.to_owned(),
                    consumer: client.repo.clone(),
                    usage: client.source.clone(),
                    reason: if options.is_empty() && key.0 == Kind::Grpc {
                        "Нет подходящего .proto и регистрации. Проверить протокол вызова"
                    } else if options.is_empty() {
                        "Поставщик не найден"
                    } else {
                        "Несколько поставщиков"
                    },
                });
            }
            continue;
        };
        if p.repo == client.repo {
            continue;
        }
        let id = (&p.repo, &client.repo, &p.source, &p.fact.name);
        if let Some(&i) = seen.get(&id) {
            let link: &mut Candidate = &mut scan.edges[i];
            if link.usage != client.source && link.also.last() != Some(&client.source) {
                link.also.push(client.source.clone())
            }
            continue;
        }
        seen.insert(id, scan.edges.len());
        scan.edges.push(Candidate {
            kind: p.fact.kind,
            name: p.fact.name.clone(),
            service: p.fact.service.clone(),
            provider: p.repo.clone(),
            definition: p.source.clone(),
            consumer: client.repo.clone(),
            usage: client.source.clone(),
            also: vec![],
        });
    }
    let ambiguous = scan
        .unresolved
        .iter()
        .filter(|u| u.reason == "Несколько поставщиков")
        .count();
    if ambiguous > 0 {
        scan.warnings
            .push(format!("Неоднозначных вызовов · {ambiguous}"))
    }
}

pub fn discover(root: &Path) -> Result<Scan, String> {
    let root = root
        .canonicalize()
        .map_err(|_| "Выберите доступную папку проектов")?;
    let mut paths = Vec::new();
    let mut budget = 3000;
    find_repos(&root, 3, &mut paths, &mut budget)?;
    paths.sort();
    let mut scan = Scan::default();
    let mut facts = Vec::new();
    let mut remaining = 64 * 1024 * 1024;
    for dir in paths {
        let name = if root == dir {
            dir.file_name()
                .and_then(|s| s.to_str())
                .filter(|s| allowed(s))
                .ok_or("Выберите папку с обычным именем")?
                .to_owned()
        } else {
            dir.strip_prefix(&root)
                .unwrap()
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        };
        let (branch, revision) = match revision(&dir) {
            Ok(tip) => tip,
            Err(e) => {
                scan.warnings.push(format!("{name} · {e}"));
                continue;
            }
        };
        let mut repo = Repository {
            name,
            branch,
            revision,
            files: 0,
            root: dir,
        };
        facts.extend(read_repo(
            &mut repo,
            &mut remaining,
            &mut scan.external,
            &mut scan.tests,
        )?);
        scan.repos.push(repo);
    }
    if scan.repos.is_empty() {
        return Err("Нет доступных Git-репозиториев с коммитами на глубине до трёх папок.".into());
    }
    pair(&facts, &mut scan);
    Ok(scan)
}
