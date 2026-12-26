use crate::Catalog;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityRule {
    MissingOwner,
    LocalRepo,
    MissingDocs,
    MissingRunbook,
    MissingSchema,
    NoConsumers,
    MissingQa,
    MissingTest,
}

impl QualityRule {
    pub fn label(self) -> &'static str {
        match self {
            Self::MissingOwner => "Не указан ответственный",
            Self::LocalRepo => "Указана локальная ссылка на репозиторий",
            Self::MissingDocs => "Нет ссылки на документацию",
            Self::MissingRunbook => "Нет инструкции для дежурного",
            Self::MissingSchema => "Версия схемы не указана",
            Self::NoConsumers => "В каталоге нет данных о потребителях",
            Self::MissingQa => "Проверка QA не описана",
            Self::MissingTest => "Нет ссылки на автотест для части проверок",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct QualityIssue {
    pub service: String,
    pub rule: QualityRule,
    pub contract: Option<String>,
    pub consumer: Option<String>,
}

impl Catalog {
    pub fn quality(&self) -> Vec<QualityIssue> {
        use QualityRule::*;
        let mut issues = Vec::new();
        let mut report = |rule, service: &str, contract: Option<&str>, consumer: Option<&str>| {
            issues.push(QualityIssue {
                service: service.into(),
                rule,
                contract: contract.map(str::to_owned),
                consumer: consumer.map(str::to_owned),
            });
        };
        for service in &self.services {
            if service.owner.trim() == "Не указан" {
                report(MissingOwner, &service.id, None, None);
            }
            if service.repo.starts_with("repo://") {
                report(LocalRepo, &service.id, None, None);
            }
            if service.docs.is_none() {
                report(MissingDocs, &service.id, None, None);
            }
            if service.lifecycle.as_deref() == Some("production") && service.runbook.is_none() {
                report(MissingRunbook, &service.id, None, None);
            }
        }
        let mut tested = HashMap::new();
        for check in &self.checks {
            let pair = (&check.contract, &check.consumer);
            let has_test = check.test.is_some();
            tested
                .entry(pair)
                .and_modify(|all| *all &= has_test)
                .or_insert(has_test);
        }
        let mut consumed = HashSet::new();
        for link in &self.links {
            consumed.insert(&link.contract);
            let rule = match tested.get(&(&link.contract, &link.consumer)) {
                None => MissingQa,
                Some(false) => MissingTest,
                Some(true) => continue,
            };
            report(
                rule,
                &link.consumer,
                Some(&link.contract),
                Some(&link.consumer),
            );
        }
        for contract in &self.contracts {
            if contract.schema.is_none() {
                report(MissingSchema, &contract.provider, Some(&contract.id), None);
            }
            if !consumed.contains(&contract.id) {
                report(NoConsumers, &contract.provider, Some(&contract.id), None);
            }
        }
        issues.sort_unstable();
        issues
    }
}
