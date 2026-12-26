use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
};
use tempfile::tempdir;

fn cli(command: &str, path: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_synapse-server"));
    cmd.arg(command).arg(path);
    cmd
}

fn initialize(path: &Path, args: &[&str]) -> String {
    let output = cli("init", path).args(args).output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap().trim().into()
}

struct Portal(Child, String, Client);

impl Drop for Portal {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Portal {
    fn serve(path: &Path) -> Self {
        let mut child = cli("serve", path)
            .arg("127.0.0.1:0")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut url)
            .unwrap();
        let portal = Self(
            child,
            url.trim().into(),
            Client::builder().no_proxy().build().unwrap(),
        );
        assert!(portal.1.starts_with("http://127.0.0.1:"));
        portal
    }

    async fn call(&self, method: &str, path: &str, token: &str, body: Value) -> Response {
        let mut request = self
            .2
            .request(method.parse().unwrap(), format!("{}{path}", self.1));
        if !token.is_empty() {
            request = request.bearer_auth(token);
        }
        if !body.is_null() {
            request = request.json(&body);
        }
        request.send().await.unwrap()
    }
    async fn get(&self, path: &str, token: &str) -> Value {
        self.call("GET", path, token, Value::Null)
            .await
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap()
    }
    async fn add(&self, name: &str, role: &str, token: &str) -> String {
        self.call(
            "POST",
            "/api/users",
            token,
            json!({"name":name,"role":role}),
        )
        .await
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

fn registration(revision: &Value) -> Value {
    json!({"revision":revision,"template":"go-http","service":{
        "id":"ledger","name":"Ledger","owner":"billing","purpose":"Проводки","repo":"repo://ledger"
    }})
}

#[tokio::test]
async fn roles_persist_and_revocation_applies_to_existing_clients() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("team");
    let admin = initialize(&dir, &["--demo"]);
    assert_eq!(admin.len(), 64);
    assert!(
        !cli("init", &dir)
            .arg("--demo")
            .output()
            .unwrap()
            .status
            .success()
    );
    let p = Portal::serve(&dir);
    assert!(!cli("rotate-admin", &dir).output().unwrap().status.success());
    let index = p.call("GET", "/", "", Value::Null).await;
    assert!(
        index.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert!(index.text().await.unwrap().contains("Synapse"));
    for token in ["", "invalid"] {
        assert_eq!(
            p.call("GET", "/api/catalog", token, Value::Null)
                .await
                .status(),
            401
        );
    }
    let viewer = p.add("reader", "viewer", &admin).await;
    let editor = p.add("author", "editor", &admin).await;
    let data = p.get("/api/catalog", &viewer).await;
    assert_eq!(data["user"]["role"], "viewer");
    assert_eq!(data["catalog"]["decisions"][0]["id"], "compat");
    let registration = registration(&data["revision"]);
    for (method, path, token, body) in [
        ("POST", "/api/services", &viewer, registration.clone()),
        ("GET", "/api/services/ledger/archive", &viewer, Value::Null),
        ("GET", "/api/users", &editor, Value::Null),
        ("GET", "/api/audit", &editor, Value::Null),
        (
            "POST",
            "/api/users",
            &editor,
            json!({"name":"mal","role":"admin"}),
        ),
        (
            "PUT",
            "/api/users/reader",
            &viewer,
            json!({"role":"admin", "revision":1}),
        ),
        ("DELETE", "/api/users/admin", &viewer, json!({"revision":1})),
        ("POST", "/api/sync", &editor, json!({})),
        (
            "POST",
            "/api/integrations/preview",
            &editor,
            json!({"provider":"github","repository":"org/name"}),
        ),
    ] {
        assert_eq!(
            p.call(method, path, token, body).await.status(),
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
    assert_eq!(
        p.call("DELETE", "/api/users/admin", &admin, json!({"revision":1}))
            .await
            .status(),
        409
    );
    let mut invalid = registration.clone();
    invalid["service"]["repo"] = json!("https://user:pass@example.org/");
    assert_eq!(
        p.call("POST", "/api/services", &editor, invalid)
            .await
            .status(),
        400
    );
    let (a, b) = tokio::join!(
        p.call("POST", "/api/services", &editor, registration.clone()),
        p.call("POST", "/api/services", &editor, registration)
    );
    let mut statuses = [a.status().as_u16(), b.status().as_u16()];
    statuses.sort();
    assert_eq!(statuses, [201, 409]);
    let zip = p
        .call("GET", "/api/services/ledger/archive", &editor, Value::Null)
        .await;
    assert_eq!(zip.headers()["content-type"], "application/zip");
    assert!(zip.bytes().await.unwrap().starts_with(b"PK"));
    let exported = p
        .call("GET", "/api/export", &viewer, Value::Null)
        .await
        .text()
        .await
        .unwrap();
    assert!(synapse_core::Catalog::parse(&exported, vec![]).is_ok());
    let users = p.get("/api/users", &admin).await;
    let audit = p.get("/api/audit", &admin).await;
    assert_eq!(audit[0]["actor"], "author");
    assert!(!users.to_string().contains("hash"));
    for key in [&admin, &viewer, &editor] {
        assert!(
            !fs::read_to_string(dir.join("state.json"))
                .unwrap()
                .contains(key)
        );
        assert!(!audit.to_string().contains(key));
        assert!(!users.to_string().contains(key));
    }
    assert!(
        p.call(
            "PUT",
            "/api/users/author",
            &admin,
            json!({"role":"viewer", "revision":users[0]["revision"]})
        )
        .await
        .status()
        .is_success()
    );
    assert_eq!(
        p.call("GET", "/api/services/ledger/archive", &editor, Value::Null)
            .await
            .status(),
        403
    );
    assert!(
        p.call(
            "DELETE",
            "/api/users/reader",
            &admin,
            json!({"revision":p.get("/api/users", &admin).await[0]["revision"]})
        )
        .await
        .status()
        .is_success()
    );
    drop(p);
    let output = cli("rotate-admin", &dir).output().unwrap();
    assert!(output.status.success());
    let new_token = String::from_utf8(output.stdout).unwrap();
    let p = Portal::serve(&dir);
    for token in [&viewer, &admin] {
        assert_eq!(
            p.call("GET", "/api/catalog", token, Value::Null)
                .await
                .status(),
            401
        );
    }
    assert_eq!(
        p.get("/api/catalog", &editor).await["templates"]["ledger"],
        "go-http"
    );
    assert_eq!(
        p.get("/api/catalog", new_token.trim()).await["user"]["role"],
        "admin"
    );
}

#[tokio::test]
async fn new_project_can_register_its_first_service() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("new");
    let admin = initialize(&dir, &["--new", "team", "Команда"]);
    let p = Portal::serve(&dir);
    let data = p.get("/api/catalog", &admin).await;
    assert_eq!(data["catalog"]["services"], json!([]));
    let mut body = registration(&data["revision"]);
    body["template"] = Value::Null;
    assert_eq!(
        p.call("POST", "/api/services", &admin, body).await.status(),
        201
    );
    assert_eq!(
        p.call("GET", "/api/services/ledger/archive", &admin, Value::Null)
            .await
            .status(),
        404
    );
    assert_eq!(
        p.get("/api/catalog", &admin).await["catalog"]["services"][0]["id"],
        "ledger"
    );
}

#[tokio::test]
async fn git_sync_reads_commits_keeps_local_registrations_and_rejects_bad_snapshots() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("team");
    let repo = tmp.path().join("catalog");
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(&repo)
                .args([
                    "-c",
                    "user.name=Tests",
                    "-c",
                    "user.email=test@example.org",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null"
                ])
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    fs::create_dir(&repo).unwrap();
    git(&["init", "-b", "main"]);
    let file = repo.join("catalog.yaml");
    fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../demo/catalog.yaml"),
        &file,
    )
    .unwrap();
    git(&["add", "catalog.yaml"]);
    git(&["commit", "-m", "Initial fixture"]);
    let admin = initialize(&dir, &["--git", repo.to_str().unwrap(), "main", "booking"]);
    let p = Portal::serve(&dir);
    let start = p.get("/api/catalog", &admin).await;
    assert!(!start.to_string().contains(repo.to_str().unwrap()));
    let mut body = registration(&start["revision"]);
    assert_eq!(
        p.call("POST", "/api/services", &admin, body.clone())
            .await
            .status(),
        201
    );
    let current = p.get("/api/catalog", &admin).await;
    body["revision"] = current["revision"].clone();
    body["service"]["owner"] = json!("new-team");
    assert_eq!(
        p.call("PUT", "/api/services/ledger", &admin, body.clone())
            .await
            .status(),
        200
    );
    let exported = p
        .call("GET", "/api/export", &admin, Value::Null)
        .await
        .text()
        .await
        .unwrap();
    assert!(exported.contains("new-team"));
    let before = p.get("/api/catalog", &admin).await;
    fs::write(&file, "private-draft-marker").unwrap();
    assert!(
        p.call("POST", "/api/sync", &admin, json!({}))
            .await
            .status()
            .is_success()
    );
    let latest = p.get("/api/catalog", &admin).await;
    assert_eq!(latest["editable"], json!(["ledger"]));
    assert_eq!(latest["revision"], before["revision"]);
    git(&["commit", "-am", "Invalid fixture"]);
    let failed = p.call("POST", "/api/sync", &admin, json!({})).await;
    assert!(!failed.status().is_success());
    assert!(
        !failed
            .text()
            .await
            .unwrap()
            .contains("private-draft-marker")
    );
    assert_eq!(p.get("/api/catalog", &admin).await, latest);
    fs::write(&file, exported.replace("new-team", "another-team")).unwrap();
    git(&["commit", "-am", "Conflicting service"]);
    assert_eq!(
        p.call("POST", "/api/sync", &admin, json!({}))
            .await
            .status(),
        409
    );
    assert_eq!(p.get("/api/catalog", &admin).await, latest);
    fs::write(&file, exported).unwrap();
    git(&["commit", "-am", "Reviewed export"]);
    assert!(
        p.call("POST", "/api/sync", &admin, json!({}))
            .await
            .status()
            .is_success()
    );
    let data = p.get("/api/catalog", &admin).await;
    assert_eq!(data["editable"], json!([]));
    assert_ne!(data["version"], start["version"]);
    assert_eq!(data["templates"]["ledger"], "go-http");
    body["revision"] = data["revision"].clone();
    assert_eq!(
        p.call("PUT", "/api/services/ledger", &admin, body)
            .await
            .status(),
        409
    );
}

#[tokio::test]
async fn stale_access_view_cannot_promote_a_reissued_account() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("team");
    let admin = initialize(&dir, &["--demo"]);
    let p = Portal::serve(&dir);
    p.add("reader", "viewer", &admin).await;
    let users = p.get("/api/users", &admin).await;
    let old = json!({"revision":users[0]["revision"]});
    let path = "/api/users/reader";
    assert!(
        p.call("DELETE", path, &admin, old.clone())
            .await
            .status()
            .is_success()
    );
    let other = p.add("reader", "viewer", &admin).await;
    assert_eq!(
        p.call(
            "PUT",
            path,
            &admin,
            json!({"revision":old["revision"],"role":"admin"})
        )
        .await
        .status(),
        409
    );
    assert_eq!(p.call("DELETE", path, &admin, old).await.status(), 409);
    assert_eq!(
        p.get("/api/catalog", &other).await["user"]["role"],
        "viewer"
    );
}

#[tokio::test]
async fn template_contract_and_cancellation_follow_the_registration() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("team");
    let admin = initialize(&dir, &["--new", "team", "Team"]);
    let p = Portal::serve(&dir);
    let editor = p.add("author", "editor", &admin).await;
    let initial = p.get("/api/catalog", &admin).await;
    assert_eq!(
        p.call(
            "POST",
            "/api/services",
            &editor,
            registration(&initial["revision"])
        )
        .await
        .status(),
        201
    );
    let snapshot = p.get("/api/catalog", &admin).await;
    assert_eq!(snapshot["catalog"]["contracts"][0]["id"], "ledger-health");
    let path = "/api/services/ledger";
    let revision = json!({"revision":snapshot["revision"]});
    assert_eq!(
        p.call("DELETE", path, &editor, revision.clone())
            .await
            .status(),
        403
    );
    assert_eq!(
        p.call(
            "DELETE",
            path,
            &admin,
            json!({"revision":initial["revision"]})
        )
        .await
        .status(),
        409
    );
    assert_eq!(p.call("DELETE", path, &admin, revision).await.status(), 200);
    let current = p.get("/api/catalog", &admin).await;
    assert_eq!(current["catalog"], initial["catalog"]);
    assert_eq!(current["templates"], json!({}));
    assert_eq!(
        p.call("GET", "/api/services/ledger/archive", &admin, Value::Null)
            .await
            .status(),
        404
    );
}

#[tokio::test]
async fn failed_save_does_not_publish_or_audit_a_registration() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("team");
    let admin = initialize(&dir, &["--demo"]);
    let p = Portal::serve(&dir);
    let initial = p.get("/api/catalog", &admin).await;
    let audit = p.get("/api/audit", &admin).await;
    let body = registration(&initial["revision"]);
    // Block the atomic replacement without moving an open lock file on Windows.
    let state = dir.join("state.json");
    let moved = dir.join("saved.json");
    fs::rename(&state, &moved).unwrap();
    fs::create_dir(&state).unwrap();
    assert_eq!(
        p.call("POST", "/api/services", &admin, body.clone())
            .await
            .status(),
        500
    );
    fs::remove_dir(&state).unwrap();
    fs::rename(&moved, &state).unwrap();
    assert_eq!(initial, p.get("/api/catalog", &admin).await);
    assert_eq!(audit, p.get("/api/audit", &admin).await);
    assert_eq!(
        p.call("POST", "/api/services", &admin, body).await.status(),
        201
    );
}

#[tokio::test]
async fn invalid_and_oversized_requests_never_expose_input_or_mutate_access() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("team");
    let admin = initialize(&dir, &["--demo"]);
    let p = Portal::serve(&dir);
    let before = p.get("/api/users", &admin).await;
    let invalid = p
        .call("GET", "/api/catalog", &"f".repeat(64), Value::Null)
        .await;
    assert_eq!(invalid.status(), 401);
    assert_eq!(invalid.headers()["cache-control"], "no-store");
    let marker = "unexpected-sensitive-input";
    let response = p
        .call(
            "POST",
            "/api/users",
            &admin,
            json!({"name":"author","role":marker}),
        )
        .await;
    assert_eq!(response.status(), 422);
    assert!(!response.text().await.unwrap().contains(marker));
    let large = json!({"name":"a".repeat(32*1024),"role":"viewer"});
    assert_eq!(
        p.call("POST", "/api/users", &admin, large).await.status(),
        413
    );
    assert_eq!(before, p.get("/api/users", &admin).await);
}

#[test]
fn rejects_public_bind_and_insecure_data_directories() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("team");
    initialize(&dir, &["--demo"]);
    let public = cli("serve", &dir).arg("0.0.0.0:0").output().unwrap();
    assert!(!public.status.success());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(dir.join("state.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o750)).unwrap();
        assert!(!cli("rotate-admin", &dir).output().unwrap().status.success());
    }
}
