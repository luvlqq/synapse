use crate::{Opened, Page, Synapse, basename, ui::*};
use gpui::{Context, Div, Entity, Window, div, prelude::*, px, rgb};
use gpui_component::input::{Input, InputState};
use std::{collections::BTreeSet, path::PathBuf};
use synapse_core::{
    Catalog, Check, Contract, Kind, Link, Metadata, Project, Service, Working,
    import::{Plan, Status, propose},
};

#[derive(Default)]
pub(super) struct Review {
    path: PathBuf,
    before: Option<Working>,
    plan: Option<Plan>,
    accepted: BTreeSet<usize>,
    draft: Option<Catalog>,
    form: Option<Form>,
    preview: Option<String>,
    dirty: bool,
}

impl Review {
    pub fn initial(&self) -> bool {
        self.draft.as_ref().is_some_and(|c| c.services.is_empty())
    }
    pub fn editing(&self) -> bool {
        self.form.is_some()
            || self.dirty
            || !self.accepted.is_empty()
            || (self.plan.is_some() && self.draft.is_some())
    }
    fn assemble(&mut self) -> Result<(), String> {
        let c = match &self.plan {
            Some(plan) => plan.merge(&self.accepted)?,
            None => self
                .before
                .as_ref()
                .ok_or("Откройте каталог")?
                .catalog
                .clone(),
        };
        self.draft = Some(c);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Record {
    Project,
    Service(usize),
    Contract(usize),
    Link(usize),
    Check(usize),
}
struct Form {
    record: Record,
    fields: Vec<(&'static str, Entity<InputState>)>,
}

impl Form {
    fn qa(
        c: &Catalog,
        contract: &str,
        consumer: &str,
        win: &mut Window,
        cx: &mut Context<Synapse>,
    ) -> Option<Self> {
        if !c
            .links
            .iter()
            .any(|l| l.contract == contract && l.consumer == consumer)
        {
            return None;
        }
        let matches = |q: &Check| q.contract == contract && q.consumer == consumer;
        if let Some(i) = c.checks.iter().position(|q| matches(q) && q.test.is_none()) {
            return Some(Self::new(Record::Check(i), c, win, cx));
        }
        if c.checks.iter().any(matches) {
            return None;
        }
        let form = Self::new(Record::Check(c.checks.len()), c, win, cx);
        for (i, value) in [contract, consumer].into_iter().enumerate() {
            form.fields[i]
                .1
                .update(cx, |field, cx| field.set_value(value.to_owned(), win, cx));
        }
        Some(form)
    }

    fn new(record: Record, c: &Catalog, win: &mut Window, cx: &mut Context<Synapse>) -> Self {
        let mut fields = Vec::new();
        let mut field = |label, text: &str| {
            fields.push((
                label,
                cx.new(|cx| InputState::new(win, cx).default_value(text.to_owned())),
            ))
        };
        match record {
            Record::Project => {
                field("Название проекта", &c.project.name);
            }
            Record::Service(i) => {
                let s = c.services.get(i);
                if c.services.is_empty() {
                    field("ID проекта", "");
                    field("Название проекта", "");
                }
                if s.is_none() {
                    field("ID нового сервиса", "");
                }
                field("Название сервиса", s.map_or("", |s| &s.name));
                field("Назначение", s.map_or("", |s| &s.purpose));
                field("Ответственный", s.map_or("", |s| &s.owner));
                field(
                    "Репозиторий · HTTP(S) или repo://ID",
                    s.map_or("", |s| &s.repo),
                );
                field(
                    "Псевдонимы через запятую",
                    &s.map(|s| s.aliases.join(", ")).unwrap_or_default(),
                );
                field("Система", s.and_then(|s| s.system.as_deref()).unwrap_or(""));
                field(
                    "Стадия · experimental, production, deprecated",
                    s.and_then(|s| s.lifecycle.as_deref()).unwrap_or(""),
                );
                field(
                    "Документация · HTTP(S)",
                    s.and_then(|s| s.docs.as_deref()).unwrap_or(""),
                );
                field(
                    "Инструкция для дежурного · HTTP(S)",
                    s.and_then(|s| s.runbook.as_deref()).unwrap_or(""),
                );
            }
            Record::Contract(i) => {
                let k = c.contracts.get(i);
                field("Метод, маршрут или событие", k.map_or("", |k| &k.name));
                field(
                    "Тип · http, grpc, event, external",
                    &format!("{:?}", k.map_or(Kind::Http, |k| k.kind)).to_lowercase(),
                );
                field("ID поставщика", k.map_or("", |k| &k.provider));
                field("Определение", k.map_or("", |k| &k.source));
                field(
                    "Версия схемы",
                    k.and_then(|k| k.schema.as_deref()).unwrap_or(""),
                );
                field(
                    "Псевдонимы через запятую",
                    &k.map(|s| s.aliases.join(", ")).unwrap_or_default(),
                );
                if k.is_none() {
                    field("ID нового контракта", "")
                }
            }
            Record::Link(i) => {
                let l = c.links.get(i);
                field("ID контракта", l.map_or("", |l| &l.contract));
                field("ID потребителя", l.map_or("", |l| &l.consumer));
                field("Место использования", l.map_or("", |l| &l.source));
                let today = chrono::Local::now().date_naive().to_string();
                field(
                    "Дата проверки · ГГГГ-ММ-ДД",
                    l.map_or(&today, |l| &l.verified),
                );
            }
            Record::Check(i) => {
                let q = c.checks.get(i);
                field("ID контракта", q.map_or("", |q| &q.contract));
                field("ID потребителя", q.map_or("", |q| &q.consumer));
                field("Предусловие", q.map_or("", |q| &q.given));
                field("Действие", q.map_or("", |q| &q.action));
                field("Ожидаемый результат", q.map_or("", |q| &q.expected));
                field(
                    "Ссылка на автотест · необязательно",
                    q.and_then(|q| q.test.as_deref()).unwrap_or(""),
                );
            }
        }
        Self { record, fields }
    }
    fn apply(&self, c: &mut Catalog, cx: &Context<Synapse>) -> Result<(), String> {
        let mut next = c.clone();
        let value = |i: usize| self.fields[i].1.read(cx).value().trim().to_owned();
        let mut offset = 0;
        if c.services.is_empty() {
            next.project.id = value(0);
            next.project.name = value(1);
            offset = 2;
        }
        let adding = matches!(self.record, Record::Service(i) if i == c.services.len());
        let get = |i: usize| value(offset + usize::from(adding) + i);
        let optional = |i| Some(get(i)).filter(|s| !s.is_empty());
        let aliases = |i| {
            get(i)
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        fn set<T>(v: &mut Vec<T>, i: usize, value: T) {
            if i == v.len() {
                v.push(value)
            } else {
                v[i] = value
            }
        }
        match self.record {
            Record::Project => next.project.name = get(0),
            Record::Service(i) => {
                let id = c
                    .services
                    .get(i)
                    .map_or_else(|| value(offset), |s| s.id.clone());
                set(
                    &mut next.services,
                    i,
                    Service {
                        id,
                        name: get(0),
                        purpose: get(1),
                        owner: get(2),
                        repo: get(3),
                        aliases: aliases(4),
                        system: optional(5),
                        lifecycle: optional(6),
                        docs: optional(7),
                        runbook: optional(8),
                    },
                )
            }
            Record::Contract(i) => {
                let id = c.contracts.get(i).map_or_else(|| get(6), |k| k.id.clone());
                let kind = match get(1).to_lowercase().as_str() {
                    "http" => Kind::Http,
                    "grpc" => Kind::Grpc,
                    "event" => Kind::Event,
                    "external" => Kind::External,
                    _ => return Err("Укажите тип http, grpc, event или external".into()),
                };
                set(
                    &mut next.contracts,
                    i,
                    Contract {
                        id,
                        name: get(0),
                        kind,
                        provider: get(2),
                        source: get(3),
                        schema: optional(4),
                        aliases: aliases(5),
                    },
                )
            }
            Record::Link(i) => set(
                &mut next.links,
                i,
                Link {
                    contract: get(0),
                    consumer: get(1),
                    source: get(2),
                    verified: get(3),
                },
            ),
            Record::Check(i) => set(
                &mut next.checks,
                i,
                Check {
                    contract: get(0),
                    consumer: get(1),
                    given: get(2),
                    action: get(3),
                    expected: get(4),
                    test: optional(5),
                },
            ),
        }
        next.validate()?;
        *c = next;
        Ok(())
    }
}

impl Synapse {
    pub(super) fn start_catalog(
        &mut self,
        path: PathBuf,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Projects || !self.can_leave() {
            return;
        }
        self.switch(Page::Review, win, cx);
        self.catalog = None;
        self.analysis = None;
        self.changes = None;
        let draft = Catalog {
            project: Metadata {
                id: String::new(),
                name: String::new(),
                format: 1,
            },
            services: vec![],
            contracts: vec![],
            links: vec![],
            checks: vec![],
            decisions: vec![],
        };
        self.review = Some(Review {
            path,
            form: Some(Form::new(Record::Service(0), &draft, win, cx)),
            draft: Some(draft),
            ..Default::default()
        });
    }

    pub(super) fn edit_object(&mut self, id: &str, win: &mut Window, cx: &mut Context<Self>) {
        self.edit_from_catalog(win, cx, |c, win, cx| {
            let record = c
                .services
                .iter()
                .position(|s| s.id == id)
                .map(Record::Service)
                .or_else(|| {
                    c.contracts
                        .iter()
                        .position(|k| k.id == id)
                        .map(Record::Contract)
                })?;
            Some(Form::new(record, c, win, cx))
        });
    }

    pub(super) fn edit_qa(
        &mut self,
        contract: &str,
        consumer: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_from_catalog(win, cx, |c, win, cx| {
            Form::qa(c, contract, consumer, win, cx)
        });
    }

    pub(super) fn add_consumer(
        &mut self,
        contract: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_from_catalog(win, cx, |c, win, cx| {
            if !c.contracts.iter().any(|k| k.id == contract)
                || c.links.iter().any(|l| l.contract == contract)
            {
                return None;
            }
            let form = Form::new(Record::Link(c.links.len()), c, win, cx);
            form.fields[0].1.update(cx, |field, cx| {
                field.set_value(contract.to_owned(), win, cx)
            });
            Some(form)
        });
    }

    fn edit_from_catalog(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
        build: impl FnOnce(&Catalog, &mut Window, &mut Context<Self>) -> Option<Form>,
    ) {
        if self.page != Page::Catalog || self.review.is_some() {
            return;
        }
        self.prepare_review(false, cx);
        let Some(mut review) = self.review.take() else {
            return;
        };
        let Some(form) = review.draft.as_ref().and_then(|c| build(c, win, cx)) else {
            self.status =
                "В рабочей копии запись отсутствует или уже исправлена. Проверьте черновик.".into();
            return;
        };
        self.switch(Page::Review, win, cx);
        review.form = Some(form);
        self.review = Some(review);
    }

    pub(super) fn prepare_review(&mut self, import: bool, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        self.status.clear();
        let before = match self
            .catalog
            .as_ref()
            .map(|c| c.project()?.working())
            .transpose()
        {
            Ok(w) => w,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let mut r = Review {
            path: self
                .catalog
                .as_ref()
                .map(|c| c.root.clone())
                .unwrap_or_default(),
            before,
            ..Default::default()
        };
        if !import {
            match r.assemble() {
                Ok(()) => self.review = Some(r),
                Err(e) => self.status = e,
            }
            return;
        }
        let Some(a) = self.analysis.as_ref() else {
            return;
        };
        if a.chosen.is_empty() {
            self.status = "Выберите репозитории в анализе кода.".into();
            return;
        }
        let scan = a.scan.clone();
        let chosen = a.chosen.clone();
        let name = basename(&a.root);
        if r.before.is_none() {
            r.path = a.root.with_file_name(format!("{name}-catalog"))
        }
        self.busy = true;
        self.status = "Сопоставляю связи с рабочей копией…".into();
        let task = cx.background_spawn(async move {
            let slug: String = name
                .chars()
                .take(100)
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let id = slug.trim_matches('-');
            let id = r
                .before
                .as_ref()
                .map_or(if id.is_empty() { "project" } else { id }, |w| {
                    w.catalog.project.id.as_str()
                });
            propose(
                &scan,
                &chosen,
                r.before.as_ref().map(|w| &w.catalog),
                id,
                &name,
            )
            .map(|plan| {
                r.plan = Some(plan);
                r
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(r) => {
                        s.review = Some(r);
                        s.status.clear()
                    }
                    Err(e) => s.status = e,
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn destination(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.review else { return };
        let Some(parent) = r.path.parent() else {
            return;
        };
        let dialog = cx.prompt_for_new_path(parent, r.path.file_name().and_then(|n| n.to_str()));
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let picked = dialog.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match picked {
                    Ok(Ok(Some(path))) => {
                        if let Some(r) = &mut s.review {
                            r.path = path;
                            s.status.clear()
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => s.status = "Не удалось выбрать место для каталога".into(),
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn save_catalog(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.busy {
            return Err("Дождитесь завершения операции".into());
        }
        let r = self.review.as_ref().ok_or("Откройте редактор")?;
        let draft = r.draft.as_ref().ok_or("Сначала соберите каталог")?;
        if r.preview.as_ref() != Some(&draft.to_yaml()?) {
            return Err("Проверьте итоговый файл перед записью".into());
        }
        if let Some(before) = &r.before {
            let opened = self
                .catalog
                .as_mut()
                .filter(|o| o.root == r.path)
                .ok_or("Проект изменился")?;
            opened.project()?.write_catalog(before, draft)?;
            opened.refresh(true)?;
        } else {
            Project::create(&r.path, draft)?;
            self.catalog = Some(Opened::open(r.path.clone(), "main".into())?);
        }
        self.changes = None;
        self.review = None;
        self.switch(Page::Catalog, win, cx);
        self.status="Черновик сохранён. Для публикации используйте Git. После слияния выберите «Общий снимок».".into();
        self.remember_project();
        Ok(())
    }

    fn discard_review(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.review = None;
        self.status.clear();
        if self.catalog.is_none() && self.analysis.is_none() {
            self.switch(Page::Projects, win, cx);
        }
    }

    pub(super) fn review_page(&self, cx: &Context<Self>) -> Div {
        let Some(r) = &self.review else {
            let mut page = col()
                .w(px(620.))
                .gap_4()
                .child(title("Редактор каталога").text_size(px(22.)));
            if let Some(a) = &self.analysis {
                page = page.child(muted(format!(
                    "Исходники · {}  /  выбрано {}",
                    a.root.display(),
                    a.chosen.len()
                )))
            }
            if let Some(c) = &self.catalog {
                page = page
                    .child(muted(format!("Рабочая копия · {}", c.root.display())))
                    .child(action(
                        "edit-local",
                        "Редактировать рабочую копию",
                        I::FileText,
                        cx,
                        |s, _, cx| s.prepare_review(false, cx),
                    ));
            } else {
                page =
                    page.child("Если каталог уже существует, подключите его на вкладке «Каталог».")
            }
            if self.analysis.is_some() {
                page = page.child(
                    action(
                        "prepare",
                        if self.catalog.is_some() {
                            "Сравнить с каталогом"
                        } else {
                            "Создать каталог из анализа"
                        },
                        I::Workflow,
                        cx,
                        |s, _, cx| s.prepare_review(true, cx),
                    )
                    .debug_selector(|| "prepare".into()),
                )
            }
            return row().flex_1().justify_center().child(page);
        };
        let query = self.search.read(cx).value().trim().to_lowercase();
        let initial = r.initial();
        let mut bar = heading(if initial {
            "Новый каталог"
        } else {
            "Рабочая копия"
        })
        .gap_2()
        .child(muted(r.path.display().to_string()).flex_1().truncate())
        .when(!initial, |bar| {
            bar.child(
                div().w(px(215.)).child(
                    Input::new(&self.search)
                        .cleanable(true)
                        .prefix(icon(I::Search, DIM)),
                ),
            )
        });
        if r.before.is_none() {
            bar = bar.child(
                button(
                    "path",
                    "Выбрать место",
                    false,
                    cx,
                    |s, _, cx| s.destination(cx),
                )
                .child("Выбрать место…"),
            )
        }
        bar = bar.when(!initial, |bar| {
            bar.child(
                button(
                    "discard",
                    "Отменить редактирование",
                    false,
                    cx,
                    Self::discard_review,
                )
                .debug_selector(|| "discard".into())
                .child(if r.editing() {
                    "Отменить правки"
                } else {
                    "Назад"
                }),
            )
        });
        let content = if let Some(c) = &r.draft {
            r.editor(c, &query, cx)
        } else {
            r.candidates(&query, cx)
        };
        col().flex_1().child(bar).child(content)
    }
}

impl Review {
    fn candidates(&self, query: &str, cx: &Context<Synapse>) -> Div {
        let plan = self.plan.as_ref().unwrap();
        let mut list = scroll(format!("proposals-{query}"));
        let mut new_visible = vec![];
        let mut total = 0;
        for (status, label, tone) in [
            (
                Status::Stale,
                "Не найдены при сканировании · сохранятся",
                GOLD,
            ),
            (Status::Changed, "Обновить источник", BLUE),
            (Status::New, "Новые", GREEN),
            (Status::Existing, "Уже в каталоге", DIM),
        ] {
            let group = plan
                .items
                .iter()
                .enumerate()
                .filter(|(_, i)| {
                    i.status == status
                        && (query.is_empty()
                            || i.title.to_lowercase().contains(query)
                            || i.detail.to_lowercase().contains(query))
                })
                .collect::<Vec<_>>();
            if group.is_empty() {
                continue;
            }
            total += group.len();
            if status == Status::New {
                new_visible.extend(group.iter().map(|(i, _)| *i))
            }
            list = list.child(section(format!("{label}    {}", group.len())).text_color(rgb(tone)));
            for (i, item) in group {
                let selected = self.accepted.contains(&i);
                let desc = col()
                    .flex_1()
                    .gap_1()
                    .child(title(item.title.clone()))
                    .child(muted(item.detail.clone()));
                if matches!(status, Status::New | Status::Changed) {
                    list = list.child(
                        button(
                            format!("candidate-{i}"),
                            item.title.clone(),
                            selected,
                            cx,
                            move |s, _, _| {
                                if let Some(r) = &mut s.review
                                    && !r.accepted.remove(&i)
                                {
                                    r.accepted.insert(i);
                                }
                            },
                        )
                        .debug_selector(move || format!("candidate-{i}"))
                        .h_auto()
                        .py_2()
                        .child(icon(
                            if selected { I::SquareCheck } else { I::Square },
                            tone,
                        ))
                        .child(desc),
                    );
                } else {
                    list = list.child(row().p_2().flex_shrink_0().child(desc))
                }
            }
        }
        if total == 0 && !query.is_empty() {
            list = list.child(muted("Нет совпадений"))
        }
        let mut help=right().p_4().gap_3()
            .child(title("Проверка связей").text_size(px(18.)))
            .child("Сервисы из выбранных репозиториев попадут в каталог. Отметьте подтверждённые контракты и вызовы.")
            .child(muted("Пропущенные предложения не вносят изменений. Отсутствие связи в коде не удалит её из каталога."))
            .child(muted("Внешние системы разделены по потребителям. Уточните владельцев, назначения и общие экземпляры."))
            .child(title(format!("Показано  {total} из {}    ·    Выбрано  {}",plan.items.len(),self.accepted.len())));
        if plan.items.is_empty() {
            help = help.child(muted("Связи не найдены. Можно начать со списка сервисов."))
        }
        help = help
            .child(
                row()
                    .child(
                        button(
                            "all-new",
                            "Выбрать новые",
                            false,
                            cx,
                            move |s, _, _| {
                                if let Some(r) = &mut s.review {
                                    r.accepted.extend(&new_visible)
                                }
                            },
                        )
                        .child("Выбрать новые"),
                    )
                    .child(
                        button(
                            "none",
                            "Снять весь выбор",
                            false,
                            cx,
                            |s, _, _| {
                                if let Some(r) = &mut s.review {
                                    r.accepted.clear()
                                }
                            },
                        )
                        .child("Снять весь выбор"),
                    ),
            )
            .child(
                action(
                    "assemble",
                    "Собрать черновик",
                    I::BookOpen,
                    cx,
                    |s, _, _| {
                        if let Some(r) = &mut s.review {
                            s.status = r.assemble().err().unwrap_or_default()
                        }
                    },
                )
                .debug_selector(|| "assemble".into()),
            );
        body().child(list).child(help)
    }

    fn editor(&self, c: &Catalog, query: &str, cx: &Context<Synapse>) -> Div {
        let mut nav = scroll(format!("records-{query}")).bg(rgb(PANEL));
        let matches = |values: &[&str]| {
            query.is_empty() || values.iter().any(|v| v.to_lowercase().contains(query))
        };
        let item = |record: Record, label: String| {
            let active = self.form.as_ref().is_some_and(|f| f.record == record);
            button(
                format!("{record:?}"),
                label.clone(),
                active,
                cx,
                move |s, w, cx| {
                    let Some(r) = &mut s.review else { return };
                    if r.form.is_some() {
                        s.status = "Примените или отмените правку в форме.".into();
                        return;
                    }
                    s.status.clear();
                    r.preview = None;
                    r.form = Some(Form::new(record, r.draft.as_ref().unwrap(), w, cx));
                },
            )
            .debug_selector(move || format!("{record:?}"))
            .child(div().truncate().child(label))
        };
        nav = nav
            .child(item(
                Record::Project,
                format!("{} · {}", c.project.id, c.project.name),
            ))
            .child(section("СЕРВИСЫ"));
        for (i, s) in c.services.iter().enumerate() {
            if !matches(&[
                &s.id,
                &s.name,
                &s.owner,
                &s.purpose,
                s.system.as_deref().unwrap_or(""),
                s.lifecycle.as_deref().unwrap_or(""),
            ]) {
                continue;
            }
            nav = nav.child(item(Record::Service(i), format!("{} · {}", s.id, s.owner)))
        }
        nav = nav
            .child(item(Record::Service(c.services.len()), "+ Сервис".into()))
            .child(section("КОНТРАКТЫ"));
        for (i, k) in c.contracts.iter().enumerate() {
            if !matches(&[&k.id, &k.name, &k.provider]) {
                continue;
            }
            nav = nav.child(item(Record::Contract(i), format!("{} · {}", k.id, k.name)))
        }
        nav = nav
            .child(item(
                Record::Contract(c.contracts.len()),
                "+ Контракт".into(),
            ))
            .child(section("СВЯЗИ"));
        for (i, l) in c.links.iter().enumerate() {
            if !matches(&[&l.contract, &l.consumer, &l.source]) {
                continue;
            }
            nav = nav.child(item(
                Record::Link(i),
                format!("{} · {}", l.contract, l.consumer),
            ))
        }
        nav = nav
            .child(item(Record::Link(c.links.len()), "+ Связь".into()))
            .child(section("ПРОВЕРКИ QA"));
        for (i, q) in c.checks.iter().enumerate() {
            if !matches(&[&q.contract, &q.consumer, &q.action]) {
                continue;
            }
            nav = nav.child(item(
                Record::Check(i),
                format!("{} · {}", q.contract, q.consumer),
            ))
        }
        nav = nav.child(item(Record::Check(c.checks.len()), "+ Проверка QA".into()));
        let initial = c.services.is_empty();
        let summary = if initial {
            "Проект и первый сервис".to_owned()
        } else {
            format!(
                "{}    /    {} сервисов    ·    {} контрактов    ·    {} связей    ·    {} проверок",
                c.project.name,
                c.services.len(),
                c.contracts.len(),
                c.links.len(),
                c.checks.len()
            )
        };
        let mut area = col().flex_1().p_4().gap_3().child(title(summary));
        if let Some(form) = &self.form {
            let mut fields = scroll("fields").gap_2();
            let mut optional = scroll("optional").gap_2().child(title("Дополнительно"));
            for (i, (label, input)) in form.fields.iter().enumerate() {
                let field = col()
                    .gap_1()
                    .flex_shrink_0()
                    .child(muted(*label))
                    .child(Input::new(input).aria_label(*label));
                if initial && i >= 7 {
                    optional = optional.child(field);
                } else {
                    fields = fields.child(field);
                }
            }
            area = area
                .child(
                    body()
                        .gap_4()
                        .child(fields)
                        .when(initial, |b| b.child(optional)),
                )
                .child(
                    row()
                        .gap_2()
                        .child(
                            action(
                                "apply",
                                "Применить",
                                I::SquareCheck,
                                cx,
                                |s, _, cx| {
                                    if let Some(r) = &mut s.review
                                        && let (Some(f), Some(c)) = (&r.form, &mut r.draft)
                                    {
                                        match f.apply(c, cx) {
                                            Ok(()) => {
                                                r.form = None;
                                                r.dirty = true;
                                                s.status.clear()
                                            }
                                            Err(e) => s.status = e,
                                        }
                                    }
                                },
                            )
                            .debug_selector(|| "apply".into()),
                        )
                        .child(
                            button(
                                "cancel-form",
                                "Отменить",
                                false,
                                cx,
                                move |s, win, cx| {
                                    if initial {
                                        s.discard_review(win, cx);
                                    } else if let Some(r) = &mut s.review {
                                        r.form = None;
                                        s.status.clear()
                                    }
                                },
                            )
                            .debug_selector(|| "cancel-form".into())
                            .child("Отменить"),
                        ),
                );
        } else if let Some(yaml) = &self.preview {
            area=area.child(muted(if self.before.is_some(){"Файл catalog.yaml будет перезаписан. Комментарии и форматирование YAML не сохранятся. Файлы решений останутся без изменений."}else{"Будет создана новая папка с локальным Git-репозиторием и catalog.yaml. Ветка main пока без коммитов."}).text_color(rgb(GOLD)))
                .child(scroll("yaml").bg(rgb(PANEL)).child(div().font_family("Menlo").text_size(px(12.)).child(yaml.clone())))
                .child(row().gap_3().child(action("save-catalog","Сохранить черновик",I::FileText,cx,|s,w,cx|{
                    if let Err(e)=s.save_catalog(w,cx){s.status=e}
                }).debug_selector(||"save-catalog".into())).child(button("back-editor","Назад",false,cx,|s,_,_|{
                    if let Some(r)=&mut s.review{r.preview=None}
                }).child("К редактору")));
        } else {
            area=area.child("Выберите запись слева, чтобы изменить её. Правки сохранятся в рабочей копии после просмотра файла.")
                .child(muted("Ссылки repo:// указывают на локальные исходники. При наличии у команды веб-ссылки на код замените ими локальные ссылки."))
                .child(row().gap_2().child(action("preview-catalog","Проверить catalog.yaml",I::FileText,cx,|s,_,_|{
                    if let Some(r)=&mut s.review && let Some(d)=&r.draft{
                        match d.to_yaml(){Ok(y)=>{r.preview=Some(y);s.status.clear()},Err(e)=>s.status=e}
                    }
                }).debug_selector(||"preview-catalog".into())).when(self.plan.is_some() && !self.dirty,|b|b.child(button("back-plan","К выбору связей",false,cx,|s,_,_|{
                    if let Some(r)=&mut s.review{r.draft=None}
                }).child("К выбору связей"))));
            let gaps = c
                .links
                .iter()
                .filter(|l| {
                    matches(&[&l.contract, &l.consumer])
                        && !c
                            .checks
                            .iter()
                            .any(|q| q.contract == l.contract && q.consumer == l.consumer)
                })
                .collect::<Vec<_>>();
            let mut qa =
                scroll("qa-missing").child(section(format!("БЕЗ ПРОВЕРКИ QA    {}", gaps.len())));
            for (i, l) in gaps.iter().enumerate() {
                let pair = (l.contract.clone(), l.consumer.clone());
                let label = format!("+ Проверка   ·   {}   /   {}", l.contract, l.consumer);
                qa = qa.child(
                    button(
                        format!("gap-{i}"),
                        label.clone(),
                        false,
                        cx,
                        move |s, w, cx| {
                            if let Some(r) = &mut s.review
                                && let Some(c) = &r.draft
                            {
                                r.form = Form::qa(c, &pair.0, &pair.1, w, cx);
                            }
                        },
                    )
                    .debug_selector(move || format!("gap-{i}"))
                    .child(div().truncate().child(label)),
                );
            }
            area = area.child(qa)
        }
        body()
            .when(!initial, |b| b.child(side().w(px(340.)).child(nav)))
            .child(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analysis::Analysis, history::History};
    use gpui_component::Root;
    use synapse_core::{Candidate, Repository, Scan};

    #[gpui::test]
    fn new_catalog_starts_empty_and_writes_only_after_preview(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("fresh");
        let mut app = None;
        let (_, cx) = cx.add_window_view(|win, cx| {
            let view = cx.new(|cx| Synapse::new(History::default(), win, cx));
            app = Some(view.clone());
            Root::new(view, win, cx)
        });
        let app = app.unwrap();
        let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let pos = cx.debug_bounds(id).expect(id).center();
            cx.simulate_click(pos, Default::default());
        };
        cx.update(|win, cx| {
            app.update(cx, |v, cx| {
                v.start_catalog(path.clone(), win, cx);
                cx.notify();
            })
        });
        click(cx, "cancel-form");
        app.read_with(cx, |v, _| {
            assert!(v.page == Page::Projects && v.review.is_none())
        });
        assert!(!path.exists());
        cx.update(|win, cx| {
            app.update(cx, |v, cx| {
                v.open_example(synapse_core::Snapshot::demo(), win, cx);
                v.switch(Page::Projects, win, cx);
                v.analysis = Some(Analysis::new(tmp.path().into(), Scan::default(), None));
                v.start_catalog(path.clone(), win, cx);
                assert!(v.page == Page::Review && v.analysis.is_none() && v.catalog.is_none());
                cx.notify();
            })
        });
        click(cx, "apply");
        let fields = app.read_with(cx, |v, _| {
            assert!(v.status.contains("project.name"), "{}", v.status);
            v.review
                .as_ref()
                .unwrap()
                .form
                .as_ref()
                .unwrap()
                .fields
                .clone()
        });
        for ((_, input), value) in fields.iter().zip([
            "payments",
            "Платежи",
            "refunds",
            "Возвраты",
            "Возвращает платежи",
            "Core",
            "repo://refunds",
        ]) {
            cx.update(|win, cx| input.update(cx, |f, cx| f.set_value(value, win, cx)));
        }
        click(cx, "apply");
        click(cx, "preview-catalog");
        assert!(!path.exists());
        click(cx, "save-catalog");
        app.read_with(cx, |v, _| {
            assert!(v.page == Page::Catalog, "{}", v.status);
            assert!(v.history.entries[0].sources.is_none());
        });
        let project = Opened::open(path, "main".into()).unwrap();
        let c = &project.visible().catalog;
        assert!(project.visible().draft && c.contracts.is_empty());
        assert_eq!(c.project.id, "payments");
        assert_eq!(c.project.name, "Платежи");
        assert_eq!(c.services.len(), 1);
        assert_eq!(c.services[0].id, "refunds");
        assert_eq!(c.services[0].repo, "repo://refunds");
        assert!(c.services[0].docs.is_none());
    }

    #[gpui::test]
    fn shortcuts_follow_the_working_copy_and_protect_edits(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("catalog");
        let mut catalog = synapse_core::Snapshot::demo().unwrap().catalog;
        catalog.decisions.clear();
        let project = Project::create(&root, &catalog).unwrap();
        let mut app = None;
        let (_, cx) = cx.add_window_view(|win, cx| {
            let view = cx.new(|cx| Synapse::new(History::default(), win, cx));
            view.update(cx, |v, _| {
                v.catalog = Some(Opened::open(root, "main".into()).unwrap());
                v.page = Page::Catalog;
            });
            app = Some(view.clone());
            Root::new(view, win, cx)
        });
        cx.update(|win, cx| {
            app.unwrap().update(cx, |v, cx| {
                v.edit_object("removed", win, cx);
                assert!(v.page == Page::Catalog && v.review.is_none() && !v.status.is_empty());
                v.edit_qa("cancelled", "web", win, cx);
                assert!(v.page == Page::Catalog && v.review.is_none() && !v.status.is_empty());
                v.edit_qa("cancelled", "payments", win, cx);
                assert!(v.page == Page::Catalog && v.review.is_none() && !v.status.is_empty());
                for id in ["removed", "cancel"] {
                    v.add_consumer(id, win, cx);
                    assert!(v.page == Page::Catalog && v.review.is_none() && !v.status.is_empty());
                }

                let mut check = catalog.checks[0].clone();
                check.test = None;
                catalog.checks.push(check);
                catalog.contracts.reverse();
                catalog.links.retain(|l| l.contract != "cancel");
                project
                    .write_catalog(&project.working().unwrap(), &catalog)
                    .unwrap();

                v.edit_qa("cancelled", "notifications", win, cx);
                assert!(v.page == Page::Review);
                v.edit_object("cancel", win, cx);
                let form = v.review.as_ref().unwrap().form.as_ref().unwrap();
                assert_eq!(form.record, Record::Check(2));
                assert_eq!(form.fields[0].1.read(cx).value(), "cancelled");
                assert_eq!(form.fields[1].1.read(cx).value(), "notifications");

                v.review = None;
                v.switch(Page::Catalog, win, cx);
                v.edit_qa("cancelled", "payments", win, cx);
                let form = v.review.as_ref().unwrap().form.as_ref().unwrap();
                assert_eq!(form.record, Record::Check(1));
                v.review = None;
                v.switch(Page::Catalog, win, cx);
                v.edit_object("cancel", win, cx);
                let form = v.review.as_ref().unwrap().form.as_ref().unwrap();
                assert_eq!(form.record, Record::Contract(0));
                v.review = None;
                v.switch(Page::Catalog, win, cx);
                v.add_consumer("cancel", win, cx);
                let form = v.review.as_ref().unwrap().form.as_ref().unwrap();
                assert_eq!(form.record, Record::Link(catalog.links.len()));
                assert_eq!(form.fields[0].1.read(cx).value(), "cancel");
                assert!(form.fields[1].1.read(cx).value().is_empty());
                assert!(form.fields[2].1.read(cx).value().is_empty());
                assert!(!form.fields[3].1.read(cx).value().is_empty());
            })
        });
    }

    #[gpui::test]
    fn import_review_edit_and_reopen_without_publishing(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("services");
        std::fs::create_dir(&root).unwrap();
        let scan = Scan {
            repos: ["api", "web"]
                .map(|name| Repository {
                    name: name.into(),
                    root: root.clone(),
                    branch: "main".into(),
                    revision: "abcd1234".into(),
                    files: 1,
                })
                .into(),
            edges: vec![Candidate {
                provider: "api".into(),
                consumer: "web".into(),
                kind: Kind::Http,
                name: "GET /users".into(),
                definition: "server.go:5".into(),
                usage: "app.ts:10".into(),
                service: None,
                also: vec![],
            }],
            ..Default::default()
        };
        let mut app = None;
        let (_, cx) = cx.add_window_view(|win, cx| {
            let view = cx.new(|cx| Synapse::new(History::default(), win, cx));
            app = Some(view.clone());
            Root::new(view, win, cx)
        });
        let app = app.unwrap();
        app.update(cx, |v, cx| {
            v.page = Page::Review;
            v.analysis = Some(Analysis::new(root.clone(), scan, None));
            cx.notify()
        });
        for label in [
            "prepare",
            "candidate-0",
            "assemble",
            "Service(0)",
            "apply",
            "Service(2)",
            "apply",
            "gap-0",
            "apply",
            "preview-catalog",
            "save-catalog",
        ] {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let pos = cx.debug_bounds(label).expect(label).center();
            cx.simulate_click(pos, Default::default());
            let updates: &[(usize, &str)] = match label {
                "Service(0)" => &[
                    (2, "Core"),
                    (5, "Accounts"),
                    (6, "production"),
                    (7, "https://example.org/docs"),
                    (8, "https://example.org/runbook"),
                ],
                "Service(2)" => &[
                    (0, "docs"),
                    (1, "Docs"),
                    (2, "Service docs"),
                    (3, "Core"),
                    (4, "repo://docs"),
                    (6, "Accounts"),
                ],
                "gap-0" => &[(2, "ready"), (3, "submit"), (4, "success")],
                "preview-catalog" => {
                    let search = app.read_with(cx, |v, _| v.search.clone());
                    cx.update(|win, cx| {
                        search.update(cx, |f, cx| f.set_value("accounts", win, cx))
                    });
                    continue;
                }
                _ => continue,
            };
            let fields = app.read_with(cx, |v, _| {
                v.review
                    .as_ref()
                    .unwrap()
                    .form
                    .as_ref()
                    .unwrap()
                    .fields
                    .clone()
            });
            for &(i, value) in updates {
                cx.update(|win, cx| fields[i].1.update(cx, |f, cx| f.set_value(value, win, cx)));
            }
        }
        cx.run_until_parked();
        app.read_with(cx, |v, cx| {
            assert!(v.page == Page::Catalog, "{}", v.status);
            assert!(v.search.read(cx).value().is_empty());
            assert!(v.catalog.as_ref().unwrap().visible().draft);
            assert_eq!(v.history.entries[0].sources.as_ref(), Some(&root));
        });
        let c = Opened::open(tmp.path().join("services-catalog"), "main".into()).unwrap();
        assert_eq!(c.visible().catalog.links.len(), 1);
        assert_eq!(c.visible().catalog.checks[0].expected, "success");
        let service = &c.visible().catalog.services[0];
        assert_eq!(service.owner, "Core");
        assert_eq!(service.system.as_deref(), Some("Accounts"));
        assert_eq!(service.lifecycle.as_deref(), Some("production"));
        assert_eq!(service.docs.as_deref(), Some("https://example.org/docs"));
        assert_eq!(
            service.runbook.as_deref(),
            Some("https://example.org/runbook")
        );
        let added = &c.visible().catalog.services[2];
        assert_eq!(added.id, "docs");
        assert_eq!(added.system.as_deref(), Some("Accounts"));
        assert!(added.lifecycle.is_none() && added.docs.is_none() && added.runbook.is_none());
        assert!(c.project().unwrap().draft().unwrap().draft);
        assert!(!root.join("catalog.yaml").exists());
        app.update(cx, |v, cx| {
            v.catalog = None;
            v.page = Page::Analysis;
            v.analysis = Some(Analysis::new(root.clone(), Scan::default(), None));
            cx.notify()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let pos = cx.debug_bounds("nearby-catalog").unwrap().center();
        cx.simulate_click(pos, Default::default());
        app.read_with(cx, |v, _| {
            assert!(v.page == Page::Catalog && v.catalog.is_none());
            assert_eq!(v.pending.as_deref(), Some(c.root.as_path()));
        });
        app.update(cx, |v, cx| v.connect_pending(cx));
        cx.run_until_parked();
        app.read_with(cx, |v, _| {
            assert_eq!(v.analysis.as_ref().unwrap().root, root);
            assert!(v.catalog.as_ref().unwrap().visible().draft);
        });
    }
}
