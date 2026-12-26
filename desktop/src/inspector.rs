use crate::{Opened, Synapse, portal::lifecycle};
use gpui::{
    AnyElement, ClipboardItem, Context, Div, Entity, Role, Stateful, Window, div, prelude::*, px,
    rgb,
};
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use synapse_core::{Catalog, Contract, Decision, Kind, QualityIssue};

const TEXT: u32 = 0xd7dce5;
const MUTED: u32 = 0x9ca5b5;
const ACCENT: u32 = 0x61afef;
const LINE: u32 = 0x343944;
const ALERT: u32 = 0xe5c07b;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    #[default]
    Overview,
    Impact,
    Decisions,
    Qa,
}

#[derive(Default)]
pub(crate) struct Inspector {
    pub(super) issue: Option<usize>,
    tab: Tab,
    form: Option<Form>,
}

impl Inspector {
    pub(super) fn focus_issue(&mut self, index: usize, qa: bool) {
        self.issue = Some(index);
        self.tab = if qa { Tab::Qa } else { Tab::Overview };
    }

    pub(crate) fn editing(&self) -> bool {
        self.form.is_some()
    }
}

fn related_contracts<'a>(c: &'a Catalog, id: &str) -> Vec<&'a Contract> {
    c.contracts
        .iter()
        .filter(|k| {
            k.provider == id
                || c.links
                    .iter()
                    .any(|l| l.consumer == id && l.contract == k.id)
        })
        .collect()
}

fn related_decisions<'a>(c: &'a Catalog, id: &str) -> Vec<&'a Decision> {
    let mut objects = vec![id];
    if let Some(k) = c.contracts.iter().find(|k| k.id == id) {
        objects.push(&k.provider);
        objects.extend(
            c.links
                .iter()
                .filter(|l| l.contract == id)
                .map(|l| l.consumer.as_str()),
        );
    } else {
        objects.extend(related_contracts(c, id).iter().map(|k| k.id.as_str()));
    }
    c.decisions
        .iter()
        .filter(|d| {
            id == "*" || id == d.id || d.objects.iter().any(|o| objects.contains(&o.as_str()))
        })
        .collect()
}

fn column() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(5.))
        .w_full()
        .min_w_0()
}

fn muted(text: impl Into<String>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn heading(text: impl Into<String>) -> Div {
    div()
        .mt(px(8.))
        .pb(px(5.))
        .border_b_1()
        .border_color(rgb(LINE))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(TEXT))
        .child(text.into())
}

fn warning(text: impl Into<String>) -> Div {
    div().text_color(rgb(ALERT)).child(text.into())
}

fn button(id: impl Into<gpui::ElementId>, label: impl Into<String>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .flex_none()
        .cursor_pointer()
        .rounded(px(4.))
        .py(px(3.))
        .px(px(5.))
        .text_color(rgb(ACCENT))
        .hover(|s| s.bg(rgb(0x333a46)))
        .focus_visible(|s| s.bg(rgb(0x344962)))
        .child(label)
}

fn action(label: &'static str) -> Stateful<Div> {
    button(label, label)
        .py(px(6.))
        .text_center()
        .bg(rgb(0x2d455e))
        .text_color(rgb(0xb7dcff))
}

fn source(label: &'static str, url: &str) -> Stateful<Div> {
    let url = url.to_owned();
    if let Some(local) = url.strip_prefix("repo://") {
        return button(label, format!("{label} · {local}"))
            .aria_description("Скопировать локальную ссылку")
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
            });
    }
    button(label, format!("{label}  ↗"))
        .debug_selector(|| format!("source-{label}"))
        .role(Role::Link)
        .aria_description(url.clone())
        .on_click(move |_, _, cx| cx.open_url(&url))
}

fn name<'a>(c: &'a Catalog, id: &'a str) -> &'a str {
    c.services
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.name.as_str())
        .or_else(|| {
            c.contracts
                .iter()
                .find(|k| k.id == id)
                .map(|k| k.name.as_str())
        })
        .unwrap_or(id)
}

fn jump(id: &str, title: &str, tab: Tab, cx: &Context<Synapse>) -> Stateful<Div> {
    let id = id.to_owned();
    button(format!("object-{id}"), format!("{title}  ›")).on_click(cx.listener(
        move |app, _, _, cx| {
            app.select(Some(id.clone()));
            app.inspector.tab = tab;
            cx.notify();
        },
    ))
}

fn service_info(
    c: &Catalog,
    service: &synapse_core::Service,
    issues: &[QualityIssue],
    tab: Tab,
    cx: &Context<Synapse>,
) -> Div {
    let id = &service.id;
    let overview = tab == Tab::Overview;
    let mut body = column();
    if overview {
        body = body
            .child(service.purpose.clone())
            .child(muted("Ответственный"))
            .child(service.owner.clone())
            .when_some(service.system.as_ref(), |b, system| {
                b.child(muted(format!("Система · {system}")))
            })
            .child(muted(format!(
                "Жизненный цикл · {}",
                lifecycle(service.lifecycle.as_deref())
            )))
            .child(muted(format!("ID · {id}")))
            .child(source("Репозиторий", &service.repo))
            .when_some(service.docs.as_deref(), |b, url| {
                b.child(source("Документация", url))
            })
            .when_some(service.runbook.as_deref(), |b, url| {
                b.child(source("Инструкция для дежурного", url))
            })
            .child(heading("Качество описания"));
        let mut gaps = issues
            .iter()
            .filter(|issue| issue.service == *id)
            .peekable();
        if gaps.peek().is_none() {
            body = body.child(muted("Пробелов по правилам каталога нет."));
        }
        for (i, issue) in gaps.enumerate() {
            let mut item = column().id(("issue", i)).child(warning(issue.rule.label()));
            if let Some(contract) = &issue.contract {
                let tab = if issue.consumer.is_some() {
                    Tab::Qa
                } else {
                    Tab::Overview
                };
                item = item.child(
                    jump(contract, name(c, contract), tab, cx)
                        .debug_selector(|| format!("issue-{contract}")),
                );
            }
            body = body.child(item);
        }
        body = body.child(heading("Контракты"));
    } else {
        body = body.child(muted("Выберите контракт для анализа"));
    }
    let related = related_contracts(c, id);
    if related.is_empty() {
        body = body.child(muted("Контракты не описаны."));
    }
    for k in related {
        let role = if k.provider == *id {
            "Поставщик"
        } else {
            "Потребитель"
        };
        body = body
            .child(muted(format!("{role} · {}", protocol(k.kind))))
            .child(jump(&k.id, &k.name, tab, cx));
    }
    if overview {
        for incoming in [true, false] {
            body = body.child(heading(if incoming {
                "Входящие связи"
            } else {
                "Исходящие связи"
            }));
            let mut found = false;
            for (i, l) in c.links.iter().enumerate() {
                let Some(k) = c.contracts.iter().find(|k| k.id == l.contract) else {
                    continue;
                };
                let (from, to) = if k.kind == Kind::Event {
                    (&k.provider, &l.consumer)
                } else {
                    (&l.consumer, &k.provider)
                };
                if (if incoming { to } else { from }) != id {
                    continue;
                }
                found = true;
                let peer = if incoming { from } else { to };
                body = body.child(
                    column()
                        .id((if incoming { "in" } else { "out" }, i))
                        .child(jump(peer, name(c, peer), Tab::Overview, cx))
                        .child(jump(&k.id, &k.name, tab, cx).text_size(px(12.))),
                );
            }
            if !found {
                body = body.child(muted("Нет записей."))
            }
        }
    }
    body
}

fn protocol(kind: Kind) -> &'static str {
    match kind {
        Kind::Event => "Событие",
        Kind::Http => "HTTP",
        Kind::Grpc => "gRPC",
        Kind::External => "Внешняя система",
    }
}

fn contract_info(c: &Catalog, k: &Contract, cx: &Context<Synapse>) -> Div {
    let mut body = column()
        .child(muted("Поставщик"))
        .child(jump(&k.provider, name(c, &k.provider), Tab::Overview, cx))
        .child(source("Определение контракта", &k.source))
        .child(muted(format!("ID · {}", k.id)))
        .child(match &k.schema {
            Some(s) => div().child(format!("Версия схемы · {s}")),
            None => warning("Версия схемы не указана"),
        })
        .child(heading(if k.kind == Kind::Event {
            "Подписчики"
        } else {
            "Клиенты"
        }));
    let mut found = false;
    for l in c.links.iter().filter(|l| l.contract == k.id) {
        found = true;
        let s = c
            .services
            .iter()
            .find(|s| s.id == l.consumer)
            .expect("validated service");
        body = body.child(
            column()
                .id(format!("usage-{}", l.consumer))
                .child(jump(&s.id, &s.name, Tab::Overview, cx))
                .child(muted(&s.owner))
                .child(source("Место использования", &l.source))
                .child(muted(format!("Проверено {}", l.verified))),
        );
    }
    if !found {
        body = body.child(warning("В каталоге нет данных о потребителях"));
    }
    body = body.child(heading("Решения"));
    let history = related_decisions(c, &k.id);
    if history.is_empty() {
        body = body.child(muted("Решения не описаны."));
    }
    for d in history {
        body = body
            .child(jump(&d.id, &d.title, Tab::Decisions, cx))
            .child(muted(&d.status));
    }
    body
}

fn impact(c: &Catalog, id: &str, qa: bool, cx: &Context<Synapse>) -> Div {
    let mut body = column();
    if qa {
        let id = id.to_owned();
        body = body
            .child(
                action("Скопировать в Markdown").on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(opened) = &app.catalog {
                        app.status = match opened.shared.markdown(&id) {
                            Ok(text) => {
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                                "Отчёт QA скопирован".into()
                            }
                            Err(err) => format!("Экспорт общего снимка · {err}"),
                        };
                        cx.notify();
                    }
                })),
            )
            .child(muted("В отчёт войдут только данные общего снимка."));
    }
    let impact = match c.impact(id) {
        Ok(i) => i,
        Err(e) => return body.child(warning(e)),
    };
    body = body.children(impact.gaps.into_iter().map(warning));
    for (title, affected) in [
        ("Прямые потребители", impact.direct),
        ("Возможное косвенное влияние", impact.indirect),
    ] {
        body = body.child(heading(format!("{title} · {}", affected.len())));
        for a in affected {
            body = body
                .child(jump(&a.service.id, &a.service.name, Tab::Overview, cx))
                .child(muted(a.service.owner));
            for route in a.routes {
                let mut row = column()
                    .id(format!("route-{}-{}", a.service.id, route.link.contract))
                    .child(
                        route
                            .path
                            .iter()
                            .map(|id| name(c, id))
                            .collect::<Vec<_>>()
                            .join(" → "),
                    )
                    .child(muted(route.reason))
                    .child(source("Место использования", &route.link.source));
                if qa {
                    for (i, q) in route.checks.into_iter().enumerate() {
                        let mut check = column()
                            .id(("check", i))
                            .pl(px(10.))
                            .border_l_2()
                            .border_color(rgb(0x98c379))
                            .child(muted("Условие"))
                            .child(q.given)
                            .child(muted("Действие"))
                            .child(q.action)
                            .child(muted("Ожидается"))
                            .child(q.expected);
                        if let Some(url) = q.test {
                            check = check.child(source("Автотест", &url));
                        }
                        row = row.child(check);
                    }
                }
                body = body.child(row.children(route.gaps.into_iter().map(warning)));
            }
        }
    }
    body
}

fn decisions(opened: &Opened, id: &str, cx: &Context<Synapse>) -> Div {
    let s = opened.visible();
    let c = &s.catalog;
    let history = related_decisions(c, id);
    let mut body = column();
    if opened.project.is_some() {
        let initial = c
            .services
            .iter()
            .map(|s| &s.id)
            .chain(c.contracts.iter().map(|k| &k.id))
            .find(|x| *x == id)
            .cloned();
        body = body.child(
            action("+  Добавить решение")
                .debug_selector(|| "add-decision".into())
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.inspector.form = Some(Form::new(initial.clone(), window, cx));
                    cx.notify();
                })),
        );
    }
    if history.is_empty() {
        body = body.child(muted("Решения не описаны."));
    }
    for d in history {
        let mut row = column()
            .id(format!("decision-{}", d.id))
            .child(heading(&d.title))
            .child(muted(format!("{} · {}", d.date, d.author)))
            .child(muted(format!(
                "{}{} · {}",
                if s.draft { "Черновик · " } else { "" },
                d.status,
                d.id
            )))
            .child(muted("Причина"))
            .child(d.reason.clone())
            .child(muted("Решение"))
            .child(d.decision.clone())
            .children(
                d.objects
                    .iter()
                    .map(|o| jump(o, name(c, o), Tab::Overview, cx)),
            )
            .child(source("PR или задача", &d.source));
        if let Some(other) = &d.replacement {
            row = row.child(jump(
                other,
                &format!("Заменено на {other}"),
                Tab::Decisions,
                cx,
            ));
        }
        body = body.child(row);
    }
    body
}

struct Form {
    id: Entity<InputState>,
    title: Entity<InputState>,
    reason: Entity<TextareaState>,
    decision: Entity<TextareaState>,
    author: Entity<InputState>,
    date: Entity<InputState>,
    source: Entity<InputState>,
    objects: Vec<String>,
    accepted: bool,
    preview: Option<(Decision, String)>,
    error: Option<String>,
}

impl Form {
    fn new(initial: Option<String>, window: &mut Window, cx: &mut Context<Synapse>) -> Self {
        Self {
            id: cx.new(|cx| InputState::new(window, cx).placeholder("cancel-v2")),
            title: cx.new(|cx| InputState::new(window, cx)),
            reason: cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6)),
            decision: cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6)),
            author: cx.new(|cx| InputState::new(window, cx)),
            date: cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(chrono::Local::now().date_naive().to_string())
            }),
            source: cx.new(|cx| InputState::new(window, cx).placeholder("https://")),
            objects: initial.into_iter().collect(),
            accepted: false,
            preview: None,
            error: None,
        }
    }

    fn draft(&self, cx: &Context<Synapse>) -> Decision {
        Decision {
            id: self.id.read(cx).value().trim().into(),
            title: self.title.read(cx).value().trim().into(),
            reason: self.reason.read(cx).value().trim().into(),
            decision: self.decision.read(cx).value().trim().into(),
            author: self.author.read(cx).value().trim().into(),
            date: self.date.read(cx).value().trim().into(),
            source: self.source.read(cx).value().trim().into(),
            status: if self.accepted {
                "принято"
            } else {
                "предложено"
            }
            .into(),
            objects: self.objects.clone(),
            replacement: None,
        }
    }
    fn render(&self, c: &Catalog, cx: &Context<Synapse>) -> Div {
        let mut body = column();
        if let Some((_, markdown)) = &self.preview {
            body = body
                .child(
                    div()
                        .font_family("Menlo")
                        .text_size(px(12.))
                        .child(markdown.clone()),
                )
                .child(button("edit-decision", "Изменить").on_click(cx.listener(
                    |app, _, _, cx| {
                        if let Some(form) = &mut app.inspector.form {
                            form.preview = None;
                            form.error = None;
                            cx.notify();
                        }
                    },
                )));
        } else {
            for (label, state) in [
                ("ID файла", &self.id),
                ("Заголовок", &self.title),
                ("Автор", &self.author),
                ("Дата · ГГГГ-ММ-ДД", &self.date),
                ("Ссылка на PR или задачу", &self.source),
            ] {
                body = body
                    .child(muted(label))
                    .child(Input::new(state).aria_label(label));
            }
            for (label, state) in [("Причина", &self.reason), ("Решение", &self.decision)]
            {
                body = body
                    .child(muted(label))
                    .child(Textarea::new(state).aria_label(label));
            }
            body = body
                .child(muted("Статус"))
                .child(
                    button(
                        "status",
                        if self.accepted {
                            "✓ Принято"
                        } else {
                            "Предложено · отметить как принято"
                        },
                    )
                    .role(Role::CheckBox)
                    .aria_label("Принято")
                    .aria_toggled(self.accepted.into())
                    .on_click(cx.listener(|app, _, _, cx| {
                        if let Some(form) = &mut app.inspector.form {
                            form.accepted = !form.accepted;
                            cx.notify();
                        }
                    })),
                )
                .child(muted("Затронутые объекты"));
            for (id, name) in c
                .services
                .iter()
                .map(|s| (&s.id, &s.name))
                .chain(c.contracts.iter().map(|k| (&k.id, &k.name)))
            {
                let checked = self.objects.contains(id);
                let id = id.clone();
                body = body.child(
                    button(
                        format!("attach-{id}"),
                        format!("{}  {name}", if checked { "✓" } else { "○" }),
                    )
                    .role(Role::CheckBox)
                    .aria_toggled(checked.into())
                    .text_color(rgb(if checked { ACCENT } else { MUTED }))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(form) = &mut app.inspector.form {
                            if checked {
                                form.objects.retain(|o| o != &id);
                            } else {
                                form.objects.push(id.clone());
                            }
                            cx.notify();
                        }
                    })),
                );
            }
        }
        body = body.child(muted(
            "Файл сохранится в рабочей копии. Опубликуйте его через Git после ревью.",
        ));
        if let Some(error) = &self.error {
            body = body.child(warning(error));
        }
        let save = self.preview.is_some();
        body.child(
            action(if save {
                "Сохранить Markdown"
            } else {
                "Проверить содержимое"
            })
            .on_click(cx.listener(move |app, _, _, cx| {
                let (Some(form), Some(opened)) = (&mut app.inspector.form, &app.catalog) else {
                    return;
                };
                if let Some((decision, _)) = &form.preview {
                    match opened.project().and_then(|project| project.save(decision)) {
                        Ok(()) => {
                            app.inspector.form = None;
                            app.reload(true, cx);
                        }
                        Err(e) => form.error = Some(e),
                    }
                } else {
                    let draft = form.draft(cx);
                    match opened.project().and_then(|project| project.preview(&draft)) {
                        Ok(markdown) => {
                            form.preview = Some((draft, markdown));
                            form.error = None;
                        }
                        Err(e) => form.error = Some(e),
                    }
                }
                cx.notify();
            })),
        )
    }
}

fn project_details(c: &Catalog, cx: &Context<Synapse>) -> Div {
    let mut body = column()
        .child(muted(
            "Выберите сервис или связь на карте, чтобы открыть подробности.",
        ))
        .child(heading("Состав каталога"));
    for (label, count) in [
        ("Сервисы", c.services.len()),
        ("Контракты", c.contracts.len()),
        ("Связи", c.links.len()),
        ("Проверки QA", c.checks.len()),
        ("Решения", c.decisions.len()),
    ] {
        body = body.child(
            div()
                .flex()
                .justify_between()
                .py(px(3.))
                .child(label)
                .child(
                    div()
                        .text_color(rgb(TEXT))
                        .font_family("Menlo")
                        .child(count.to_string()),
                ),
        );
    }
    body.child(jump("*", "Все решения", Tab::Decisions, cx))
}

impl Synapse {
    pub(crate) fn inspector(
        &self,
        issues: &[QualityIssue],
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(opened) = &self.catalog else {
            return div().into_any_element();
        };
        let snapshot = opened.visible();
        let c = &snapshot.catalog;
        let id = self.selected.as_deref().unwrap_or("");
        let service = c.services.iter().find(|s| s.id == id);
        let contract = c.contracts.iter().find(|k| k.id == id);
        let form = self.inspector.form.as_ref();
        let tab = self.inspector.tab;
        let (kind, title) = if let Some(f) = form {
            (
                "Решения",
                if f.preview.is_some() {
                    "Проверить Markdown"
                } else {
                    "Новое решение"
                },
            )
        } else if let Some(s) = service {
            ("Сервис", s.name.as_str())
        } else if let Some(k) = contract {
            (protocol(k.kind), k.name.as_str())
        } else if id.is_empty() {
            ("Проект", c.project.name.as_str())
        } else {
            ("Каталог", "Решения")
        };
        let mut header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .p(px(14.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(muted(kind))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .text_size(px(16.))
                            .child(title.to_owned()),
                    ),
            );
        let tabs = form.is_none() && (service.is_some() || contract.is_some());
        if tabs && tab == Tab::Overview && opened.project.is_some() {
            let id = id.to_owned();
            header = header.child(
                button("edit-object", "Изменить")
                    .aria_description("Открыть в редакторе рабочей копии")
                    .debug_selector(|| "edit-object".into())
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.edit_object(&id, window, cx);
                        cx.notify();
                    })),
            );
        }
        if !id.is_empty() {
            header = header.child(
                button(
                    "close-inspector",
                    if form.is_some() { "Отмена" } else { "×" },
                )
                .aria_label(if form.is_some() {
                    "Отменить ввод решения"
                } else {
                    "Закрыть карточку"
                })
                .text_color(rgb(MUTED))
                .on_click(cx.listener(|app, _, _, cx| {
                    if app.inspector.form.take().is_none() {
                        app.select(None);
                    }
                    cx.notify();
                })),
            );
        }
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x252931))
            .text_color(rgb(0xabb2bf))
            .text_size(px(13.))
            .line_height(px(19.))
            .whitespace_normal()
            .child(header);
        if tabs {
            let mut row = div()
                .flex()
                .flex_none()
                .px(px(8.))
                .justify_between()
                .border_b_1()
                .border_color(rgb(LINE));
            for (choice, label) in [
                (Tab::Overview, "Обзор"),
                (Tab::Impact, "Влияние"),
                (Tab::Decisions, "Решения"),
                (Tab::Qa, "Что проверить"),
            ] {
                let active = choice == tab;
                row = row.child(
                    button(label, label)
                        .text_size(px(12.))
                        .rounded_none()
                        .pb(px(6.))
                        .role(Role::Tab)
                        .aria_selected(active)
                        .border_b_2()
                        .border_color(rgb(if active { ACCENT } else { 0x252931 }))
                        .text_color(rgb(if active { TEXT } else { MUTED }))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.inspector.tab = choice;
                            cx.notify();
                        })),
                );
            }
            panel = panel.child(row);
        }
        let contents = if let Some(form) = form {
            form.render(c, cx)
        } else if id.is_empty() {
            project_details(c, cx)
        } else if !tabs || tab == Tab::Decisions {
            decisions(opened, id, cx)
        } else if let Some(s) = service {
            service_info(c, s, issues, tab, cx)
        } else if let Some(k) = contract
            && tab == Tab::Overview
        {
            contract_info(c, k, cx)
        } else {
            impact(c, id, tab == Tab::Qa, cx)
        };
        panel
            .child(
                div()
                    .id(format!("details-{id}-{tab:?}-{title}"))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(column().p(px(14.)).child(contents)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synapse_core::{Project, Snapshot};

    #[gpui::test]
    fn overview_explores_demo_and_edits_only_working_copies(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let mut app = None;
        let (_, cx) = cx.add_window_view(|win, cx| {
            let view = cx.new(|cx| {
                let mut s = Synapse::new(crate::History::default(), win, cx);
                s.open_example(Snapshot::demo(), win, cx);
                s
            });
            app = Some(view.clone());
            gpui_component::Root::new(view, win, cx)
        });
        let app = app.unwrap();
        for (id, selector, target, tab) in [
            ("bookings", "issue-cancelled", "cancelled", Tab::Overview),
            ("web", "issue-cancel", "cancel", Tab::Qa),
        ] {
            app.update(cx, |s, cx| {
                s.select(Some(id.into()));
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(cx.debug_bounds("source-Документация").is_some());
            assert_eq!(
                cx.debug_bounds("source-Инструкция для дежурного").is_some(),
                id == "bookings"
            );
            assert!(cx.debug_bounds("edit-object").is_none());
            let pos = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_click(pos, Default::default());
            app.read_with(cx, |s, _| {
                assert_eq!(s.selected.as_deref(), Some(target));
                assert_eq!(s.inspector.tab, tab);
            });
        }
        for key in ["view-quality", "rule-MissingQa", "issue-row-2"] {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let pos = cx.debug_bounds(key).expect(key).center();
            cx.simulate_click(pos, Default::default());
        }
        app.read_with(cx, |s, _| {
            assert_eq!(s.selected.as_deref(), Some("cancelled"));
            assert_eq!(s.inspector.tab, Tab::Qa);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("fix-2").is_none());
        assert!(cx.debug_bounds("issue-row-0").is_none());
        app.update(cx, |s, cx| {
            s.select(Some("*".into()));
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("add-decision").is_none());

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("booking");
        let mut catalog = Snapshot::demo().unwrap().catalog;
        catalog.decisions.clear();
        Project::create(&root, &catalog).unwrap();
        app.update(cx, |s, cx| {
            s.catalog = Some(Opened::open(root, "main".into()).unwrap());
            s.select(Some("bookings".into()));
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let pos = cx.debug_bounds("edit-object").unwrap().center();
        cx.simulate_click(pos, Default::default());
        app.read_with(cx, |s, _| {
            assert!(s.page == crate::Page::Review);
            assert!(s.review.as_ref().unwrap().editing());
        });
    }

    #[test]
    fn history_is_scoped_to_the_current_selection() {
        let c = synapse_core::Snapshot::demo().unwrap().catalog;
        for id in ["*", "compat", "payments", "bookings", "cancelled"] {
            assert_eq!(related_decisions(&c, id).len(), 1, "{id}");
        }
        for id in ["web", "cancel", "missing"] {
            assert!(related_decisions(&c, id).is_empty(), "{id}");
        }
    }
}
