mod common;
use common::git;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
use synapse_core::Snapshot;

const CHECK: &str = env!("CARGO_BIN_EXE_synapse-check");

fn commit(root: &Path, yaml: &str) -> String {
    fs::write(root.join("catalog.yaml"), yaml).unwrap();
    git(root, &["add", "catalog.yaml"]);
    git(root, &["commit", "-qm", "fixture"]);
    git(root, &["rev-parse", "HEAD"])
}

#[test]
fn check_reads_the_selected_commit_and_ignores_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-b", "main"]);
    let main = commit(root, include_str!("../../demo/catalog.yaml"));
    let mut catalog = Snapshot::demo().unwrap().catalog;
    let issues = catalog.quality();
    assert!(!issues.is_empty());
    git(root, &["switch", "-c", "clean"]);
    catalog.decisions.clear();
    catalog.services.truncate(1);
    catalog.contracts.clear();
    catalog.links.clear();
    catalog.checks.clear();
    let clean = commit(root, &catalog.to_yaml().unwrap());
    fs::write(root.join("catalog.yaml"), "draft-only").unwrap();

    for (branch, version, status, expected) in
        [("main", main, 1, issues), ("clean", clean, 0, vec![])]
    {
        let output = Command::new(CHECK).arg(root).arg(branch).output().unwrap();
        assert_eq!(output.status.code(), Some(status));
        assert!(output.stderr.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({"project_id":"booking","version":version,"issues":expected})
        );
    }
}

#[test]
fn invalid_input_fails_without_exposing_rejected_values_or_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-b", "main"]);
    commit(root, "project: {format: private-marker}");

    for args in [vec![], vec!["main", "extra"], vec!["missing"], vec!["main"]] {
        let output = Command::new(CHECK).arg(root).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(!error.is_empty());
        assert!(!error.contains("private-marker"));
        assert!(!error.contains(root.to_str().unwrap()));
    }
}
