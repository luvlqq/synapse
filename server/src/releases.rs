use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use synapse_core::{Catalog, Snapshot, changes};

const TOO_LARGE: &str =
    "Слишком много данных для релиза. Сократите диапазон коммитов или набор контрактов.";

fn configured() -> BTreeMap<String, PathBuf> {
    let config = std::env::var("SYNAPSE_REPOSITORIES").unwrap_or_default();
    let mut repos: BTreeMap<String, PathBuf> = serde_json::from_str(&config).unwrap_or_default();
    repos.retain(|name, path| {
        !name.is_empty()
            && name.len() <= 128
            && !name.starts_with('.')
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || "_.-".contains(c))
            && path.is_absolute()
    });
    repos
}

pub fn repositories() -> Vec<String> {
    configured().into_keys().collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub revision: u64,
    title: String,
    #[serde(default)]
    due: String,
    #[serde(default)]
    contracts: BTreeSet<String>,
    #[serde(default)]
    repository: String,
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub revision: u64,
    index: usize,
    done: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Release {
    pub id: u64,
    pub title: String,
    pub due: String,
    created_at: String,
    version: String,
    repository: String,
    from: String,
    to: String,
    files: usize,
    skipped: usize,
    contracts: Vec<String>,
    services: Vec<Service>,
    checks: Vec<Step>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Service {
    id: String,
    name: String,
    team: String,
    role: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Step {
    kind: String,
    risk: bool,
    title: String,
    description: String,
    contract: String,
    service: String,
    consumer: String,
    team: String,
    test: String,
    actor: String,
    at: String,
}

impl Release {
    pub fn check(&mut self, input: Check, actor: &str) -> Result<(), String> {
        let step = self
            .checks
            .get_mut(input.index)
            .ok_or("Проверка не найдена.")?;
        if input.done != step.actor.is_empty() {
            return Err("Отметка уже установлена. Обновите данные.".into());
        }
        if input.done {
            step.actor = actor.into();
            step.at = Utc::now().to_rfc3339();
        } else {
            step.actor.clear();
            step.at.clear();
        }
        Ok(())
    }

    fn changes(&mut self, report: changes::Report) -> Result<(), String> {
        if report.files == 0 {
            return Err("Между версиями нет изменённых файлов.".into());
        }
        if report.changes.len() > 512 {
            return Err(TOO_LARGE.into());
        }
        self.from = report.from;
        self.to = report.to;
        self.files = report.files;
        self.skipped = report.skipped;
        if self.skipped > 0 || report.changes.is_empty() {
            self.checks.push(Step {
                kind: "unknown".into(),
                title: "Проверить изменения вручную".into(),
                description: format!(
                    "Пропущено файлов: {} из {}. Изменений контрактов: {}. Сверьте коммиты и уточните потребителей.",
                    self.skipped, self.files, report.changes.len()
                ),
                ..Step::default()
            });
        }
        let mut contracts = BTreeSet::new();
        for change in report.changes {
            let mut description = format!("{} · {}", change.path, change.reason);
            let mut kind = if change.risk { "risk" } else { "change" };
            let contract = match change.contracts.as_slice() {
                [id] => id.clone(),
                ids => {
                    kind = "unknown";
                    description.push_str(if ids.is_empty() {
                        " · Нет совпадения в каталоге."
                    } else {
                        " · Проверьте соответствие контрактам: "
                    });
                    description.push_str(&ids.join(", "));
                    String::new()
                }
            };
            contracts.extend(change.contracts);
            self.checks.push(Step {
                kind: kind.into(),
                title: change.name,
                description,
                contract,
                risk: change.risk,
                ..Step::default()
            });
        }
        self.contracts = contracts.into_iter().collect();
        Ok(())
    }
}

pub fn prepare(input: Input, catalog: &Catalog, version: &str) -> Result<Release, String> {
    let mut release = Release {
        title: input.title.trim().into(),
        due: input.due,
        version: version.into(),
        created_at: Utc::now().to_rfc3339(),
        repository: input.repository,
        ..Release::default()
    };
    if release.title.is_empty()
        || release.title.chars().count() > 160
        || release.title.chars().any(char::is_control)
    {
        return Err("Укажите название релиза от 1 до 160 знаков.".into());
    }
    crate::work::validate_due(&release.due)?;
    if release.repository.is_empty() {
        if input.contracts.is_empty() || !input.from.is_empty() || !input.to.is_empty() {
            return Err("Выберите контракты для проверки или репозиторий с версиями.".into());
        }
        release.contracts = input.contracts.into_iter().collect();
    } else {
        if !input.contracts.is_empty() {
            return Err("Выберите один источник изменений.".into());
        }
        let path = configured()
            .remove(&release.repository)
            .ok_or("Репозиторий не подключён к порталу.")?;
        let snapshot = Snapshot {
            catalog: catalog.clone(),
            version: version.into(),
            date: String::new(),
            warnings: vec![],
            draft: false,
        };
        let report = changes::compare(
            &path,
            &release.repository,
            &input.from,
            &input.to,
            Some(&snapshot),
        )?;
        release.changes(report)?;
    }
    if release.contracts.len() > 64 {
        return Err(TOO_LARGE.into());
    }
    let mut services = BTreeMap::new();
    let mut pairs = BTreeSet::new();
    for id in &release.contracts {
        let impact = catalog.impact(id)?;
        let provider = catalog
            .services
            .iter()
            .find(|s| s.id == impact.contract.provider)
            .ok_or("Поставщик не найден.")?;
        services.insert(
            provider.id.clone(),
            Service {
                id: provider.id.clone(),
                name: provider.name.clone(),
                team: provider.owner.clone(),
                role: "provider".into(),
            },
        );
        for step in release
            .checks
            .iter_mut()
            .filter(|step| step.contract == *id && step.consumer.is_empty())
        {
            step.service = provider.id.clone();
            step.team = provider.owner.clone();
        }
        let unknown = impact.direct.is_empty();
        if release.repository.is_empty() || unknown {
            release.checks.push(Step {
                kind: if unknown { "unknown" } else { "change" }.into(),
                title: format!("Проверить совместимость · {}", impact.contract.name),
                description: impact.gaps.join(". "),
                contract: id.clone(),
                service: provider.id.clone(),
                team: provider.owner.clone(),
                ..Step::default()
            });
        }
        for (role, affected) in [("direct", impact.direct), ("indirect", impact.indirect)] {
            for affected_service in affected {
                let s = affected_service.service;
                services
                    .entry(s.id.clone())
                    .and_modify(|previous| {
                        if previous.role == "indirect" {
                            previous.role = role.into()
                        }
                    })
                    .or_insert_with(|| Service {
                        id: s.id.clone(),
                        name: s.name.clone(),
                        team: s.owner.clone(),
                        role: role.into(),
                    });
                for route in affected_service.routes {
                    if !pairs.insert((route.link.contract.clone(), s.id.clone())) {
                        continue;
                    }
                    if release.checks.len() + route.checks.len().max(1) > 512 {
                        return Err(TOO_LARGE.into());
                    }
                    let mut step = Step {
                        kind: "qa".into(),
                        title: format!("{} · {}", s.name, route.link.contract),
                        description: route.path.join(" → "),
                        service: s.id.clone(),
                        consumer: s.id.clone(),
                        team: s.owner.clone(),
                        contract: route.link.contract,
                        ..Step::default()
                    };
                    if route.checks.is_empty() {
                        step.description.push_str(
                            ". В каталоге нет сценария QA. Уточните и проверьте поведение клиента.",
                        );
                        release.checks.push(step);
                    } else {
                        for check in route.checks {
                            release.checks.push(Step {
                                description: format!(
                                    "{}\n{}\n{}\nОжидается: {}",
                                    step.description, check.given, check.action, check.expected
                                ),
                                test: check.test.unwrap_or_default(),
                                ..step.clone()
                            });
                        }
                    }
                }
            }
        }
    }
    release.services = services.into_values().collect();
    if release.checks.len() > 512
        || serde_json::to_vec(&release).map_err(|_| TOO_LARGE)?.len() > 512 * 1024
    {
        return Err(TOO_LARGE.into());
    }
    Ok(release)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn git_does_not_treat_unmatched_or_skipped_changes_as_clear() {
        let report = |files| changes::Report {
            from: "before".into(),
            to: "after".into(),
            files,
            skipped: 1,
            markdown: String::new(),
            changes: vec![changes::Change {
                name: "GET /old".into(),
                path: "api.yaml".into(),
                reason: "Удалено".into(),
                risk: true,
                contracts: vec![],
            }],
        };
        let mut release = Release::default();
        assert!(release.changes(report(0)).is_err());
        release.changes(report(2)).unwrap();
        assert_eq!(release.checks.len(), 2);
        assert!(
            release
                .checks
                .iter()
                .all(|s| s.kind == "unknown" && s.actor.is_empty())
        );
        assert!(release.checks[1].risk);
    }

    #[test]
    fn reports_refuse_to_truncate_review_steps() {
        let mut catalog = Snapshot::demo().unwrap().catalog;
        let build = |catalog: &Catalog| {
            prepare(
                from_value(json!({"title":"R","revision":1,"contracts":["cancelled"]})).unwrap(),
                catalog,
                "demo",
            )
        };
        catalog.checks.resize(510, catalog.checks[0].clone());
        assert_eq!(build(&catalog).unwrap().checks.len(), 512);
        catalog.checks.push(catalog.checks[0].clone());
        assert!(build(&catalog).is_err());
    }

    #[test]
    fn validate_inputs_and_ensure_only_operator_aliases_can_be_used() {
        let catalog = Snapshot::demo().unwrap().catalog;
        let valid =
            json!({"revision":1,"title":"a".repeat(160),"contracts":["cancel"],"due":"2028-02-29"});
        assert!(prepare(from_value(valid.clone()).unwrap(), &catalog, "v1").is_ok());
        for (field, value) in [
            ("title", json!("a".repeat(161))),
            ("title", json!(" ")),
            ("contracts", json!([])),
            ("contracts", json!(["absent"])),
            ("due", json!("2027-02-29")),
            ("from", json!("HEAD~1")),
        ] {
            let mut input = valid.clone();
            input[field] = value;
            assert!(
                prepare(from_value(input).unwrap(), &catalog, "v1").is_err(),
                "{field}"
            );
        }
        let git = from_value(json!({"revision":1,"title":"git","repository":"../../private","from":"HEAD~1","to":"HEAD"})).unwrap();
        assert!(prepare(git, &catalog, "v1").is_err());
    }

    #[test]
    fn manual_snapshot_follows_indirect_routes_and_recognizes_unknown_consumers() {
        let mut catalog = Snapshot::demo().unwrap().catalog;
        catalog.contracts[1].provider = "payments".into();
        let input =
            || from_value(json!({"revision":1,"title":"R","contracts":["cancelled"]})).unwrap();
        let release = prepare(input(), &catalog, "v1").unwrap();
        assert!(
            release
                .services
                .iter()
                .any(|s| s.id == "web" && s.role == "indirect")
        );
        assert!(release.checks.iter().any(|s| s.consumer == "web"
            && s.contract == "cancel"
            && s.description.contains("bookings → payments → web")));
        catalog.links.clear();
        catalog.checks.clear();
        let release = prepare(input(), &catalog, "v1").unwrap();
        assert!(release.checks.iter().any(|s| s.kind == "unknown"));
    }

    #[test]
    fn manual_snapshot_keeps_qa_and_uncovered_consumers() {
        let catalog = Snapshot::demo().unwrap().catalog;
        let input =
            from_value(json!({"title":"R1","revision":1,"contracts":["cancelled","cancelled"]}))
                .unwrap();
        let mut release = prepare(input, &catalog, "v1").unwrap();
        assert_eq!(release.contracts, ["cancelled"]);
        assert_eq!(release.services.len(), 3);
        assert!(
            release
                .checks
                .iter()
                .any(|c| c.consumer == "payments" && c.description.contains("один возврат"))
        );
        assert!(
            release
                .checks
                .iter()
                .any(|c| c.consumer == "notifications" && c.kind == "qa" && c.test.is_empty())
        );
        let index = release.checks.len() - 1;
        let mark =
            |index, done| from_value(json!({"revision":2,"index":index,"done":done})).unwrap();
        assert!(release.check(mark(index + 1, true), "alex").is_err());
        release.check(mark(index, true), "alex").unwrap();
        assert_eq!(release.checks[index].actor, "alex");
        assert!(release.check(mark(index, true), "other").is_err());
        release.check(mark(index, false), "alex").unwrap();
        assert!(release.checks[index].actor.is_empty());
    }
}
