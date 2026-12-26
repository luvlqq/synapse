use super::*;
use gpui::*;
use gpui_component::{Sizable, input::Input};
pub(super) use gpui_kit_assets::IconName as I;

pub(super) const BASE: u32 = 0x1e2127;
pub(super) const PANEL: u32 = 0x252931;
pub(super) const DIM: u32 = 0x969faf;
pub(super) const BRIGHT: u32 = 0xdce1ea;
pub(super) const LINE: u32 = 0x353a44;
pub(super) const BLUE: u32 = 0x70b5f6;
pub(super) const GREEN: u32 = 0x98c379;
pub(super) const GOLD: u32 = 0xe5c07b;
pub(super) const PURPLE: u32 = 0xc99bec;

pub(super) fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub(super) fn col() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
pub(super) fn icon(i: I, color: u32) -> Svg {
    svg()
        .path(i.path())
        .size(px(16.))
        .flex_shrink_0()
        .text_color(rgb(color))
}
pub(super) fn muted(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(DIM))
        .child(s.into())
}
pub(super) fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(BRIGHT))
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
pub(super) fn section(s: impl Into<SharedString>) -> Div {
    muted(s)
        .font_weight(FontWeight::SEMIBOLD)
        .px_2()
        .py_2()
        .flex_shrink_0()
}
pub(super) fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    cx: &Context<Synapse>,
    f: impl Fn(&mut Synapse, &mut Window, &mut Context<Synapse>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id.into())
        .role(Role::Button)
        .aria_label(label.into())
        .focusable()
        .tab_stop(true)
        .flex_shrink_0()
        .px_2()
        .gap_2()
        .h(px(29.))
        .rounded(px(4.))
        .cursor_pointer()
        .when(active, |b| b.bg(rgb(0x324760)).text_color(rgb(0xe4efff)))
        .hover(|s| s.bg(rgb(0x373e49)).text_color(rgb(0xf1f3f5)))
        .focus_visible(|s| s.border_1().border_color(rgb(BLUE)))
        .on_click(cx.listener(move |app, _, win, cx| {
            f(app, win, cx);
            cx.notify()
        }))
}
pub(super) fn action(
    id: &'static str,
    label: &'static str,
    i: I,
    cx: &Context<Synapse>,
    f: impl Fn(&mut Synapse, &mut Window, &mut Context<Synapse>) + 'static,
) -> Stateful<Div> {
    button(id, label, false, cx, f)
        .bg(rgb(0x304966))
        .text_color(rgb(0xd0e6ff))
        .child(icon(i, BLUE))
        .child(label)
}
pub(super) fn protocol(k: Kind) -> (&'static str, u32) {
    match k {
        Kind::Http => ("HTTP", GREEN),
        Kind::Grpc => ("gRPC", BLUE),
        Kind::Event => ("События", PURPLE),
        Kind::External => ("Внешние", GOLD),
    }
}
pub(super) fn body() -> Div {
    row().items_stretch().flex_1().min_h_0().overflow_hidden()
}
pub(super) fn side() -> Div {
    col()
        .w(px(245.))
        .flex_shrink_0()
        .bg(rgb(PANEL))
        .border_r_1()
        .border_color(rgb(LINE))
}
pub(super) fn right() -> Div {
    col()
        .w(px(356.))
        .flex_shrink_0()
        .bg(rgb(PANEL))
        .border_l_1()
        .border_color(rgb(LINE))
}
pub(super) fn scroll(id: impl Into<SharedString>) -> Stateful<Div> {
    col()
        .id(id.into())
        .flex_1()
        .overflow_y_scroll()
        .p_2()
        .gap_1()
}
pub(super) fn heading(text: &'static str) -> Div {
    row()
        .h(px(38.))
        .flex_shrink_0()
        .px_3()
        .border_b_1()
        .border_color(rgb(LINE))
        .child(title(text))
}

impl Synapse {
    fn searchable(&self) -> bool {
        self.pending.is_none()
            && match self.page {
                Page::Analysis => self.analysis.is_some(),
                Page::Catalog => self.catalog.is_some(),
                Page::Review => self.review.as_ref().is_some_and(|r| !r.initial()),
                _ => false,
            }
    }

    fn chrome(&self, cx: &Context<Self>) -> Div {
        let mut tabs = row()
            .flex_shrink_0()
            .h(px(36.))
            .bg(rgb(0x20232a))
            .border_b_1()
            .border_color(rgb(LINE));
        for (page, i, label) in [
            (Page::Projects, I::Folders, "Проекты"),
            (Page::Catalog, I::BookOpen, "Каталог"),
            (Page::Analysis, I::Workflow, "Анализ кода"),
            (Page::Review, I::FileText, "Редактор"),
            (Page::Changes, I::GitBranch, "Изменения"),
            (Page::Prompt, I::SquareTerminal, "Промпт"),
            (Page::Rules, I::FileText, "Правила"),
        ] {
            if self.analysis.is_none()
                && (matches!(page, Page::Prompt | Page::Rules | Page::Changes)
                    || (page == Page::Review
                        && self.review.is_none()
                        && (self.catalog.is_none() || self.example())))
            {
                continue;
            }
            let active = self.page == page;
            tabs = tabs.child(
                button(label, label, false, cx, move |s, w, c| s.switch(page, w, c))
                    .debug_selector(|| label.to_string())
                    .h_full()
                    .rounded_none()
                    .px_3()
                    .border_t_2()
                    .border_color(rgb(if active { BLUE } else { 0x20232a }))
                    .bg(rgb(if active { PANEL } else { 0x20232a }))
                    .text_color(rgb(if active { BRIGHT } else { DIM }))
                    .child(icon(i, if active { BLUE } else { DIM }))
                    .child(label),
            );
        }
        let name = match self.page {
            Page::Projects => None,
            Page::Catalog | Page::Review if self.catalog.is_some() => self
                .catalog
                .as_ref()
                .map(|c| c.shared.catalog.project.name.clone()),
            _ => self.analysis.as_ref().map(|a| basename(&a.root)),
        };
        let mut top = row()
            .h(px(40.))
            .bg(rgb(0x292d35))
            .pl(px(84.))
            .pr_2()
            .gap_1()
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move())
                    .child(icon(I::Waypoints, BLUE))
                    .min_w_0()
                    .child(title("Synapse"))
                    .when_some(name, |b, n| {
                        b.child(muted("/")).child(div().truncate().child(n))
                    }),
            );
        if self.page != Page::Review && self.searchable() {
            let searching = !self.search.read(cx).value().trim().is_empty();
            let left = self.page == Page::Analysis || self.portal.has_filters(searching);
            let right = self.page == Page::Analysis
                || self.portal.map(searching)
                || self.selected.is_some();
            top = top
                .child(
                    row()
                        .w(px(290.))
                        .gap_1()
                        .child(
                            Input::new(&self.search)
                                .small()
                                .prefix(icon(I::Search, DIM))
                                .cleanable(true),
                        )
                        .child(muted("⌘K")),
                )
                .child(div().flex_1())
                .when(left, |bar| {
                    bar.child(
                        button(
                            "left",
                            "Панель проекта",
                            false,
                            cx,
                            |s, _, _| s.hide_left = !s.hide_left,
                        )
                        .child(icon(I::PanelLeft, if self.hide_left { DIM } else { BLUE })),
                    )
                })
                .when(right, |bar| {
                    bar.child(
                        button("right", "Инспектор", false, cx, |s, _, _| {
                            s.hide_right = !s.hide_right
                        })
                        .child(icon(
                            I::PanelRight,
                            if self.hide_right { DIM } else { BLUE },
                        )),
                    )
                });
        }
        col().flex_shrink_0().child(top).child(tabs)
    }

    fn home(&self, cx: &Context<Self>) -> Div {
        let want_catalog = self.page == Page::Catalog;
        let want_scan = self.page == Page::Analysis;
        let heading = if want_catalog {
            "Открыть каталог"
        } else if want_scan {
            "Анализ исходников"
        } else {
            "Проекты"
        };
        let desc = if want_catalog {
            "Общий снимок Git, решения, влияние и проверки QA."
        } else if want_scan {
            "Локальная карта вызовов и внешних зависимостей по коду."
        } else {
            "Найдите сервис, его владельца и зависимые системы. Данные остаются на вашем Mac."
        };
        let mut page = col()
            .flex_shrink_0()
            .w_full()
            .max_w(px(952.))
            .px_8()
            .py_8()
            .gap_2()
            .child(
                row()
                    .gap_3()
                    .mb_1()
                    .child(
                        svg()
                            .path(I::Waypoints.path())
                            .size(px(35.))
                            .text_color(rgb(BLUE)),
                    )
                    .child(title(heading).text_size(px(26.))),
            )
            .child(div().text_color(rgb(DIM)).mb_4().child(desc));
        if want_catalog && let Some(a) = &self.analysis {
            page=page.child(muted(format!("Выберите каталог для анализа «{}». Для другого проекта откройте вкладку «Проекты».",basename(&a.root))).mb_3());
        } else if want_scan
            && !self.example()
            && let Some(c) = &self.catalog
        {
            page = page.child(
                muted(format!(
                    "Анализ для каталога «{}». Для другого проекта откройте вкладку «Проекты».",
                    c.shared.catalog.project.name
                ))
                .mb_3(),
            );
        }
        if let Some(path) = &self.pending {
            return row().flex_1().justify_center().child(
                col()
                    .w(px(510.))
                    .gap_3()
                    .child(title("Подключить каталог").text_size(px(22.)))
                    .child(muted(path.display().to_string()))
                    .child("Основная ветка")
                    .child(Input::new(&self.branch))
                    .child(
                        row()
                            .gap_3()
                            .child(action(
                                "confirm",
                                "Открыть каталог",
                                I::FolderOpen,
                                cx,
                                |s, _, cx| s.connect_pending(cx),
                            ))
                            .child(
                                button("cancel", "Назад", false, cx, |s, _, _| {
                                    if !s.busy {
                                        s.pending = None;
                                        s.status.clear()
                                    }
                                })
                                .child("Назад"),
                            ),
                    ),
            );
        }
        let mut options = row().gap_3().mb_2();
        for (command, i, label, caption, key, tone) in [
            (
                Page::Catalog,
                I::BookOpen,
                "Открыть каталог",
                "Папка с catalog.yaml",
                "⌘O",
                BLUE,
            ),
            (
                Page::Review,
                I::BookPlus,
                "Новый каталог",
                "Начать с одного сервиса",
                "⌘N",
                PURPLE,
            ),
            (
                Page::Analysis,
                I::FolderSearch,
                "Анализировать код",
                "Папка с репозиториями",
                "⇧⌘O",
                GREEN,
            ),
        ] {
            if self.page != Page::Projects && self.page != command {
                continue;
            }
            options = options.child(
                button(label, label, false, cx, move |s, w, c| {
                    if command == Page::Review {
                        s.new_catalog(w, c)
                    } else {
                        s.choose(command == Page::Catalog, w, c)
                    }
                })
                .debug_selector(|| label.into())
                .flex_1()
                .h(px(74.))
                .px_4()
                .gap_3()
                .border_1()
                .border_color(rgb(0x3c4350))
                .bg(rgb(PANEL))
                .child(svg().path(i.path()).size(px(23.)).text_color(rgb(tone)))
                .child(
                    col()
                        .flex_1()
                        .gap_1()
                        .child(title(label).text_size(px(15.)))
                        .child(muted(caption)),
                )
                .child(muted(key).font_family("Menlo")),
            );
        }
        page = page.child(options);
        if self.page == Page::Projects
            && let Ok(value) = std::env::var("SYNAPSE_PORTAL_URL")
            && let Some(url) = crate::portal::team_portal_url(&value)
        {
            page = page.child(
                button(
                    "team-portal",
                    "Командный портал",
                    false,
                    cx,
                    move |_, _, cx| cx.open_url(&url),
                )
                .child(icon(I::Users, BLUE))
                .child("Командный портал")
                .child(muted(value))
                .mb_2(),
            );
        }
        if !want_catalog && !want_scan && self.pending.is_none() {
            page = page.child(
                row()
                    .gap_2()
                    .mb_2()
                    .child(muted("Открыть пример"))
                    .child(
                        button(
                            "example-booking",
                            "Пример бронирований",
                            false,
                            cx,
                            |s, w, cx| s.open_example(Snapshot::demo(), w, cx),
                        )
                        .debug_selector(|| "example-booking".into())
                        .child(icon(I::Boxes, BLUE))
                        .child("Бронирования"),
                    )
                    .child(
                        button(
                            "example-pilot",
                            "Пример Prometheus",
                            false,
                            cx,
                            |s, w, cx| s.open_example(Snapshot::pilot(), w, cx),
                        )
                        .debug_selector(|| "example-pilot".into())
                        .child(icon(I::ChartLine, PURPLE))
                        .child("Prometheus"),
                    )
                    .child(muted("Только чтение")),
            );
        }
        for star in [true, false] {
            let mut first = true;
            for (idx, item) in self.history.entries.iter().enumerate() {
                let cat = item.branch.is_some();
                if item.starred != star || (want_catalog && !cat) || (want_scan && cat) {
                    continue;
                }
                if first {
                    page = page.child(
                        row()
                            .gap_2()
                            .mt_3()
                            .pb_2()
                            .border_b_1()
                            .border_color(rgb(LINE))
                            .child(icon(
                                if star { I::Star } else { I::FolderClock },
                                if star { GOLD } else { DIM },
                            ))
                            .child(title(if star {
                                "Избранное"
                            } else {
                                "Недавние"
                            })),
                    );
                    first = false;
                }
                let op = if star {
                    "Убрать из избранного"
                } else {
                    "В избранное"
                };
                let label = if let Some(b) = &item.branch {
                    if item.sources.is_some() {
                        format!("Каталог + код · {b}")
                    } else {
                        format!("Каталог · {b}")
                    }
                } else {
                    "Анализ кода".into()
                };
                let path = item.root.display().to_string();
                let root = item.root.clone();
                let branch = item.branch.clone();
                let name = item.name.clone();
                page = page.child(
                    row()
                        .h(px(54.))
                        .flex_shrink_0()
                        .gap_1()
                        .child(
                            button(
                                format!("open-{idx}"),
                                format!("{name} · {label}"),
                                false,
                                cx,
                                move |s, w, c| {
                                    if !s.can_leave() {
                                        return;
                                    }
                                    if let Some(branch) = &branch {
                                        s.connect(root.clone(), branch.clone(), c)
                                    } else {
                                        s.open_sources(root.clone(), w, c)
                                    }
                                },
                            )
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap_3()
                            .child(icon(
                                if cat { I::BookOpen } else { I::FolderCode },
                                if cat { BLUE } else { GREEN },
                            ))
                            .child(
                                col()
                                    .flex_1()
                                    .child(title(name.clone()).truncate().text_size(px(15.)))
                                    .child(muted(path).truncate()),
                            )
                            .child(muted(label).text_color(rgb(if cat { BLUE } else { GREEN }))),
                        )
                        .child(
                            button(
                                format!("star-{idx}"),
                                format!("{op} · {name}"),
                                false,
                                cx,
                                move |s, _, _| {
                                    if let Err(e) = s.history.star(idx) {
                                        s.status = e
                                    }
                                },
                            )
                            .child(icon(
                                if star { I::StarFill } else { I::Star },
                                if star { GOLD } else { DIM },
                            )),
                        )
                        .child(
                            button(
                                format!("forget-{idx}"),
                                format!("Убрать из истории · {name}"),
                                false,
                                cx,
                                move |s, _, _| {
                                    if let Err(e) = s.history.forget(idx) {
                                        s.status = e
                                    }
                                },
                            )
                            .child(icon(I::X, DIM)),
                        ),
                );
            }
        }
        row()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .justify_center()
            .child(
                col()
                    .id("home")
                    .w_full()
                    .items_center()
                    .overflow_y_scroll()
                    .pt(px(38.))
                    .child(page),
            )
    }
}

impl Render for Synapse {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Projects => self.home(cx),
            Page::Catalog if self.catalog.is_some() => self.library(win, cx),
            Page::Catalog => self.home(cx),
            Page::Review => self.review_page(cx),
            _ if self.analysis.is_none() => self.home(cx),
            Page::Changes => self.changes_page(win, cx),
            _ => self.analysis_page(cx),
        };
        let mut info = row()
            .h(px(26.))
            .px_3()
            .gap_2()
            .flex_shrink_0()
            .bg(rgb(0x282c34))
            .border_t_1()
            .border_color(rgb(LINE))
            .text_size(px(12.));
        let mut alert = self.status.clone();
        if self.page == Page::Catalog
            && let Some(c) = &self.catalog
        {
            let snap = c.visible();
            if self.example() {
                info = info
                    .child(icon(I::BookOpen, BLUE))
                    .child("Пример · только чтение")
                    .child(muted(snap.warnings.join(" ")).truncate());
            } else {
                info = info
                    .child(icon(I::GitBranch, BLUE))
                    .child(c.branch.clone())
                    .child(muted(if c.shared.draft {
                        "Нет коммита".into()
                    } else {
                        format!(
                            "{}  ·  {}",
                            snap.version.chars().take(8).collect::<String>(),
                            snap.date.chars().take(10).collect::<String>()
                        )
                    }))
                    .child(if snap.draft {
                        "Черновик"
                    } else {
                        "Локальный снимок"
                    });
                if snap.warnings.len() > 1 {
                    alert.push_str("  ");
                    alert.push_str(&snap.warnings[1..].join(" "))
                }
            }
        } else if matches!(self.page, Page::Analysis | Page::Prompt | Page::Rules)
            && let Some(a) = &self.analysis
        {
            info = info
                .child(icon(I::FolderCode, BLUE))
                .child(basename(&a.root))
                .child(muted("Предварительная карта · изменения не публикуются"));
            if alert.is_empty() {
                alert = a.scan.warnings.join(" ")
            }
        } else {
            info = info
                .child(icon(I::FolderOpen, DIM))
                .child("Локальная рабочая область")
        }
        let mut view = col()
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(BASE))
            .text_color(rgb(0xbfc6d1))
            .text_size(px(14.))
            .on_action(cx.listener(|s, _: &Quit, _, cx| {
                if s.can_leave() {
                    cx.quit()
                } else {
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &Projects, w, cx| {
                s.switch(Page::Projects, w, cx);
                cx.notify()
            }))
            .on_action(cx.listener(|s, _: &NewCatalog, w, cx| s.new_catalog(w, cx)))
            .on_action(cx.listener(|s, _: &OpenCatalog, w, cx| s.choose(true, w, cx)))
            .on_action(cx.listener(|s, _: &OpenSources, w, cx| s.choose(false, w, cx)))
            .on_action(cx.listener(|s, _: &Search, w, cx| {
                if s.searchable() {
                    s.search.update(cx, |field, cx| field.focus(w, cx))
                }
            }))
            .child(self.chrome(cx))
            .child(page);
        if !alert.is_empty() {
            view = view.child(
                row()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .bg(rgb(0x373439))
                    .text_color(rgb(GOLD))
                    .child(icon(I::Info, GOLD))
                    .child(div().flex_1().child(alert))
                    .when(!self.status.is_empty() && !self.busy, |b| {
                        b.child(
                            button(
                                "dismiss",
                                "Скрыть сообщение",
                                false,
                                cx,
                                |s, _, _| s.status.clear(),
                            )
                            .child(icon(I::X, DIM)),
                        )
                    }),
            );
        }
        view.child(
            info.child(div().flex_1())
                .child(muted(concat!("Synapse   ", env!("CARGO_PKG_VERSION")))),
        )
    }
}
