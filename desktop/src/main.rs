mod analysis;
mod changes;
mod graph;
mod history;
mod inspector;
mod portal;
mod prompt;
mod review;
mod ui;
use analysis::Analysis;
use gpui::{
    AppContext, Bounds, Context, Entity, KeyBinding, Menu, MenuItem, PathPromptOptions, QuitMode,
    TaskExt, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, point, prelude::*, px,
    size,
};
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use graph::{Edge, Graph, Node};
use history::History;
use inspector::Inspector;
use std::path::{Path, PathBuf};
use synapse_core::{Catalog, Kind, Project, Snapshot};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Projects,
    Catalog,
    Analysis,
    Changes,
    Review,
    Prompt,
    Rules,
}
impl Page {
    fn attach_catalog(self, already_open: bool) -> bool {
        self == Self::Catalog && !already_open
    }

    fn attach_sources(self, already_open: bool) -> bool {
        self == Self::Analysis && !already_open
    }
}

struct Opened {
    project: Option<Project>,
    shared: Snapshot,
    draft: Option<Snapshot>,
    branch: String,
    root: PathBuf,
}
impl Opened {
    fn open(root: PathBuf, branch: String) -> Result<Self, String> {
        let mut project = Project::open(&root, &branch)?;
        let shared = match project.refresh() {
            Ok(s) => s,
            Err(_) if project.unpublished() => project.draft()?,
            Err(e) => return Err(e),
        };
        Ok(Self {
            project: Some(project),
            shared,
            draft: None,
            branch,
            root,
        })
    }
    fn project(&self) -> Result<&Project, String> {
        self.project
            .as_ref()
            .ok_or_else(|| "Пример доступен только для чтения".into())
    }
    fn visible(&self) -> &Snapshot {
        self.draft.as_ref().unwrap_or(&self.shared)
    }
    fn refresh(&mut self, draft: bool) -> Result<(), String> {
        let project = self
            .project
            .as_mut()
            .ok_or("Пример доступен только для чтения")?;
        let shared = match project.refresh() {
            Ok(s) => s,
            Err(_) if self.shared.draft && draft => {
                self.shared = project.draft()?;
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let local = if draft {
            let mut local = project.draft()?;
            local
                .warnings
                .extend(shared.warnings.iter().skip(1).cloned());
            Some(local)
        } else {
            None
        };
        self.shared = shared;
        self.draft = local;
        Ok(())
    }
}

fn catalog_graph(c: &Catalog, kind: Option<Kind>, owner: Option<&str>) -> (Vec<Node>, Vec<Edge>) {
    let owned =
        |id: &str| owner.is_none_or(|o| c.services.iter().any(|s| s.id == id && s.owner == o));
    let edges: Vec<_> = c
        .links
        .iter()
        .filter_map(|l| {
            let k = c.contracts.iter().find(|k| k.id == l.contract)?;
            if kind.is_some_and(|v| v != k.kind) || (!owned(&l.consumer) && !owned(&k.provider)) {
                return None;
            }
            let (from, to) = if k.kind == Kind::Event {
                (&k.provider, &l.consumer)
            } else {
                (&l.consumer, &k.provider)
            };
            Some(Edge {
                from: from.clone(),
                to: to.clone(),
                kind: k.kind,
                id: k.id.clone(),
                label: k.name.clone(),
            })
        })
        .collect();
    let nodes = c
        .services
        .iter()
        .filter(|s| {
            (owned(&s.id)
                && kind.is_none_or(|v| {
                    c.contracts
                        .iter()
                        .any(|k| k.kind == v && k.provider == s.id)
                }))
                || edges.iter().any(|e| e.from == s.id || e.to == s.id)
        })
        .map(|s| Node {
            id: s.id.clone(),
            name: s.name.clone(),
            detail: s.owner.clone(),
            external: c
                .contracts
                .iter()
                .any(|k| k.provider == s.id && k.kind == Kind::External),
        })
        .collect();
    (nodes, edges)
}

struct Synapse {
    focus: gpui::FocusHandle,
    page: Page,
    history: History,
    catalog: Option<Opened>,
    analysis: Option<Analysis>,
    changes: Option<changes::Changes>,
    review: Option<review::Review>,
    graph: Graph,
    selected: Option<String>,
    inspector: Inspector,
    status: String,
    busy: bool,
    pending: Option<PathBuf>,
    search: Entity<InputState>,
    branch: Entity<InputState>,
    kind: Option<Kind>,
    portal: portal::Portal,
    hide_left: bool,
    hide_right: bool,
}
impl Synapse {
    fn new(history: History, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Найти в проекте"));
        let branch = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value("main")
                .placeholder("Ветка каталога")
        });
        cx.subscribe(&search, |s, field, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                if s.page == Page::Analysis {
                    s.selected = None;
                } else if s.page == Page::Catalog
                    && !s.inspector.editing()
                    && let (Some(id), Some(c)) = (&s.selected, &s.catalog)
                    && !field.read(cx).value().trim().is_empty()
                    && !c
                        .visible()
                        .catalog
                        .search(&field.read(cx).value(), usize::MAX)
                        .iter()
                        .any(|hit| &hit.id == id)
                {
                    s.select(None);
                }
                cx.notify()
            }
            InputEvent::PressEnter { .. } if s.page == Page::Catalog => {
                let query = field.read(cx).value();
                if let Some(c) = &s.catalog
                    && !query.trim().is_empty()
                    && let Some(hit) = c.visible().catalog.search(&query, 1).first()
                {
                    s.select(Some(hit.id.clone()));
                    cx.notify();
                }
            }
            _ => {}
        })
        .detach();
        cx.subscribe(&branch, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                s.connect_pending(cx)
            }
        })
        .detach();
        Self {
            focus,
            page: Page::Projects,
            history,
            catalog: None,
            analysis: None,
            changes: None,
            review: None,
            graph: Graph::default(),
            selected: None,
            inspector: Inspector::default(),
            status: String::new(),
            busy: false,
            pending: None,
            search,
            branch,
            kind: None,
            portal: Default::default(),
            hide_left: false,
            hide_right: false,
        }
    }
    fn can_leave(&mut self) -> bool {
        if self.review.as_ref().is_some_and(|r| r.editing()) {
            self.status = "Сохраните изменения каталога или отмените редактирование.".into();
            return false;
        }
        if self.inspector.editing() {
            self.hide_right = false;
            self.status = "Сначала сохраните или закройте форму решения".into();
            return false;
        }
        !self.busy
    }
    fn select(&mut self, id: Option<String>) {
        if !self.can_leave() {
            return;
        }
        self.selected = id;
        self.inspector = Inspector::default();
        if self.selected.is_some() {
            self.hide_right = false
        }
    }
    fn switch(&mut self, page: Page, win: &mut Window, cx: &mut Context<Self>) {
        if self.page == page || !self.can_leave() {
            return;
        }
        self.pending = None;
        self.page = page;
        self.reset();
        win.focus(&self.focus, cx);
        self.search
            .update(cx, |field, cx| field.set_value("", win, cx));
    }
    fn reset(&mut self) {
        self.review = None;
        self.selected = None;
        self.inspector = Inspector::default();
        self.status.clear();
        self.kind = None;
        self.portal = Default::default();
        self.graph = Graph::default();
    }
    fn new_catalog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        let Some(home) = std::env::home_dir() else {
            self.status = "Не удалось определить домашнюю папку.".into();
            cx.notify();
            return;
        };
        let picker = cx.prompt_for_new_path(&home, Some("team-catalog"));
        self.busy = true;
        cx.spawn_in(win, async move |this, cx| {
            let path = picker.await;
            let _ = this.update_in(cx, |s, win, cx| {
                s.busy = false;
                match path {
                    Ok(Ok(Some(path))) if matches!(path.try_exists(), Ok(false)) => {
                        s.switch(Page::Projects, win, cx);
                        s.start_catalog(path, win, cx);
                    }
                    Ok(Ok(Some(_))) => s.status = "Выберите новое имя папки для каталога.".into(),
                    Ok(Ok(None)) => (),
                    _ => s.status = "Не удалось выбрать место для каталога".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, catalog: bool, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                if catalog {
                    "Выбрать каталог"
                } else {
                    "Выбрать исходники"
                }
                .into(),
            ),
        });
        self.busy = true;
        cx.spawn_in(win, async move |this, cx| {
            let picked = picker.await;
            let _ = this.update_in(cx, |s, win, cx| {
                s.busy = false;
                match picked {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(root) = paths.pop() {
                            if catalog {
                                if !s.page.attach_catalog(s.catalog.is_some()) {
                                    s.switch(Page::Projects, win, cx);
                                }
                                s.pending = Some(root);
                                s.branch.update(cx, |f, cx| {
                                    f.set_value("main", win, cx);
                                    f.focus(win, cx)
                                });
                            } else {
                                s.open_sources(root, win, cx)
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => s.status = "Не удалось выбрать папку".into(),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn open_example(
        &mut self,
        snapshot: Result<Snapshot, String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_leave() {
            return;
        }
        let shared = match snapshot {
            Ok(s) => s,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        self.switch(Page::Catalog, win, cx);
        self.analysis = None;
        self.changes = None;
        self.catalog = Some(Opened {
            project: None,
            shared,
            draft: None,
            branch: String::new(),
            root: PathBuf::new(),
        });
    }
    fn open_sources(&mut self, root: PathBuf, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        if !self.page.attach_sources(self.analysis.is_some()) || self.example() {
            self.catalog = None;
        }
        self.changes = None;
        self.switch(Page::Analysis, win, cx);
        self.search.update(cx, |f, cx| f.set_value("", win, cx));
        self.scan(root, false, cx)
    }
    fn connect_pending(&mut self, cx: &mut Context<Self>) {
        if let Some(root) = self.pending.clone() {
            let branch = self.branch.read(cx).value().trim().to_owned();
            if branch.is_empty() {
                self.status = "Укажите локальную ветку".into();
                cx.notify();
                return;
            }
            self.connect(root, branch, cx)
        }
    }
    fn connect(&mut self, root: PathBuf, branch: String, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        self.busy = true;
        self.status = "Читаю каталог…".into();
        let task = cx.background_spawn(async move { Opened::open(root, branch) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(c) => {
                        s.reset();
                        s.pending = None;
                        if !s.page.attach_catalog(s.catalog.is_some()) {
                            s.analysis = None;
                        }
                        s.page = Page::Catalog;
                        s.changes = None;
                        let sources = s
                            .history
                            .entries
                            .iter()
                            .find(|e| e.root == c.root && e.branch.as_ref() == Some(&c.branch))
                            .and_then(|e| e.sources.clone());
                        s.catalog = Some(c);
                        s.remember_project();
                        if let Some(root) = sources
                            && s.analysis.is_none()
                        {
                            s.scan(root, false, cx)
                        }
                    }
                    Err(e) => s.status = e,
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    fn example(&self) -> bool {
        self.catalog.as_ref().is_some_and(|c| c.project.is_none())
    }
    fn remember_project(&mut self) {
        if self.example() {
            return;
        }
        let save = if let Some(c) = &self.catalog {
            self.history.remember_catalog(
                c.root.clone(),
                c.branch.clone(),
                c.shared.catalog.project.name.clone(),
                self.analysis.as_ref().map(|a| a.root.clone()),
            )
        } else if let Some(a) = &self.analysis {
            self.history
                .remember(a.root.clone(), None, basename(&a.root))
        } else {
            return;
        };
        if let Err(e) = save {
            self.status = e
        }
    }
    fn reload(&mut self, draft: bool, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        if let Some(c) = &mut self.catalog {
            self.status.clear();
            match c.refresh(draft) {
                Ok(_) => {
                    self.changes = None;
                    self.select(None);
                    self.kind = None;
                    self.portal.clear_filters();
                    self.graph = Graph::default();
                }
                Err(e) => self.status = e,
            }
            cx.notify()
        }
    }
    fn scan(&mut self, root: PathBuf, rescan: bool, cx: &mut Context<Self>) {
        if !self.can_leave() {
            return;
        }
        self.busy = true;
        if !rescan {
            self.analysis = None;
        }
        self.status = "Анализирую локальные коммиты…".into();
        let path = root.clone();
        let task = cx.background_spawn(async move { synapse_core::discover(&path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(scan) => {
                        let old = s.analysis.as_ref().filter(|a| rescan && a.root == root);
                        let analysis = Analysis::new(root.clone(), scan, old);
                        s.reset();
                        s.changes = None;
                        s.analysis = Some(analysis);
                        s.remember_project();
                    }
                    Err(e) => s.status = e,
                }
                cx.notify();
            });
        })
        .detach();
    }
}
fn basename(root: &Path) -> String {
    root.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}

actions!(
    synapse,
    [Quit, Search, Projects, NewCatalog, OpenCatalog, OpenSources]
);
fn main() {
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-k", Search, None),
                KeyBinding::new("cmd-n", NewCatalog, None),
                KeyBinding::new("cmd-o", OpenCatalog, None),
                KeyBinding::new("cmd-shift-o", OpenSources, None),
                KeyBinding::new("cmd-1", Projects, None),
            ]);
            cx.set_menus([
                Menu::new("Synapse").items([MenuItem::action("Завершить Synapse", Quit)]),
                Menu::new("Файл").items([
                    MenuItem::action("Проекты", Projects),
                    MenuItem::action("Новый каталог…", NewCatalog),
                    MenuItem::action("Открыть каталог…", OpenCatalog),
                    MenuItem::action("Анализ исходников…", OpenSources),
                    MenuItem::action("Поиск", Search),
                ]),
            ]);
            let bounds = Bounds::centered(None, size(px(1380.), px(860.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(1020.), px(620.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Synapse".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(14.), px(13.))),
                    }),
                    ..Default::default()
                },
                |win, cx| {
                    let app = cx.new(|cx| Synapse::new(History::load(), win, cx));
                    let weak = app.downgrade();
                    win.on_window_should_close(cx, move |_, cx| {
                        weak.update(cx, |s, cx| {
                            let allow = s.can_leave();
                            cx.notify();
                            allow
                        })
                        .unwrap_or(true)
                    });
                    cx.new(|cx| Root::new(app, win, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[gpui::test]
    fn explore_catalog_without_a_clone(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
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
        click(cx, "Новый каталог");
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        app.read_with(cx, |s, _| assert!(!s.busy && s.page == Page::Projects));
        click(cx, "example-booking");
        app.read_with(cx, |s, _| {
            assert!(s.page == Page::Catalog);
            assert!(s.history.entries.is_empty());
            assert_eq!(
                s.catalog.as_ref().unwrap().visible().catalog.project.id,
                "booking"
            );
        });
        click(cx, "filter-ЖИЗНЕННЫЙ ЦИКЛ-production");
        click(cx, "filter-СИСТЕМЫ-Бронирование");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for other in ["service-web", "service-payments", "service-notifications"] {
            assert!(cx.debug_bounds(other).is_none());
        }
        click(cx, "service-bookings");
        app.read_with(cx, |s, _| {
            assert_eq!(s.selected.as_deref(), Some("bookings"))
        });
        click(cx, "view-quality");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            cx.debug_bounds("filter-КОМАНДЫ-Финансовые операции")
                .is_none()
        );
        click(cx, "view-map");
        click(cx, "view-services");
        click(cx, "service-bookings");
        cx.dispatch_action(Search);
        cx.simulate_input("nomatch");
        app.read_with(cx, |s, _| assert!(s.selected.is_none()));
        click(cx, "view-services");
        cx.dispatch_action(Search);
        app.read_with(cx, |s, cx| assert!(s.search.read(cx).value().is_empty()));
        cx.simulate_input("billing");
        app.read_with(cx, |s, cx| assert_eq!(s.search.read(cx).value(), "billing"));
        cx.simulate_keystrokes("enter");
        app.read_with(cx, |s, _| {
            assert_eq!(s.selected.as_deref(), Some("payments"))
        });
        click(cx, "Проекты");
        click(cx, "example-pilot");
        app.read_with(cx, |s, cx| {
            assert!(s.history.entries.is_empty());
            assert_eq!(
                s.catalog.as_ref().unwrap().visible().catalog.project.id,
                "prometheus-pilot"
            );
            assert!(s.selected.is_none());
            assert!(s.search.read(cx).value().is_empty());
        });
        click(cx, "Проекты");
        click(cx, "Новый каталог");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fresh");
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.run_until_parked();
        app.read_with(cx, |s, _| {
            assert!(s.page == Page::Review && s.review.is_some() && s.catalog.is_none());
            assert!(!path.exists());
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("Редактор").is_some());
        cx.dispatch_action(Search);
        cx.simulate_input("hidden");
        app.read_with(cx, |s, cx| assert!(s.search.read(cx).value().is_empty()));
    }

    #[gpui::test]
    fn click_between_workspaces(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        assert!(
            std::process::Command::new("git")
                .args(["init", "-q"])
                .arg(dir.path())
                .status()
                .unwrap()
                .success()
        );
        let mut app = None;
        let (_, cx) = cx.add_window_view(|win, cx| {
            let view = cx.new(|cx| Synapse::new(History::default(), win, cx));
            app = Some(view.clone());
            Root::new(view, win, cx)
        });
        let app = app.unwrap();
        app.update(cx, |v, cx| {
            v.catalog = Some(Opened {
                project: Some(Project::open(dir.path(), "main").unwrap()),
                shared: Snapshot::demo().unwrap(),
                draft: None,
                branch: "main".into(),
                root: dir.path().to_owned(),
            });
            let scan = synapse_core::Scan {
                repos: vec![synapse_core::Repository {
                    name: "api".into(),
                    root: dir.path().to_owned(),
                    branch: "main".into(),
                    revision: "01234567".into(),
                    files: 1,
                }],
                ..Default::default()
            };
            v.analysis = Some(Analysis::new(dir.path().into(), scan, None));
            cx.notify();
        });
        for (tab, page) in [
            ("Каталог", Page::Catalog),
            ("Анализ кода", Page::Analysis),
            ("Изменения", Page::Changes),
            ("Редактор", Page::Review),
            ("Промпт", Page::Prompt),
            ("Правила", Page::Rules),
            ("Каталог", Page::Catalog),
        ] {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let pos = cx.debug_bounds(tab).expect(tab).center();
            cx.simulate_click(pos, Default::default());
            app.read_with(cx, |s, _| {
                assert!(s.page == page, "{tab}");
                assert!(s.analysis.is_some() && s.catalog.is_some());
            });
        }
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.dispatch_action(Search);
        cx.simulate_input("booking.cancelled");
        cx.simulate_keystrokes("enter");
        app.read_with(cx, |v, _| {
            assert_eq!(v.selected.as_deref(), Some("cancelled"))
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    #[test]
    fn link_tabs_only_when_adding_a_missing_view() {
        assert!(Page::Catalog.attach_catalog(false));
        assert!(!Page::Catalog.attach_catalog(true));
        assert!(!Page::Projects.attach_catalog(false));
        assert!(!Page::Analysis.attach_catalog(false));
        assert!(Page::Analysis.attach_sources(false));
        assert!(!Page::Analysis.attach_sources(true));
        assert!(!Page::Projects.attach_sources(false));
    }
    #[test]
    fn catalog_keeps_roles_distinct_from_arrows() {
        let c = synapse_core::Snapshot::demo().unwrap().catalog;
        let (_, edges) = catalog_graph(&c, None, None);
        assert_eq!(edges.len(), c.links.len());
        for (link, edge) in c.links.iter().zip(edges) {
            let contract = c.contracts.iter().find(|c| c.id == link.contract).unwrap();
            let (from, to) = if contract.kind == synapse_core::Kind::Event {
                (&contract.provider, &link.consumer)
            } else {
                (&link.consumer, &contract.provider)
            };
            assert_eq!((&edge.from, &edge.to), (from, to));
        }
    }
}
