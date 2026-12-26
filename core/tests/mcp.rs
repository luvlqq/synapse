mod common;
use common::git;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use synapse_core::Snapshot;
use tempfile::tempdir;

const SERVER: &str = env!("CARGO_BIN_EXE_synapse-mcp");

fn session(args: &[&str], test: impl FnOnce(&mut dyn FnMut(Value) -> Value)) {
    let mut child = Command::new(SERVER)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut send = |message: Value| {
        writeln!(input, "{message}").unwrap();
        if message.get("id").is_none() {
            return Value::Null;
        }
        let response: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
        assert_eq!(response["id"], message["id"]);
        response
    };
    let init = send(
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}
        }}),
    );
    assert!(init["result"]["capabilities"]["tools"].is_object());
    send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let list = send(json!({"jsonrpc":"2.0","id":"tools","method":"tools/list"}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 4);
    let quality = tools.iter().find(|t| t["name"] == "list_quality").unwrap();
    assert_eq!(quality["inputSchema"]["required"], json!([]));
    assert_eq!(quality["inputSchema"]["properties"]["limit"]["maximum"], 10);
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    let mut id = 0;
    test(&mut |params| {
        id += 1;
        send(json!({"jsonrpc":"2.0","method":"tools/call","id":id,"params":params}))
    });
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn tools_cannot_select_another_project_or_file() {
    session(&["--demo"], |call| {
        for request in [
            json!({"name":"get_service","arguments":{"service_id":"payments","path":"../catalog.yaml"}}),
            json!({"name":"get_impact","arguments":{"contract_id":"cancelled","project_id":"other"}}),
            json!({"name":"search_context","arguments":{"query":"event","limit":11}}),
            json!({"name":"get_service","arguments":{"service_id":null}}),
            json!({"name":"list_quality","arguments":{"service_id":"  "}}),
            json!({"name":"list_quality","arguments":{"service_id":null}}),
            json!({"name":"list_quality","arguments":{"offset":-1}}),
            json!({"name":"list_quality","arguments":{"limit":0}}),
            json!({"name":"list_quality","arguments":{"limit":11}}),
            json!({"name":"list_quality","arguments":{"path":"/tmp"}}),
            json!({"name":"get_service","arguments":{"service_id":"payments","offset":1}}),
            json!({"name":"save","arguments":{}}),
        ] {
            assert_eq!(call(request)["error"]["code"], -32602);
        }
    });
}

#[test]
fn list_quality_pages_match_selected_snapshot_and_service() {
    let mut snapshot = Snapshot::demo().unwrap();
    let issues = snapshot.catalog.quality();
    assert!(issues.len() > 1);
    session(&["--demo"], |call| {
        let all = call(json!({"name":"list_quality"}));
        let data = &all["result"]["structuredContent"]["data"];
        assert_eq!(data["total"], issues.len());
        assert_eq!(data["issues"], json!(&issues[..issues.len().min(10)]));
        let mut list =
            |arguments| call(json!({"name":"list_quality","arguments":arguments}))["result"].take();
        let first = list(json!({"limit":1}));
        let page = &first["structuredContent"]["data"];
        assert_eq!(page["issues"], json!(&issues[..1]));
        assert_eq!(page["next_offset"], 1);
        let next = list(json!({"offset":page["next_offset"],"limit":1}));
        assert_eq!(
            next["structuredContent"]["data"]["issues"],
            json!(&issues[1..2])
        );
        let beyond = list(json!({"offset":issues.len()}));
        assert_eq!(
            beyond["structuredContent"]["data"],
            json!({"issues":[], "total":issues.len(), "next_offset":null})
        );
        let service = list(json!({"service_id":"bookings"}));
        assert_eq!(
            service["structuredContent"]["data"]["issues"],
            snapshot.context("get_service", "bookings", 1)["data"]["quality"]
        );
        assert_eq!(list(json!({"service_id":"unknown"}))["isError"], true);
    });
    snapshot.draft = true;
    assert!(
        snapshot
            .context_page("list_quality", "", 10, 0)
            .get("data")
            .is_none()
    );
}

#[test]
fn stdio_and_core_agree_on_impact() {
    let demo = Snapshot::demo().unwrap();
    let expected = demo.catalog.impact("cancelled").unwrap();
    session(&["--demo"], |call| {
        let response = call(json!({"name":"get_impact","arguments":{"contract_id":"cancelled"}}));
        let result = &response["result"];
        let context = &result["structuredContent"];
        assert_eq!(result["isError"], false);
        assert_eq!(result["content"][0]["text"], context.to_string());
        assert_eq!(context["project_id"], "booking");
        assert_eq!(context["version"], demo.version);
        assert_eq!(context["data"]["direct"], json!(expected.direct));
        assert!(!context["sources"].as_array().unwrap().is_empty());
        let unknown = call(json!({"name":"get_impact","arguments":{"contract_id":"unknown"}}));
        assert_eq!(unknown["result"]["isError"], true);
        assert!(unknown["result"]["structuredContent"]["error"].is_string());
        let search =
            call(json!({"name":"search_context","arguments":{"query":"booking","limit":1}}));
        assert_eq!(
            search["result"]["structuredContent"]["data"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    });
}

#[test]
fn only_selected_branch_is_visible_even_after_a_bad_commit() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let repo = root.to_str().unwrap();
    let catalog = root.join("catalog.yaml");
    let yaml = include_str!("../../demo/catalog.yaml");
    let commit = |text: &str| {
        fs::write(&catalog, text).unwrap();
        git(root, &["add", "catalog.yaml"]);
        git(root, &["commit", "-m", "test"]);
        git(root, &["rev-parse", "HEAD"])
    };
    git(root, &["init", "-b", "main"]);
    let first = commit(yaml);
    let mismatch = Command::new(SERVER)
        .args([repo, "main", "other"])
        .output()
        .unwrap();
    assert!(!mismatch.status.success() && mismatch.stdout.is_empty());

    fs::write(&catalog, yaml.replace("Платежи", "Draft")).unwrap();
    session(&[repo, "main", "booking"], |call| {
        let mut service = || {
            call(json!({"name":"get_service","arguments":{"service_id":"payments"}}))["result"]["structuredContent"].take()
        };
        let data = service();
        assert_eq!(data["data"]["service"]["name"], "Платежи");
        assert_eq!(data["version"], first);
        commit(&yaml.replace("format: 1", "format: private-marker"));
        let stale = service();
        assert_eq!(stale["version"], first);
        assert_ne!(stale["warnings"], data["warnings"]);
        assert!(!stale.to_string().contains("private-marker"));
        let invalid = Command::new(SERVER)
            .args([repo, "main", "booking"])
            .output()
            .unwrap();
        assert!(!invalid.status.success() && invalid.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&invalid.stderr).contains("private-marker"));
        commit(
            &yaml
                .replace("id: booking\n", "id: other\n")
                .replace("Платежи", "Other service"),
        );
        assert_eq!(service()["version"], first);
        let fresh = commit(&yaml.replace("Платежи", "Published"));
        let updated = service();
        assert_eq!(updated["version"], fresh);
        assert_eq!(updated["data"]["service"]["name"], "Published");
    });
}

#[test]
fn public_example_exposes_only_its_two_clients() {
    session(&["--pilot"], |call| {
        let response =
            call(json!({"name":"get_impact","arguments":{"contract_id":"instant-query"}}));
        let context = &response["result"]["structuredContent"];
        assert_eq!(context["project_id"], "prometheus-pilot");
        assert_eq!(context["data"]["direct"].as_array().unwrap().len(), 2);
        let missing = call(json!({"name":"get_service","arguments":{"service_id":"payments"}}));
        assert_eq!(missing["result"]["isError"], true);
    });
}
