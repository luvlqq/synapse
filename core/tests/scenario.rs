use synapse_core::Snapshot;

#[test]
fn booking_event_has_two_subscribers_and_no_web() {
    let demo = Snapshot::demo().unwrap();
    let impact = demo.catalog.impact("cancelled").unwrap();
    assert_eq!(
        impact
            .direct
            .iter()
            .map(|d| d.service.id.as_str())
            .collect::<Vec<_>>(),
        ["payments", "notifications"]
    );
}

#[test]
fn http_impact_follows_roles_and_stops_after_the_next_consumer() {
    let mut c = Snapshot::demo().unwrap().catalog;
    assert_eq!(c.impact("cancel").unwrap().direct[0].service.id, "web");
    for (provider, consumer) in [
        ("payments", "web"),
        ("notifications", "web"),
        ("payments", "bookings"),
        ("payments", "notifications"),
    ] {
        let mut contract = c.contracts[1].clone();
        contract.id = format!("{provider}-{consumer}");
        contract.provider = provider.into();
        let mut link = c.links[0].clone();
        link.contract = contract.id.clone();
        link.consumer = consumer.into();
        c.contracts.push(contract);
        c.links.push(link);
    }
    let i = c.impact("cancelled").unwrap();
    assert_eq!(i.indirect.len(), 1);
    assert_eq!(
        i.indirect[0].routes[0].path,
        ["bookings", "payments", "web"]
    );
    assert!(!i.direct[1].routes[0].gaps.is_empty());
    assert!(!i.gaps.is_empty());
    c.links.clear();
    assert!(
        c.impact("cancelled")
            .unwrap()
            .gaps
            .contains(&"В каталоге нет данных о потребителях".to_string())
    );
}

#[test]
fn aliases_history_and_draft_boundaries() {
    let mut s = Snapshot::demo().unwrap();
    assert_eq!(s.catalog.search("BILLING", 10)[0].id, "payments");
    let report = s.markdown("cancelled").unwrap();
    for phrase in [
        "demo-0.2",
        "возврат",
        "payments",
        "notifications",
        "/pull/42",
        "не описана",
    ] {
        assert!(report.contains(phrase), "{phrase}");
    }
    assert!(!report.contains("web"));
    s.catalog.decisions[0].status = "предложено".into();
    assert!(s.catalog.search("старого", 10).is_empty());
    s.draft = true;
    assert!(s.markdown("cancelled").is_err());
    assert!(s.context("get_service", "web", 1)["error"].is_string());
}

#[test]
fn invalid_data_is_actionable() {
    let mut c = Snapshot::demo().unwrap().catalog;
    c.links[0].consumer = "missing".into();
    assert!(c.validate().unwrap_err().contains("links[0].consumer"));
    c.services.push(c.services[0].clone());
    assert!(c.validate().unwrap_err().contains("services[4].id"));
}

#[test]
fn export_does_not_repeat_rejected_content() {
    let mut s = Snapshot::demo().unwrap();
    s.warnings
        .push("Показан последний корректный снимок. rejected-data".into());
    let report = s.markdown("cancelled").unwrap();
    assert!(report.contains("последний корректный"));
    assert!(!report.contains("rejected-data"));
}

#[test]
fn public_pilot_has_two_http_clients() {
    let c = Snapshot::pilot().unwrap().catalog;
    let impact = c.impact("instant-query").unwrap();
    assert_eq!(impact.direct.len(), 2);
    assert_eq!(impact.decisions[0].id, "query-limit");
    assert!(impact.indirect.is_empty());
}

#[test]
fn report_preserves_checks_on_every_route_to_a_single_service() {
    let mut s = Snapshot::demo().unwrap();
    let c = &mut s.catalog;
    for provider in ["payments", "notifications"] {
        let mut contract = c.contracts[1].clone();
        contract.id = format!("via-{provider}");
        contract.provider = provider.into();
        let mut link = c.links[2].clone();
        link.contract = contract.id.clone();
        c.contracts.push(contract);
        c.links.push(link);
    }
    let mut check = c.checks[0].clone();
    check.contract = "via-notifications".into();
    check.consumer = "web".into();
    check.action = "Second path\nwith [brackets]".into();
    c.checks.push(check);
    c.validate().unwrap();
    assert_eq!(c.impact("cancelled").unwrap().indirect.len(), 1);
    let report = s.markdown("cancelled").unwrap();
    assert!(report.contains("via-notifications"));
    assert!(report.contains("Second path with \\[brackets\\]"));
}

#[test]
fn grpc_impact_lists_callers() {
    let yaml = include_str!("../../demo/catalog.yaml").replace("kind: http", "kind: grpc");
    let catalog = synapse_core::Catalog::parse(&yaml, vec![]).unwrap();
    let impact = catalog.impact("cancel").unwrap();
    assert_eq!(impact.direct[0].service.id, "web");
    assert!(impact.direct[0].routes[0].reason.starts_with("Вызывает"));
}

#[test]
fn external_dependency_impact_uses_client_roles() {
    let yaml = include_str!("../../demo/catalog.yaml").replace("kind: http", "kind: external");
    let catalog = synapse_core::Catalog::parse(&yaml, vec![]).unwrap();
    let impact = catalog.impact("cancel").unwrap();
    assert_eq!(impact.direct[0].service.id, "web");
    assert!(impact.direct[0].routes[0].reason.starts_with("Использует"));
}
