use serde_json::json;
use std::{
    io::{self, Write},
    path::Path,
    process::ExitCode,
};
use synapse_core::Project;

fn check() -> Result<ExitCode, &'static str> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, branch] = args.as_slice() else {
        return Err("Usage: synapse-check <repo> <branch>");
    };
    let branch = branch.to_str().ok_or("Некорректное имя ветки.")?;
    let snapshot = Project::open(Path::new(root), branch)
        .and_then(|mut project| project.refresh())
        .map_err(|_| "Проверьте локальный репозиторий, ветку и формат каталога в коммите.")?;
    let issues = snapshot.catalog.quality();
    let report = json!({
        "project_id": snapshot.catalog.project.id,
        "version": snapshot.version,
        "issues": issues,
    });
    writeln!(io::stdout().lock(), "{report}").map_err(|_| "Не удалось записать отчёт.")?;
    Ok(if issues.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    check().unwrap_or_else(|message| {
        eprintln!("{message}");
        ExitCode::from(2)
    })
}
