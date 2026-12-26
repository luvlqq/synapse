use crate::Kind;
use regex::Regex;
use serde_json::Value;
use std::{collections::BTreeMap, sync::LazyLock};

#[path = "go.rs"]
pub(crate) mod go;

#[derive(Debug, PartialEq)]
pub(crate) struct Fact {
    pub kind: Kind,
    pub service: Option<String>,
    pub name: String,
    pub provider: bool,
    pub api_fetch: bool,
    pub line: usize,
}

// shortcut: match common literal call sites. Dynamic dispatch and configuration
// need confirmation by an agent with access to the project.
static CALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?x)
    //[^\n]* | /\*(?s:.*?)(?:\*/|\z)
    | "(?:\\.|[^"\\])*" | '(?:\\.|[^'\\])*' | \x60[^\x60]*\x60
    | \bpackage\s+(?<package>[\w.]+)\s*;
    | \bservice\s+(?<service>\w+)\s*\{
    | \brpc\s+(?<rpc>[A-Za-z_][A-Za-z0-9_]*)\s*\(
    | (?:\.|\b)Register(?<registration>\w+)Server\s*\(
    | (?<scope>[{}])
    | \b(?<assigned>\w+)[\t\ ]*:?=[\t\ ]*
      (?: &?(?:\w+\.)?(?<typed>\w+)Request\b
        | "(?<base>/[\w/.-]*)" (?:\s*\+\s*[\w.]+\s*\+\s*"(?<tail>[\w/.-]+)")? [\t\ ]*(?m:$|;)
      )?
    | \.[hH]andle\(\s*http\.Method(?<verb>Get|Post|Put|Patch|Delete|Head|Options)\s*,\s*
      (?:"(?<server>/[^"\n]*)"|(?<prefix>\w+)(?:\s*\+\s*"(?<suffix>/[^"\n]*)")?)\s*,
    | \.Handle(?:Func)?\(\s*"(?<method_go>GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+(?<pattern>/[^"\n]*)"\s*,
    | \.(?<call>[A-Z][A-Za-z0-9_]*)\s*\(\s*[^,;\n{}'"/\x60]*,\s*
      (?:&(?:\w+\.)?(?<request>\w+)Request\s*\{|&?(?<arg>\w+)\s*[,)])
    | \b(?:(?<api_fetch>apiFetch)|fetch)(?:<[^\n(]*>)?\s*\(\s*['"\x60](?<client>/[^'"\x60\n]*)['"\x60]\s*
      (?:,?\s*\)|,\s*\{\s*(?<flags>(?:\w+\s*:\s*(?:true|false)\s*,\s*)*)
        (?:\}|(?<flag>\w+)\s*:\s*(?:true|false)\s*\}|method\s*:\s*['"](?<method>(?i:GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS))['"]\s*[,}]))
    | \bkafka\.(?<role>Writer(?:Config)?|ReaderConfig)\s*\{[^{}'"/\x60]*?\bTopic:\s*"(?<topic>[A-Za-z0-9][A-Za-z0-9._-]{0,248})"\s*[,}]
"#).unwrap()
});

pub(crate) fn registrations(text: &str) -> Vec<String> {
    if !text.contains("Register") {
        return vec![];
    }
    CALL.captures_iter(text)
        .filter_map(|caps| {
            caps.name("registration")
                .map(|name| name.as_str().to_owned())
        })
        .collect()
}

pub(crate) fn openapi_paths(doc: &Value) -> impl Iterator<Item = (String, &Value)> {
    let base = doc["basePath"].as_str().unwrap_or("").trim_end_matches('/');
    doc["paths"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(route, _)| route.starts_with('/') && !route.starts_with("//"))
        .flat_map(move |(route, item)| {
            item.as_object()
                .into_iter()
                .flatten()
                .filter(|(m, _)| {
                    matches!(
                        m.as_str(),
                        "get" | "post" | "delete" | "patch" | "put" | "head" | "options" | "trace"
                    )
                })
                .map(move |(method, op)| {
                    (format!("{} {base}{route}", method.to_ascii_uppercase()), op)
                })
        })
}

pub(crate) fn is_spec(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        name.rsplit_once('.'),
        Some(("openapi" | "swagger", "yaml" | "yml" | "json"))
    )
}

fn route(path: &str) -> Option<String> {
    static QUERY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\$\{buildQuery\((?:[^{}]|\{[^{}]*\})*\)\}$").unwrap());
    static SEGMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$?\{[^{}]+\}").unwrap());
    let path = QUERY.replace(path, "");
    let path = SEGMENT.replace_all(path.split('?').next()?, "{}");
    (!path.starts_with("//")
        && path.len() <= 256
        && path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/_-{}.~".contains(&c)))
    .then(|| path.into_owned())
}

fn graphql(text: &str) -> Vec<Fact> {
    use graphql_parser::{query as q, schema as s};
    let mut facts = vec![];
    let mut add = |group: &str, name: &str, line: usize, provider| {
        facts.push(Fact {
            kind: Kind::Http,
            name: format!("GraphQL {group}.{name}"),
            service: None,
            provider,
            api_fetch: false,
            line,
        });
    };
    if let Ok(doc) = s::parse_schema::<&str>(text) {
        for def in doc.definitions {
            let (name, fields) = match def {
                s::Definition::TypeDefinition(s::TypeDefinition::Object(ty)) => {
                    (ty.name, ty.fields)
                }
                s::Definition::TypeExtension(s::TypeExtension::Object(ty)) => (ty.name, ty.fields),
                _ => continue,
            };
            if matches!(name, "Query" | "Mutation" | "Subscription") {
                for f in fields {
                    add(name, f.name, f.position.line, true)
                }
            }
        }
    } else if let Ok(doc) = q::parse_query::<&str>(text) {
        for def in doc.definitions {
            let q::Definition::Operation(op) = def else {
                continue;
            };
            let (name, selection) = match op {
                q::OperationDefinition::SelectionSet(s) => ("Query", s),
                q::OperationDefinition::Query(q) => ("Query", q.selection_set),
                q::OperationDefinition::Mutation(m) => ("Mutation", m.selection_set),
                q::OperationDefinition::Subscription(s) => ("Subscription", s.selection_set),
            };
            for item in selection.items {
                if let q::Selection::Field(f) = item {
                    add(name, f.name, f.position.line, false)
                }
            }
        }
    }
    facts
}

pub(crate) fn extract(path: &str, text: &str) -> Vec<Fact> {
    if path.ends_with("_grpc.pb.go") {
        return go::signatures(text);
    }
    if path.ends_with(".sql") {
        return vec![];
    }
    if path.ends_with(".graphql") || path.ends_with(".gql") {
        return graphql(text);
    }
    if is_spec(path) {
        let Ok(doc) = serde_yaml_ng::from_str::<Value>(text) else {
            return vec![];
        };
        if doc.get("openapi").is_none() && doc.get("swagger").is_none() {
            return vec![];
        }
        let lines = text
            .lines()
            .enumerate()
            .filter_map(|(i, l)| {
                let key = l.trim_start().split_once(':')?.0.trim_matches(['"', '\'']);
                key.starts_with('/').then_some((key, i + 1))
            })
            .collect::<BTreeMap<_, _>>();
        return openapi_paths(&doc)
            .filter_map(|(key, _)| {
                let (method, path) = key.split_once(' ')?;
                let raw = path
                    .strip_prefix(doc["basePath"].as_str().unwrap_or("").trim_end_matches('/'))?;
                Some(Fact {
                    kind: Kind::Http,
                    service: None,
                    name: format!("{method} {}", route(path)?),
                    provider: true,
                    api_fetch: false,
                    line: lines.get(raw).copied().unwrap_or(1),
                })
            })
            .collect();
    }
    if path.ends_with(".go") {
        let mut package = go::Package::default();
        package.collect(text);
        return go::analyze(text, &package).0;
    }
    basic(path, text)
}

fn basic(path: &str, text: &str) -> Vec<Fact> {
    let ext = path.rsplit('.').next().unwrap();
    let mut line = 1;
    let mut pos = 0;
    let mut facts = Vec::new();
    let mut package = "";
    let mut service = None;
    let mut requests = BTreeMap::new();
    let mut bases = BTreeMap::new();
    let mut depth = 0usize;
    for caps in CALL.captures_iter(text) {
        let (kind, name, provider, at) = match ext {
            "proto" if caps.name("package").is_some() => {
                package = caps.name("package").unwrap().as_str();
                continue;
            }
            "proto" if caps.name("service").is_some() => {
                let name = &caps["service"];
                service = Some(if package.is_empty() {
                    name.to_owned()
                } else {
                    format!("{package}.{name}")
                });
                continue;
            }
            "proto" if caps.name("rpc").is_some() => {
                (Kind::Grpc, caps["rpc"].to_owned(), true, "rpc")
            }
            "go" if caps.name("scope").is_some() => {
                if &caps["scope"] == "{" {
                    depth += 1;
                } else {
                    depth = depth.saturating_sub(1);
                    requests.retain(|_, (_, level)| *level <= depth);
                    bases.retain(|_, (_, level)| *level <= depth);
                }
                continue;
            }
            "go" if caps.name("assigned").is_some() => {
                let var = caps.name("assigned").unwrap().as_str();
                let rest = &text[caps.get(0).unwrap().end()..];
                if rest.starts_with('=') {
                    continue;
                }
                requests.remove(var);
                bases.remove(var);
                if let Some(base) = caps.name("base") {
                    let mut path = base.as_str().to_owned();
                    if let Some(tail) = caps.name("tail") {
                        path.push_str("{}");
                        path.push_str(tail.as_str());
                    }
                    bases.insert(var, (path, depth));
                }
                if let Some(req) = caps.name("typed")
                    && rest.trim_start().starts_with('{')
                {
                    requests.insert(var, (req.as_str(), depth));
                }
                continue;
            }
            "go" if caps.name("call").is_some() => {
                let request = if let Some(req) = caps.name("request") {
                    depth += 1;
                    Some(req.as_str())
                } else {
                    requests.get(&caps["arg"]).map(|(name, _)| *name)
                };
                if request != Some(&caps["call"]) {
                    continue;
                }
                (Kind::Grpc, caps["call"].to_owned(), false, "call")
            }
            "go" if caps.name("verb").is_some() || caps.name("method_go").is_some() => {
                let (method, path, at) = if let Some(prefix) = caps.name("prefix") {
                    let Some((base, _)) = bases.get(prefix.as_str()) else {
                        continue;
                    };
                    let suffix = caps.name("suffix").map_or("", |s| s.as_str());
                    (&caps["verb"], route(&format!("{base}{suffix}")), "prefix")
                } else if let Some(pat) = caps.name("pattern") {
                    (&caps["method_go"], route(pat.as_str()), "pattern")
                } else {
                    (&caps["verb"], route(&caps["server"]), "server")
                };
                let Some(path) = path else { continue };
                (
                    Kind::Http,
                    format!("{} {path}", method.to_ascii_uppercase()),
                    true,
                    at,
                )
            }
            "go" if caps.name("topic").is_some() => (
                Kind::Event,
                caps["topic"].to_owned(),
                caps["role"].starts_with("Writer"),
                "topic",
            ),
            "ts" | "tsx" | "js" | "jsx" if caps.name("client").is_some() => {
                if caps.name("flag").is_some_and(|s| s.as_str() == "method")
                    || caps.name("flags").is_some_and(|flags| {
                        flags
                            .as_str()
                            .split(',')
                            .any(|flag| flag.split(':').next().unwrap().trim() == "method")
                    })
                {
                    continue;
                }
                let Some(path) = route(&caps["client"]) else {
                    continue;
                };
                let method = caps
                    .name("method")
                    .map_or("GET", |m| m.as_str())
                    .to_ascii_uppercase();
                (Kind::Http, format!("{method} {path}"), false, "client")
            }
            _ => continue,
        };
        let start = caps.name(at).unwrap().start();
        line += text[pos..start].bytes().filter(|b| *b == b'\n').count();
        pos = start;
        facts.push(Fact {
            service: service.clone(),
            kind,
            name,
            provider,
            api_fetch: caps.name("api_fetch").is_some(),
            line,
        });
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    fn fact(kind: Kind, name: &str, provider: bool, line: usize) -> Fact {
        Fact {
            service: None,
            kind,
            name: name.into(),
            provider,
            api_fetch: false,
            line,
        }
    }

    #[test]
    fn registration_ignores_comments_and_literals() {
        let go = r#"// RegisterCommentServer(s, h)
_ = "RegisterStringServer(s, h)"
_ = `RegisterRawServer(s, h)`
/* pb.RegisterOldServer(s,h) */
pb.RegisterStoreServer(s, h)
RegisterCartServer (s, h)"#;
        assert_eq!(registrations(go), ["Store", "Cart"]);
    }

    #[test]
    fn proto_and_typed_client_call() {
        let proto = "// rpc Hidden(Request) returns (Response);\n  rpc Reserve(ReserveRequest) returns (Response);";
        assert_eq!(
            extract("booking.proto", proto),
            [fact(Grpc, "Reserve", true, 2)]
        );
        let go = "client.Save(ctx, &misc.Input{})\nresp, err := c.ws.Reserve(c.auth(ctx), &v1.ReserveRequest{})";
        assert_eq!(extract("client.go", go), [fact(Grpc, "Reserve", false, 2)]);
    }

    #[test]
    fn server_and_fetch_emit_only_method_and_route() {
        let go = r#"s.handle(http.MethodGet, "/api/orders/{id}", auth, s.get)"#;
        assert_eq!(
            extract("server.go", go),
            [fact(Http, "GET /api/orders/{}", true, 1)]
        );
        let ts = r#"return apiFetch<Page<Order>>(`/orders/${encodeURIComponent(id)}${buildQuery(query)}`);
apiFetch('/orders', {
 method: 'POST', body: {privateField}
});
fetch("/orders?user=private");
fetch('/orders/' + id);
fetch('/orders', { method: option });
fetch('https://host/path');"#;
        assert_eq!(
            extract("client.ts", ts),
            [
                Fact {
                    api_fetch: true,
                    ..fact(Http, "GET /orders/{}", false, 1)
                },
                Fact {
                    api_fetch: true,
                    ..fact(Http, "POST /orders", false, 2)
                },
                fact(Http, "GET /orders", false, 5),
            ]
        );
    }

    #[test]
    fn rejects_computed_methods_and_commented_topics() {
        let ts = r#"fetch('/private', { ...opts });
fetch('/private', {headers: {}, method:'POST'});
fetch('/private', {/* method: 'PUT' */ method: option});
fetch('/private', {method: compute()});"#;
        assert!(extract("client.js", ts).is_empty());
        let go = r#"kafka.Writer{
            // Topic: "obsolete",
            Topic: dynamic,
        }"#;
        assert!(extract("events.go", go).is_empty());
    }

    #[test]
    fn ignores_comments_strings_dynamic_topics_and_unrelated_files() {
        let go = r#"/* fake
c.Reserve(ctx, &v1.ReserveRequest{})
*/
w := &kafka.Writer{
 Topic: "booking.created",
}
kafka.NewReader(kafka.ReaderConfig{Topic: "booking.created"})
kafka.WriterConfig{Topic: "booking.removed"}
kafka.ReaderConfig{Topic: cfg.Topic}
_ = "c.Reserve(ctx, &v1.ReserveRequest{})"
"#;
        assert_eq!(
            extract("events.go", go),
            [
                fact(Event, "booking.created", true, 5),
                fact(Event, "booking.created", false, 7),
                fact(Event, "booking.removed", true, 8),
            ]
        );
        assert_eq!(extract("events.md", go), []);
    }

    #[test]
    fn proto_rpc_has_qualified_service_name() {
        let text = r#"package sample.v2;
service Search { rpc Find(FindRequest) returns (Reply); }
// service Ignored {}
service
  MyStore {
  rpc Save(SaveRequest) returns (Reply);
}"#;
        let found = extract("api.proto", text);
        assert_eq!(
            found
                .iter()
                .map(|f| f.service.as_deref())
                .collect::<Vec<_>>(),
            [Some("sample.v2.Search"), Some("sample.v2.MyStore")]
        );
    }

    #[test]
    fn static_fetch_with_object_query_options_generic_and_trailing_comma() {
        let ts = r#"apiFetch<Page>(
  `/stores/${id}/items${buildQuery({ limit: n })}`,
);
apiFetch<{ ok: boolean; id: number }>('/items', {method:'PATCH'});
apiFetch('/items', { bypass: true });
apiFetch('/items', { bypass: true, method: 'PUT' });
apiFetch('/bad', { bypass: true, method: dynamic });
apiFetch('/bad', { method: true });
"#;
        let found = extract("api.ts", ts);
        assert_eq!(
            found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            [
                "GET /stores/{}/items",
                "PATCH /items",
                "GET /items",
                "PUT /items"
            ]
        );
    }

    #[test]
    fn go_routes_resolve_scoped_bases_and_never_serialize_dynamic_fields() {
        let text = r#"func install() {
    base := "/api/" + x.group + "-options"
    r.handle(http.MethodGet, base, list)
    r.Handle(http.MethodPost, base+"/{key}/activate", update)
    r.HandleFunc("PUT /api/users/{id}", update)
    base = fromConfig()
    r.handle(http.MethodGet, base, list)
    root := "/static"
    r.handle(http.MethodPost, root, submit)
}
func unrelated() {
    r.handle(http.MethodGet, root, list)
}"#;
        let found = extract("routes.go", text);
        assert_eq!(
            found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            [
                "GET /api/{}-options",
                "POST /api/{}-options/{}/activate",
                "PUT /api/users/{}",
                "POST /static"
            ]
        );
    }

    #[test]
    fn typed_argument_inside_string_is_not_a_call() {
        let text = r#"client.Debug("msg, &pb.DebugRequest{}")"#;
        assert!(extract("client.go", text).is_empty());
    }

    #[test]
    fn go_tracks_typed_requests_within_their_scope() {
        let text = r#"func request() {
    req := &pb.PlaceRequest{}
    client.Place(ctx, req)
    client.Delete(ctx, req)
    req = other()
    client.Place(ctx, req)
    c := pb.CancelRequest{}
    client.Cancel(ctx, &c)
    other := &pb.OtherRequest{}
}
func another() {
    client.Other(ctx, other)
    client.Unrelated(ctx, req)
    // req := &pb.PlaceRequest{}
    client.Place(ctx, req)
}
"#;
        let found = extract("client.go", text);
        assert_eq!(
            found
                .iter()
                .map(|f| (f.name.as_str(), f.line))
                .collect::<Vec<_>>(),
            [("Place", 3), ("Cancel", 8)]
        );
    }
}
