use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use url::Url;

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub catalog: Catalog,
    pub version: String,
    pub date: String,
    pub warnings: Vec<String>,
    pub draft: bool,
}

impl Snapshot {
    pub fn pilot() -> Result<Self, String> {
        let catalog = Catalog::parse(
            include_str!("../../pilot/catalog.yaml"),
            vec![(
                "decisions/query-limit.md".into(),
                include_str!("../../pilot/decisions/query-limit.md").into(),
            )],
        )?;
        Ok(Self {
            catalog,
            version: "oss-0.1".into(),
            date: "2026-12-23".into(),
            warnings: vec![
                "Пример по открытому коду. Проверки QA предложены для пилота и ещё не выполнялись."
                    .into(),
            ],
            draft: false,
        })
    }

    pub fn demo() -> Result<Self, String> {
        let catalog = Catalog::parse(
            include_str!("../../demo/catalog.yaml"),
            vec![(
                "decisions/compat.md".into(),
                include_str!("../../demo/decisions/compat.md").into(),
            )],
        )?;
        Ok(Self {
            catalog,
            version: "demo-0.2".into(),
            date: "2026-12-26".into(),
            warnings: vec!["Демонстрационные данные. Ссылки вымышлены.".into()],
            draft: false,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub project: Metadata,
    pub services: Vec<Service>,
    pub contracts: Vec<Contract>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(skip_deserializing)]
    pub decisions: Vec<Decision>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub id: String,
    pub name: String,
    pub format: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub purpose: String,
    pub owner: String,
    pub repo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runbook: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Ord, PartialOrd, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Event,
    Http,
    Grpc,
    External,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub provider: String,
    pub source: String,
    pub schema: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub contract: String,
    pub consumer: String,
    pub source: String,
    pub verified: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub contract: String,
    pub consumer: String,
    pub given: String,
    pub action: String,
    pub expected: String,
    pub test: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub id: String,
    pub title: String,
    pub objects: Vec<String>,
    pub author: String,
    pub date: String,
    pub status: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decision: String,
}

fn yaml<T: serde::de::DeserializeOwned>(data: &str, file: &str) -> Result<T, String> {
    serde_yaml_ng::from_str(data)
        .map_err(|e| format!("{file} · исправьте YAML или обязательное поле — {e}"))
}

const REASON: &str = "## Причина\n";
const ANSWER: &str = "\n## Решение\n";

impl Decision {
    fn parse(file: &str, data: &str) -> Result<Self, String> {
        let data = data.replace("\r\n", "\n");
        let (header, body) = data
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---\n"))
            .ok_or_else(|| format!("{file} · ограничьте заголовок строками ---"))?;
        let mut d: Decision = yaml(header, file)?;
        let (reason, decision) = body
            .trim_start()
            .strip_prefix(REASON)
            .and_then(|s| s.split_once(ANSWER))
            .ok_or_else(|| format!("{file} · добавьте разделы ## Причина и ## Решение"))?;
        d.reason = reason.trim().into();
        d.decision = decision.trim().into();
        if file != d.path() {
            return Err(format!("{file} · id должен совпадать с именем файла"));
        }
        Ok(d)
    }

    fn path(&self) -> String {
        format!("decisions/{}.md", self.id)
    }

    pub fn markdown(&self) -> Result<String, String> {
        let mut header = self.clone();
        let reason = std::mem::take(&mut header.reason);
        let decision = std::mem::take(&mut header.decision);
        let yaml = serde_yaml_ng::to_string(&header).map_err(|e| e.to_string())?;
        let text = format!(
            "---\n{yaml}---\n\n{REASON}\n{}\n{ANSWER}\n{}\n",
            reason.trim(),
            decision.trim()
        );
        let parsed = Self::parse(&self.path(), &text)?;
        if parsed.reason != reason.trim() || parsed.decision != decision.trim() {
            return Err("Проверьте заголовки разделов и переносы строк".into());
        }
        Ok(text)
    }
}

fn required(path: &str, fields: &[(&str, &str)]) -> Result<(), String> {
    for (field, value) in fields {
        if value.trim().is_empty() {
            return Err(format!("{path}.{field} · заполните поле"));
        }
    }
    Ok(())
}
fn url(path: &str, value: &str, strict: bool) -> Result<(), String> {
    let violation = std::cell::Cell::new(false);
    let parsed = Url::options()
        .syntax_violation_callback(Some(&|_| violation.set(true)))
        .parse(value);
    if value.contains(['\n', '\r', '<', '>'])
        || (strict && violation.get())
        || !parsed.is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
    {
        return Err(format!(
            "{path} · укажите ссылку HTTP(S) без учётных данных"
        ));
    }
    Ok(())
}
fn evidence(path: &str, value: &str) -> Result<(), String> {
    let Some(local) = value.strip_prefix("repo://") else {
        return url(path, value, false);
    };
    let bad = format!("{path} · укажите ID репозитория и относительный путь к исходнику");
    let (id, location) = local
        .split_once('/')
        .map_or((local, None), |(id, f)| (id, Some(f)));
    add_id(&mut HashSet::new(), path, id)?;
    if let Some(location) = location {
        let (file, line) = location.rsplit_once("#L").ok_or(&bad)?;
        if !line.parse::<u32>().is_ok_and(|n| n > 0)
            || file.split('/').any(|part| {
                matches!(part, "" | "." | "..")
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.@+".contains(&b))
            })
        {
            return Err(bad);
        }
    }
    Ok(())
}
fn date(path: &str, value: &str) -> Result<(), String> {
    if value.len() != 10 || NaiveDate::parse_from_str(value, "%Y-%m-%d").is_err() {
        return Err(format!("{path} · укажите дату ГГГГ-ММ-ДД"));
    }
    Ok(())
}
fn add_id(ids: &mut HashSet<String>, path: &str, id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || id.starts_with('.')
    {
        return Err(format!(
            "{path}.id · используйте латиницу, цифры, дефис, точку или подчёркивание, до 128 знаков, без точки в начале"
        ));
    }
    if !ids.insert(id.into()) {
        return Err(format!("{path}.id · дубликат {id}, задайте уникальный ID"));
    }
    Ok(())
}

impl Catalog {
    pub fn parse(data: &str, files: Vec<(String, String)>) -> Result<Self, String> {
        let mut catalog: Catalog = yaml(data, "catalog.yaml")?;
        for (file, text) in files {
            catalog.decisions.push(Decision::parse(&file, &text)?)
        }
        catalog.validate()?;
        Ok(catalog)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.project.format != 1 {
            return Err("catalog.yaml · project.format · поддерживается версия 1".into());
        }
        required("catalog.yaml · project", &[("name", &self.project.name)])?;
        add_id(
            &mut HashSet::new(),
            "catalog.yaml · project",
            &self.project.id,
        )?;
        let mut ids = HashSet::new();
        if self.services.is_empty() {
            return Err("catalog.yaml · services · добавьте сервис".into());
        }
        for (i, s) in self.services.iter().enumerate() {
            let p = format!("catalog.yaml · services[{i}]");
            add_id(&mut ids, &p, &s.id)?;
            required(
                &p,
                &[
                    ("name", &s.name),
                    ("purpose", &s.purpose),
                    ("owner", &s.owner),
                ],
            )?;
            evidence(&format!("{p}.repo"), &s.repo)?;
            if let Some(system) = &s.system {
                required(&p, &[("system", system)])?;
            }
            if !matches!(
                s.lifecycle.as_deref(),
                None | Some("experimental" | "production" | "deprecated")
            ) {
                return Err(format!(
                    "{p}.lifecycle · укажите experimental, production или deprecated"
                ));
            }
            for (field, link) in [("docs", &s.docs), ("runbook", &s.runbook)] {
                if let Some(link) = link {
                    url(&format!("{p}.{field}"), link, true)?;
                }
            }
        }
        let service = |id: &str| self.services.iter().any(|s| s.id == id);
        for (i, c) in self.contracts.iter().enumerate() {
            let p = format!("catalog.yaml · contracts[{i}]");
            add_id(&mut ids, &p, &c.id)?;
            required(&p, &[("name", &c.name)])?;
            if !service(&c.provider) {
                return Err(format!("{p}.provider · укажите ID существующего сервиса"));
            }
            if let Some(schema) = &c.schema {
                required(&p, &[("schema", schema)])?;
            }
            evidence(&format!("{p}.source"), &c.source)?;
        }
        let mut pairs = HashSet::new();
        for (i, l) in self.links.iter().enumerate() {
            let p = format!("catalog.yaml · links[{i}]");
            if !service(&l.consumer) {
                return Err(format!("{p}.consumer · укажите ID существующего сервиса"));
            }
            if !self.contracts.iter().any(|c| c.id == l.contract) {
                return Err(format!("{p}.contract · укажите ID существующего контракта"));
            }
            if !pairs.insert((&l.contract, &l.consumer)) {
                return Err(format!("{p}.consumer · удалите повтор связи"));
            }
            evidence(&format!("{p}.source"), &l.source)?;
            date(&format!("{p}.verified"), &l.verified)?;
        }
        for (i, q) in self.checks.iter().enumerate() {
            let p = format!("catalog.yaml · checks[{i}]");
            if !pairs.contains(&(&q.contract, &q.consumer)) {
                return Err(format!("{p}.contract/consumer · добавьте связь в links"));
            }
            required(
                &p,
                &[
                    ("given", &q.given),
                    ("action", &q.action),
                    ("expected", &q.expected),
                ],
            )?;
            if let Some(test) = &q.test {
                url(&format!("{p}.test"), test, false)?
            }
        }
        let mut all = ids.clone();
        for d in &self.decisions {
            let p = d.path();
            add_id(&mut all, &p, &d.id)?;
            required(
                &p,
                &[
                    ("title", &d.title),
                    ("author", &d.author),
                    ("reason", &d.reason),
                    ("decision", &d.decision),
                ],
            )?;
            if d.objects.is_empty() || d.objects.iter().any(|o| !ids.contains(o)) {
                return Err(format!(
                    "{p}.objects · выберите существующие сервисы или контракты"
                ));
            }
            url(&format!("{p}.source"), &d.source, false)?;
            date(&format!("{p}.date"), &d.date)?;
            match d.status.as_str() {
                "принято" | "предложено" if d.replacement.is_none() => (),
                "заменено"
                    if d.replacement.as_ref().is_some_and(|id| {
                        *id != d.id && self.decisions.iter().any(|r| r.id == *id)
                    }) => {}
                _ => {
                    return Err(format!(
                        "{p}.status · укажите «принято», «предложено» или «заменено» с ID замены в replacement"
                    ));
                }
            }
        }
        Ok(())
    }
}
