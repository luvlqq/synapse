//! Compare two local commits without checking out files or running repository code.
use crate::{Kind, Snapshot, storage::git_command};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, hash_map::DefaultHasher},
    fmt::Write,
    hash::{Hash, Hasher},
    io::Read,
    path::Path,
    process::Stdio,
    sync::LazyLock,
};

pub struct Report {
    pub from: String,
    pub to: String,
    pub files: usize,
    pub skipped: usize,
    pub changes: Vec<Change>,
    pub markdown: String,
}

pub struct Change {
    pub name: String,
    pub path: String,
    pub reason: String,
    pub risk: bool,
    pub contracts: Vec<String>,
}

const READ_ERROR: &str = "Не удалось прочитать локальные объекты Git. Проверьте полноту клона.";
const MAX_BYTES: usize = 1_048_576;
const MAX_FILES: usize = 128;

fn read(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut child = git_command(root)
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| READ_ERROR)?;
    let mut data = vec![];
    let result = child
        .stdout
        .take()
        .unwrap()
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut data);
    let status = child.wait().map_err(|_| READ_ERROR)?;
    if data.len() > MAX_BYTES {
        return Err(
            "Слишком большой файл или диапазон Git. Сравните более близкие коммиты.".into(),
        );
    }
    if result.is_err() || !status.success() {
        return Err(READ_ERROR.into());
    }
    Ok(data)
}

fn commit(root: &Path, value: &str) -> Result<String, String> {
    let value = value.trim();
    let error = "Укажите существующую локальную ветку, тег или SHA коммита.";
    if value.is_empty()
        || value.len() > 256
        || value.starts_with('-')
        || value.contains("..")
        || !value
            .chars()
            .all(|c| c.is_alphanumeric() || "._/@-~^+".contains(c))
    {
        return Err(error.into());
    }
    let bytes = read(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{value}^{{commit}}"),
        ],
    )
    .map_err(|_| error)?;
    let oid = String::from_utf8(bytes).map_err(|_| error)?;
    let oid = oid.trim();
    if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(error.into());
    }
    Ok(oid.into())
}

#[derive(Default)]
struct Signature {
    shape: String,
    // Owners of a field in a schema, qualified by service for gRPC.
    methods: BTreeSet<String>,
    required: bool,
}

type Surface = BTreeMap<(Kind, String), Signature>;

fn proto(text: &str) -> Option<Surface> {
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?x)
        //[^\n]* | /\*(?s:.*?)(?:\*/|\z) | "(?:\\.|[^"\\])*" | '(?:\\.|[^'\\])*'
        | \bpackage\s+([\w.]+)\s*;
        | \b(message|service|enum)\s+(\w+)\s*\{
        | \brpc\s+(\w+)\s*\(\s*((?:stream\s+)?[\w.]+)\s*\)\s*returns\s*\(\s*((?:stream\s+)?[\w.]+)\s*\)
        | \b(?:(optional|required|repeated)\s+)?(map\s*<[\w.,\s]+>|[\w.]+)\s+(\w+)\s*=\s*(\d+)
        | \b(\w+)\s*=\s*(-?\d+)
        | [\{\}]
    "#).unwrap()
    });
    let mut package = "";
    let mut scopes = vec![];
    let mut surface = Surface::new();
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    for caps in TOKENS.captures_iter(text) {
        let group = |n| caps.get(n).map_or("", |v| v.as_str());
        if let Some(pkg) = caps.get(1) {
            package = pkg.as_str();
        } else if let Some(scope) = caps.get(2) {
            scopes.push((scope.as_str(), group(3)));
        } else if &caps[0] == "{" {
            scopes.push(("", ""));
        } else if &caps[0] == "}" {
            scopes.pop()?;
        } else if let Some(&(scope, parent)) = scopes.iter().rev().find(|(_, s)| !s.is_empty()) {
            let (name, shape) = match scope {
                "service" if caps.get(4).is_some() => {
                    let name = format!("{package}.{parent}/{}", group(4))
                        .trim_start_matches('.')
                        .to_owned();
                    let shape = format!("{} → {}", group(5), group(6))
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    methods.push((name.clone(), shape.clone()));
                    (name, shape)
                }
                "message" if caps.get(8).is_some() => {
                    let name = format!("{parent}.{}", group(9));
                    let shape = format!("{} {} = {}", group(7), group(8), group(10))
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    fields.push((parent, name.clone(), group(8)));
                    (name, shape)
                }
                "enum" if caps.get(11).is_some() => {
                    let name = format!("{parent}.{}", group(11));
                    fields.push((parent, name.clone(), ""));
                    (name, group(12).to_owned())
                }
                _ => continue,
            };
            if name.len() > 512 || shape.len() > 512 || surface.len() >= 4096 {
                return None;
            }
            surface.insert(
                (Kind::Grpc, name),
                Signature {
                    shape,
                    required: group(7) == "required",
                    ..Default::default()
                },
            );
        }
    }
    if !scopes.is_empty() || methods.len().saturating_mul(fields.len()) > 65_536 {
        return None;
    }
    let identifiers = |v: &str| {
        v.split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
    };
    for (rpc, shape) in methods {
        let mut types = identifiers(&shape);
        for _ in 0..8 {
            let count = types.len();
            for &(parent, ref name, ty) in &fields {
                if types.contains(parent) {
                    types.extend(identifiers(ty));
                    surface
                        .get_mut(&(Kind::Grpc, name.clone()))
                        .unwrap()
                        .methods
                        .insert(rpc.clone());
                }
            }
            if types.len() == count {
                break;
            }
        }
    }
    Some(surface)
}

// Compare operation shapes including reachable local references. Keep examples,
// descriptions and arbitrary literal values out of the report.
fn fingerprint(doc: &Value, op: &Value, budget: &mut usize) -> Option<String> {
    let mut hash = DefaultHasher::new();
    let mut stack = vec![op];
    let mut seen = BTreeSet::new();
    while let Some(node) = stack.pop() {
        *budget = budget.checked_sub(1)?;
        std::mem::discriminant(node).hash(&mut hash);
        match node {
            Value::Object(props) => {
                for (key, value) in props {
                    if matches!(
                        key.as_str(),
                        "description" | "example" | "examples" | "summary" | "externalDocs"
                    ) {
                        continue;
                    }
                    key.hash(&mut hash);
                    stack.push(value);
                    if key == "$ref"
                        && let Some(ptr) = value.as_str().and_then(|s| s.strip_prefix('#'))
                        && seen.insert(ptr)
                        && let Some(target) = doc.pointer(ptr)
                    {
                        stack.push(target);
                    }
                }
            }
            Value::Array(values) => stack.extend(values),
            _ => node.hash(&mut hash),
        }
    }
    Some(hash.finish().to_string())
}

fn schema(path: &str, text: &str) -> Option<Surface> {
    let mut result = Surface::new();
    let doc = serde_yaml_ng::from_str::<Value>(text).ok()?;
    let mut budget = 200_000;
    let mut add = |kind, name: String, op: &Value| {
        if !name.is_empty()
            && name.len() <= 256
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"{} /._-:~".contains(&c))
        {
            result.insert(
                (kind, name),
                Signature {
                    shape: fingerprint(&doc, op, &mut budget)?,
                    ..Default::default()
                },
            );
        }
        Some(())
    };
    if doc.get("openapi").is_some() || doc.get("swagger").is_some() {
        doc["paths"].as_object()?;
        for (name, op) in crate::matcher::openapi_paths(&doc) {
            add(Kind::Http, name, op)?;
        }
    } else if doc.get("asyncapi").is_some() {
        for (name, item) in doc["channels"].as_object()? {
            add(
                Kind::Event,
                item["address"].as_str().unwrap_or(name).into(),
                item,
            )?;
        }
    } else if (path.ends_with(".avsc")
        || path.ends_with(".schema.json")
        || path.starts_with("events/")
        || path.contains("/events/"))
        && let Some(name) = doc["name"].as_str().or_else(|| doc["title"].as_str())
    {
        add(Kind::Event, name.into(), &doc)?;
    } else {
        return None;
    }
    Some(result)
}

fn supported(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap();
    match file.rsplit('.').next().unwrap() {
        "go" => !file.ends_with(".pb.go") && !file.ends_with("_test.go"),
        "proto" | "graphql" | "gql" | "avsc" => true,
        "yaml" | "yml" | "json" => {
            crate::matcher::is_spec(path)
                || file.starts_with("asyncapi.")
                || file.ends_with(".schema.json")
                || path
                    .split('/')
                    .any(|p| matches!(p, "events" | "schemas" | "openapi" | "asyncapi"))
        }
        _ => false,
    }
}

fn surface(path: &str, text: &str) -> Option<Surface> {
    if path.ends_with(".proto") {
        return proto(text);
    }
    if path.ends_with(".graphql") || path.ends_with(".gql") {
        use graphql_parser::schema::{Definition, TypeDefinition, parse_schema};
        let mut result = Surface::new();
        let doc = parse_schema::<&str>(text).ok()?;
        for definition in doc.definitions {
            if let Definition::TypeDefinition(TypeDefinition::Object(object)) = definition
                && matches!(object.name, "Query" | "Mutation" | "Subscription")
            {
                for field in object.fields {
                    let name = format!("GraphQL {}.{}", object.name, field.name);
                    let args = field
                        .arguments
                        .into_iter()
                        .map(|arg| (arg.name, arg.value_type))
                        .collect::<BTreeMap<_, _>>();
                    let shape = format!("{args:?} {:?}", field.field_type);
                    result.insert(
                        (Kind::Http, name),
                        Signature {
                            shape,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        return Some(result);
    }
    if !path.ends_with(".go") {
        return schema(path, text);
    }
    Some(
        crate::matcher::extract(path, text)
            .into_iter()
            .filter(|f| f.provider)
            .map(|f| ((f.kind, f.name), Signature::default()))
            .collect(),
    )
}

fn matches_name(kind: Kind, name: &str, candidate: &str) -> bool {
    static PARAM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{[^{}]*\}|:[\w-]+").unwrap());
    match kind {
        Kind::Http => PARAM.replace_all(name, "{}") == PARAM.replace_all(candidate, "{}"),
        Kind::Grpc if name.contains('/') => {
            let (service, method) = name.split_once('/').unwrap();
            candidate == method
                || candidate.trim_start_matches('/') == name
                || candidate == format!("{service}.{method}")
        }
        _ => name == candidate,
    }
}

fn contracts(
    snapshot: Option<&Snapshot>,
    repo: &str,
    path: &str,
    key: &(Kind, String),
    sig: &Signature,
) -> Vec<String> {
    let Some(snap) = snapshot else { return vec![] };
    let catalog = &snap.catalog;
    catalog
        .contracts
        .iter()
        .filter(|contract| {
            if contract.kind != key.0 {
                return false;
            }
            let Some(service) = catalog.services.iter().find(|s| s.id == contract.provider) else {
                return false;
            };
            if ![&service.id, &service.name]
                .into_iter()
                .chain(&service.aliases)
                .any(|s| s.eq_ignore_ascii_case(repo))
                && !service
                    .repo
                    .trim_end_matches('/')
                    .trim_end_matches(".git")
                    .ends_with(&format!("/{repo}"))
            {
                return false;
            }
            if sig.methods.is_empty() && key.0 == Kind::Grpc && !key.1.contains('/') {
                // Imported .proto types may refer to a definition without a local RPC.
                return contract
                    .source
                    .split(['?', '#'])
                    .next()
                    .is_some_and(|s| s.ends_with(&format!("/{path}")));
            }
            let names = std::iter::once(&contract.name).chain(&contract.aliases);
            let qualified = key.0 == Kind::Grpc && names.clone().any(|name| name.contains('/'));
            names
                .filter(|name| !qualified || name.contains('/'))
                .any(|candidate| {
                    if sig.methods.is_empty() {
                        matches_name(key.0, &key.1, candidate)
                    } else {
                        sig.methods
                            .iter()
                            .any(|name| matches_name(key.0, name, candidate))
                    }
                })
        })
        .map(|c| c.id.clone())
        .collect()
}

pub fn compare(
    root: &Path,
    repo: &str,
    before: &str,
    after: &str,
    snapshot: Option<&Snapshot>,
) -> Result<Report, String> {
    if snapshot.is_some_and(|s| s.draft) {
        return Err("Для сравнения доступен только общий снимок.".into());
    }
    let from = commit(root, before).map_err(|e| format!("База. {e}"))?;
    let to = commit(root, after).map_err(|e| format!("Новая версия. {e}"))?;
    let bytes = read(
        root,
        &[
            "diff-tree",
            "-r",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "-z",
            &from,
            &to,
            "--",
        ],
    )?;
    let mut report = Report {
        from,
        to,
        files: 0,
        skipped: 0,
        changes: vec![],
        markdown: String::new(),
    };
    let mut entries = bytes.split(|&v| v == 0);
    let mut analyzed = 0;
    while let Some(header) = entries.next().filter(|h| !h.is_empty()) {
        let path = entries.next().ok_or(READ_ERROR)?;
        report.files += 1;
        let Ok(path) = std::str::from_utf8(path) else {
            report.skipped += 1;
            continue;
        };
        let header = std::str::from_utf8(header).map_err(|_| READ_ERROR)?;
        let data = header.split_whitespace().collect::<Vec<_>>();
        let [left, right, old, new, _] = data.as_slice() else {
            return Err(READ_ERROR.into());
        };
        if ![left.trim_start_matches(':'), right]
            .iter()
            .all(|m| m.starts_with("100") || *m == "000000")
            || !path.split('/').all(|part| {
                !part.starts_with('.')
                    && !matches!(
                        part,
                        "vendor" | "generated" | "node_modules" | "testdata" | "target" | "dist"
                    )
                    && part
                        .chars()
                        .all(|c| c.is_alphanumeric() || "._- ".contains(c))
            })
            || !supported(path)
            || analyzed >= MAX_FILES
        {
            report.skipped += 1;
            continue;
        }
        analyzed += 1;
        let load = |id: &str| -> Result<Surface, String> {
            if id.bytes().all(|b| b == b'0') {
                return Ok(Surface::new());
            }
            let blob = read(root, &["cat-file", "blob", id])?;
            surface(path, std::str::from_utf8(&blob).map_err(|_| READ_ERROR)?)
                .ok_or_else(|| READ_ERROR.to_owned())
        };
        let (Ok(old), Ok(new)) = (load(old), load(new)) else {
            report.skipped += 1;
            continue;
        };
        if old.is_empty() && new.is_empty() {
            report.skipped += 1;
            continue;
        }
        for key in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
            let (sig, reason, risk) = match (old.get(key), new.get(key)) {
                (Some(a), Some(b)) if a.shape != b.shape => {
                    let reason = if key.0 == Kind::Grpc {
                        format!("{} → {}", a.shape, b.shape)
                    } else {
                        "Изменена схема".into()
                    };
                    (a, reason, true)
                }
                (Some(a), None) => (a, "Удалено".into(), true),
                (None, Some(b)) if b.required => (b, "Добавлено обязательное поле".into(), true),
                (None, Some(b)) => (b, "Добавлено".into(), false),
                _ => continue,
            };
            report.changes.push(Change {
                name: key.1.clone(),
                path: path.into(),
                reason,
                risk,
                contracts: contracts(snapshot, repo, path, key, sig),
            });
        }
    }
    let mut out = format!(
        "# Git · `{}`\n\n`{}` → `{}`\n\nИзменено файлов · {}. Пропущено или не распознано · {}.\n\n",
        repo.replace(['`', '\n', '\r'], " "),
        report.from,
        report.to,
        report.files,
        report.skipped
    );
    out.push_str("Статический анализ неполный. Проверьте совместимость вручную.\n\n");
    let mut ids = BTreeSet::new();
    for change in &report.changes {
        let action = if change.risk {
            "Проверить совместимость со старым клиентом"
        } else {
            "Проверить новый сценарий"
        };
        let gap = if change.contracts.is_empty() {
            " · нет соответствия в общем каталоге"
        } else {
            ""
        };
        writeln!(
            out,
            "- [ ] {action} · `{}` · `{}` · `{}`{gap}",
            change.name, change.reason, change.path
        )
        .unwrap();
        ids.extend(&change.contracts);
    }
    if let Some(snap) = snapshot {
        writeln!(out, "\nОбщий снимок · `{}`", snap.version).unwrap();
        for id in ids {
            out.push('\n');
            out.push_str(&snap.markdown(id)?);
        }
    } else {
        out.push_str("\nНет общего снимка. Потребители и их проверки неизвестны.\n");
    }
    report.markdown = out;
    Ok(report)
}
