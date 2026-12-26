use super::{
    Page, Synapse, basename,
    graph::{Edge, Graph, Node},
    prompt,
    ui::*,
};
use gpui::{ClipboardItem, Context, Div, PromptLevel, Window, div, prelude::*, px, rgb};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use synapse_core::{Kind, Scan, rules};

pub(super) struct Analysis {
    pub root: PathBuf,
    pub scan: std::sync::Arc<Scan>,
    pub(super) chosen: BTreeSet<String>,
    nearby_catalog: Option<PathBuf>,
    missing: bool,
    repo: String,
    file: &'static str,
    preview: Option<String>,
}
struct Finding {
    id: String,
    kind: Kind,
    name: String,
    provider: String,
    consumer: String,
    source: String,
    reason: String,
}

impl Analysis {
    pub fn new(root: PathBuf, scan: Scan, old: Option<&Self>) -> Self {
        let chosen: BTreeSet<_> = scan
            .repos
            .iter()
            .filter(|r| old.is_none_or(|o| o.chosen.contains(&r.name)))
            .map(|r| r.name.clone())
            .collect();
        let repo = chosen.first().cloned().unwrap_or_default();
        let nearby_catalog = root
            .parent()
            .map(|dir| dir.join(format!("{}-catalog", basename(&root))))
            .filter(|dir| {
                dir.symlink_metadata().is_ok_and(|m| m.is_dir())
                    && dir.join("catalog.yaml").is_file()
                    && dir.join(".git").exists()
            });
        Self {
            nearby_catalog,
            root,
            scan: scan.into(),
            chosen,
            missing: false,
            repo,
            file: "AGENTS.md",
            preview: None,
        }
    }
    fn findings(&self, kind: Option<Kind>, query: &str) -> (Vec<Node>, Vec<Edge>, Vec<Finding>) {
        let query = query.to_lowercase();
        let mut list = vec![];
        let mut external = BTreeMap::new();
        let mut connected = BTreeSet::new();
        let mut edges = vec![];
        let mut add = |r: Finding| {
            if kind.is_some_and(|k| k != r.kind) || (self.missing && r.reason.is_empty()) {
                return;
            }
            if !query.is_empty()
                && ![&r.name, &r.provider, &r.consumer, &r.source, &r.reason]
                    .iter()
                    .any(|f| f.to_lowercase().contains(&query))
            {
                return;
            }
            connected.insert(r.provider.clone());
            connected.insert(r.consumer.clone());
            if r.reason.is_empty() {
                let (mut from, mut to) = (r.consumer.clone(), r.provider.clone());
                if r.kind == Kind::Event {
                    std::mem::swap(&mut from, &mut to)
                }
                edges.push(Edge {
                    id: r.id.clone(),
                    kind: r.kind,
                    from,
                    to,
                    label: r.name.clone(),
                });
            }
            list.push(r)
        };
        let mut linked = BTreeSet::new();
        let mut excluded = BTreeSet::new();
        for (i, e) in self.scan.edges.iter().enumerate() {
            let key = (&e.provider, &e.name, &e.definition);
            if !self.chosen.contains(&e.consumer) {
                excluded.insert(key);
                continue;
            }
            let local = self.chosen.contains(&e.provider);
            let mut source = e.usage.clone();
            for other in &e.also {
                source.push_str(&format!("\n{other}"))
            }
            if local {
                linked.insert(key);
                source.push_str(&format!("\n{}", e.definition))
            }
            add(Finding {
                id: format!("#edge{i}"),
                kind: e.kind,
                name: match &e.service {
                    Some(s) => format!("{s}/{}", e.name),
                    None => e.name.clone(),
                },
                provider: if local {
                    e.provider.clone()
                } else {
                    String::new()
                },
                consumer: e.consumer.clone(),
                source,
                reason: if local {
                    String::new()
                } else {
                    "Поставщик за пределами выборки".into()
                },
            });
        }
        for (i, e) in self
            .scan
            .external
            .iter()
            .enumerate()
            .filter(|(_, e)| self.chosen.contains(&e.consumer))
        {
            let id = format!("@{}", e.name);
            external.insert(id.clone(), (&e.name, e.category));
            add(Finding {
                id: format!("#ext{i}"),
                kind: Kind::External,
                provider: id,
                consumer: e.consumer.clone(),
                name: e.name.clone(),
                source: format!("{}\n{}", e.evidence, e.usage),
                reason: String::new(),
            });
        }
        for d in self
            .scan
            .declarations
            .iter()
            .filter(|d| self.chosen.contains(&d.provider))
        {
            let key = (&d.provider, &d.name, &d.definition);
            if linked.contains(&key) {
                continue;
            }
            add(Finding {
                id: d.provider.clone(),
                kind: d.kind,
                name: match &d.service {
                    Some(s) => format!("{s}/{}", d.name),
                    None => d.name.clone(),
                },
                provider: d.provider.clone(),
                consumer: String::new(),
                source: d.definition.clone(),
                reason: if excluded.contains(&key) {
                    "Клиент за пределами выборки"
                } else if d.registered {
                    "Клиент не найден"
                } else {
                    "Не найдена регистрация сервера"
                }
                .into(),
            });
        }
        for u in self
            .scan
            .unresolved
            .iter()
            .filter(|u| self.chosen.contains(&u.consumer))
        {
            add(Finding {
                id: u.consumer.clone(),
                kind: u.kind,
                name: u.name.clone(),
                provider: String::new(),
                consumer: u.consumer.clone(),
                source: u.usage.clone(),
                reason: u.reason.into(),
            });
        }
        let all = query.is_empty() && kind.is_none() && !self.missing;
        let mut nodes: Vec<_> = self
            .scan
            .repos
            .iter()
            .filter(|r| self.chosen.contains(&r.name) && (all || connected.contains(&r.name)))
            .map(|r| Node {
                id: r.name.clone(),
                name: r.name.clone(),
                detail: format!(
                    "{} · {}",
                    r.branch,
                    r.revision.chars().take(8).collect::<String>()
                ),
                external: false,
            })
            .collect();
        for (id, (name, category)) in external {
            if connected.contains(&id) {
                nodes.push(Node {
                    id,
                    name: name.clone(),
                    detail: match category {
                        "database" => "База данных",
                        "broker" => "Брокер",
                        "worker" => "Фоновая задача",
                        "storage" => "Хранилище",
                        "rpc" => "Сетевой RPC",
                        _ => "API",
                    }
                    .into(),
                    external: true,
                })
            }
        }
        (nodes, edges, list)
    }
    fn rule_root(&self) -> Result<PathBuf, String> {
        let repo = self
            .scan
            .repos
            .iter()
            .find(|r| r.name == self.repo && self.chosen.contains(&r.name))
            .ok_or("Выберите репозиторий")?;
        if repo.root.canonicalize().as_ref().ok() != Some(&repo.root)
            || !repo
                .root
                .join(".git")
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir())
        {
            return Err("Репозиторий изменился. Повторите анализ.".into());
        }
        Ok(repo.root.clone())
    }
}

impl Synapse {
    fn rule_preview(&mut self) {
        if let Some(a) = self.analysis.as_mut() {
            a.preview = None;
            match a.rule_root().and_then(|root| rules::preview(&root, a.file)) {
                Ok(block) => {
                    a.preview = Some(block);
                    self.status.clear()
                }
                Err(e) => self.status = e,
            }
        }
    }
    fn confirm_rule(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        let Some(a) = &self.analysis else { return };
        let Some(block) = a.preview.clone() else {
            return;
        };
        let file = a.file;
        let root = match a.rule_root() {
            Ok(p) => p,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let answer = win.prompt(
            PromptLevel::Warning,
            "Добавить правило Synapse в рабочую копию?",
            Some(&format!("{}\n\n{}", root.join(file).display(), block)),
            &["Отмена", "Добавить"],
            cx,
        );
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let yes = answer.await == Ok(1);
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                if yes && let Some(a) = &mut s.analysis {
                    s.status = if a.file != file || a.rule_root().as_ref().ok() != Some(&root) {
                        "Обновите предпросмотр".into()
                    } else {
                        match rules::apply(&root, file, &block) {
                            Ok(()) => format!("Правило добавлено в {file}"),
                            Err(e) => e,
                        }
                    };
                    a.preview = None;
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn scan_tree(&self, a: &Analysis, cx: &Context<Self>) -> Div {
        let rules = self.page == Page::Rules;
        let mut tree = scroll("repositories");
        for r in &a.scan.repos {
            let name = r.name.clone();
            if rules && !a.chosen.contains(&name) {
                continue;
            }
            let checked = a.chosen.contains(&name);
            let key = name.clone();
            tree = tree.child(
                button(
                    format!("repo-{name}"),
                    name.clone(),
                    rules && name == a.repo,
                    cx,
                    move |s, _, _| {
                        if !s.can_leave() {
                            return;
                        }
                        let Some(a) = &mut s.analysis else { return };
                        a.preview = None;
                        if rules {
                            a.repo = key.clone();
                            s.rule_preview();
                            return;
                        }
                        if !a.chosen.remove(&key) {
                            a.chosen.insert(key.clone());
                        }
                        s.changes = None;
                        if !a.chosen.contains(&a.repo) {
                            a.repo = a.chosen.first().cloned().unwrap_or_default();
                        }
                        s.select(None);
                        s.graph = Graph::default();
                    },
                )
                .h(px(48.))
                .child(icon(
                    if rules {
                        I::FolderGit
                    } else if checked {
                        I::SquareCheck
                    } else {
                        I::Square
                    },
                    if checked { BLUE } else { DIM },
                ))
                .child(
                    col()
                        .child(title(name).truncate())
                        .child(muted(format!("{} · {} файлов", r.branch, r.files)).truncate()),
                ),
            );
        }
        side()
            .child(
                heading("Репозитории")
                    .justify_between()
                    .child(muted(format!("{}/{}", a.chosen.len(), a.scan.repos.len()))),
            )
            .child(tree)
            .child(
                col()
                    .gap_1()
                    .p_2()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .when_some(
                        a.nearby_catalog
                            .clone()
                            .filter(|_| !rules && self.catalog.is_none()),
                        |b, path| {
                            let label = basename(&path);
                            b.child(
                                button(
                                    "nearby-catalog",
                                    format!("Подключить {label}"),
                                    false,
                                    cx,
                                    move |s, w, cx| {
                                        s.switch(Page::Catalog, w, cx);
                                        if s.page == Page::Catalog && s.catalog.is_none() {
                                            s.pending = Some(path.clone());
                                            let branch = s
                                                .history
                                                .entries
                                                .iter()
                                                .find(|e| e.root == path && e.branch.is_some())
                                                .and_then(|e| e.branch.clone())
                                                .unwrap_or_else(|| "main".into());
                                            s.branch.update(cx, |field, cx| {
                                                field.set_value(branch, w, cx)
                                            });
                                        }
                                    },
                                )
                                .debug_selector(|| "nearby-catalog".into())
                                .child(icon(I::FolderGit, GREEN))
                                .child(div().truncate().child(label)),
                            )
                        },
                    )
                    .when(!rules, |b| {
                        b.child(action(
                            "build-catalog",
                            if self.catalog.is_some() {
                                "Сравнить с каталогом"
                            } else {
                                "Создать каталог…"
                            },
                            I::BookOpen,
                            cx,
                            |s, w, c| {
                                s.switch(Page::Review, w, c);
                                if s.page == Page::Review {
                                    s.prepare_review(true, c)
                                }
                            },
                        ))
                    })
                    .child(
                        button(
                            "repeat",
                            "Пересканировать",
                            false,
                            cx,
                            |s, _, c| {
                                if let Some(a) = &s.analysis {
                                    s.scan(a.root.clone(), true, c)
                                }
                            },
                        )
                        .child(icon(I::RefreshCw, BLUE))
                        .child("Пересканировать"),
                    )
                    .child(
                        button("pick", "Другая папка", false, cx, |s, w, c| {
                            s.choose(false, w, c)
                        })
                        .child(icon(I::FolderOpen, DIM))
                        .child("Другая папка"),
                    ),
            )
    }
    pub(super) fn analysis_page(&mut self, cx: &mut Context<Self>) -> Div {
        let a = self.analysis.as_ref().unwrap();
        let mut view = body().when(!self.hide_left || self.page != Page::Analysis, |v| {
            v.child(self.scan_tree(a, cx))
        });
        if a.chosen.is_empty() {
            return view.child(muted("Выберите хотя бы один репозиторий").p_4());
        }
        if self.page == Page::Prompt {
            let project = self
                .catalog
                .as_ref()
                .map(|p| p.shared.catalog.project.id.as_str());
            let text = prompt::generate(&a.scan, &a.chosen, project);
            let content = scroll("prompt-text")
                .p_5()
                .font_family("Menlo")
                .text_size(px(13.))
                .children(
                    text.lines()
                        .map(|l| div().flex_shrink_0().child(l.to_owned())),
                );
            return view.child(
                col()
                    .flex_1()
                    .child(
                        heading("Промпт для Codex или Claude")
                            .justify_between()
                            .child(action(
                                "copy",
                                "Скопировать промпт",
                                I::Copy,
                                cx,
                                move |s, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                    s.status = "Промпт скопирован".into()
                                },
                            )),
                    )
                    .child(
                        muted("Передавайте данные только разрешённым для проекта инструментам.")
                            .p_3(),
                    )
                    .child(content),
            );
        }
        if self.page == Page::Rules {
            let mut area = scroll("rules")
                .p_5()
                .gap_3()
                .child(title(format!("Инструкции · {}", a.repo)).text_size(px(18.)));
            let mut choices = row().gap_2();
            for file in ["AGENTS.md", "CLAUDE.md"] {
                choices = choices.child(
                    button(file, file, a.file == file, cx, move |s, _, _| {
                        if let Some(a) = &mut s.analysis {
                            a.file = file
                        }
                        s.rule_preview();
                    })
                    .child(file),
                )
            }
            area = area.child(choices).child(muted(
                "Правило будет добавлено в конец выбранного файла после подтверждения.",
            ));
            if let Some(block) = &a.preview {
                area = area
                    .child(
                        div()
                            .font_family("Menlo")
                            .p_4()
                            .bg(rgb(PANEL))
                            .child(block.clone()),
                    )
                    .child(row().child(action(
                        "write",
                        "Добавить правило…",
                        I::Plus,
                        cx,
                        Self::confirm_rule,
                    )));
            } else {
                area = area.child(row().child(action(
                    "preview",
                    "Предпросмотр",
                    I::FileText,
                    cx,
                    |s, _, _| s.rule_preview(),
                )))
            }
            return view.child(area);
        }
        let query = self.search.read(cx).value();
        let (nodes, edges, items) = a.findings(self.kind, query.trim());
        let mut tools = row()
            .flex_shrink_0()
            .h(px(38.))
            .px_2()
            .border_b_1()
            .border_color(rgb(LINE))
            .gap_1();
        for (kind, label) in [
            (None, "Все"),
            (Some(Kind::Grpc), "gRPC"),
            (Some(Kind::Http), "HTTP"),
            (Some(Kind::Event), "События"),
            (Some(Kind::External), "Внешние"),
        ] {
            let count = match kind {
                Some(Kind::External) => a
                    .scan
                    .external
                    .iter()
                    .filter(|e| a.chosen.contains(&e.consumer))
                    .map(|e| &e.name)
                    .collect::<BTreeSet<_>>()
                    .len(),
                Some(k) => a
                    .scan
                    .declarations
                    .iter()
                    .filter(|e| a.chosen.contains(&e.provider) && k == e.kind)
                    .count(),
                None => 0,
            };
            if let Some(k) = kind
                && count == 0
                && !a.scan.unresolved.iter().any(|e| k == e.kind)
                && !a.scan.edges.iter().any(|e| k == e.kind)
            {
                continue;
            }
            let name = if count == 0 {
                label.into()
            } else {
                format!("{label}  {count}")
            };
            tools = tools.child(
                button(
                    format!("layer-{label}"),
                    name.clone(),
                    self.kind == kind && !a.missing,
                    cx,
                    move |s, _, _| {
                        if let Some(a) = &mut s.analysis {
                            a.missing = false
                        }
                        s.kind = kind;
                        s.select(None);
                        s.graph = Graph::default();
                    },
                )
                .text_size(px(12.))
                .text_color(rgb(kind.map(protocol).map_or(BRIGHT, |p| p.1)))
                .child(name),
            );
        }
        tools = tools.child(
            button("gaps", "Пробелы", a.missing, cx, |s, _, _| {
                if let Some(a) = &mut s.analysis {
                    a.missing = true
                }
                s.kind = None;
                s.select(None);
                s.graph = Graph::default()
            })
            .child("Пробелы")
            .text_size(px(12.))
            .text_color(rgb(GOLD)),
        );
        let internal = edges.iter().filter(|e| e.kind != Kind::External).count();
        let counts = format!(
            "{}    /    {} внутренних    ·    {} внешних",
            basename(&a.root),
            internal,
            edges.len() - internal
        );
        let graph = self.graph.render(nodes, edges, self.selected.clone(), cx);
        view = view.child(
            col()
                .flex_1()
                .child(tools)
                .child(muted(counts).px_3().py_2())
                .child(col().flex_1().child(graph)),
        );
        if self.hide_right {
            return view;
        }
        let selected = items
            .iter()
            .find(|f| self.selected.as_ref() == Some(&f.id) && f.reason.is_empty());
        let visible = items
            .iter()
            .filter(|f| {
                self.selected.as_ref().is_none_or(|id| {
                    id == &f.consumer
                        || id == &f.provider
                        || selected.is_some_and(|e| {
                            e.kind == f.kind && e.consumer == f.consumer && e.provider == f.provider
                        })
                })
            })
            .collect::<Vec<_>>();
        let gaps = visible.iter().filter(|r| !r.reason.is_empty()).count();
        let mut header = heading("Связи").gap_2().child(muted(format!(
            "{}    ·    Пробелы  {gaps}",
            visible.len() - gaps
        )));
        if self.selected.is_some() {
            header = header.child(
                button(
                    "clear",
                    "Снять выделение",
                    false,
                    cx,
                    |s, _, _| s.select(None),
                )
                .child(icon(I::X, DIM)),
            )
        }
        let mut list = scroll(format!(
            "findings-{:?}-{:?}-{}",
            self.selected, self.kind, a.missing
        ));
        if visible.is_empty() {
            list =
                list.child(muted("Нет совпадений. Динамические вызовы могут отсутствовать.").p_2())
        }
        for (index, f) in visible.iter().enumerate() {
            let id = f.id.clone();
            let (proto, tone) = protocol(f.kind);
            let route = if f.consumer.is_empty() {
                f.provider.clone()
            } else if f.provider.is_empty() {
                f.consumer.clone()
            } else if f.kind == Kind::Event {
                format!("{} → {}", f.provider, f.consumer)
            } else {
                format!("{} → {}", f.consumer, f.provider.trim_start_matches('@'))
            };
            list = list.child(
                button(
                    format!("finding-{index}"),
                    f.name.clone(),
                    self.selected.as_ref() == Some(&id),
                    cx,
                    move |s, _, _| s.select(Some(id.clone())),
                )
                .h_auto()
                .py_2()
                .child(
                    col()
                        .flex_1()
                        .gap_1()
                        .child(
                            row()
                                .gap_2()
                                .child(muted(proto).text_color(rgb(tone)))
                                .child(muted(route).truncate()),
                        )
                        .child(title(f.name.clone()).text_size(px(13.)))
                        .child(
                            muted(f.source.clone())
                                .font_family("Menlo")
                                .text_size(px(11.)),
                        )
                        .when(!f.reason.is_empty(), |b| {
                            b.child(muted(f.reason.clone()).text_color(rgb(GOLD)))
                        }),
                ),
            );
        }
        let tests = a
            .scan
            .tests
            .iter()
            .filter(|t| {
                a.chosen.contains(&t.repo)
                    && self.kind.is_none_or(|k| k == t.kind)
                    && self.selected.as_ref().is_none_or(|id| {
                        id == &t.repo
                            || selected.is_some_and(|e| e.kind == t.kind && e.name == t.name)
                    })
                    && format!("{} {} {}", t.repo, t.name, t.source)
                        .to_lowercase()
                        .contains(&query.trim().to_lowercase())
            })
            .collect::<Vec<_>>();
        if !tests.is_empty() && !a.missing {
            list = list.child(section(format!("Возможные тесты · {}", tests.len())));
            for t in tests {
                list = list.child(
                    col()
                        .flex_shrink_0()
                        .p_2()
                        .child(title(t.name.clone()))
                        .child(muted(format!("{} · {}", t.repo, t.source))),
                );
            }
        }
        view.child(right().child(header).child(list))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excluded_client_becomes_gap_and_rescan_keeps_selection() {
        let seed = || Scan {
            repos: ["client", "api"]
                .map(|name| synapse_core::Repository {
                    name: name.into(),
                    revision: "abcd".into(),
                    branch: "main".into(),
                    root: "/tmp".into(),
                    files: 1,
                })
                .into(),
            edges: vec![synapse_core::Candidate {
                kind: Kind::Grpc,
                provider: "api".into(),
                consumer: "client".into(),
                definition: "data.proto:2".into(),
                usage: "app.go:3".into(),
                name: "Call".into(),
                service: None,
                also: vec!["more.go:9".into()],
            }],
            declarations: vec![synapse_core::Declaration {
                kind: Kind::Grpc,
                provider: "api".into(),
                definition: "data.proto:2".into(),
                name: "Call".into(),
                service: None,
                registered: true,
            }],
            ..Default::default()
        };
        let mut a = Analysis::new("/tmp".into(), seed(), None);
        assert_eq!(a.findings(None, "more.go").1.len(), 1);
        a.chosen.remove("client");
        let a = Analysis::new("/tmp".into(), seed(), Some(&a));
        let (nodes, edges, list) = a.findings(None, "");
        assert_eq!(nodes.len(), 1);
        assert!(edges.is_empty());
        assert_eq!(list.len(), 1);
        assert!(list[0].reason.contains("выборки"));
    }
}
