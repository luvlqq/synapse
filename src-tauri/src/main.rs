mod analysis;
use std::{path::PathBuf, sync::Mutex};
use synapse_core::{Decision, Hit, Impact, Project, Snapshot};
use tauri::State;

#[derive(Default)]
struct Workspace {
    project: Option<Project>,
    shared: Option<Snapshot>,
    draft: Option<Snapshot>,
}

impl Workspace {
    fn visible(&self) -> Result<&Snapshot, String> {
        self.draft
            .as_ref()
            .or(self.shared.as_ref())
            .ok_or_else(|| "Откройте каталог".into())
    }

    fn repository(&self) -> Result<&Project, String> {
        self.project
            .as_ref()
            .ok_or_else(|| "Откройте рабочую копию каталога".into())
    }
}

type Session<'a> = State<'a, Mutex<Workspace>>;

#[tauri::command]
fn connect(state: Session, root: PathBuf, branch: String) -> Result<Snapshot, String> {
    let mut w = state.lock().unwrap();
    *w = Workspace::default();
    let mut project = Project::open(&root, &branch)?;
    let snapshot = project.refresh()?;
    w.project = Some(project);
    w.shared = Some(snapshot.clone());
    Ok(snapshot)
}

#[tauri::command]
fn reload(state: Session, draft: bool) -> Result<Snapshot, String> {
    let mut w = state.lock().unwrap();
    if let Some(p) = &mut w.project {
        let shared = p.refresh()?;
        w.draft = if draft {
            let mut local = p.draft()?;
            local
                .warnings
                .extend(shared.warnings.iter().skip(1).cloned());
            Some(local)
        } else {
            None
        };
        w.shared = Some(shared);
    }
    w.visible().cloned()
}

#[tauri::command]
fn search(state: Session, query: String) -> Result<Vec<Hit>, String> {
    Ok(state
        .lock()
        .unwrap()
        .visible()?
        .catalog
        .search(&query, usize::MAX))
}

#[tauri::command]
fn impact(state: Session, id: String) -> Result<Impact, String> {
    state.lock().unwrap().visible()?.catalog.impact(&id)
}

#[tauri::command]
fn report(state: Session, id: String) -> Result<String, String> {
    let w = state.lock().unwrap();
    let shared = w.shared.as_ref().ok_or("Откройте общий снимок")?;
    if w.draft.is_some() && !shared.catalog.contracts.iter().any(|c| c.id == id) {
        return Err(
            "Контракта ещё нет в общем снимке. Экспорт станет доступен после публикации.".into(),
        );
    }
    shared.markdown(&id)
}

#[tauri::command]
fn preview(state: Session, decision: Decision) -> Result<String, String> {
    state.lock().unwrap().repository()?.preview(&decision)
}

#[tauri::command]
fn save(state: Session, decision: Decision) -> Result<(), String> {
    state.lock().unwrap().repository()?.save(&decision)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(Mutex::new(Workspace::default()))
        .manage(analysis::Sources::default())
        .invoke_handler(tauri::generate_handler![
            connect,
            reload,
            search,
            impact,
            report,
            preview,
            save,
            analysis::analyze,
            analysis::forget_sources,
            analysis::preview_rule,
            analysis::apply_rule
        ])
        .run(tauri::generate_context!())
        .expect("Не удалось запустить Synapse");
}
