mod common;
use common::git;
use std::{fs, path::Path};
use synapse_core::discover;

fn repo(root: &Path, name: &str, files: &[(&str, &str)]) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-b", "main"]);
    for (file, text) in files {
        fs::write(dir.join(file), text).unwrap();
    }
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-m", "fixture"]);
}

#[test]
fn uses_committed_code_and_pairs_the_server_with_clients_not_proto_copies() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let proto = "service Store {\n rpc Lookup(Request) returns (Response);\n}";
    repo(
        root,
        "store",
        &[
            ("api.proto", proto),
            ("server.go", "store.RegisterStoreServer(s, store)"),
        ],
    );
    let call = "resp, err := c.api.Lookup(ctx, &store.LookupRequest{})";
    repo(
        root,
        "app/bot",
        &[
            ("client.go", call),
            ("copy.proto", proto),
            ("private.env", "ignored"),
        ],
    );
    repo(root, "node_modules/others", &[("client.go", call)]);
    repo(
        root,
        "other",
        &[("client_test.go", call), ("copy.proto", proto)],
    );
    fs::write(root.join("app/bot/client.go"), "").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("app/bot"), root.join("mirror")).unwrap();
    let scan = discover(root).unwrap();
    assert_eq!(scan.repos.len(), 3);
    assert_eq!(scan.edges.len(), 1);
    let link = &scan.edges[0];
    assert_eq!(link.name, "Lookup");
    assert_eq!(link.provider, "store");
    assert_eq!(link.consumer, "app/bot");
    assert_eq!(link.definition, "api.proto:2");
    assert_eq!(link.usage, "client.go:1");
    assert!(
        !serde_json::to_string(&scan)
            .unwrap()
            .contains(root.to_str().unwrap())
    );
}

#[test]
fn groups_duplicate_calls_and_does_not_guess_ambiguous_routes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let route = "s.handle(http.MethodGet, \"/api/items\", auth, s.list)";
    repo(root, "api", &[("routes.go", route)]);
    repo(
        root,
        "site",
        &[("data.ts", "apiFetch('/items')\napiFetch('/items')")],
    );
    assert_eq!(discover(root).unwrap().edges.len(), 1);
    repo(root, "api2", &[("routes.go", route)]);
    let scan = discover(root).unwrap();
    assert!(scan.edges.is_empty());
    assert!(!scan.warnings.is_empty());
}

#[test]
fn proto_without_registered_server_and_unprefixed_fetch_are_not_links() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    repo(
        root,
        "copy",
        &[
            (
                "api.proto",
                "service Store {\n rpc Lookup(Request) returns (Response);\n}",
            ),
            (
                "server.go",
                "// store.RegisterStoreServer(s, store)\ns.handle(http.MethodGet, \"/api/items\", auth, s.list)",
            ),
        ],
    );
    repo(
        root,
        "client",
        &[
            (
                "bot.go",
                "resp, err := c.api.Lookup(ctx, &store.LookupRequest{})",
            ),
            ("app.ts", "fetch('/items')"),
        ],
    );
    assert!(discover(root).unwrap().edges.is_empty());
}

#[test]
fn inventories_declared_methods_without_creating_consumers_or_repeating_proto_copies() {
    let tmp = tempfile::tempdir().unwrap();
    let proto = "package booking.v1;\nservice Store {\n rpc Read(ReadRequest) returns (Response);\n rpc Unused(UnusedRequest) returns (Response);\n}";
    repo(
        tmp.path(),
        "api",
        &[
            ("store.proto", proto),
            ("server.go", "pb.RegisterStoreServer(s, store)"),
        ],
    );
    repo(
        tmp.path(),
        "client",
        &[
            ("copy.proto", proto),
            (
                "client.go",
                "x.Read(ctx, &pb.ReadRequest{})\nx.Read(ctx, &pb.ReadRequest{})\nx.Other(ctx, &pb.OtherRequest{})",
            ),
        ],
    );
    let scan = discover(tmp.path()).unwrap();
    let data = serde_json::to_value(scan).unwrap();
    let declarations = data["declarations"].as_array().expect("inventory");
    assert_eq!(declarations.len(), 2);
    assert_eq!(declarations[1]["service"], "booking.v1.Store");
    assert_eq!(declarations[1]["name"], "Unused");
    assert_eq!(data["edges"].as_array().unwrap().len(), 1);
    assert_eq!(data["edges"][0]["also"][0], "client.go:2");
    assert_eq!(data["unresolved"][0]["name"], "Other");
}

#[test]
fn infrastructure_is_separate_from_client_edges_and_omits_arguments() {
    let tmp = tempfile::tempdir().unwrap();
    repo(
        tmp.path(),
        "api",
        &[(
            "storage.go",
            "package api\nimport \"gorm.io/driver/postgres\"\ndb, err := gorm.Open(postgres.Open(privateSetting), cfg)",
        )],
    );
    let data = serde_json::to_value(discover(tmp.path()).unwrap()).unwrap();
    assert_eq!(data["external"][0]["name"], "PostgreSQL");
    assert_eq!(data["external"][0]["consumer"], "api");
    assert_eq!(data["external"][0]["usage"], "storage.go:3");
    assert!(!data.to_string().contains("privateSetting"));
    assert_eq!(data["edges"].as_array().unwrap().len(), 0);
}

#[test]
fn uses_rpc_service_identity_when_the_client_has_a_schema() {
    let tmp = tempfile::tempdir().unwrap();
    let proto =
        "package payments.v1;\nservice Store {\n rpc Read(ReadRequest) returns (Response);\n}";
    repo(
        tmp.path(),
        "store",
        &[
            ("store.proto", proto),
            ("server.go", "pb.RegisterStoreServer(s, store)"),
        ],
    );
    repo(
        tmp.path(),
        "bot",
        &[
            ("bot.proto", &proto.replace("payments.v1", "orders.v1")),
            ("client.go", "x.Read(ctx, &pb.ReadRequest{})"),
        ],
    );
    let result = discover(tmp.path()).unwrap();
    assert!(result.edges.is_empty());
    assert_eq!(result.unresolved.len(), 1);
}

#[test]
fn separates_clients_from_tests_and_resolves_test_identity() {
    let tmp = tempfile::tempdir().unwrap();
    repo(
        tmp.path(),
        "api",
        &[
            (
                "api.proto",
                "package v1; service Files { rpc Read(Input) returns (Output); }",
            ),
            (
                "server.go",
                "package main\nfunc register() {pb.RegisterFilesServer(s,h); r.GET(\"/users\", h)}",
            ),
        ],
    );
    let test = "package client\nfunc TestRead() { f := pb.NewFilesClient(conn); f.Read(ctx, req); s := sdk.NewStripeClient(opts); s.Fake(ctx, req) }";
    let client = r#"package main
import "net/http"
func request() { http.NewRequestWithContext(ctx, http.MethodGet, "/users", nil) }
"#;
    repo(
        tmp.path(),
        "worker",
        &[("client_test.go", test), ("client.go", client)],
    );
    let scan = discover(tmp.path()).unwrap();
    assert_eq!(scan.tests.len(), 1);
    assert_eq!(scan.tests[0].name, "v1.Files/Read");
    assert_eq!(scan.edges.len(), 1);
    assert_eq!(scan.edges[0].name, "GET /users");
}

#[test]
fn matches_sarama_and_franz_go_but_does_not_infer_topics_from_arguments() {
    let tmp = tempfile::tempdir().unwrap();
    let producer = r#"package api
import "github.com/twmb/franz-go/pkg/kgo"
func emit() { rec := &kgo.Record{Topic:"orders.paid", Value: payload}; client.Produce(ctx, rec, cb) }"#;
    let consumer = r#"package worker
import "github.com/IBM/sarama"
func start(c sarama.ConsumerGroup) { c.Consume(ctx, []string{"orders.paid", topicFromConfig}, handler) }"#;
    repo(tmp.path(), "api", &[("producer.go", producer)]);
    repo(tmp.path(), "worker", &[("consumer.go", consumer)]);
    let scan = discover(tmp.path()).unwrap();
    assert_eq!(scan.edges.len(), 1);
    assert_eq!(scan.edges[0].name, "orders.paid");
    assert!(scan.unresolved.is_empty());
    assert_eq!(scan.external.len(), 2);
}

#[test]
fn scans_typed_paths_query_files_and_generated_grpc_signatures_without_sdk_noise() {
    let tmp = tempfile::tempdir().unwrap();
    let schema = r#"// Code generated by protoc-gen-go-grpc. DO NOT EDIT.
package pb
const (
    Store_Find_FullMethodName = "/sales.v1.Store/Find"
    Store_List_FullMethodName = "/sales.v1.Store/List"
)
func RegisterStoreServer(s grpc.ServiceRegistrar, srv StoreServer) {}
"#;
    let server =
        "package server\nfunc setup() {pb.RegisterStoreServer(s,h); r.GET(\"/users/:id\", h)}";
    let query = "-- name: Active :many\nSELECT id FROM active_users\nWHERE tag = 'FROM private';";
    let client = r#"package client
func run(){
    s := pb.NewStoreClient(cc)
    s.Find(ctx, req)
    payment := sdk.NewStripeClient(opts)
    payment.SomeMethod(ctx, data)
    db.Query(ctx, "SELECT $$FROM private$$ FROM orders")
}"#;
    repo(
        tmp.path(),
        "api",
        &[
            ("store_grpc.pb.go", schema),
            ("api.go", server),
            ("users.sql", query),
        ],
    );
    repo(
        tmp.path(),
        "mobile",
        &[
            ("api.go", client),
            ("[user]($item).tsx", "fetch('/users/{id}')"),
        ],
    );
    let scan = discover(tmp.path()).unwrap();
    assert_eq!(scan.edges.len(), 2);
    assert!(
        scan.edges
            .iter()
            .any(|e| e.name == "Find" && e.service.as_deref() == Some("sales.v1.Store"))
    );
    assert!(scan.unresolved.is_empty());
    assert!(
        scan.external
            .iter()
            .any(|e| e.evidence == "SELECT active_users" && e.usage == "users.sql:2")
    );
    assert!(!serde_json::to_string(&scan).unwrap().contains("private"));
}

#[test]
fn dynamic_kafka_is_evidence_only_and_duplicate_topics_are_unambiguous() {
    let tmp = tempfile::tempdir().unwrap();
    let producer = r#"package publish
import stream "github.com/segmentio/kafka-go"
func emit(){
    w := &stream.Writer{Topic: cfg.Topic}
    w.WriteMessages(ctx, stream.Message{Topic: "orders.confirmed"})
    w.WriteMessages(ctx, stream.Message{Topic: "orders.confirmed"})
}"#;
    repo(tmp.path(), "api", &[("event.go", producer)]);
    repo(
        tmp.path(),
        "subscriber",
        &[(
            "reader.go",
            "package workers\nfunc read(){ kafka.NewReader(kafka.ReaderConfig{Topic:\"orders.confirmed\"}) }",
        )],
    );
    let scan = discover(tmp.path()).unwrap();
    assert_eq!(scan.edges.len(), 1);
    assert_eq!(scan.declarations.len(), 1);
    assert!(
        scan.external
            .iter()
            .any(|e| e.name == "Kafka" && e.consumer == "api" && e.evidence.contains("producer"))
    );
}

#[test]
fn schema_inventory_matches_routes_ignores_duplicate_handlers_and_only_suggests_tests() {
    let tmp = tempfile::tempdir().unwrap();
    let schema = r#"openapi: 3.1.0
paths:
  /api/orders/{orderId}:
    get:
      operationId: findOrder
    patch:
      operationId: patchOrder
"#;
    let swagger = r#"{"swagger":"2.0","basePath":"/v1","paths":{"/users":{"post":{}}}}"#;
    let router =
        "package main\nfunc register() { api := r.Group(\"/api\"); api.GET(\"/orders/:id\", h) }";
    repo(
        tmp.path(),
        "api",
        &[
            ("openapi.yaml", schema),
            ("swagger.json", swagger),
            ("router.go", router),
            ("schema.graphql", "type Query { order(id: ID!): Order! }"),
            ("private.yaml", &schema.replace("orders", "private")),
            (
                "api_test.go",
                "package main\nfunc test() { r.GET(\"/fromtest\", foo) }",
            ),
        ],
    );
    let calls = "fetch('/api/orders/{id}')\nfetch('/v1/users',{method:'POST'})";
    repo(
        tmp.path(),
        "client",
        &[
            ("client.ts", calls),
            ("client.test.ts", calls),
            (
                "orders.gql",
                "query Fetch($id: ID!) { order(id: $id) { id } }",
            ),
        ],
    );
    let scan = discover(tmp.path()).unwrap();
    let names = scan
        .edges
        .iter()
        .map(|e| e.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.contains(&"GraphQL Query.order"));
    assert!(names.contains(&"GET /api/orders/{}"));
    assert!(names.contains(&"POST /v1/users"));
    assert_eq!(scan.declarations.len(), 4);
    assert_eq!(scan.tests.len(), 3);
    assert!(scan.edges.iter().all(|e| e.also.is_empty()));
    assert!(!serde_json::to_string(&scan).unwrap().contains("private"));
}

#[test]
fn reports_database_operations_redis_prefixes_and_workers_but_not_payloads() {
    let tmp = tempfile::tempdir().unwrap();
    let go = r#"package db
import (
    "github.com/redis/go-redis/v9"
    "github.com/jackc/pgx/v5/pgxpool"
    "github.com/robfig/cron/v3"
    "github.com/hibiken/asynq"
)
func run(ctx context.Context) {
    pg, _ := pgxpool.New(ctx, dsn)
    query := "SELECT o.id FROM shop.orders o JOIN customers c ON o.user_id = c.id WHERE c.email = 'private@example.org'"
    pg.Query(ctx, query)
    pg.Exec(ctx, "INSERT INTO payments (id) VALUES ($1) ON CONFLICT DO UPDATE SET id=$1", id)
    pg.Exec(ctx, "UPDATE shop.orders SET owner_id=$1", id)
    pg.Exec(ctx, "DELETE FROM pending WHERE id=$1", id)
    cache := redis.NewClient(cfg)
    cache.Get(ctx, "booking:" + customer)
    cache.Set(ctx, fmt.Sprintf("booking:%d", id), token, ttl)
    cache.Get(ctx, "token:private")
    cache.Get(ctx, private)
    cron.New().AddFunc(spec, refresh)
    mux := asynq.NewServeMux()
    mux.HandleFunc("jobs:send", send)
    // pg.Query(ctx, "SELECT id FROM private")
    fmt.Println("SELECT id FROM private")
}"#;
    repo(tmp.path(), "store", &[("worker.go", go)]);
    let scan = discover(tmp.path()).unwrap();
    let evidence = scan
        .external
        .iter()
        .map(|d| format!("{} {}", d.name, d.evidence))
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "PostgreSQL SELECT shop.orders",
        "PostgreSQL SELECT customers",
        "PostgreSQL INSERT payments",
        "PostgreSQL UPDATE shop.orders",
        "PostgreSQL DELETE pending",
        "Redis GET booking:{}",
        "Redis SET booking:{}",
        "Cron",
        "Asynq",
    ] {
        assert!(evidence.contains(expected), "{expected} not in {evidence}");
    }
    assert!(!evidence.contains("SET id"));
    let serialized = serde_json::to_string(&scan).unwrap();
    for unknown in ["private", "example.org", "dsn", "customer:", "UPDATE SET"] {
        assert!(!serialized.contains(unknown), "{unknown}");
    }
}

#[test]
fn go_client_types_disambiguate_methods_and_accept_unrelated_request_names() {
    let tmp = tempfile::tempdir().unwrap();
    for service in ["Store", "Offers"] {
        let proto = format!("package v1; service {service} {{ rpc Read(Input) returns (Reply); }}");
        let register =
            format!("package main\nfunc register() {{ pb.Register{service}Server(s, h) }}");
        repo(
            tmp.path(),
            service,
            &[("api.proto", &proto), ("server.go", &register)],
        );
    }
    let go = r#"package client
type App struct { api store.StoreClient }
func (a App) run(ctx context.Context, req *store.Input) {
    a.api.Read(ctx, req)
    o := pb.NewOffersClient(conn)
    o.Read(ctx, &pb.ReadRequest{})
    pb.NewStoreClient(conn).Read(ctx, req)
    conn.Invoke(ctx, "/v1.Store/Read", req, resp)
    // unknown.Read(ctx, req)
}"#;
    repo(tmp.path(), "web", &[("app.go", go)]);
    let scan = discover(tmp.path()).unwrap();
    assert_eq!(scan.edges.len(), 2);
    let store = scan.edges.iter().find(|e| e.provider == "Store").unwrap();
    assert_eq!(store.usage, "app.go:4");
    assert_eq!(store.also, ["app.go:7", "app.go:8"]);
    assert!(scan.unresolved.is_empty());
}

#[test]
fn resolves_kafka_constants_in_packages_and_tracks_consumers() {
    let tmp = tempfile::tempdir().unwrap();
    let go = r#"package pub
import stream "github.com/segmentio/kafka-go"
func emit() {
    w := &stream.Writer{Addr: stream.TCP(addr), Topic: orders}
    w.WriteMessages(ctx, stream.Message{Topic: "booking.created", Value: data})
    _ = stream.Message{Topic: cfg.Dynamic}
}"#;
    repo(
        tmp.path(),
        "worker",
        &[
            ("worker.go", go),
            (
                "events.go",
                "package pub\nconst orders = \"booking.cancelled\"",
            ),
        ],
    );
    let client = r#"package sub
import "github.com/segmentio/kafka-go"
func watch() {
    kafka.NewReader(kafka.ReaderConfig{
        Brokers: []string{addr}, GroupTopics: []string{"booking.created", "booking.cancelled"},
    })
}"#;
    repo(tmp.path(), "sub", &[("stream.go", client)]);
    let scan = discover(tmp.path()).unwrap();
    assert_eq!(scan.edges.len(), 2);
    assert!(
        scan.edges
            .iter()
            .all(|e| e.provider == "worker" && e.consumer == "sub")
    );
    assert!(!serde_json::to_string(&scan).unwrap().contains("Dynamic"));
}
