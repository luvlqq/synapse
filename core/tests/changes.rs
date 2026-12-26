mod common;

use common::git;
use std::fs;
use synapse_core::{Kind, Snapshot, changes::compare};

fn fixture(files: &[(&str, &str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    for phase in ["before", "after"] {
        for (path, old, new) in files {
            fs::write(root.join(path), if phase == "before" { old } else { new }).unwrap();
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", phase]);
        if phase == "before" {
            git(root, &["switch", "-qc", "feature/test"]);
        }
    }
    git(root, &["update-ref", "refs/merge-requests/12/head", "HEAD"]);
    dir
}

#[test]
fn proto_diff_resolves_commits_and_only_affected_methods() {
    let dir = fixture(&[(
        "booking.proto",
        "package api; service Booking { rpc Cancel(Request) returns (Reply); rpc List(Other) returns (Reply); rpc Drop(Other) returns (Reply); } message Request { string id = 1; bool paid = 2; }",
        "package api; service Booking { rpc Cancel(Request) returns (Reply); rpc List(Other) returns (Reply); } message Request { int64 id = 1; bool paid = 3; string note = 4; }",
    )]);
    let root = dir.path();
    fs::write(root.join("booking.proto"), "UNPUBLISHED").unwrap();
    let mut snapshot = Snapshot::demo().unwrap();
    let rpc = &mut snapshot.catalog.contracts[0];
    rpc.kind = Kind::Grpc;
    rpc.name = "api.Booking/Cancel".into();

    let report = compare(
        root,
        "bookings",
        "main",
        "refs/merge-requests/12/head",
        Some(&snapshot),
    )
    .unwrap();

    assert_eq!(report.from, git(root, &["rev-parse", "HEAD~1"]));
    assert_eq!(report.to, git(root, &["rev-parse", "feature/test"]));
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.risk && c.name.contains("Drop"))
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.risk && c.name.contains("Request.id"))
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.risk && c.name.contains("Request.paid"))
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| !c.risk && c.name.contains("Request.note"))
    );
    assert!(!report.markdown.contains("List"));
    assert!(!report.markdown.contains("UNPUBLISHED"));
    for text in [
        "booking.proto",
        "Финансовые операции",
        "ровно один возврат",
        "Пробел",
        "demo-0.2",
    ] {
        assert!(report.markdown.contains(text), "{text}");
    }
    assert_eq!(report.markdown.matches("ровно один возврат").count(), 1);
    assert_eq!(
        fs::read_to_string(root.join("booking.proto")).unwrap(),
        "UNPUBLISHED"
    );
}

#[test]
fn http_and_event_schema_use_only_the_published_provider() {
    let dir = fixture(&[
        (
            "openapi.yaml",
            "openapi: 3.0.0\npaths:\n  /bookings/{uuid}:\n    delete:\n      requestBody: {$ref: '#/components/schemas/Booking'}\ncomponents:\n  schemas:\n    Booking:\n      properties: {id: {type: string}}",
            "openapi: 3.0.0\npaths:\n  /bookings/{uuid}:\n    delete:\n      requestBody: {$ref: '#/components/schemas/Booking'}\ncomponents:\n  schemas:\n    Booking:\n      properties: {id: {type: integer}}",
        ),
        (
            "asyncapi.json",
            r#"{"asyncapi":"2.6.0","channels":{"booking.cancelled":{"publish":{"message":{"payload":{"properties":{"amount":{"type":"number"}}}}}}}}"#,
            r#"{"asyncapi":"2.6.0","channels":{"booking.cancelled":{"publish":{"message":{"payload":{"properties":{}}}}}}}"#,
        ),
        (
            "private.yaml",
            "password: secret-example",
            "password: DO_NOT_SHARE",
        ),
        (
            "routes.go",
            r#"mux.HandleFunc("GET /guests", list)"#,
            r#"mux.HandleFunc("GET /new", list)"#,
        ),
        (
            "events.go",
            r#"kafka.Writer{Topic: "guests"}"#,
            r#"kafka.Writer{Topic: "guests.v2"}"#,
        ),
    ]);
    let snapshot = Snapshot::demo().unwrap();
    let report = compare(dir.path(), "booking-api", "HEAD~1", "HEAD", Some(&snapshot)).unwrap();

    assert!(
        report
            .changes
            .iter()
            .any(|c| c.risk && c.contracts == ["cancel"])
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.risk && c.contracts == ["cancelled"])
    );
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.risk && c.name == "GET /guests")
    );
    assert!(report.changes.iter().any(|c| c.risk && c.name == "guests"));
    assert!(report.markdown.contains("Финансовые операции"));
    assert!(!report.markdown.contains("DO_NOT_SHARE"));
    assert!(!report.markdown.contains("private.yaml"));

    let other = compare(dir.path(), "other", "HEAD~1", "HEAD", Some(&snapshot)).unwrap();
    assert!(!other.markdown.contains("Финансовые операции"));
}

#[test]
fn refuse_invalid_refs_and_drafts_and_handle_equal_tips() {
    let dir = fixture(&[("api.proto", "// comment", "/* another */")]);
    let root = dir.path();
    let mut snapshot = Snapshot::demo().unwrap();
    snapshot.draft = true;
    assert!(compare(root, "api", "main", "HEAD", Some(&snapshot)).is_err());
    for name in [
        "",
        "--help",
        "~",
        "main..HEAD",
        "HEAD:api.proto",
        "@{yesterday}",
        "unknown",
        "-n",
    ] {
        assert!(compare(root, "api", "HEAD", name, None).is_err(), "{name}");
    }
    let report = compare(root, "api", "HEAD", "HEAD", None).unwrap();
    assert!(report.changes.is_empty());
    assert_eq!(report.files, 0);
    assert!(report.markdown.contains("неизвестны"));
}

#[test]
fn same_rpc_name_in_distinct_services_and_recursive_fields() {
    let dir = fixture(&[(
        "api.proto",
        "service Legacy { rpc Cancel(Request) returns (Reply); } message Request { Request parent = 2; string id = 1; }",
        "service Legacy { rpc Cancel(Request) returns (Reply); } message Request { Request parent = 2; int64 id = 1; }",
    )]);
    let mut snapshot = Snapshot::demo().unwrap();
    let rpc = &mut snapshot.catalog.contracts[0];
    rpc.kind = Kind::Grpc;
    rpc.name = "Cancel".into();
    rpc.aliases = vec!["Booking/Cancel".into()];
    let report = compare(dir.path(), "bookings", "main", "HEAD", Some(&snapshot)).unwrap();
    assert_eq!(report.changes.len(), 1);
    assert!(report.changes[0].contracts.is_empty());
}

#[test]
fn ignored_config_files_and_oversized_source_do_not_fake_removed_contracts() {
    let big = " ".repeat(1_048_577);
    let dir = fixture(&[
        (
            "private.yaml",
            "openapi: 3\npaths:\n  /SECRET_PATH:\n    get: {}",
            "openapi: 3\npaths: {}",
        ),
        ("huge.proto", "message Payload { string id = 1; }", &big),
    ]);
    let report = compare(dir.path(), "bookings", "main", "HEAD", None).unwrap();
    assert_eq!(report.skipped, 2);
    assert!(report.changes.is_empty());
    assert!(!report.markdown.contains("SECRET_PATH"));
}

#[test]
fn graphql_requires_revalidation_of_changed_operation_signatures() {
    let dir = fixture(&[(
        "api.graphql",
        "type Query { book(id: ID): Book }",
        "type Query { book(id: ID!): Book }",
    )]);
    let report = compare(dir.path(), "bookings", "main", "HEAD", None).unwrap();
    assert!(
        report
            .changes
            .iter()
            .any(|c| c.risk && c.name == "GraphQL Query.book")
    );
}

#[test]
fn broken_schemas_and_excessive_proto_fanout_are_skipped_not_deleted() {
    let fields = (1..=257)
        .map(|i| format!("string k{i} = {i};"))
        .collect::<String>();
    let methods = (1..=257)
        .map(|i| format!("rpc Read{i}(Req) returns (Res);"))
        .collect::<String>();
    let large = format!("message Req {{ {fields} }} service Api {{ {methods} }}");
    let dir = fixture(&[
        (
            "openapi.yaml",
            "openapi: 3\npaths:\n  /api:\n    get: {}",
            "openapi: [",
        ),
        ("api.graphql", "type Query { book: Book }", "type Query {"),
        (
            "bad.proto",
            "message Req { string id = 1; }",
            "message Req {",
        ),
        ("large.proto", "message Req { string id = 1; }", &large),
    ]);
    let report = compare(dir.path(), "bookings", "main", "HEAD", None).unwrap();
    assert_eq!(report.skipped, 4);
    assert!(report.changes.is_empty());
}
