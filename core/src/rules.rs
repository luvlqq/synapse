use std::path::Path;

pub fn preview(root: &Path, file: &str) -> Result<String, String> {
    rule(root, file, None)
}

pub fn apply(root: &Path, file: &str, expected: &str) -> Result<(), String> {
    rule(root, file, Some(expected)).map(drop)
}

#[cfg(not(unix))]
fn rule(_: &Path, _: &str, _: Option<&str>) -> Result<String, String> {
    Err("Установка правила доступна только на macOS и Unix.".into())
}

#[cfg(unix)]
fn rule(root: &Path, file: &str, expected: Option<&str>) -> Result<String, String> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::{
        fs::File,
        io::{Read, Write},
        os::unix::fs::MetadataExt,
    };

    const MARKER: &str = "<!-- synapse:contracts -->";
    const RULE: &str = "## Synapse · актуальность контрактов

При изменении схемы, маршрута, RPC, события или места вызова проверь влияние на поставщика и потребителей.
Обнови в рабочей копии связанного каталога Synapse файл `catalog.yaml` — `contracts`, `links`, версии схем, ссылки на код, даты проверки и сценарии QA в `checks`. Указывай только подтверждённые сведения.
Если каталог не определён или недоступен, предложи изменения в ответе и уточни путь.
Не включай секреты, личные данные и локальные пути. Не выполняй автоматический commit или push.
";
    const LIMIT: u64 = 256 * 1024;
    if !matches!(file, "AGENTS.md" | "CLAUDE.md") {
        return Err("Выберите AGENTS.md или CLAUDE.md.".into());
    }
    let flags = OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let dir = open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | flags,
        Mode::empty(),
    )
    .map_err(|_| "Папка репозитория недоступна.")?;
    let access = if expected.is_some() {
        OFlags::RDWR | OFlags::APPEND
    } else {
        OFlags::RDONLY
    };
    let mut block = format!("{MARKER}\n{RULE}");
    let mut f = match openat(&dir, file, access | flags, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) => match expected {
            None => return Ok(block),
            Some(s) if s != block => return Err("Обновите предпросмотр правила.".into()),
            Some(_) => openat(
                dir,
                file,
                flags | access | OFlags::CREATE | OFlags::EXCL,
                Mode::RUSR | Mode::WUSR,
            )
            .map(File::from)
            .map_err(|_| "Не удалось создать файл. Обновите предпросмотр.")?,
        },
        Err(_) => {
            return Err(format!(
                "Не удалось открыть {file}. Проверьте права и отсутствие симлинка."
            ));
        }
    };
    if expected.is_some() {
        f.try_lock().map_err(|_| "Файл занят. Повторите попытку.")?;
    }
    let meta = f.metadata().map_err(|_| "Не удалось проверить файл.")?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err("Выберите обычный файл без ссылок.".into());
    }
    let mut text = String::new();
    (&f).take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Проверьте доступ к файлу и кодировку UTF-8.")?;
    if text.len() as u64 > LIMIT || text.contains('\0') {
        return Err("Ожидается текстовый файл до 256 КиБ.".into());
    }
    if text.contains(MARKER) {
        return Err(format!("Правило Synapse уже есть в {file}."));
    }
    if file == "CLAUDE.md"
        && text
            .split_whitespace()
            .any(|t| matches!(t, "@AGENTS.md" | "@./AGENTS.md"))
    {
        return Err("CLAUDE.md уже импортирует AGENTS.md. Добавьте правило в AGENTS.md.".into());
    }
    if !text.is_empty() && !text.ends_with("\n\n") && !text.ends_with("\r\n\r\n") {
        block.insert_str(0, if text.ends_with('\n') { "\n" } else { "\n\n" });
    }
    if text.contains("\r\n") {
        block = block.replace('\n', "\r\n");
    }
    if let Some(expected) = expected {
        if block != expected {
            return Err("Обновите предпросмотр правила.".into());
        }
        f.write_all(block.as_bytes())
            .map_err(|_| format!("Ошибка записи. Проверьте {file}."))?;
    }
    Ok(block)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn only_appends_the_preview_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = "AGENTS.md";
        let target = root.join(file);
        let empty = preview(root, file).unwrap();
        assert!(!target.exists());
        assert!(empty.contains("catalog.yaml") && empty.contains("links"));
        assert!(apply(root, file, "injected").is_err());
        assert!(!target.exists());
        fs::write(&target, "# Local").unwrap();
        assert!(apply(root, file, &empty).is_err());
        let block = preview(root, file).unwrap();
        assert!(block.starts_with("\n\n"));
        apply(root, file, &block).unwrap();
        assert!(preview(root, file).is_err());
        assert!(apply(root, file, &block).is_err());
        assert_eq!(
            fs::read_to_string(target).unwrap(),
            format!("# Local{block}")
        );
    }

    #[test]
    fn claude_import_uses_agents_rule() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = "CLAUDE.md";
        let block = preview(root, file).unwrap();
        apply(root, file, &block).unwrap();
        assert_eq!(fs::read_to_string(root.join(file)).unwrap(), block);
        fs::write(root.join(file), "@AGENTS.md\n").unwrap();
        assert!(preview(root, file).unwrap_err().contains("AGENTS.md"));
        assert!(apply(root, file, &block).is_err());
    }

    #[test]
    fn keeps_crlf_and_respects_concurrent_writers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = "AGENTS.md";
        let target = root.join(file);
        fs::write(&target, "# Local\r\n").unwrap();
        let block = preview(root, file).unwrap();
        assert!(block.starts_with("\r\n<!--"));
        let locked = fs::File::open(&target).unwrap();
        locked.lock().unwrap();
        assert!(apply(root, file, &block).is_err());
        assert_eq!(fs::read_to_string(target).unwrap(), "# Local\r\n");
    }

    #[test]
    fn refuses_unsafe_targets_even_after_preview() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = "AGENTS.md";
        let block = preview(root, file).unwrap();
        for path in ["../AGENTS.md", ".git/config", "CLAUDE.md/foo"] {
            assert!(apply(root, path, &block).is_err());
        }
        let other = root.join("other");
        fs::write(&other, "").unwrap();
        let target = root.join(file);
        symlink(&other, &target).unwrap();
        assert!(apply(root, file, &block).is_err());
        fs::remove_file(&target).unwrap();
        fs::hard_link(&other, &target).unwrap();
        assert!(apply(root, file, &block).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "");
    }
}
