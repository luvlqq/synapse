use crate::{Graph, Node, Synapse, catalog_graph, ui::*};
use gpui::{Context, Div, Stateful, Window, div, prelude::*, px, relative, rgb};
use std::collections::{BTreeMap, HashMap};
use synapse_core::{Catalog, QualityIssue, QualityRule, Service};

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
enum View {
    #[default]
    Services,
    Contracts,
    Quality,
    Map,
    Decisions,
}

#[derive(Default)]
pub(super) struct Portal {
    view: View,
    owner: Option<String>,
    system: Option<String>,
    stage: Option<String>,
    rule: Option<QualityRule>,
}

impl Portal {
    pub fn has_filters(&self, searching: bool) -> bool {
        !searching && self.view != View::Decisions
    }

    pub fn map(&self, searching: bool) -> bool {
        !searching && self.view == View::Map
    }

    pub fn clear_filters(&mut self) {
        *self = Self {
            view: self.view,
            ..Self::default()
        };
    }
    fn matches(&self, s: &Service) -> bool {
        self.owner.as_ref().is_none_or(|o| o == &s.owner)
            && self
                .system
                .as_ref()
                .is_none_or(|v| s.system.as_ref() == Some(v))
            && self
                .stage
                .as_ref()
                .is_none_or(|v| s.lifecycle.as_ref() == Some(v))
    }
}

pub(super) fn team_portal_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    let local = match url.host()? {
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
        url::Host::Domain(domain) => domain == "localhost",
    };
    (url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && (url.scheme() == "https" || (local && url.scheme() == "http")))
        .then(|| url.into())
}

pub(super) fn lifecycle(stage: Option<&str>) -> &'static str {
    match stage {
        Some("production") => "В эксплуатации",
        Some("experimental") => "Эксперимент",
        Some("deprecated") => "Устарел",
        _ => "Не указан",
    }
}

fn counts<T: Ord>(values: impl Iterator<Item = T>) -> BTreeMap<T, usize> {
    let mut result = BTreeMap::new();
    for v in values {
        *result.entry(v).or_default() += 1;
    }
    result
}

fn coverage(c: &Catalog, issues: &[QualityIssue]) -> [(&'static str, usize, usize); 4] {
    use QualityRule::*;
    let missing = |rule| issues.iter().filter(|q| q.rule == rule).count();
    let services = c.services.len();
    let contracts = c.contracts.len();
    let links = c.links.len();
    let checked = links - missing(MissingQa);
    [
        ("Документация", services - missing(MissingDocs), services),
        ("Версии схем", contracts - missing(MissingSchema), contracts),
        ("Сценарии QA", checked, links),
        ("Ссылки на тесты", checked - missing(MissingTest), links),
    ]
}

fn quality_summary(c: &Catalog, issues: &[QualityIssue]) -> Div {
    let mut metrics = row().gap_4().items_start();
    for (label, done, total) in coverage(c, issues) {
        if total == 0 {
            continue;
        }
        let tone = if done == total { GREEN } else { BLUE };
        metrics = metrics.child(
            col()
                .flex_1()
                .gap_1()
                .child(muted(label))
                .child(title(format!("{done} / {total}")).text_size(px(17.)))
                .child(
                    div().bg(rgb(LINE)).rounded_sm().h(px(4.)).child(
                        div()
                            .h_full()
                            .rounded_sm()
                            .bg(rgb(tone))
                            .w(relative(done as f32 / total as f32)),
                    ),
                ),
        );
    }
    col()
        .flex_shrink_0()
        .p_4()
        .gap_3()
        .bg(rgb(0x21252d))
        .border_b_1()
        .border_color(rgb(LINE))
        .child(muted("ПОКРЫТИЕ ПО ВСЕМУ КАТАЛОГУ"))
        .child(metrics)
}

fn column(label: &str, detail: &str) -> Div {
    col()
        .flex_1()
        .gap_1()
        .child(title(label.to_owned()).truncate())
        .child(muted(detail.to_owned()).truncate())
}

fn list_row(
    key: String,
    label: String,
    active: bool,
    cx: &Context<Synapse>,
    click: impl Fn(&mut Synapse) + 'static,
) -> Stateful<Div> {
    button(key.clone(), label, active, cx, move |s, _, _| click(s))
        .debug_selector(|| key)
        .h(px(62.))
        .px_3()
        .gap_3()
        .min_w_0()
        .border_b_1()
        .border_color(rgb(LINE))
}

impl Synapse {
    fn object_row(
        &self,
        id: &str,
        key: String,
        label: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let active = self.selected.as_deref() == Some(id);
        let id = id.to_owned();
        list_row(key, label, active, cx, move |s| s.select(Some(id.clone())))
    }

    fn catalog_bar(&self, c: &Catalog, issues: usize, searching: bool, cx: &Context<Self>) -> Div {
        use View::*;
        let mut bar = row()
            .px_3()
            .gap_1()
            .h(px(47.))
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(LINE))
            .text_size(px(13.));
        for (view, key, label, glyph, count) in [
            (
                Services,
                "view-services",
                "Сервисы",
                I::Boxes,
                c.services.len(),
            ),
            (
                Contracts,
                "view-contracts",
                "Контракты",
                I::Cable,
                c.contracts.len(),
            ),
            (Map, "view-map", "Карта", I::Waypoints, c.links.len()),
            (Quality, "view-quality", "Качество", I::ListChecks, issues),
            (
                Decisions,
                "view-decisions",
                "Решения",
                I::BookMarked,
                c.decisions.len(),
            ),
        ] {
            let active = !searching && self.portal.view == view;
            bar = bar.child(
                button(key, label, active, cx, move |s, w, cx| {
                    if !s.can_leave() {
                        return;
                    }
                    s.portal = Portal {
                        view,
                        ..Default::default()
                    };
                    s.kind = None;
                    s.graph = Graph::default();
                    if view != Map {
                        s.select(None);
                    }
                    s.search.update(cx, |f, cx| f.set_value("", w, cx));
                    w.focus(&s.focus, cx);
                })
                .debug_selector(|| key.into())
                .child(icon(glyph, if active { BLUE } else { DIM }))
                .child(label)
                .child(
                    muted(count.to_string()).text_color(rgb(if view == Quality && count > 0 {
                        GOLD
                    } else {
                        DIM
                    })),
                ),
            );
        }
        let bar = bar.child(div().flex_1());
        if self.example() {
            return bar.child(
                button(
                    "open-real",
                    "Открыть каталог",
                    false,
                    cx,
                    |s, w, cx| s.choose(true, w, cx),
                )
                .child(icon(I::FolderOpen, BLUE))
                .child("Открыть каталог…"),
            );
        }
        let draft = self.catalog.as_ref().unwrap().visible().draft;
        bar.children(
            [(false, "Общий снимок"), (true, "Черновик")].map(|(d, label)| {
                button(label, label, draft == d, cx, move |s, _, cx| {
                    s.reload(d, cx)
                })
                .child(label)
            }),
        )
        .child(
            button(
                "refresh",
                "Перечитать каталог",
                false,
                cx,
                move |s, _, cx| s.reload(draft, cx),
            )
            .child(icon(I::RefreshCw, DIM)),
        )
    }

    fn filters(
        &self,
        c: &Catalog,
        issues: &[QualityIssue],
        nodes: &[Node],
        cx: &Context<Self>,
    ) -> Div {
        let p = &self.portal;
        let mut list = scroll(format!("filters-{:?}", p.view));
        let all = p.owner.is_none()
            && p.system.is_none()
            && p.stage.is_none()
            && p.rule.is_none()
            && self.kind.is_none();
        list = list.child(
            button(
                "clear-filters",
                if all {
                    "Все записи"
                } else {
                    "Сбросить фильтры"
                },
                all,
                cx,
                |s, _, _| {
                    if s.can_leave() {
                        s.portal.clear_filters();
                        s.kind = None;
                        s.select(None);
                    }
                },
            )
            .debug_selector(|| "clear-filters".into())
            .child(icon(I::ListFilter, BLUE))
            .child(if all {
                "Все записи"
            } else {
                "Сбросить фильтры"
            }),
        );
        if p.view == View::Quality {
            list = list.child(section("ПРОБЕЛЫ"));
            for (rule, count) in counts(issues.iter().map(|q| q.rule)) {
                let active = p.rule == Some(rule);
                list = list.child(
                    button(
                        format!("rule-{rule:?}"),
                        rule.label(),
                        active,
                        cx,
                        move |s, _, _| {
                            if s.can_leave() {
                                s.portal.rule = (!active).then_some(rule);
                                s.select(None)
                            }
                        },
                    )
                    .debug_selector(|| format!("rule-{rule:?}"))
                    .h_auto()
                    .py_2()
                    .child(div().flex_1().text_size(px(13.)).child(rule.label()))
                    .child(muted(count.to_string()).text_color(rgb(GOLD))),
                );
            }
        }
        if matches!(p.view, View::Map | View::Contracts) {
            list = list.child(section("ТИП КОНТРАКТА"));
            for (kind, count) in counts(c.contracts.iter().map(|k| k.kind)) {
                let (label, tone) = protocol(kind);
                let active = self.kind == Some(kind);
                list = list.child(
                    button(
                        format!("kind-{label}"),
                        label,
                        active,
                        cx,
                        move |s, _, _| {
                            if s.can_leave() {
                                s.kind = (!active).then_some(kind);
                                s.select(None);
                            }
                        },
                    )
                    .child(icon(I::Cable, tone))
                    .child(div().flex_1().child(label))
                    .child(muted(count.to_string())),
                );
            }
        }
        let by_id: HashMap<_, _> = c.services.iter().map(|s| (s.id.as_str(), s)).collect();
        let records: Vec<_> = match p.view {
            View::Quality => issues.iter().map(|q| by_id[q.service.as_str()]).collect(),
            View::Contracts => c
                .contracts
                .iter()
                .map(|k| by_id[k.provider.as_str()])
                .collect(),
            _ => c.services.iter().collect(),
        };
        #[derive(Clone, Copy, PartialEq)]
        enum Facet {
            Team,
            System,
            Stage,
        }
        use Facet::*;
        for facet in [Team, System, Stage] {
            if p.view == View::Map && facet != Team {
                break;
            }
            let (label, glyph, selected) = match facet {
                Team => ("КОМАНДЫ", I::Users, &p.owner),
                System => ("СИСТЕМЫ", I::Layers, &p.system),
                Stage => ("ЖИЗНЕННЫЙ ЦИКЛ", I::CircleDot, &p.stage),
            };
            let values = counts(records.iter().filter_map(|s| match facet {
                Team => Some(s.owner.as_str()),
                System => s.system.as_deref(),
                Stage => s.lifecycle.as_deref(),
            }));
            if values.is_empty() {
                continue;
            }
            list = list.child(section(label));
            for (v, count) in values {
                let name = if facet == Stage {
                    lifecycle(Some(v))
                } else {
                    v
                };
                let active = selected.as_deref() == Some(v);
                let value = v.to_owned();
                list = list.child(
                    button(
                        format!("{label}-{v}"),
                        name.to_owned(),
                        active,
                        cx,
                        move |s, _, _| {
                            if !s.can_leave() {
                                return;
                            }
                            let field = match facet {
                                Team => &mut s.portal.owner,
                                System => &mut s.portal.system,
                                Stage => &mut s.portal.stage,
                            };
                            *field = (!active).then(|| value.clone());
                            s.select(None);
                        },
                    )
                    .debug_selector(|| format!("filter-{label}-{v}"))
                    .child(icon(glyph, DIM))
                    .child(div().flex_1().truncate().child(name.to_owned()))
                    .child(muted(count.to_string())),
                );
            }
        }
        if p.view == View::Map {
            list = list.child(section("СЕРВИСЫ"));
            for n in nodes {
                let id = n.id.clone();
                list = list.child(
                    button(
                        format!("node-{}", n.id),
                        n.name.clone(),
                        self.selected.as_ref() == Some(&n.id),
                        cx,
                        move |s, _, _| s.select(Some(id.clone())),
                    )
                    .child(icon(I::Box, BLUE))
                    .child(div().truncate().child(n.name.clone())),
                );
            }
        }
        side().child(list)
    }

    fn directory(
        &self,
        c: &Catalog,
        issues: &[QualityIssue],
        query: &str,
        cx: &Context<Self>,
    ) -> Div {
        let mut rows = Vec::new();
        let p = &self.portal;
        let services: HashMap<_, _> = c.services.iter().map(|s| (s.id.as_str(), s)).collect();
        let heading = if !query.is_empty() {
            for hit in c.search(query, usize::MAX) {
                let (label, glyph, tone) = match hit.kind {
                    "service" => ("Сервис", I::Box, BLUE),
                    "contract" => ("Контракт", I::Cable, GREEN),
                    _ => ("Решение", I::BookMarked, PURPLE),
                };
                let secondary = services
                    .get(hit.id.as_str())
                    .map_or(hit.id.as_str(), |s| s.owner.as_str());
                rows.push(
                    self.object_row(&hit.id, format!("hit-{}", hit.id), hit.name.clone(), cx)
                        .child(icon(glyph, tone))
                        .child(column(&hit.name, secondary))
                        .child(muted(label))
                        .into_any_element(),
                );
            }
            "Поиск по всему каталогу"
        } else {
            match p.view {
                View::Services => {
                    let gaps = counts(issues.iter().map(|q| q.service.as_str()));
                    for s in c.services.iter().filter(|s| p.matches(s)) {
                        let n = gaps.get(s.id.as_str()).copied().unwrap_or_default();
                        let (status, tone) = if n == 0 {
                            ("Без пробелов".to_owned(), GREEN)
                        } else {
                            (format!("Пробелы · {n}"), GOLD)
                        };
                        rows.push(
                            self.object_row(
                                &s.id,
                                format!("service-{}", s.id),
                                format!("{} · {} · {status}", s.name, s.owner),
                                cx,
                            )
                            .child(icon(I::Box, BLUE))
                            .child(column(&s.name, &s.id))
                            .child(column(
                                &s.owner,
                                s.system.as_deref().unwrap_or("Без системы"),
                            ))
                            .child(
                                col()
                                    .w(px(111.))
                                    .gap_1()
                                    .child(muted(lifecycle(s.lifecycle.as_deref())))
                                    .child(muted(status).text_color(rgb(tone))),
                            )
                            .into_any_element(),
                        );
                    }
                    "Сервисы"
                }
                View::Contracts => {
                    let consumers = counts(c.links.iter().map(|l| l.contract.as_str()));
                    for k in &c.contracts {
                        let provider = services[k.provider.as_str()];
                        if !p.matches(provider) || self.kind.is_some_and(|kind| k.kind != kind) {
                            continue;
                        }
                        let (label, tone) = protocol(k.kind);
                        let n = consumers.get(k.id.as_str()).copied().unwrap_or_default();
                        rows.push(
                            self.object_row(
                                &k.id,
                                format!("contract-{}", k.id),
                                k.name.clone(),
                                cx,
                            )
                            .child(icon(I::Cable, tone))
                            .child(column(
                                &k.name,
                                &format!(
                                    "{} · {}",
                                    label,
                                    k.schema.as_deref().unwrap_or("Нет версии")
                                ),
                            ))
                            .child(column(&provider.name, &provider.owner))
                            .child(muted(format!("Клиенты · {n}")))
                            .into_any_element(),
                        );
                    }
                    "Контракты по поставщикам"
                }
                View::Decisions => {
                    for d in &c.decisions {
                        rows.push(
                            self.object_row(
                                &d.id,
                                format!("decision-{}", d.id),
                                d.title.clone(),
                                cx,
                            )
                            .child(icon(I::BookMarked, PURPLE))
                            .child(column(&d.title, &format!("{} · {}", d.author, d.date)))
                            .child(muted(d.status.clone()).text_color(rgb(
                                if d.status == "принято" {
                                    GREEN
                                } else {
                                    DIM
                                },
                            )))
                            .into_any_element(),
                        );
                    }
                    "Архитектурные решения"
                }
                View::Quality => {
                    let contracts: HashMap<_, _> = c
                        .contracts
                        .iter()
                        .map(|k| (k.id.as_str(), k.name.as_str()))
                        .collect();
                    for (i, q) in issues.iter().enumerate() {
                        let service = services[q.service.as_str()];
                        if !p.matches(service) || p.rule.is_some_and(|rule| rule != q.rule) {
                            continue;
                        }
                        let target = q.contract.as_ref().unwrap_or(&q.service).clone();
                        let qa = q.consumer.is_some();
                        let context = q
                            .contract
                            .as_deref()
                            .map_or(service.owner.as_str(), |id| contracts[id]);
                        let detail = format!("{} · {}", service.name, context);
                        let mut item = row().gap_2().flex_shrink_0().child(
                            list_row(
                                format!("issue-row-{i}"),
                                format!("{} · {detail}", q.rule.label()),
                                self.inspector.issue == Some(i),
                                cx,
                                move |s| {
                                    if s.can_leave() {
                                        s.select(Some(target.clone()));
                                        s.inspector.focus_issue(i, qa);
                                    }
                                },
                            )
                            .flex_1()
                            .child(icon(I::CircleAlert, GOLD))
                            .child(column(q.rule.label(), &detail)),
                        );
                        if !self.example() {
                            let issue = q.clone();
                            item = item.child(
                                button(
                                    format!("fix-{i}"),
                                    format!("Исправить · {detail}"),
                                    false,
                                    cx,
                                    move |s, w, cx| match (&issue.contract, &issue.consumer) {
                                        (Some(k), Some(u)) => s.edit_qa(k, u, w, cx),
                                        (Some(k), None)
                                            if issue.rule == QualityRule::NoConsumers =>
                                        {
                                            s.add_consumer(k, w, cx)
                                        }
                                        _ => s.edit_object(
                                            issue.contract.as_ref().unwrap_or(&issue.service),
                                            w,
                                            cx,
                                        ),
                                    },
                                )
                                .debug_selector(|| format!("fix-{i}"))
                                .child(icon(I::Pencil, BLUE))
                                .child("Исправить"),
                            );
                        }
                        rows.push(item.into_any_element());
                    }
                    "Пробелы в каталоге"
                }
                View::Map => unreachable!(),
            }
        };
        let mut top = row()
            .h(px(56.))
            .px_4()
            .gap_3()
            .flex_shrink_0()
            .child(title(heading).text_size(px(18.)))
            .child(muted(rows.len().to_string()));
        if query.is_empty() && p.view == View::Decisions {
            top = top.child(div().flex_1()).child(
                button(
                    "decisions",
                    "Все решения",
                    false,
                    cx,
                    |s, _, _| s.select(Some("*".into())),
                )
                .child("Все решения"),
            );
        }
        let mut list = scroll(format!("rows-{:?}-{query}", p.view)).gap_0().pt_0();
        if rows.is_empty() {
            list = list.child(
                muted(match (query.is_empty(), p.view) {
                    (true, View::Quality) if issues.is_empty() => {
                        "Проверки каталога не выявили пробелов."
                    }
                    (true, View::Decisions) => "В каталоге пока нет решений.",
                    (true, View::Contracts) if c.contracts.is_empty() => {
                        "Контракты пока не описаны."
                    }
                    _ => "Нет совпадений. Измените запрос или сбросьте фильтры.",
                })
                .p_3(),
            );
        }
        col()
            .flex_1()
            .when(query.is_empty() && p.view == View::Quality, |v| {
                v.child(quality_summary(c, issues))
            })
            .child(top)
            .when(query.is_empty() && p.view == View::Services, |v| {
                v.child(
                    row()
                        .mx_2()
                        .px_3()
                        .pb_2()
                        .gap_3()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .child(div().w(px(16.)))
                        .child(muted("Название и ID").flex_1())
                        .child(muted("Команда и система").flex_1())
                        .child(muted("Стадия и качество").w(px(111.))),
                )
            })
            .child(list.children(rows))
    }

    pub(super) fn library(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = &self.catalog.as_ref().unwrap().visible().catalog;
        let issues = c.quality();
        let query = self.search.read(cx).value();
        let query = query.trim();
        let searching = !query.is_empty();
        let map = self.portal.map(searching);
        let bar = self.catalog_bar(c, issues.len(), searching, cx);
        let mut parts = body();
        let graph = map.then(|| catalog_graph(c, self.kind, self.portal.owner.as_deref()));
        if !self.hide_left && self.portal.has_filters(searching) {
            let nodes = graph
                .as_ref()
                .map_or(&[][..], |(nodes, _)| nodes.as_slice());
            parts = parts.child(self.filters(c, &issues, nodes, cx));
        }
        if let Some((nodes, edges)) = graph {
            parts = parts.child(col().flex_1().child(self.graph.render(
                nodes,
                edges,
                self.selected.clone(),
                cx,
            )));
        } else {
            parts = parts.child(self.directory(c, &issues, query, cx));
        }
        if !self.hide_right && (self.selected.is_some() || map) {
            parts = parts.child(right().child(self.inspector(&issues, win, cx)));
        }
        col().flex_1().child(bar).child(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synapse_core::Snapshot;

    #[test]
    fn team_portal_only_opens_https_or_local_origins_without_secrets() {
        for url in [
            "https://portal.example.org",
            "http://127.0.0.1:8787/",
            "http://[::1]:8787",
        ] {
            assert!(team_portal_url(url).is_some());
        }
        for url in [
            "http://team.example",
            "file:///tmp",
            "https://u:p@portal.example",
            "https://portal.example/?token=bad",
            "https://portal.example/#bad",
            "http://localhost.example",
        ] {
            assert!(team_portal_url(url).is_none());
        }
    }

    #[test]
    fn coverage_counts_unique_pairs_and_omits_empty_denominators() {
        let mut c = Snapshot::demo().unwrap().catalog;
        c.checks.push(c.checks[0].clone());
        let values = |c: &Catalog| {
            coverage(c, &c.quality())
                .into_iter()
                .filter(|(_, _, total)| *total > 0)
                .map(|(_, covered, total)| (covered, total))
                .collect::<Vec<_>>()
        };
        assert_eq!(values(&c), [(3, 4), (1, 2), (1, 3), (1, 3)]);
        c.checks[1].test = None;
        assert_eq!(values(&c)[3], (0, 3));
        c.checks.clear();
        c.links.clear();
        c.contracts.clear();
        assert_eq!(values(&c), [(3, 4)]);
    }
}
