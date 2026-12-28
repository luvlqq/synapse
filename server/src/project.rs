use crate::{
    store::Data,
    work::{Kind, Status},
};
use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    services: usize,
    gaps: usize,
    tasks: usize,
    debt: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Sample {
    at: String,
    revision: u64,
    #[serde(flatten)]
    total: Counts,
    teams: BTreeMap<String, Counts>,
}

impl Data {
    pub fn sample(&mut self) {
        let owners: BTreeMap<_, _> = self
            .catalog
            .services
            .iter()
            .map(|s| (s.id.as_str(), s.owner.as_str()))
            .collect();
        let mut teams = BTreeMap::<String, Counts>::new();
        let mut total = Counts {
            services: owners.len(),
            ..Counts::default()
        };
        for owner in owners.values() {
            teams.entry(owner.to_string()).or_default().services += 1;
        }
        for issue in self.catalog.quality() {
            total.gaps += 1;
            if let Some(owner) = owners.get(issue.service.as_str()) {
                teams.entry(owner.to_string()).or_default().gaps += 1;
            }
        }
        for item in &self.work.items {
            let f = &item.fields;
            if f.status == Status::Done {
                continue;
            }
            let team = teams.entry(f.team.clone()).or_default();
            match f.kind {
                Kind::Debt => {
                    team.debt += 1;
                    total.debt += 1;
                }
                Kind::Task => {
                    team.tasks += 1;
                    total.tasks += 1;
                }
            }
        }
        if self
            .history
            .last()
            .is_some_and(|s| s.teams == teams && s.total == total)
        {
            return;
        }
        self.history.push(Sample {
            at: Utc::now().to_rfc3339(),
            revision: self.revision,
            total,
            teams,
        });
        if self.history.len() > 120 {
            self.history.remove(0);
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    consumer: String,
    provider: String,
    reason: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    id: u64,
    date: NaiveDate,
    title: String,
    service: String,
    decision: String,
    impact: String,
    postmortem: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Restrict {
        consumer: String,
        provider: String,
        reason: String,
    },
    Allow {
        consumer: String,
        provider: String,
    },
    Incident {
        id: Option<u64>,
        date: NaiveDate,
        title: String,
        service: String,
        decision: String,
        impact: String,
        postmortem: String,
    },
}

impl Change {
    pub fn apply(self, data: &mut Data) -> Result<(&'static str, String), &'static str> {
        let exists = |id: &str| data.catalog.services.iter().any(|s| s.id == id);
        match self {
            Self::Restrict {
                consumer,
                provider,
                reason,
            } => {
                if provider == consumer
                    || !exists(&provider)
                    || !exists(&consumer)
                    || reason.trim().is_empty()
                    || reason.chars().count() > 500
                {
                    return Err("Выберите два разных сервиса и укажите причину ограничения.");
                }
                if data.policies.len() >= 500
                    || data
                        .policies
                        .iter()
                        .any(|p| p.provider == provider && p.consumer == consumer)
                {
                    return Err("Такое ограничение уже задано или достигнут предел в 500 правил.");
                }
                let target = format!("{consumer} → {provider}");
                data.policies.push(Policy {
                    consumer,
                    provider,
                    reason,
                });
                Ok(("policy.add", target))
            }
            Self::Allow { consumer, provider } => {
                let index = data
                    .policies
                    .iter()
                    .position(|p| p.consumer == consumer && p.provider == provider)
                    .ok_or("Правило не найдено.")?;
                data.policies.remove(index);
                Ok(("policy.remove", format!("{consumer} → {provider}")))
            }
            Self::Incident {
                id,
                date,
                title,
                service,
                decision,
                impact,
                postmortem,
            } => {
                let previous = match id {
                    Some(id) => Some(
                        data.incidents
                            .iter_mut()
                            .find(|i| i.id == id)
                            .ok_or("Инцидент не найден.")?,
                    ),
                    None if data.incidents.len() >= 1000 => {
                        return Err("Достигнут предел в 1000 инцидентов.");
                    }
                    None => None,
                };
                if title.trim().is_empty()
                    || title.chars().count() > 180
                    || impact.trim().is_empty()
                    || impact.chars().count() > 2000
                    || postmortem.chars().count() > 6000
                {
                    return Err("Укажите название и последствия. Проверьте длину полей.");
                }
                if !exists(&service) && !previous.as_ref().is_some_and(|i| i.service == service)
                    || !decision.is_empty()
                        && !data.catalog.decisions.iter().any(|d| d.id == decision)
                        && !previous.as_ref().is_some_and(|i| i.decision == decision)
                {
                    return Err("Проверьте сервис и решение в каталоге.");
                }
                let build = |id| Incident {
                    id,
                    date,
                    title,
                    service,
                    decision,
                    impact,
                    postmortem,
                };
                if let Some(prev) = previous {
                    *prev = build(prev.id);
                    Ok(("incident.update", prev.id.to_string()))
                } else {
                    let id = data.incidents.len() as u64 + 1;
                    data.incidents.push(build(id));
                    Ok(("incident.create", id.to_string()))
                }
            }
        }
    }
}
