use std::{path::PathBuf, sync::Mutex};
use synapse_core::{Scan, discover, rules};
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[derive(Default)]
pub struct Sources(Mutex<Vec<(String, PathBuf)>>);

impl Sources {
    fn root(&self, name: &str) -> Result<PathBuf, String> {
        let roots = self.0.lock().unwrap();
        let (_, root) = roots
            .iter()
            .find(|(key, _)| key == name)
            .ok_or("Сначала выберите папку проектов.")?;
        if root.canonicalize().as_ref().ok() != Some(root)
            || !root
                .join(".git")
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir())
        {
            return Err("Репозиторий изменился. Повторите анализ.".into());
        }
        Ok(root.clone())
    }
}

#[tauri::command]
pub async fn analyze(
    window: WebviewWindow,
    sources: State<'_, Sources>,
    root: Option<PathBuf>,
) -> Result<Option<(PathBuf, Scan)>, String> {
    let path = if let Some(path) = root {
        if !path.is_absolute() || !path.is_dir() {
            return Err("Папка анализа недоступна. Выберите её заново.".into());
        }
        path
    } else {
        let Some(folder) = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Папка с Git-репозиториями сервисов")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        folder
            .into_path()
            .map_err(|_| "Выберите локальную папку.")?
    };
    sources.0.lock().unwrap().clear();
    let (path, scan) =
        tauri::async_runtime::spawn_blocking(move || discover(&path).map(|scan| (path, scan)))
            .await
            .map_err(|_| "Анализ прерван.")??;
    *sources.0.lock().unwrap() = scan
        .repos
        .iter()
        .map(|r| (r.name.clone(), r.root.clone()))
        .collect();
    Ok(Some((path, scan)))
}

#[tauri::command]
pub fn forget_sources(sources: State<'_, Sources>) {
    sources.0.lock().unwrap().clear();
}

#[tauri::command]
pub fn preview_rule(
    sources: State<'_, Sources>,
    repo: String,
    file: String,
) -> Result<String, String> {
    rules::preview(&sources.root(&repo)?, &file)
}

#[tauri::command]
pub async fn apply_rule(
    window: WebviewWindow,
    sources: State<'_, Sources>,
    repo: String,
    file: String,
    expected: String,
) -> Result<bool, String> {
    let root = sources.root(&repo)?;
    let block = rules::preview(&root, &file)?;
    if block != expected {
        return Err("Обновите предпросмотр.".into());
    }
    if !window
        .dialog()
        .message(format!(
            "Добавить правило Synapse в {}?\n\n{}",
            root.join(&file).display(),
            block.trim()
        ))
        .parent(&window)
        .title("Изменить инструкции проекта")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Добавить".into(),
            "Отмена".into(),
        ))
        .blocking_show()
    {
        return Ok(false);
    }
    if sources.root(&repo)? != root {
        return Err("Повторите анализ.".into());
    }
    rules::apply(&root, &file, &block)?;
    Ok(true)
}
