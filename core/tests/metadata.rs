use std::collections::BTreeSet;
use synapse_core::{Catalog, Repository, Scan, import::propose};

const LEGACY: &str = "project: {id: demo, name: Demo, format: 1}
contracts: []
services:
  - id: api
    name: API
    purpose: Handles requests
    owner: Core
    repo: repo://api
";

#[test]
fn service_details_survive_reimport_and_yaml_round_trip() {
    let details = "    system: Checkout
    lifecycle: production
    docs: https://example.org/docs
    runbook: http://example.org/runbook
";
    let catalog = Catalog::parse(&format!("{LEGACY}{details}"), vec![]).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let scan = Scan {
        repos: vec![Repository {
            name: "api".into(),
            root: tmp.path().into(),
            branch: "main".into(),
            revision: "abcdef".into(),
            files: 1,
        }],
        ..Default::default()
    };
    let plan = propose(
        &scan,
        &BTreeSet::from(["api".into()]),
        Some(&catalog),
        "demo",
        "Demo",
    )
    .unwrap();
    let updated = plan.merge(&BTreeSet::new()).unwrap();
    let yaml = updated.to_yaml().unwrap();
    let restored = Catalog::parse(&yaml, vec![]).unwrap();
    assert_eq!(restored.services.len(), 1);
    let service = &restored.services[0];
    assert_eq!(service.system.as_deref(), Some("Checkout"));
    assert_eq!(service.lifecycle.as_deref(), Some("production"));
    assert_eq!(service.docs.as_deref(), Some("https://example.org/docs"));
    assert_eq!(
        service.runbook.as_deref(),
        Some("http://example.org/runbook")
    );
}

#[test]
fn old_services_omit_optional_fields_and_invalid_values_point_to_the_field() {
    let legacy = Catalog::parse(LEGACY, vec![]).unwrap().to_yaml().unwrap();
    for (field, invalid) in [
        ("system", "  "),
        ("lifecycle", "live"),
        ("docs", "file:///tmp/1"),
        ("docs", "https://user:password@example.org/documentation"),
        ("docs", "https:invalid"),
        ("runbook", "repo://api"),
        ("runbook", "https://example.org/unsafe\tpath"),
    ] {
        assert!(!legacy.contains(&format!("{field}:")));
        let err = Catalog::parse(&format!("{LEGACY}    {field}: '{invalid}'"), vec![]).unwrap_err();
        assert!(err.contains(&format!("services[0].{field}")), "{err}");
    }
}
