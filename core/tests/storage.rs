mod common;
use common::git;
use std::{fs, path::Path};
use synapse_core::{Project, Snapshot};
use tempfile::tempdir;

#[test]
fn only_repository_root_and_local_branches_are_allowed() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    assert!(Project::open(root, "main").is_err());
    git(root, &["init", "-b", "main"]);
    fs::create_dir(root.join("child")).unwrap();
    assert!(Project::open(&root.join("child"), "main").is_err());
    assert!(Project::open(root, "main~1").is_err());
    let mut project = Project::open(root, "main").unwrap();
    assert!(project.refresh().is_err());
}

const DEMO: &str = include_str!("../../demo/catalog.yaml");

fn commit(root: &Path) {
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "Update fixture"]);
}

fn repository(root: &Path) -> Project {
    git(root, &["init", "-b", "main"]);
    fs::write(root.join("catalog.yaml"), DEMO).unwrap();
    commit(root);
    Project::open(root, "main").unwrap()
}

#[test]
fn pilot_size_catalog() {
    use std::time::Instant;
    let dir = tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-b", "main"]);
    let mut catalog = Snapshot::demo().unwrap().catalog;
    while catalog.services.len() < 10 {
        let mut service = catalog.services[0].clone();
        service.id = format!("service-{}", catalog.services.len());
        catalog.services.push(service);
    }
    for i in catalog.links.len()..50 {
        let mut contract = catalog.contracts[0].clone();
        contract.id = format!("contract-{i}");
        contract.name = format!("event.{i}");
        contract.provider = "payments".into();
        let mut link = catalog.links[0].clone();
        link.contract.clone_from(&contract.id);
        link.consumer.clone_from(&catalog.services[2 + i % 8].id);
        catalog.contracts.push(contract);
        catalog.links.push(link);
    }
    fs::create_dir(root.join("decisions")).unwrap();
    let mut decision = catalog.decisions.remove(0);
    for i in 0..100 {
        decision.id = format!("decision-{i}");
        fs::write(
            root.join(format!("decisions/{}.md", decision.id)),
            decision.markdown().unwrap(),
        )
        .unwrap();
    }
    let mut data = serde_json::to_value(catalog).unwrap();
    data.as_object_mut().unwrap().remove("decisions");
    fs::write(
        root.join("catalog.yaml"),
        serde_yaml_ng::to_string(&data).unwrap(),
    )
    .unwrap();
    commit(root);

    let start = Instant::now();
    let mut project = Project::open(root, "main").unwrap();
    let c = project.refresh().unwrap().catalog;
    let opened = start.elapsed();
    let start = Instant::now();
    let hits = c.search("decision-99", 10);
    let search = start.elapsed();
    let start = Instant::now();
    let impact = c.impact("cancelled").unwrap();
    let analysis = start.elapsed();
    let start = Instant::now();
    let refreshed = project.refresh().unwrap();
    eprintln!(
        "open {opened:?}, search {search:?}, impact {analysis:?}, refresh {:?}",
        start.elapsed()
    );
    assert_eq!(refreshed.catalog.decisions.len(), 100);
    assert_eq!(hits[0].id, "decision-99");
    assert_eq!(impact.direct.len(), 2);
    assert_eq!(impact.indirect.len(), 7);
}

#[test]
fn decisions_reach_a_second_clone_only_after_merge_and_refresh() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut project = repository(root);
    let initial = project.refresh().unwrap();
    assert_eq!(initial.version, git(root, &["rev-parse", "main"]));
    assert_eq!(initial.date, git(root, &["show", "-s", "--format=%cI"]));
    assert!(!initial.draft);
    let second = tempdir().unwrap();
    git(second.path(), &["clone", root.to_str().unwrap(), "."]);
    let mut colleague = Project::open(second.path(), "main").unwrap();
    assert_eq!(colleague.refresh().unwrap().version, initial.version);

    git(root, &["switch", "-c", "change"]);
    let mut decision = Snapshot::demo().unwrap().catalog.decisions.remove(0);
    decision.id = "../outside".into();
    assert!(project.preview(&decision).is_err());
    assert!(project.save(&decision).is_err());
    assert!(!root.join("outside.md").exists());
    decision.id = "new".into();
    let preview = project.preview(&decision).unwrap();
    assert!(!root.join("decisions").exists());
    project.save(&decision).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("decisions/new.md")).unwrap(),
        preview
    );
    assert!(project.save(&decision).is_err());
    let draft = project.draft().unwrap();
    assert!(draft.draft);
    assert_eq!(draft.catalog.decisions[0].id, "new");
    assert!(project.refresh().unwrap().catalog.decisions.is_empty());
    commit(root);
    assert!(project.refresh().unwrap().catalog.decisions.is_empty());
    git(root, &["switch", "main"]);
    git(root, &["merge", "--ff-only", "change"]);
    let merged = project.refresh().unwrap();
    assert_ne!(merged.version, initial.version);
    assert!(colleague.refresh().unwrap().catalog.decisions.is_empty());
    git(second.path(), &["pull", "--ff-only", "origin", "main"]);
    let updated = colleague.refresh().unwrap();
    assert_eq!(updated.version, merged.version);
    assert_eq!(updated.catalog.decisions[0].id, "new");
}

#[test]
fn bad_snapshots_and_project_switches_preserve_only_last_good_data() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut project = repository(root);
    let good = project.refresh().unwrap();
    fs::write(root.join("catalog.yaml"), "project: []").unwrap();
    commit(root);
    let stale = project.refresh().unwrap();
    assert_eq!(stale.version, good.version);
    assert!(stale.warnings.len() > good.warnings.len());
    assert!(Project::open(root, "main").unwrap().refresh().is_err());

    fs::write(
        root.join("catalog.yaml"),
        DEMO.replacen("id: booking", "id: another", 1),
    )
    .unwrap();
    commit(root);
    assert!(project.draft().is_err());
    let stale = project.refresh().unwrap();
    assert_eq!(stale.catalog.project.id, "booking");
    let other = Project::open(root, "main").unwrap().refresh().unwrap();
    assert_eq!(other.catalog.project.id, "another");
    fs::write(root.join("catalog.yaml"), DEMO).unwrap();
    commit(root);
    let recovered = project.refresh().unwrap();
    assert_ne!(recovered.version, good.version);
    assert_eq!(recovered.warnings, good.warnings);
}

#[cfg(unix)]
#[test]
fn symbolic_links_never_redirect_catalog_reads_or_decision_writes() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut project = repository(root);
    let good = project.refresh().unwrap();
    let outside = tempdir().unwrap();
    symlink(outside.path(), root.join("decisions")).unwrap();
    let decision = Snapshot::demo().unwrap().catalog.decisions.remove(0);
    assert!(project.draft().is_err());
    assert!(project.save(&decision).is_err());
    assert!(outside.path().read_dir().unwrap().next().is_none());
    commit(root);
    assert_eq!(project.refresh().unwrap().version, good.version);
    fs::remove_file(root.join("decisions")).unwrap();
    fs::create_dir(root.join("decisions")).unwrap();
    symlink(
        outside.path().join("outside.md"),
        root.join("decisions/compat.md"),
    )
    .unwrap();
    assert!(project.draft().is_err());
    assert!(project.save(&decision).is_err());
    commit(root);
    assert_eq!(project.refresh().unwrap().version, good.version);
}
