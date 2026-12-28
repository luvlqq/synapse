use chrono::{NaiveDate, Utc};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use synapse_core::Catalog;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Work {
    pub items: Vec<Item>,
    pub migrations: Vec<Migration>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    Debt,
}

#[derive(Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Open,
    Doing,
    Review,
    Done,
}

#[derive(Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub assignee: String,
    #[serde(default)]
    pub team: String,
    #[serde(default)]
    pub due: String,
    #[serde(default)]
    pub external: String,
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub contract: String,
    #[serde(default)]
    pub consumer: String,
    #[serde(default)]
    pub decision: String,
    pub debt: Option<u64>,
    pub release: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    #[serde(flatten)]
    pub fields: Fields,
    pub created_at: String,
    pub updated_at: String,
    pub comments: Vec<Comment>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comment {
    actor: String,
    at: String,
    text: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Migration {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub service: String,
    pub contract: String,
    pub target: String,
    pub due: String,
    pub created_at: String,
    pub consumers: Vec<Progress>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub consumer: String,
    pub team: String,
    pub status: Status,
    pub assignee: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    SaveItem {
        id: Option<u64>,
        item: Box<Fields>,
    },
    Comment {
        id: u64,
        text: String,
    },
    StartMigration {
        title: String,
        #[serde(default)]
        service: String,
        #[serde(default)]
        contract: String,
        target: String,
        #[serde(default)]
        due: String,
    },
    Progress {
        id: u64,
        consumer: String,
        status: Status,
        assignee: String,
    },
}

fn validate_line(value: &str, name: &str, limit: usize, required: bool) -> Result<(), String> {
    if required && value.trim().is_empty() {
        return Err(format!("{name} · заполните поле."));
    }
    if value.chars().count() > limit || value.chars().any(char::is_control) {
        return Err(format!(
            "{name} · используйте одну строку до {limit} знаков."
        ));
    }
    Ok(())
}

pub(crate) fn validate_due(due: &str) -> Result<(), String> {
    if !due.is_empty()
        && !NaiveDate::parse_from_str(due, "%Y-%m-%d")
            .is_ok_and(|d| d.to_string() == due && due.len() == 10 && !due.starts_with("0000"))
    {
        return Err("Укажите дату в формате ГГГГ-ММ-ДД.".into());
    }
    Ok(())
}

impl Fields {
    fn prepare(&mut self, catalog: &Catalog, old: Option<&Self>) -> Result<(), String> {
        self.title = self.title.trim().into();
        self.assignee = self.assignee.trim().into();
        validate_line(&self.title, "Название", 240, true)?;
        validate_line(&self.assignee, "Исполнитель", 128, false)?;
        validate_due(&self.due)?;
        if self.description.chars().count() > 8000 {
            return Err("Описание · до 8000 знаков.".into());
        }
        if !self.external.is_empty() {
            let violation = std::cell::Cell::new(false);
            let url = Url::options()
                .syntax_violation_callback(Some(&|_| violation.set(true)))
                .parse(&self.external);
            if self.external.chars().count() > 2048
                || violation.get()
                || !url.is_ok_and(|u| {
                    matches!(u.scheme(), "http" | "https")
                        && u.host().is_some()
                        && u.username().is_empty()
                        && u.password().is_none()
                })
            {
                return Err("Укажите ссылку HTTP(S) до 2048 знаков без учётных данных.".into());
            }
        }
        // A Git sync may remove a reference already recorded in the team's history.
        let service = |id: &str| catalog.services.iter().find(|s| s.id == id);
        let contract = catalog.contracts.iter().find(|c| c.id == self.contract);
        if !self.service.is_empty()
            && old.is_none_or(|o| o.service != self.service)
            && service(&self.service).is_none()
        {
            return Err("Сервис не найден.".into());
        }
        if !self.contract.is_empty()
            && old.is_none_or(|o| o.contract != self.contract)
            && contract.is_none()
        {
            return Err("Контракт не найден.".into());
        }
        if !self.consumer.is_empty()
            && old.is_none_or(|o| o.contract != self.contract || o.consumer != self.consumer)
            && !catalog
                .links
                .iter()
                .any(|l| l.contract == self.contract && l.consumer == self.consumer)
        {
            return Err("В каталоге нет такой связи контракта с потребителем.".into());
        }
        if !self.decision.is_empty()
            && old.is_none_or(|o| o.decision != self.decision)
            && !catalog.decisions.iter().any(|d| d.id == self.decision)
        {
            return Err("Решение не найдено.".into());
        }
        let owner = service(&self.consumer)
            .or_else(|| service(&self.service))
            .or_else(|| contract.and_then(|c| service(&c.provider)))
            .map_or("", |s| s.owner.as_str());
        if self.team.trim().is_empty() {
            self.team = owner.into();
        } else if self.team != owner && old.is_none_or(|o| o.team != self.team) {
            self.team = self.team.trim().into();
            validate_line(&self.team, "Команда", 128, false)?;
        }
        Ok(())
    }

    fn duplicates(&self, other: &Self) -> bool {
        self.status != Status::Done
            && other.status != Status::Done
            && self.kind == other.kind
            && self.debt == other.debt
            && self.release == other.release
            && self.service == other.service
            && self.contract == other.contract
            && self.consumer == other.consumer
            && self.decision == other.decision
            && self.title.to_lowercase() == other.title.to_lowercase()
    }
}

impl Migration {
    fn active(&self) -> bool {
        self.consumers.iter().any(|c| c.status != Status::Done)
    }

    fn include_consumers(&mut self, catalog: &Catalog) {
        let sources: std::collections::HashSet<_> = catalog
            .contracts
            .iter()
            .filter(|c| c.id == self.contract || c.provider == self.service)
            .map(|c| &c.id)
            .collect();
        for link in catalog
            .links
            .iter()
            .filter(|l| sources.contains(&l.contract))
        {
            let Some(service) = catalog.services.iter().find(|s| s.id == link.consumer) else {
                continue;
            };
            if let Some(record) = self
                .consumers
                .iter_mut()
                .find(|c| c.consumer == link.consumer)
            {
                record.team.clone_from(&service.owner);
            } else {
                self.consumers.push(Progress {
                    consumer: link.consumer.clone(),
                    team: service.owner.clone(),
                    status: Status::Open,
                    assignee: String::new(),
                });
            }
        }
    }
}

impl Work {
    fn check_migration(&self, service: &str, contract: &str, target: &str) -> Result<(), String> {
        if service.is_empty() == contract.is_empty() {
            return Err("Выберите один исходный контракт или сервис.".into());
        }
        if self.migrations.iter().any(|m| {
            m.service == service
                && m.contract == contract
                && m.active()
                && m.target.to_lowercase() == target.to_lowercase()
        }) {
            return Err("Такая миграция уже идёт.".into());
        }
        Ok(())
    }

    pub fn reconcile(&mut self, catalog: &Catalog) {
        for migration in self.migrations.iter_mut().filter(|m| m.active()) {
            migration.include_consumers(catalog);
        }
    }

    pub fn apply(
        &mut self,
        action: Action,
        actor: &str,
        catalog: &Catalog,
        release_ids: &[u64],
    ) -> Result<(&'static str, u64), String> {
        let now = Utc::now().to_rfc3339();
        match action {
            Action::SaveItem { id, mut item } => {
                let kind = item.kind;
                let old = self.items.iter().position(|i| Some(i.id) == id);
                item.prepare(catalog, old.map(|index| &self.items[index].fields))?;
                if let Some(debt) = item.debt
                    && (kind != Kind::Task
                        || !self
                            .items
                            .iter()
                            .any(|i| i.id == debt && i.fields.kind == Kind::Debt))
                {
                    return Err(
                        "Задачу можно связать только с существующей записью техдолга.".into(),
                    );
                }
                if item.release.is_some_and(|r| !release_ids.contains(&r)) {
                    return Err("Релиз не найден.".into());
                }
                if self
                    .items
                    .iter()
                    .any(|i| Some(i.id) != id && item.duplicates(&i.fields))
                {
                    return Err("Такая запись уже открыта.".into());
                }
                if let Some(id) = id {
                    let old = &mut self.items[old.ok_or("Запись не найдена.")?];
                    if old.fields.kind != kind {
                        return Err("Нельзя менять тип записи.".into());
                    }
                    old.fields = *item;
                    old.updated_at = now;
                    Ok((
                        if kind == Kind::Task {
                            "task.update"
                        } else {
                            "debt.update"
                        },
                        id,
                    ))
                } else {
                    if self.items.len() >= 2000 {
                        return Err("Достигнут предел в 2000 задач и записей техдолга.".into());
                    }
                    let id = self.items.len() as u64 + 1;
                    self.items.push(Item {
                        id,
                        fields: *item,
                        created_at: now.clone(),
                        updated_at: now,
                        comments: vec![],
                    });
                    Ok((
                        if kind == Kind::Task {
                            "task.create"
                        } else {
                            "debt.create"
                        },
                        id,
                    ))
                }
            }
            Action::Comment { id, text } => {
                let text = text.trim();
                if text.is_empty() || text.chars().count() > 2000 {
                    return Err("Введите комментарий до 2000 знаков.".into());
                }
                let item = self
                    .items
                    .iter_mut()
                    .find(|i| i.id == id)
                    .ok_or("Запись не найдена.")?;
                if item.comments.len() >= 100 {
                    return Err("Достигнут предел в 100 комментариев к записи.".into());
                }
                item.comments.push(Comment {
                    actor: actor.into(),
                    at: now.clone(),
                    text: text.into(),
                });
                item.updated_at = now;
                Ok((
                    if item.fields.kind == Kind::Task {
                        "task.comment"
                    } else {
                        "debt.comment"
                    },
                    id,
                ))
            }
            Action::StartMigration {
                title,
                service,
                contract,
                target,
                due,
            } => {
                let title = title.trim();
                let target = target.trim();
                validate_line(title, "Название", 240, true)?;
                validate_line(target, "Цель миграции", 240, true)?;
                validate_due(&due)?;
                if self.migrations.len() >= 200 {
                    return Err("Достигнут предел в 200 миграций.".into());
                }
                self.check_migration(&service, &contract, target)?;
                let id = self.migrations.len() as u64 + 1;
                let mut migration = Migration {
                    id,
                    title: title.into(),
                    service,
                    contract,
                    target: target.into(),
                    due,
                    created_at: now,
                    consumers: vec![],
                };
                migration.include_consumers(catalog);
                if migration.consumers.is_empty() {
                    return Err("Выберите контракт или сервис с известными потребителями.".into());
                }
                self.migrations.push(migration);
                Ok(("migration.start", id))
            }
            Action::Progress {
                id,
                consumer,
                status,
                assignee,
            } => {
                if status == Status::Review {
                    return Err("Выберите этап миграции.".into());
                }
                let assignee = assignee.trim();
                validate_line(assignee, "Исполнитель", 128, false)?;
                let index = self
                    .migrations
                    .iter()
                    .position(|m| m.id == id)
                    .ok_or("Миграция не найдена.")?;
                let previous = &self.migrations[index];
                let reopen = status != Status::Done && !previous.active();
                if reopen {
                    self.check_migration(&previous.service, &previous.contract, &previous.target)?;
                }
                let migration = &mut self.migrations[index];
                let record = migration
                    .consumers
                    .iter_mut()
                    .find(|c| c.consumer == consumer)
                    .ok_or("Потребитель не участвует в миграции.")?;
                record.status = status;
                record.assignee = assignee.into();
                if reopen {
                    migration.include_consumers(catalog);
                }
                Ok(("migration.progress", id))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use synapse_core::Snapshot;

    fn run(
        work: &mut Work,
        catalog: &Catalog,
        action: Value,
    ) -> Result<(&'static str, u64), String> {
        let input = serde_json::from_value(action).map_err(|e| e.to_string())?;
        work.apply(input, "alex", catalog, &[5])
    }

    #[test]
    fn assigns_consumer_then_service_then_provider_team() {
        let mut catalog = Snapshot::demo().unwrap().catalog;
        catalog.services[1].owner = "я".repeat(150);
        let mut work = Work::default();
        let mut action = json!({"action":"save_item","item":{"kind":"task","title":"Review","consumer":"payments","service":"notifications","contract":"cancelled"}});
        for expected in [1, 2, 0] {
            run(&mut work, &catalog, action.clone()).unwrap();
            let team = &work.items.last().unwrap().fields.team;
            assert_eq!(team, &catalog.services[expected].owner);
            if expected == 1 {
                let mut update = action.clone();
                update["id"] = json!(1);
                update["item"]["team"] = json!(team);
                run(&mut work, &catalog, update).unwrap();
                action["item"]["consumer"] = json!("");
            } else {
                action["item"]["service"] = json!("");
            }
        }
    }

    #[test]
    fn limits_only_block_new_entries() {
        let catalog = Snapshot::demo().unwrap().catalog;
        let mut work = Work::default();
        let task =
            json!({"action":"save_item","item":{"kind":"task","title":"Review","status":"done"}});
        let note = json!({"action":"comment","id":1,"text":"Evidence"});
        let migration = json!({"action":"start_migration","contract":"cancelled","title":"Migrate","target":"v2"});
        run(&mut work, &catalog, task.clone()).unwrap();
        run(&mut work, &catalog, migration.clone()).unwrap();
        work.items.resize(1999, work.items[0].clone());
        work.migrations.resize(199, work.migrations[0].clone());
        let mut next = migration.clone();
        next["target"] = json!("v3");
        run(&mut work, &catalog, next.clone()).unwrap();
        next["target"] = json!("v4");
        assert!(run(&mut work, &catalog, next).is_err());
        run(&mut work, &catalog, task.clone()).unwrap();
        assert!(run(&mut work, &catalog, task).is_err());
        for _ in 0..100 {
            run(&mut work, &catalog, note.clone()).unwrap();
        }
        assert!(run(&mut work, &catalog, note).is_err());
        assert_eq!(work.items[0].comments.len(), 100);
        assert_eq!(work.items.len(), 2000);
        assert_eq!(work.migrations.len(), 200);
    }

    #[test]
    fn service_migration_counts_each_consumer_once() {
        let mut catalog = Snapshot::demo().unwrap().catalog;
        let mut duplicate = catalog.links[0].clone();
        duplicate.contract = "cancel".into();
        catalog.links.push(duplicate);
        let mut work = Work::default();
        let mut start = json!({"action":"start_migration","service":"bookings","title":"Sunset","target":"new-bookings"});
        run(&mut work, &catalog, start.clone()).unwrap();
        assert_eq!(work.migrations[0].consumers.len(), 3);
        start["contract"] = json!("cancel");
        assert!(run(&mut work, &catalog, start).is_err());
    }

    #[test]
    fn migration_tracks_real_consumers_without_losing_progress() {
        let mut catalog = Snapshot::demo().unwrap().catalog;
        let mut work = Work::default();
        let start = json!({"action":"start_migration","contract":"cancelled","title":"Upgrade API","target":"v2"});
        let progress = |consumer: &str, status: &str| {
            json!({"action":"progress","id":1,
            "consumer":consumer,"status":status,"assignee":"team"})
        };
        assert_eq!(
            run(&mut work, &catalog, start.clone()).unwrap(),
            ("migration.start", 1)
        );
        assert_eq!(work.migrations[0].consumers.len(), 2);
        assert_eq!(work.migrations[0].consumers[0].team, "Финансовые операции");
        for invalid in [
            start.clone(),
            progress("web", "done"),
            progress("payments", "review"),
        ] {
            assert!(run(&mut work, &catalog, invalid).is_err());
        }
        run(&mut work, &catalog, progress("payments", "doing")).unwrap();
        catalog.links[0].consumer = "web".into();
        work.reconcile(&catalog);
        work.reconcile(&catalog);
        let consumers = &work.migrations[0].consumers;
        assert_eq!(consumers.len(), 3);
        assert_eq!(consumers[0].assignee, "team");
        assert!(consumers[0].status == Status::Doing);
        for consumer in ["payments", "notifications", "web"] {
            run(&mut work, &catalog, progress(consumer, "done")).unwrap();
        }
        catalog.links[0].consumer = "bookings".into();
        work.reconcile(&catalog);
        assert_eq!(work.migrations[0].consumers.len(), 3);
        run(&mut work, &catalog, start).unwrap();
        assert!(run(&mut work, &catalog, progress("web", "doing")).is_err());
        catalog.links.clear();
        let empty =
            json!({"action":"start_migration","contract":"cancelled","title":"Next","target":"v3"});
        assert!(run(&mut work, &catalog, empty).is_err());
    }

    #[test]
    fn tasks_keep_debt_links_and_comments_after_reload() {
        let catalog = Snapshot::demo().unwrap().catalog;
        let mut work = Work::default();
        let debt = json!({"action":"save_item","item":{"kind":"debt","title":"Legacy","service":"payments"}});
        assert_eq!(run(&mut work, &catalog, debt).unwrap(), ("debt.create", 1));
        for title in ["Check old clients", "Remove support"] {
            let task = json!({"action":"save_item","item":{"kind":"task","title":title,"debt":1,
                "contract":"cancelled","consumer":"payments","decision":"compat","release":5}});
            run(&mut work, &catalog, task.clone()).unwrap();
            assert!(run(&mut work, &catalog, task).is_err());
        }
        run(
            &mut work,
            &catalog,
            json!({"action":"comment","id":2,"text":"Reviewed"}),
        )
        .unwrap();
        let mut reloaded: Work =
            serde_json::from_value(serde_json::to_value(work).unwrap()).unwrap();
        let update = json!({"action":"save_item","id":2,"item":{"kind":"task","title":"Checked",
            "status":"done","debt":1,"due":"2028-02-29"}});
        assert_eq!(
            run(&mut reloaded, &catalog, update).unwrap(),
            ("task.update", 2)
        );
        let data = serde_json::to_value(&reloaded.items).unwrap();
        assert_eq!(data[1]["status"], "done");
        assert_eq!(data[1]["comments"][0]["actor"], "alex");
        assert_eq!(data[1]["comments"][0]["text"], "Reviewed");
        assert_eq!(data[2]["release"], 5);
        assert_eq!(data[2]["priority"], "medium");
        assert_eq!(data[0]["status"], "open");
    }

    #[test]
    fn rejects_invalid_entries_without_modifying_work() {
        let catalog = Snapshot::demo().unwrap().catalog;
        let mut work = Work::default();
        for field in [
            json!({"title":"  "}),
            json!({"title":"ж".repeat(241)}),
            json!({"assignee":"a".repeat(129)}),
            json!({"due":"2027-02-29"}),
            json!({"due":"2027-2-1"}),
            json!({"debt":8}),
            json!({"release":87}),
            json!({"service":"typo"}),
            json!({"decision":"typo"}),
            json!({"contract":"missing"}),
            json!({"consumer":"payments"}),
            json!({"contract":"cancel","consumer":"payments"}),
            json!({"external":"javascript:alert(1)"}),
            json!({"external":"https://me:secret@example.com/x"}),
            json!({"external":"https:example.com"}),
            json!({"external":"https://example.com/\npath"}),
            json!({"status":"ignored"}),
            json!({"id":8}),
            json!({"priority":"ignored"}),
        ] {
            let mut item = json!({"kind":"task","title":"Test"});
            item.as_object_mut()
                .unwrap()
                .extend(field.as_object().unwrap().clone());
            assert!(
                run(
                    &mut work,
                    &catalog,
                    json!({"action":"save_item","item":item})
                )
                .is_err(),
                "{field}"
            );
        }
        assert!(work.items.is_empty());
        let item = json!({"kind":"debt","title":"ж".repeat(240),"external":"https://example.com/issues/3"});
        run(
            &mut work,
            &catalog,
            json!({"action":"save_item","item":item}),
        )
        .unwrap();
        for change in [
            json!({"action":"save_item","id":1,"item":{"kind":"task","title":"Edit"}}),
            json!({"action":"save_item","item":{"kind":"debt","title":"Edit","debt":1}}),
            json!({"action":"comment","id":1,"text":"  "}),
            json!({"action":"comment","id":1,"text":"x".repeat(2001)}),
            json!({"action":"comment","id":1,"text":"Hi","actor":"fake"}),
        ] {
            assert!(run(&mut work, &catalog, change).is_err());
        }
        assert_eq!(work.items.len(), 1);
        assert!(work.items[0].comments.is_empty());
    }

    #[test]
    fn existing_links_remain_editable_after_sync() {
        let mut catalog = Snapshot::demo().unwrap().catalog;
        let mut work = Work::default();
        let item = json!({"kind":"task","title":"Review","consumer":"payments","contract":"cancelled",
            "service":"payments","decision":"compat"});
        run(
            &mut work,
            &catalog,
            json!({"action":"save_item","item":item}),
        )
        .unwrap();
        catalog.links.clear();
        catalog.services.clear();
        catalog.contracts.clear();
        catalog.decisions.clear();
        let mut update = json!({"action":"save_item","id":1,"item":item});
        update["item"]["status"] = json!("done");
        run(&mut work, &catalog, update.clone()).unwrap();
        update["item"]["consumer"] = json!("other");
        assert!(run(&mut work, &catalog, update).is_err());
        assert_eq!(work.items[0].fields.consumer, "payments");
    }
}
