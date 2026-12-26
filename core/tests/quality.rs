use serde_json::json;
use synapse_core::{QualityRule, Snapshot};

#[test]
fn service_context_is_searchable_and_links_are_cited() {
    let mut snapshot = Snapshot::demo().unwrap();
    let service = &mut snapshot.catalog.services[0];
    service.owner = "Команда путешествий".into();
    service.purpose = "Синхронизация маршрутов".into();
    service.system = Some("TRAVEL".into());
    service.lifecycle = Some("deprecated".into());
    service.docs = Some("https://example.org/doc".into());
    service.runbook = Some("https://example.org/playbook".into());
    service.aliases.push("web".into());
    snapshot.catalog.validate().unwrap();

    for query in ["путешествий", "МАРШРУТОВ", " travel ", "DEPRECATED"] {
        assert_eq!(snapshot.catalog.search(query, 1)[0].id, "bookings");
    }
    assert_eq!(snapshot.catalog.search("WEB", 1)[0].id, "web");
    let data = snapshot.context("get_service", "bookings", 1);
    let sources = data["sources"].as_array().unwrap();
    assert!(sources.contains(&json!("https://example.org/doc")));
    assert!(sources.contains(&json!("https://example.org/playbook")));
}

#[test]
fn service_and_provider_gaps_have_specific_owners_and_resolve() {
    let mut c = Snapshot::demo().unwrap().catalog;
    let provider = &mut c.services[0];
    provider.owner = "Не указан".into();
    provider.repo = "repo://bookings".into();
    provider.docs = None;
    provider.lifecycle = Some("production".into());
    provider.runbook = None;
    let unused_link = c.links.pop().unwrap();
    c.validate().unwrap();

    let issues = c.quality();
    let provider_issues: Vec<_> = issues.iter().filter(|i| i.service == "bookings").collect();
    use QualityRule::*;
    assert_eq!(
        provider_issues
            .iter()
            .map(|i| (i.rule, i.contract.as_deref()))
            .collect::<Vec<_>>(),
        [
            (MissingOwner, None),
            (LocalRepo, None),
            (MissingDocs, None),
            (MissingRunbook, None),
            (MissingSchema, Some("cancelled")),
            (NoConsumers, Some("cancel")),
        ]
    );
    assert!(provider_issues.iter().all(|i| i.consumer.is_none()));
    assert!(
        !issues
            .iter()
            .any(|i| i.service == "payments" && i.contract.is_some())
    );

    let provider = &mut c.services[0];
    provider.owner = "Команда бронирований".into();
    provider.repo = "https://example.org/bookings".into();
    provider.docs = Some("https://example.org/docs".into());
    provider.lifecycle = Some("experimental".into());
    c.contracts[0].schema = Some("v1".into());
    c.links.push(unused_link);
    c.validate().unwrap();
    assert!(c.quality().iter().all(|i| i.service != "bookings"));
}

#[test]
fn qa_gaps_are_per_consumer_and_contract() {
    let mut snapshot = Snapshot::demo().unwrap();
    let catalog = &mut snapshot.catalog;
    let mut without_test = catalog.checks[0].clone();
    without_test.test = None;
    catalog.checks.extend([without_test.clone(), without_test]);
    let mut other = catalog.links[2].clone();
    other.consumer = "payments".into();
    catalog.links.push(other);
    catalog.validate().unwrap();

    let page = snapshot.context("list_quality", "payments", 10);
    let issues = page["data"]["issues"].as_array().expect("quality issues");
    let qa: Vec<_> = issues.iter().filter(|i| !i["consumer"].is_null()).collect();
    assert_eq!(
        json!(qa),
        json!([
            {"service":"payments","rule":"missing_qa","contract":"cancel","consumer":"payments"},
            {"service":"payments","rule":"missing_test","contract":"cancelled","consumer":"payments"},
        ])
    );
    let service = snapshot.context("get_service", "payments", 1);
    assert_eq!(service["data"]["quality"], page["data"]["issues"]);
}
