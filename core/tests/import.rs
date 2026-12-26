use std::{collections::BTreeSet, path::Path};
use synapse_core::{
    Candidate, Declaration, External, Kind, Repository, Scan,
    import::{Status, propose},
};

fn repo(root: &Path, name: &str, origin: &str) -> Repository {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join(".git/objects")).unwrap();
    std::fs::create_dir_all(dir.join(".git/refs")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(
        dir.join(".git/config"),
        format!("[remote \"origin\"]\n url = {origin}\n"),
    )
    .unwrap();
    Repository {
        name: name.into(),
        branch: "main".into(),
        revision: "0123456789abcdef".into(),
        files: 1,
        root: dir,
    }
}

fn scan(root: &Path) -> Scan {
    let mut scan = Scan::default();
    scan.repos.push(repo(
        root,
        "app",
        "https://user:pass@github.com/org/app.git?token=redact",
    ));
    scan.repos
        .push(repo(root, "store", "git@gitlab.example:group/store.git"));
    scan.edges.push(Candidate {
        kind: Kind::Grpc,
        name: "Read".into(),
        service: Some("v1.Store".into()),
        provider: "store".into(),
        definition: "api.proto:3".into(),
        consumer: "app".into(),
        usage: "src/main.go:4".into(),
        also: vec![],
    });
    scan.declarations.push(Declaration {
        kind: Kind::Grpc,
        name: "Read".into(),
        service: Some("v1.Store".into()),
        provider: "store".into(),
        definition: "api.proto:3".into(),
        registered: true,
    });
    scan
}
fn both() -> BTreeSet<String> {
    BTreeSet::from(["app".into(), "store".into()])
}

#[test]
fn generate_only_accepted_links_with_safe_attribution() {
    let t = tempfile::tempdir().unwrap();
    let scan = scan(t.path());
    let plan = propose(&scan, &both(), None, "p", "New").unwrap();
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].status, Status::New);
    let rejected = plan.merge(&BTreeSet::new()).unwrap();
    assert_eq!(rejected.services.len(), 2);
    assert!(rejected.contracts.is_empty() && rejected.links.is_empty());
    let accepted = plan.merge(&BTreeSet::from([0])).unwrap();
    assert_eq!(accepted.contracts[0].name, "v1.Store/Read");
    assert_eq!(
        accepted.contracts[0].source,
        "https://gitlab.example/group/store/-/blob/0123456789abcdef/api.proto#L3"
    );
    assert_eq!(
        accepted.links[0].source,
        "https://github.com/org/app/blob/0123456789abcdef/src/main.go#L4"
    );
    assert_eq!(accepted.services[0].repo, "https://github.com/org/app");
    assert!(!format!("{plan:?}").contains("pass"));
    assert!(!format!("{plan:?}").contains("redact"));
    assert!(plan.merge(&BTreeSet::from([1])).is_err());
}
#[test]
fn refresh_matches_aliases_preserves_manual_fields_and_never_removes_missing_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut scan = scan(dir.path());
    let mut base = propose(&scan, &both(), None, "p", "Name")
        .unwrap()
        .merge(&BTreeSet::from([0]))
        .unwrap();
    let app = &mut base.services[0];
    app.name = "Application".into();
    app.aliases.push("app".into());
    app.owner = "Team".into();
    let contract = &mut base.contracts[0];
    contract.aliases.push(contract.name.clone());
    contract.name = "Read".into();
    contract.schema = Some("v3".into());
    base.checks.push(synapse_core::Check {
        contract: contract.id.clone(),
        consumer: app.id.clone(),
        given: "G".into(),
        action: "A".into(),
        expected: "E".into(),
        test: None,
    });
    let plan = propose(&scan, &both(), Some(&base), "p", "Name").unwrap();
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].status, Status::Existing);
    scan.edges[0].usage = "src/v2.go:12".into();
    let plan = propose(&scan, &both(), Some(&base), "p", "Name").unwrap();
    assert_eq!(plan.items[0].status, Status::Changed);
    let unchanged = plan.merge(&BTreeSet::new()).unwrap();
    assert_eq!(
        serde_json::to_value(&unchanged).unwrap(),
        serde_json::to_value(&base).unwrap()
    );
    let updated = plan.merge(&BTreeSet::from([0])).unwrap();
    assert_eq!(updated.services.len(), 2);
    assert_eq!(updated.services[0].owner, "Team");
    assert_eq!(updated.contracts.len(), 1);
    assert_eq!(updated.contracts[0].schema.as_deref(), Some("v3"));
    assert_eq!(updated.checks.len(), 1);
    assert!(updated.links[0].source.ends_with("v2.go#L12"));
    scan.edges.clear();
    let plan = propose(&scan, &both(), Some(&updated), "p", "Name").unwrap();
    assert!(plan.items.iter().any(|i| i.status == Status::Stale));
    assert_eq!(
        plan.merge(&(0..plan.items.len()).collect())
            .unwrap()
            .links
            .len(),
        1
    );
    let subset = propose(
        &scan,
        &BTreeSet::from(["store".into()]),
        Some(&updated),
        "p",
        "Name",
    )
    .unwrap();
    assert!(subset.items.iter().all(|i| i.status != Status::Stale));
}
#[test]
fn choose_external_operations_individually_and_include_only_selected_declarations() {
    let dir = tempfile::tempdir().unwrap();
    let mut scan = scan(dir.path());
    for operation in ["SELECT users", "INSERT users"] {
        scan.external.push(External {
            category: "database",
            name: "PostgreSQL".into(),
            evidence: operation.into(),
            consumer: "app".into(),
            usage: "db.go:11".into(),
        });
    }
    let app = propose(&scan, &BTreeSet::from(["app".into()]), None, "p", "Name").unwrap();
    assert_eq!(app.items.len(), 2);
    assert_eq!(app.merge(&BTreeSet::new()).unwrap().services.len(), 1);
    let both = app.merge(&BTreeSet::from([0, 1])).unwrap();
    assert_eq!(both.services.len(), 2);
    assert_eq!(both.contracts.len(), 2);
    assert_eq!(both.links.len(), 2);
    let repeated = propose(
        &scan,
        &BTreeSet::from(["app".into()]),
        Some(&both),
        "p",
        "Name",
    )
    .unwrap();
    assert_eq!(repeated.items.len(), 2);
    assert!(repeated.items.iter().all(|i| i.status == Status::Existing));
    scan.external.clear();
    let missing = propose(
        &scan,
        &BTreeSet::from(["app".into()]),
        Some(&both),
        "p",
        "Name",
    )
    .unwrap();
    assert_eq!(missing.items.len(), 2);
    assert!(missing.items.iter().all(|i| i.status == Status::Stale));
    assert_eq!(
        missing.merge(&BTreeSet::from([0, 1])).unwrap().links.len(),
        2
    );
    let store = propose(&scan, &BTreeSet::from(["store".into()]), None, "p", "Name").unwrap();
    let catalog = store.merge(&BTreeSet::from([0])).unwrap();
    assert_eq!(catalog.services.len(), 1);
    assert_eq!(catalog.contracts.len(), 1);
    assert_eq!(catalog.links.len(), 0);
}

#[test]
fn local_sources_are_relative_and_never_escape_the_selected_repository() {
    let dir = tempfile::tempdir().unwrap();
    let mut scan = scan(dir.path());
    scan.repos[0] = repo(dir.path(), "app", "file:///Users/private/org/app");
    let plan = propose(&scan, &both(), None, "p", "Name").unwrap();
    let catalog = plan.merge(&BTreeSet::from([0])).unwrap();
    assert_eq!(catalog.services[0].repo, "repo://app");
    assert_eq!(catalog.links[0].source, "repo://app/src/main.go#L4");
    assert!(!format!("{plan:?}").contains("private"));
    for location in [
        "../secret:1",
        "/home/name/x:2",
        "src/file.go:0",
        "src/file.go:1?query",
        "src/file.go#L1",
    ] {
        scan.edges[0].usage = location.into();
        assert!(propose(&scan, &both(), None, "p", "Name").is_err());
    }
}
#[test]
fn refresh_does_not_conflate_services_or_move_a_link_to_another_rpc() {
    let dir = tempfile::tempdir().unwrap();
    let mut scan = scan(dir.path());
    let mut base = propose(&scan, &both(), None, "p", "Name")
        .unwrap()
        .merge(&BTreeSet::from([0]))
        .unwrap();
    let old = &mut base.contracts[0];
    old.aliases.push(old.name.clone());
    old.name = "Read".into();
    scan.edges[0].service = Some("v2.NextStore".into());
    scan.declarations[0].service = Some("v2.NextStore".into());
    let plan = propose(&scan, &both(), Some(&base), "p", "Name").unwrap();
    assert!(plan.items.iter().any(|i| i.status == Status::New));
    assert!(plan.items.iter().any(|i| i.status == Status::Stale));
    let merged = plan.merge(&(0..plan.items.len()).collect()).unwrap();
    assert_eq!(merged.contracts.len(), 2);
    assert_eq!(merged.links.len(), 2);
    assert!(propose(&scan, &both(), Some(&base), "different", "Name").is_err());
    base.services[1].aliases.push("app".into());
    assert!(propose(&scan, &both(), Some(&base), "p", "Name").is_err());
}

#[test]
fn service_only_local_repositories_with_colliding_slugs_round_trip() {
    let t = tempfile::tempdir().unwrap();
    let mut scan = Scan::default();
    let mut chosen = BTreeSet::new();
    for name in ["ui/app", "ui-app", "приложение"] {
        scan.repos.push(repo(t.path(), name, ""));
        chosen.insert(name.into());
    }
    let base = propose(&scan, &chosen, None, "p", "Name")
        .unwrap()
        .merge(&BTreeSet::new())
        .unwrap();
    assert_eq!(base.services.len(), 3);
    let unchanged = propose(&scan, &chosen, Some(&base), "p", "Name")
        .unwrap()
        .merge(&BTreeSet::new())
        .unwrap();
    assert_eq!(unchanged.services.len(), 3);
    assert!(propose(&scan, &BTreeSet::new(), Some(&base), "p", "Name").is_err());
}

#[test]
fn lost_declaration_without_clients_is_marked_for_review() {
    let t = tempfile::tempdir().unwrap();
    let mut scan = scan(t.path());
    scan.edges.clear();
    let base = propose(&scan, &both(), None, "p", "Name")
        .unwrap()
        .merge(&BTreeSet::from([0]))
        .unwrap();
    scan.declarations.clear();
    let plan = propose(&scan, &both(), Some(&base), "p", "Name").unwrap();
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].status, Status::Stale);
    assert_eq!(plan.merge(&BTreeSet::from([0])).unwrap().contracts.len(), 1);
}
#[test]
fn dynamic_source_segments_are_encoded() {
    let dir = tempfile::tempdir().unwrap();
    let mut scan = scan(dir.path());
    scan.edges[0].usage = "src/(app)/[id]/$name here.tsx:9".into();
    let plan = propose(&scan, &both(), None, "p", "Name").unwrap();
    let result = plan.merge(&BTreeSet::from([0])).unwrap();
    assert!(
        result.links[0]
            .source
            .ends_with("/src/%28app%29/%5Bid%5D/%24name%20here.tsx#L9")
    );
}
#[test]
fn choose_clients_separately_and_review_moved_definitions_without_rewriting_links() {
    let t = tempfile::tempdir().unwrap();
    let mut scan = scan(t.path());
    scan.repos.push(repo(
        t.path(),
        "cli",
        "ssh://git@gitlab.example/org/cli.git",
    ));
    scan.edges.push(Candidate {
        kind: Kind::Grpc,
        name: "Read".into(),
        service: Some("v1.Store".into()),
        provider: "store".into(),
        definition: "api.proto:3".into(),
        consumer: "cli".into(),
        usage: "read.go:9".into(),
        also: vec![],
    });
    let mut chosen = both();
    chosen.insert("cli".into());
    let initial = propose(&scan, &chosen, None, "p", "Name").unwrap();
    let cli = initial
        .items
        .iter()
        .position(|i| i.title.contains("cli"))
        .unwrap();
    let mut old = initial.merge(&BTreeSet::from([cli])).unwrap();
    assert_eq!(old.links.len(), 1);
    assert_eq!(old.links[0].consumer, "cli");
    old.links[0].verified = "2020-05-01".into();
    scan.repos[1].revision = "abcde".into();
    let plan = propose(&scan, &chosen, Some(&old), "p", "Name").unwrap();
    let updates = plan
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| (item.status == Status::Changed).then_some(i))
        .collect();
    let changed = plan.merge(&updates).unwrap();
    assert!(changed.contracts[0].source.ends_with("/abcde/api.proto#L3"));
    assert_eq!(changed.links[0].verified, "2020-05-01");
    assert_eq!(changed.links.len(), 1);
    let all = plan.merge(&(0..plan.items.len()).collect()).unwrap();
    assert_eq!(all.links.len(), 2);
    assert_eq!(all.contracts.len(), 1);
}
