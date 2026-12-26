use crate::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write;

#[derive(Debug, Serialize)]
pub struct Hit {
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    pub source: String,
}

#[derive(Debug, Serialize)]
pub struct Affected {
    pub service: Service,
    pub routes: Vec<Route>,
}

#[derive(Debug, Serialize)]
pub struct Route {
    pub link: Link,
    pub path: Vec<String>,
    pub reason: String,
    pub checks: Vec<Check>,
    pub gaps: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Impact {
    pub contract: Contract,
    pub direct: Vec<Affected>,
    pub indirect: Vec<Affected>,
    pub gaps: Vec<String>,
    pub decisions: Vec<Decision>,
}

impl Catalog {
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let q = query.trim().to_lowercase();
        let mut hits = vec![];
        let mut add = |kind,
                       id: &String,
                       name: &String,
                       source: &String,
                       aliases: &[String],
                       context: &[&str]| {
            let rank = if q.is_empty() || id.eq_ignore_ascii_case(&q) {
                Some(0)
            } else {
                [id, name]
                    .into_iter()
                    .chain(aliases)
                    .map(|s| s.to_lowercase())
                    .filter(|s| s.contains(&q))
                    .map(|s| {
                        if s == q {
                            1
                        } else if s.starts_with(&q) {
                            2
                        } else {
                            3
                        }
                    })
                    .min()
                    .or_else(|| {
                        context
                            .iter()
                            .any(|s| s.to_lowercase().contains(&q))
                            .then_some(4)
                    })
            };
            if let Some(rank) = rank {
                hits.push((
                    rank,
                    Hit {
                        kind,
                        id: id.clone(),
                        name: name.clone(),
                        source: source.clone(),
                    },
                ))
            }
        };
        for s in &self.services {
            add(
                "service",
                &s.id,
                &s.name,
                &s.repo,
                &s.aliases,
                &[
                    &s.owner,
                    &s.purpose,
                    s.system.as_deref().unwrap_or_default(),
                    s.lifecycle.as_deref().unwrap_or_default(),
                ],
            )
        }
        for c in &self.contracts {
            add("contract", &c.id, &c.name, &c.source, &c.aliases, &[])
        }
        for d in &self.decisions {
            if d.status == "принято" {
                add(
                    "decision",
                    &d.id,
                    &d.title,
                    &d.source,
                    &[],
                    &[&d.reason, &d.decision],
                )
            }
        }
        hits.sort_by_key(|h| h.0);
        hits.into_iter().take(limit).map(|(_, h)| h).collect()
    }

    fn affected(&self, link: &Link, contract: &Contract, mut path: Vec<String>) -> Affected {
        let service = self
            .services
            .iter()
            .find(|s| s.id == link.consumer)
            .expect("validated service");
        let checks: Vec<_> = self
            .checks
            .iter()
            .filter(|q| q.contract == link.contract && q.consumer == link.consumer)
            .cloned()
            .collect();
        let mut gaps = vec![];
        if checks.is_empty() {
            gaps.push(QualityRule::MissingQa.label().into())
        } else if checks.iter().any(|q| q.test.is_none()) {
            gaps.push(QualityRule::MissingTest.label().into())
        }
        let role = match contract.kind {
            Kind::Http | Kind::Grpc => "Вызывает",
            Kind::Event => "Подписан на",
            Kind::External => "Использует",
        };
        let reason = format!("{role} {} ({})", contract.name, contract.id);
        path.push(service.id.clone());
        Affected {
            service: service.clone(),
            routes: vec![Route {
                link: link.clone(),
                checks,
                path,
                reason,
                gaps,
            }],
        }
    }

    pub fn impact(&self, id: &str) -> Result<Impact, String> {
        let contract = self
            .contracts
            .iter()
            .find(|c| c.id == id)
            .ok_or("Неизвестный ID контракта")?;
        let mut gaps = vec![];
        if contract.schema.is_none() {
            gaps.push(QualityRule::MissingSchema.label().into())
        }
        let direct: Vec<_> = self
            .links
            .iter()
            .filter(|l| l.contract == id)
            .map(|l| self.affected(l, contract, vec![contract.provider.clone()]))
            .collect();
        if direct.is_empty() {
            gaps.push(QualityRule::NoConsumers.label().into())
        }
        let mut seen: HashSet<_> = direct.iter().map(|d| d.service.id.as_str()).collect();
        seen.insert(&contract.provider);
        let decisions = self
            .decisions
            .iter()
            .filter(|d| {
                d.status == "принято"
                    && d.objects
                        .iter()
                        .any(|o| o == id || seen.contains(o.as_str()))
            })
            .cloned()
            .collect();
        let mut indirect: Vec<Affected> = vec![];
        for d in &direct {
            for c in self.contracts.iter().filter(|c| c.provider == d.service.id) {
                for l in self.links.iter().filter(|l| l.contract == c.id) {
                    if seen.contains(l.consumer.as_str()) {
                        continue;
                    }
                    let mut a = self.affected(l, c, d.routes[0].path.clone());
                    let route = &mut a.routes[0];
                    route.reason = format!("Проверить · {}", route.reason);
                    if let Some(previous) = indirect.iter_mut().find(|e| e.service.id == l.consumer)
                    {
                        previous.routes.extend(a.routes)
                    } else {
                        indirect.push(a)
                    }
                }
            }
        }
        Ok(Impact {
            contract: contract.clone(),
            direct,
            indirect,
            gaps,
            decisions,
        })
    }

    fn service(&self, id: &str) -> Result<Value, String> {
        let service = self
            .services
            .iter()
            .find(|s| s.id == id)
            .ok_or("Неизвестный ID сервиса")?;
        let dependencies: Vec<_> = self
            .links
            .iter()
            .filter(|l| {
                l.consumer == id
                    || self
                        .contracts
                        .iter()
                        .any(|c| c.id == l.contract && c.provider == id)
            })
            .collect();
        let contracts: Vec<_> = self
            .contracts
            .iter()
            .filter(|c| c.provider == id || dependencies.iter().any(|l| l.contract == c.id))
            .collect();
        let decisions: Vec<_> = self
            .decisions
            .iter()
            .filter(|d| {
                d.status == "принято"
                    && d.objects
                        .iter()
                        .any(|o| o == id || contracts.iter().any(|c| c.id == *o))
            })
            .collect();
        let gaps: Vec<_> = contracts
            .iter()
            .filter(|c| c.schema.is_none())
            .map(|c| format!("{} · версия схемы не указана", c.id))
            .collect();
        let quality = self.quality_for(id);
        Ok(
            json!({ "service":service,"dependencies":dependencies,"contracts":contracts,
                   "decisions":decisions,"gaps":gaps,"quality":quality }),
        )
    }

    fn quality_for(&self, id: &str) -> Vec<QualityIssue> {
        let mut issues = self.quality();
        if !id.is_empty() {
            issues.retain(|i| i.service == id);
        }
        issues
    }

    fn list_quality(&self, id: &str, limit: usize, offset: usize) -> Result<Value, String> {
        if !id.is_empty() && !self.services.iter().any(|s| s.id == id) {
            return Err("Неизвестный ID сервиса".into());
        }
        let issues = self.quality_for(id);
        let total = issues.len();
        let start = offset.min(total);
        let end = (start + limit.clamp(1, 10)).min(total);
        Ok(
            json!({ "total":total, "issues":&issues[start..end], "next_offset":(end < total).then_some(end) }),
        )
    }
}

fn sources<'a>(data: &'a Value, urls: &mut BTreeSet<&'a str>) {
    match data {
        Value::Array(values) => {
            for v in values {
                sources(v, urls)
            }
        }
        Value::Object(obj) => {
            for (k, v) in obj {
                if matches!(k.as_str(), "source" | "repo" | "test" | "docs" | "runbook")
                    && let Some(s) = v.as_str()
                {
                    urls.insert(s);
                } else {
                    sources(v, urls)
                }
            }
        }
        _ => (),
    }
}

fn plain(text: &str) -> String {
    let mut result = String::new();
    for c in text.chars() {
        if "\\[]*<>#\x60!_".contains(c) {
            result.push('\\')
        }
        result.push(if c.is_control() { ' ' } else { c });
    }
    result
}

impl Snapshot {
    // Keep diagnostics from rejected files in the desktop window only.
    fn public_warnings(&self) -> Vec<String> {
        let mut warnings = self.warnings.iter().take(1).cloned().collect::<Vec<_>>();
        if self.warnings.len() > 1 {
            warnings.push(
                "Показан последний корректный снимок. Проверьте каталог в приложении.".into(),
            );
        }
        warnings
    }
    pub fn context(&self, tool: &str, key: &str, limit: usize) -> Value {
        self.context_page(tool, key, limit, 0)
    }
    pub fn context_page(&self, tool: &str, key: &str, limit: usize, offset: usize) -> Value {
        if self.draft {
            return json!({"error":"Черновики недоступны"});
        }
        let mut response = json!({"project_id":self.catalog.project.id,"version":self.version,"date":self.date,"sources":["catalog.yaml"],"warnings":self.public_warnings()});
        let result = match tool {
            "search_context" => Ok(json!(self.catalog.search(key, limit.min(10)))),
            "get_service" => self.catalog.service(key),
            "get_impact" => self.catalog.impact(key).map(|i| json!(i)),
            "list_quality" => self.catalog.list_quality(key, limit, offset),
            _ => Err("Неизвестная операция".into()),
        };
        match result {
            Ok(data) => {
                let mut urls = BTreeSet::from(["catalog.yaml"]);
                sources(&data, &mut urls);
                response["sources"] = json!(urls);
                response["data"] = data;
            }
            Err(error) => response["error"] = json!(error),
        }
        response
    }

    pub fn markdown(&self, id: &str) -> Result<String, String> {
        if self.draft {
            return Err("Экспорт доступен только для общего снимка".into());
        }
        let i = self.catalog.impact(id)?;
        let mut out = format!(
            "## Что проверить — [{}](<{}>)\n\n{} · локальный снимок `{}` · {}\n",
            plain(&i.contract.name),
            i.contract.source,
            plain(&self.catalog.project.name),
            self.version,
            self.date
        );
        if let Some(schema) = i.contract.schema {
            writeln!(out, "Схема {}", plain(&schema)).unwrap()
        }
        for w in self.public_warnings().iter().chain(&i.gaps) {
            writeln!(out, "- **{w}**").unwrap()
        }
        for (title, items) in [
            ("Прямые потребители", i.direct),
            ("Косвенное влияние · проверить", i.indirect),
        ] {
            if items.is_empty() {
                continue;
            }
            writeln!(out, "\n### {title}").unwrap();
            for a in items {
                writeln!(
                    out,
                    "\n- [{}](<{}>) · {}",
                    plain(&a.service.name),
                    a.service.repo,
                    plain(&a.service.owner)
                )
                .unwrap();
                for route in a.routes {
                    writeln!(
                        out,
                        "  - {} · {} · [место использования](<{}>) · проверено {}",
                        route.path.join(" → "),
                        plain(&route.reason),
                        route.link.source,
                        route.link.verified
                    )
                    .unwrap();
                    for q in route.checks {
                        write!(
                            out,
                            "    - [ ] {} {} {}",
                            plain(&q.given),
                            plain(&q.action),
                            plain(&q.expected)
                        )
                        .unwrap();
                        if let Some(url) = q.test {
                            write!(out, " [Автотест](<{url}>)").unwrap()
                        }
                        out.push('\n')
                    }
                    for gap in route.gaps {
                        writeln!(out, "    - **Пробел** · {gap}").unwrap()
                    }
                }
            }
        }
        if !i.decisions.is_empty() {
            out.push_str("\n### Принятые решения\n");
            for d in i.decisions {
                writeln!(out, "- [{}](<{}>)", plain(&d.title), d.source).unwrap()
            }
        }
        Ok(out)
    }
}
