use std::fs;
use synapse_core::{Project, Snapshot};
mod common;

#[test]
fn editing_keeps_the_published_report_and_decision_intact() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("catalog");
    let mut c = Snapshot::demo().unwrap().catalog;
    let decision = c.decisions.remove(0);
    let mut project = Project::create(&root, &c).unwrap();
    project.save(&decision).unwrap();
    common::git(&root, &["add", "catalog.yaml", "decisions"]);
    common::git(&root, &["commit", "-qm", "fixture"]);
    let public = project.refresh().unwrap();
    let working = project.working().unwrap();
    let mut edit = working.catalog.clone();
    edit.services[0].owner = "Local".into();
    edit.checks[0].expected = "draft-only".into();
    project.write_catalog(&working, &edit).unwrap();
    let local = project.draft().unwrap();
    assert_eq!(local.catalog.decisions[0].id, decision.id);
    assert_eq!(local.catalog.checks[0].expected, "draft-only");
    assert_eq!(
        project.refresh().unwrap().markdown("cancelled"),
        public.markdown("cancelled")
    );
    assert_eq!(common::git(&root, &["diff", "--name-only"]), "catalog.yaml");
}

#[test]
fn first_save_is_local_only_and_conflicting_updates_are_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("catalog");
    let mut c = Snapshot::demo().unwrap().catalog;
    c.decisions.clear();
    c.services[0].repo = "repo://local".into();
    c.links[0].source = "repo://local/src/handler.go#L7".into();
    let mut p = Project::create(&root, &c).unwrap();
    assert!(Project::create(&root, &c).is_err());
    assert!(p.refresh().is_err());
    let local = p.draft().unwrap();
    assert!(local.draft && local.markdown("cancelled").is_err());
    let yaml = root.join("catalog.yaml");
    assert!(!fs::read_to_string(&yaml).unwrap().contains("decisions:"));
    let before = p.working().unwrap();
    c.services[0].owner = "QA".into();
    p.write_catalog(&before, &c).unwrap();
    assert_eq!(p.draft().unwrap().catalog.services[0].owner, "QA");
    assert!(p.write_catalog(&before, &before.catalog).is_err());
    let before = p.working().unwrap();
    fs::write(&yaml, "# concurrent edit").unwrap();
    assert!(p.write_catalog(&before, &c).is_err());
    assert_eq!(fs::read_to_string(&yaml).unwrap(), "# concurrent edit");
}

#[test]
fn reject_paths_credentials_and_links_outside_the_catalog() {
    let mut c = Snapshot::demo().unwrap().catalog;
    for url in [
        "repo://local/../secrets#L4",
        "repo://token@local/test#L1",
        "repo://local/%2e%2e/env#L1",
        "repo://local/path?token=x",
        "repo:///etc/passwd",
        "file:///tmp/foo",
    ] {
        c.contracts[0].source = url.into();
        assert!(c.validate().is_err(), "{url}");
    }
    c.contracts[0].source = "repo://local/proto/api.proto#L7".into();
    assert!(c.validate().is_ok());
    c.decisions[0].source = "repo://local".into();
    assert!(c.validate().is_err());
}
