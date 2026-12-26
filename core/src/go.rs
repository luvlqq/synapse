use super::{Fact, Kind, basic};
use crate::external::Dependency;
use std::collections::BTreeMap;
use tree_sitter::{Node, Parser, Tree};

fn parse(text: &str) -> Tree {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .unwrap();
    parser.parse(text, None).unwrap()
}

// Iterative traversal also works for deeply nested literals.
fn walk(root: Node<'_>, mut visit: impl FnMut(Node<'_>)) {
    let mut cursor = root.walk();
    loop {
        visit(cursor.node());
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

fn field<'a>(node: Node<'_>, key: &str, text: &'a str) -> &'a str {
    node.child_by_field_name(key)
        .map_or("", |n| &text[n.byte_range()])
}

fn literal(value: &str) -> Option<&str> {
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '`'))?;
    let value = value.strip_prefix(quote)?.strip_suffix(quote)?;
    (!value.contains(quote)).then_some(value)
}

#[derive(Default)]
pub(crate) struct Package {
    constants: BTreeMap<String, String>,
    fields: BTreeMap<(String, String), String>,
}

impl Package {
    pub(crate) fn collect(&mut self, text: &str) {
        if !text.contains("const") && !text.contains("struct") {
            return;
        }
        let tree = parse(text);
        let root = tree.root_node();
        for decl in root.named_children(&mut root.walk()) {
            match decl.kind() {
                "const_declaration" => {
                    for spec in decl.named_children(&mut decl.walk()) {
                        if let Some(value) = literal(field(spec, "value", text)) {
                            self.constants
                                .insert(field(spec, "name", text).into(), value.into());
                        }
                    }
                }
                "type_declaration" => {
                    for spec in decl.named_children(&mut decl.walk()) {
                        let ty = field(spec, "name", text);
                        walk(spec, |f| {
                            if f.kind() == "field_declaration" {
                                self.fields.insert(
                                    (ty.into(), field(f, "name", text).into()),
                                    field(f, "type", text).into(),
                                );
                            }
                        });
                    }
                }
                _ => {}
            }
        }
    }
}

fn client_type(ty: &str) -> Option<&str> {
    let service = ty.rsplit('.').next()?.strip_suffix("Client")?;
    (service.chars().next()?.is_ascii_uppercase()
        && service
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    .then_some(service)
}

// Generated helpers are never registrations or call sites. Only keep method constants.
pub(crate) fn signatures(text: &str) -> Vec<Fact> {
    let tree = parse(text);
    let mut facts = Vec::new();
    walk(tree.root_node(), |node| {
        if node.kind() == "const_spec"
            && field(node, "name", text).ends_with("_FullMethodName")
            && let Some((service, method)) = literal(field(node, "value", text))
                .and_then(|v| v.strip_prefix('/'))
                .and_then(|v| v.split_once('/'))
            && topic(service)
            && topic(method)
        {
            facts.push(Fact {
                kind: Kind::Grpc,
                service: Some(service.into()),
                name: method.into(),
                provider: true,
                api_fetch: false,
                line: node.start_position().row + 1,
            });
        }
    });
    facts
}

fn constructor(value: &str) -> Option<&str> {
    let (function, _) = value.split_once('(')?;
    client_type(function.trim())?
        .strip_prefix("New")
        .filter(|s| !s.is_empty())
}

fn topic(value: &str) -> bool {
    value.len() <= 249
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

// Keep a short namespace only. The suffix may contain a user ID, token or account name.
fn key_prefix(expr: &str) -> String {
    let first = expr
        .strip_prefix("fmt.Sprintf(")
        .unwrap_or(expr)
        .split([',', '+'])
        .next()
        .unwrap_or("")
        .trim();
    if let Some((prefix, _)) = literal(first).and_then(|key| key.split_once(':'))
        && prefix.len() <= 32
        && prefix.starts_with(|c: char| c.is_ascii_alphabetic())
        && prefix
            .bytes()
            .all(|c| c.is_ascii_alphabetic() || b"-_".contains(&c))
    {
        return format!("{prefix}:{{}}");
    }
    "· ключ скрыт".into()
}

pub(crate) fn analyze<'a>(text: &'a str, package: &'a Package) -> (Vec<Fact>, Vec<Dependency>) {
    let mut facts = basic("code.go", text);
    let mut deps = vec![];
    let tree = parse(text);
    let mut imports = BTreeMap::new();
    // Name, scope end, initializer or explicit type. A later assignment can invalidate a binding.
    let mut locals = Vec::new();
    let mut scope = vec![text.len()];
    walk(tree.root_node(), |node| {
        let start = node.start_byte();
        while scope.last().is_some_and(|&end| end <= start) {
            scope.pop();
        }
        while locals.last().is_some_and(|&(_, end, _)| end <= start) {
            locals.pop();
        }
        let line = node.start_position().row + 1;
        let f = |name| field(node, name, text);
        match node.kind() {
            "import_spec" => {
                if let Some(path) = literal(f("path")) {
                    let alias = match (f("name"), path) {
                        ("", "github.com/segmentio/kafka-go") => "kafka",
                        ("", _) => path.rsplit('/').next().unwrap(),
                        (name, _) => name,
                    };
                    imports.insert(alias, path);
                }
                return;
            }
            "function_declaration" | "method_declaration" | "func_literal" | "block" => {
                scope.push(node.end_byte());
                return;
            }
            "const_spec"
            | "parameter_declaration"
            | "var_spec"
            | "short_var_declaration"
            | "assignment_statement" => {
                let (name, value) = if !f("left").is_empty() {
                    (f("left"), f("right"))
                } else {
                    (
                        f("name"),
                        if f("type").is_empty() {
                            f("value")
                        } else {
                            f("type")
                        },
                    )
                };
                if !name.is_empty() {
                    locals.push((name, *scope.last().unwrap_or(&text.len()), value));
                }
                return;
            }
            "call_expression" | "composite_literal" => {}
            _ => return,
        }
        let binding = |name: &str| {
            locals
                .iter()
                .rev()
                .find(|(key, _, _)| *key == name)
                .map(|&(_, _, v)| v)
        };
        let resolve = |key| {
            literal(key).or_else(|| {
                if let Some(bound) = binding(key) {
                    literal(bound)
                } else {
                    package.constants.get(key).map(String::as_str)
                }
            })
        };
        let mut event = |value: &'a str, provider: bool, line: usize| {
            if let Some(name) = resolve(value).filter(|v| topic(v)) {
                facts.push(Fact {
                    kind: Kind::Event,
                    service: None,
                    name: name.into(),
                    provider,
                    api_fetch: false,
                    line,
                });
            }
        };
        if node.kind() == "composite_literal" {
            let Some((pkg, ty)) = f("type").split_once('.') else {
                return;
            };
            let kafka =
                pkg == "kafka" || imports.get(pkg) == Some(&"github.com/segmentio/kafka-go");
            let sarama = imports.get(pkg).is_some_and(|s| s.ends_with("/sarama"));
            let franz = imports.get(pkg).is_some_and(|s| s.ends_with("/kgo"));
            if !(kafka && matches!(ty, "ReaderConfig" | "WriterConfig" | "Writer" | "Message")
                || sarama && ty == "ProducerMessage"
                || franz && ty == "Record")
            {
                return;
            }
            let Some(body) = node.child_by_field_name("body") else {
                return;
            };
            if imports.contains_key(pkg) {
                let evidence = match ty {
                    "ReaderConfig" => "consumer · kafka.NewReader",
                    "Record" => "producer · kgo.Record",
                    "ProducerMessage" => "producer · sarama.ProducerMessage",
                    _ => "producer · kafka.Writer",
                };
                deps.push(Dependency {
                    name: "Kafka".into(),
                    category: "broker",
                    evidence: evidence.into(),
                    line,
                });
            }
            for item in body.named_children(&mut body.walk()) {
                let Some(value) = item.child_by_field_name("value") else {
                    continue;
                };
                match field(item, "key", text) {
                    "Topic" => event(
                        &text[value.byte_range()],
                        ty != "ReaderConfig",
                        value.start_position().row + 1,
                    ),
                    "GroupTopics" => walk(value, |n| {
                        if n.kind() == "literal_element" {
                            event(&text[n.byte_range()], false, n.start_position().row + 1)
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }

        let Some(function) = node.child_by_field_name("function") else {
            return;
        };
        let method = field(function, "field", text);
        let recv = field(function, "operand", text);
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return;
        };
        let args = arguments
            .named_children(&mut arguments.walk())
            .filter(|n| n.kind() != "comment")
            .map(|n| &text[n.byte_range()])
            .collect::<Vec<_>>();
        let kafka = imports.get(recv).is_some_and(|s| s.ends_with("/kgo"));
        let mut add = |name: &str, category: &'static str, evidence: String| {
            deps.push(Dependency {
                name: name.into(),
                category,
                evidence,
                line,
            })
        };
        if kafka && method == "ConsumeTopics" {
            add("Kafka", "broker", "consumer · kgo.ConsumeTopics".into());
            for arg in args {
                event(arg, false, line)
            }
            return;
        }
        if method == "Consume" && imports.values().any(|s| s.ends_with("/sarama")) {
            add("Kafka", "broker", "consumer · sarama.Consume".into());
            if let Some(topics) = arguments
                .named_child(1)
                .filter(|n| n.kind() == "composite_literal")
            {
                walk(topics, |n| {
                    if n.kind() == "literal_element" {
                        event(&text[n.byte_range()], false, n.start_position().row + 1)
                    }
                });
            }
            return;
        }
        if imports.get(recv) == Some(&"net/http")
            && matches!(method, "NewRequest" | "NewRequestWithContext")
        {
            let i = usize::from(method == "NewRequestWithContext");
            if let Some(verb) = args
                .get(i)
                .and_then(|v| resolve(v).or_else(|| v.strip_prefix("http.Method")))
                .map(str::to_ascii_uppercase)
                .filter(|v| {
                    matches!(
                        v.as_str(),
                        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
                    )
                })
                && let Some(path) = args
                    .get(i + 1)
                    .and_then(|v| resolve(v))
                    .filter(|p| p.starts_with('/'))
                    .and_then(super::route)
            {
                facts.push(Fact {
                    kind: Kind::Http,
                    service: None,
                    name: format!("{verb} {path}"),
                    provider: false,
                    api_fetch: false,
                    line,
                });
            }
            return;
        }
        let imported = |path: &str| imports.values().any(|v| v.starts_with(path));
        if matches!(
            method,
            "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS"
        ) && args.len() >= 2
            && let Some(suffix) = resolve(args[0]).filter(|p| p.starts_with('/'))
        {
            let prefix = binding(recv)
                .and_then(|expr| expr.split_once(".Group("))
                .and_then(|(_, args)| {
                    args.split([',', ')'])
                        .next()
                        .and_then(|v| resolve(v.trim()))
                })
                .unwrap_or("");
            let path = format!("{prefix}{suffix}")
                .split('/')
                .map(|s| if s.starts_with(':') { "{}" } else { s })
                .collect::<Vec<_>>()
                .join("/");
            if let Some(path) = super::route(&path) {
                facts.push(Fact {
                    kind: Kind::Http,
                    service: None,
                    name: format!("{method} {path}"),
                    provider: true,
                    api_fetch: false,
                    line,
                });
            }
            return;
        }
        match method {
            "AddFunc" | "AddJob" | "Schedule" if imported("github.com/robfig/cron") => {
                add("Cron", "worker", format!("cron.{method}"));
            }
            "HandleFunc" | "Handle" | "Enqueue" | "EnqueueContext"
                if imported("github.com/hibiken/asynq")
                    && (recv.contains("asynq")
                        || binding(recv).is_some_and(|v| v.contains("asynq."))) =>
            {
                add("Asynq", "worker", format!("asynq.{method}"));
            }
            "Get" | "Set" | "SetNX" | "Del" | "Exists" | "Incr" | "Decr" | "Expire" | "HSet"
            | "HGet" | "HGetAll" | "LPush" | "RPush" | "SAdd" | "SMembers" | "ZAdd" | "Publish"
            | "Subscribe"
                if (imported("github.com/redis/go-redis/")
                    || imported("github.com/go-redis/redis/"))
                    && args.len() >= 2
                    && (recv.to_ascii_lowercase().contains("redis")
                        || recv.ends_with("rdb")
                        || binding(recv).is_some_and(|v| v.contains("redis."))) =>
            {
                let key = binding(args[1]).unwrap_or(args[1]);
                add(
                    "Redis",
                    "database",
                    format!("{} {}", method.to_ascii_uppercase(), key_prefix(key)),
                );
            }
            "Exec" | "ExecContext" | "Query" | "QueryContext" | "QueryRow" | "QueryRowContext"
            | "Get" | "GetContext" | "Select" | "SelectContext" | "Raw" | "Prepare"
            | "PrepareContext" | "NamedExec" | "NamedExecContext" => {
                if let Some(q) = args
                    .iter()
                    .take(3)
                    .filter_map(|arg| resolve(arg))
                    .find(|q| {
                        q.split_whitespace().next().is_some_and(|op| {
                            matches!(
                                op.to_ascii_uppercase().as_str(),
                                "SELECT" | "INSERT" | "UPDATE" | "DELETE" | "WITH" | "--"
                            )
                        })
                    })
                {
                    crate::external::sql(q, Some(line), &mut deps);
                }
            }
            _ => {}
        }
        if method == "Invoke"
            && let Some(path) = args.get(1).and_then(|v| resolve(v))
            && let Some((service, method)) = path.strip_prefix('/').and_then(|s| s.split_once('/'))
            && topic(service)
            && topic(method)
        {
            facts.push(Fact {
                kind: Kind::Grpc,
                service: Some(service.into()),
                name: method.into(),
                provider: false,
                api_fetch: false,
                line,
            });
            return;
        }
        if method.starts_with(char::is_uppercase) && !args.is_empty() {
            let ty = binding(recv).or_else(|| {
                let (obj, key) = recv.split_once('.')?;
                let parent = binding(obj)?.trim_start_matches(['*', '&']);
                package
                    .fields
                    .get(&(parent.into(), key.into()))
                    .map(String::as_str)
            });
            let service = constructor(recv)
                .or_else(|| ty.and_then(|t| constructor(t).or_else(|| client_type(t))));
            if let Some(service) = service {
                facts.retain(|f| {
                    f.kind != Kind::Grpc
                        || f.line != line
                        || f.name != method
                        || f.service.is_some()
                });
                facts.push(Fact {
                    kind: Kind::Grpc,
                    service: Some(service.into()),
                    name: method.into(),
                    provider: false,
                    api_fetch: false,
                    line,
                });
            }
        }
    });
    facts.sort_by_key(|f| f.line);
    facts.dedup();
    (facts, deps)
}
