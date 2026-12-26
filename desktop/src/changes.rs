use super::{Synapse, ui::*};
use gpui::{AppContext, ClipboardItem, Context, Div, Entity, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use synapse_core::changes::{Report, compare};

pub(super) struct Changes {
    repo: String,
    before: Entity<InputState>,
    after: Entity<InputState>,
    report: Option<Report>,
    preview: bool,
}

impl Changes {
    fn new(repo: String, window: &mut Window, cx: &mut Context<Synapse>) -> Self {
        let mut field = |value: &'static str| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
            cx.subscribe(&input, |s, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => s.run_compare(cx),
                InputEvent::Change => {
                    if let Some(state) = &mut s.changes {
                        state.report = None;
                        state.preview = false;
                        if !s.busy {
                            s.status.clear();
                        }
                        cx.notify();
                    }
                }
                _ => {}
            })
            .detach();
            input
        };
        Self {
            repo,
            before: field("HEAD~1"),
            after: field("HEAD"),
            report: None,
            preview: false,
        }
    }
}

impl Synapse {
    fn run_compare(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(a), Some(state)) = (&self.analysis, &mut self.changes) else {
            return;
        };
        let Some(repo) = a
            .scan
            .repos
            .iter()
            .find(|r| r.name == state.repo && a.chosen.contains(&r.name))
        else {
            return;
        };
        let root = repo.root.clone();
        let name = repo.name.clone();
        let before = state.before.read(cx).value();
        let after = state.after.read(cx).value();
        let shared = self
            .catalog
            .as_ref()
            .map(|c| &c.shared)
            .filter(|s| !s.draft)
            .cloned();
        state.report = None;
        state.preview = false;
        self.busy = true;
        self.status = "Сравниваю коммиты…".into();
        cx.notify();
        let task = cx.background_spawn({
            let before = before.clone();
            let after = after.clone();
            async move { compare(&root, &name, &before, &after, shared.as_ref()) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.status.clear();
                if let Some(state) = &mut s.changes
                    && state.before.read(cx).value() == before
                    && state.after.read(cx).value() == after
                {
                    match result {
                        Ok(report) => state.report = Some(report),
                        Err(e) => s.status = e,
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn changes_page(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Div {
        let a = self.analysis.as_ref().unwrap();
        let Some(first) = a.chosen.first() else {
            return body().child(muted("Выберите репозиторий на вкладке анализа кода.").p_4());
        };
        let state = self
            .changes
            .get_or_insert_with(|| Changes::new(first.clone(), win, cx));
        let mut repos = scroll("change-repos");
        for name in &a.chosen {
            let pick = name.clone();
            repos = repos.child(
                button(
                    format!("compare-{name}"),
                    name.clone(),
                    state.repo == *name,
                    cx,
                    move |s, _, _| {
                        if !s.busy
                            && let Some(state) = &mut s.changes
                            && state.repo != pick
                        {
                            state.repo.clone_from(&pick);
                            state.report = None;
                            state.preview = false;
                            s.status.clear();
                        }
                    },
                )
                .child(icon(I::FolderGit, DIM))
                .child(div().truncate().child(name.clone())),
            );
        }
        let mut form = col().flex_shrink_0().gap_2().p_3();
        for (label, field) in [
            ("Базовая версия", &state.before),
            ("Новая версия", &state.after),
        ] {
            form = form
                .child(muted(label))
                .child(Input::new(field).aria_label(label).small());
        }
        let sidebar = side()
            .w(px(264.))
            .child(heading("Локальные версии Git"))
            .child(
                form.child(
                    action(
                        "compare",
                        "Сравнить",
                        I::Workflow,
                        cx,
                        |s, _, cx| s.run_compare(cx),
                    )
                    .debug_selector(|| "compare-refs".to_string()),
                )
                .child(muted(
                    "Ветка, тег, SHA или локальная ссылка, например refs/merge-requests/12/head.",
                )),
            )
            .child(section("Репозиторий"))
            .child(repos);
        let view = body().child(sidebar);
        let Some(report) = &state.report else {
            return view.child(col().p_5().gap_3()
                .child(title(format!("Изменения · {}", state.repo)))
                .child(if self.busy {"Читаю локальные коммиты…"} else {"Выберите две версии для сравнения."})
                .child(muted("Synapse сравнит объявления gRPC, HTTP и событий. Рабочие файлы и черновики в отчёт не попадут."))
                .child(muted(if self.catalog.as_ref().is_some_and(|c| !c.shared.draft) {
                    "Потребители и проверки QA появятся для контрактов из общего снимка."
                } else {
                    "Подключите общий каталог для поиска потребителей и проверок QA."
                }))
                .child(div().text_color(rgb(GOLD)).child(self.status.clone())));
        };
        let risks = report.changes.iter().filter(|c| c.risk).count();
        let mut content=col().flex_1().child(
            row().flex_shrink_0().p_3().gap_2()
                .child(title(format!("{} · {} → {}",state.repo,&report.from[..8],&report.to[..8])).flex_1().truncate())
                .child(button("diff","Контракты",!state.preview,cx,|s,_,_|s.changes.as_mut().unwrap().preview=false).child("Контракты"))
                .child(button("qa","Отчёт QA",state.preview,cx,|s,_,_|s.changes.as_mut().unwrap().preview=true).child("Отчёт QA"))
                .child(action("copy-diff","Скопировать Markdown",I::Copy,cx,|s,_,cx| {
                    if let Some(report)=s.changes.as_ref().and_then(|state|state.report.as_ref()) {
                        cx.write_to_clipboard(ClipboardItem::new_string(report.markdown.clone()));
                        s.status="Отчёт QA скопирован".into()
                    }
                }).debug_selector(||"copy-changes".to_string())))
            .child(muted(format!("Файлов · {}     Пропущено или не распознано · {}     Изменений · {}     Рисков · {risks}",report.files,report.skipped,report.changes.len())).px_3().pb_2());
        if state.preview {
            let md = scroll("qa-report")
                .p_3()
                .font_family("Menlo")
                .text_size(px(13.))
                .children(
                    report
                        .markdown
                        .lines()
                        .map(|line| div().flex_shrink_0().child(line.to_owned())),
                );
            return view.child(content.child(md));
        }
        content = content.child(
            muted(
                "Возможные нарушения совместимости требуют проверки. Статический анализ неполный.",
            )
            .px_3()
            .pb_2(),
        );
        let mut list = scroll("diff-list");
        if report.changes.is_empty() {
            list = list.child(
                title(if report.files == 0 {
                    "Снимки совпадают"
                } else {
                    "Изменений в распознанных объявлениях не найдено"
                })
                .p_2(),
            )
        }
        for change in &report.changes {
            let (label, color) = if change.risk {
                ("Риск", GOLD)
            } else {
                ("Новое", GREEN)
            };
            let mut item = col()
                .flex_shrink_0()
                .p_3()
                .gap_1()
                .bg(rgb(PANEL))
                .child(
                    row()
                        .gap_3()
                        .child(div().text_color(rgb(color)).child(label))
                        .child(title(change.name.clone())),
                )
                .child(change.reason.clone())
                .child(muted(change.path.clone()));
            if change.contracts.is_empty() {
                item = item.child(muted("Нет соответствия в общем каталоге"));
            } else if let Some(c) = &self.catalog {
                for id in &change.contracts {
                    if let Ok(impact) = c.shared.catalog.impact(id) {
                        let consumers = impact
                            .direct
                            .iter()
                            .map(|a| format!("{} ({})", a.service.name, a.service.owner))
                            .collect::<Vec<_>>()
                            .join(", ");
                        item = item.child(div().text_color(rgb(BLUE)).child(
                            if consumers.is_empty() {
                                format!("{} · нет данных о потребителях", impact.contract.name)
                            } else {
                                format!("{} → {consumers}", impact.contract.name)
                            },
                        ));
                    }
                }
            }
            list = list.child(item);
        }
        view.child(content.child(list))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Analysis, History, Page, Synapse};
    use gpui::AppContext;
    use gpui_component::Root;
    use synapse_core::{Repository, Scan};

    #[gpui::test]
    fn comparing_local_refs_shows_report_and_invalidates_it_on_edit(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .current_dir(dir.path())
                    .args([
                        "-c",
                        "user.name=Test",
                        "-c",
                        "user.email=test@example.invalid",
                        "-c",
                        "commit.gpgSign=false",
                        "-c",
                        "core.hooksPath=/dev/null"
                    ])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        git(&["init", "-q", "-b", "main"]);
        for source in [
            "message Item { string id = 1; }",
            "message Item { int64 id = 1; }",
        ] {
            std::fs::write(dir.path().join("item.proto"), source).unwrap();
            git(&["add", "item.proto"]);
            git(&["commit", "-qm", "fixture"]);
        }
        let mut app = None;
        let (_, cx) = cx.add_window_view(|win, cx| {
            let view = cx.new(|cx| Synapse::new(History::default(), win, cx));
            app = Some(view.clone());
            Root::new(view, win, cx)
        });
        let app = app.unwrap();
        app.update(cx, |v, cx| {
            v.analysis = Some(Analysis::new(
                dir.path().into(),
                Scan {
                    repos: vec![Repository {
                        name: "api".into(),
                        root: dir.path().to_owned(),
                        branch: "main".into(),
                        revision: "01234567".into(),
                        files: 1,
                    }],
                    ..Default::default()
                },
                None,
            ));
            v.page = Page::Changes;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let pos = cx.debug_bounds("compare-refs").unwrap().center();
        cx.simulate_click(pos, Default::default());
        cx.run_until_parked();
        let field = app.read_with(cx, |v, _| {
            let state = v.changes.as_ref().unwrap();
            assert!(state.report.as_ref().unwrap().changes[0].risk);
            state.before.clone()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let pos = cx.debug_bounds("copy-changes").unwrap().center();
        cx.simulate_click(pos, Default::default());
        cx.update(|window, cx| {
            assert!(
                cx.read_from_clipboard()
                    .unwrap()
                    .text()
                    .unwrap()
                    .contains("Item.id")
            );
            field.update(cx, |f, cx| f.focus(window, cx));
        });
        cx.simulate_input("main");
        app.read_with(cx, |v, _| {
            assert!(v.changes.as_ref().unwrap().report.is_none())
        });
    }
}
