use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub root: PathBuf,
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<PathBuf>,
    pub name: String,
    pub opened: u64,
    pub starred: bool,
}

impl Entry {
    fn valid(&self) -> bool {
        let text = |value: &str| !value.trim().is_empty() && !value.contains(['\n', '\r', '\0']);
        let valid_path = |path: &Path| {
            path.is_absolute()
                && path.to_str().is_some_and(|s| {
                    text(s)
                        && !s.starts_with("//")
                        && !s.split(['/', '\\']).any(|segment| segment == "..")
                })
        };
        valid_path(&self.root)
            && self.sources.as_deref().is_none_or(valid_path)
            && self.branch.as_deref().is_none_or(text)
            && text(&self.name)
            && (1..=8640000000000000).contains(&self.opened)
    }
}

fn decode(bytes: &[u8]) -> Option<Vec<Entry>> {
    let rows = serde_json::from_slice::<Vec<serde_json::Value>>(bytes).ok()?;
    Some(
        rows.into_iter()
            .filter_map(|row| serde_json::from_value(row).ok())
            .filter(Entry::valid)
            .collect(),
    )
}

#[cfg(target_os = "macos")]
fn legacy(base: &Path) -> Option<Vec<Entry>> {
    // shortcut: the existing macOS app stores UTF-16LE in WebKit's first-party
    // store. Add another decoder only if migrating a different WebKit version.
    const QUERY: &str = "SELECT hex(value) FROM ItemTable
        WHERE key='synapse.projects.v1' AND length(value)<=1048576 LIMIT 1";
    for dir in fs::read_dir(base.canonicalize().ok()?).ok()?.flatten() {
        let db = dir
            .path()
            .join(dir.file_name())
            .join("LocalStorage/localstorage.sqlite3");
        if !db.is_file() || db.canonicalize().as_ref().ok() != Some(&db) {
            continue;
        }
        let output = std::process::Command::new("/usr/bin/sqlite3")
            .args(["-safe", "-batch", "-init", "/dev/null", "-readonly"])
            .arg(db)
            .arg(QUERY)
            .output()
            .ok()?;
        if !output.status.success() || output.stdout.is_empty() {
            continue;
        }
        let hex = std::str::from_utf8(&output.stdout).ok()?.trim();
        if !hex.is_ascii() || !hex.len().is_multiple_of(4) {
            continue;
        }
        let utf16 = (0..hex.len())
            .step_by(4)
            .map(|i| u16::from_str_radix(&hex[i..i + 4], 16).map(u16::swap_bytes))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if let Some(entries) = decode(String::from_utf16(&utf16).ok()?.as_bytes()) {
            return Some(entries);
        }
    }
    None
}

#[derive(Default)]
pub struct History {
    pub entries: Vec<Entry>,
    file: Option<PathBuf>,
}

impl History {
    pub fn load() -> Self {
        let Some(home) = std::env::home_dir() else {
            return Self::default();
        };
        #[cfg(target_os = "macos")]
        let base = home.join("Library/Application Support");
        #[cfg(not(target_os = "macos"))]
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let file = base.join("dev.synapse.catalog/projects.json");
        #[cfg(target_os = "macos")]
        if matches!(file.try_exists(), Ok(false)) {
            return Self {
                entries: legacy(
                    &home.join("Library/WebKit/dev.synapse.catalog/WebsiteData/Default"),
                )
                .unwrap_or_default(),
                file: Some(file),
            };
        }
        Self::from_path(file)
    }

    fn from_path(file: PathBuf) -> Self {
        let entries = match fs::read(&file) {
            Ok(data) => decode(&data),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Vec::new()),
            Err(_) => None,
        };
        match entries {
            Some(entries) => Self {
                entries,
                file: Some(file),
            },
            None => Self::default(),
        }
    }

    pub fn remember(
        &mut self,
        root: PathBuf,
        branch: Option<String>,
        name: String,
    ) -> Result<(), String> {
        self.store(root, branch, name, None)
    }

    pub fn remember_catalog(
        &mut self,
        root: PathBuf,
        branch: String,
        name: String,
        sources: Option<PathBuf>,
    ) -> Result<(), String> {
        self.store(root, Some(branch), name, sources)
    }
    fn store(
        &mut self,
        root: PathBuf,
        branch: Option<String>,
        name: String,
        sources: Option<PathBuf>,
    ) -> Result<(), String> {
        let mut entry = Entry {
            root,
            branch,
            sources,
            name,
            opened: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            starred: false,
        };
        if !entry.valid() {
            return Err("Проверьте путь, ветку и название проекта.".into());
        }
        if let Some(index) = self
            .entries
            .iter()
            .position(|e| e.root == entry.root && e.branch == entry.branch)
        {
            let old = self.entries.remove(index);
            entry.starred = old.starred;
            entry.sources = entry.sources.or(old.sources);
        }
        if let Some(path) = &entry.sources
            && let Some(i) = self
                .entries
                .iter()
                .position(|e| e.root == *path && e.branch.is_none())
        {
            entry.starred |= self.entries.remove(i).starred;
        }
        self.entries.insert(0, entry);
        self.save()
    }

    pub fn star(&mut self, index: usize) -> Result<(), String> {
        let e = self.entries.get_mut(index).ok_or("Запись не найдена")?;
        e.starred = !e.starred;
        self.save()
    }

    pub fn forget(&mut self, index: usize) -> Result<(), String> {
        if index >= self.entries.len() {
            return Err("Запись не найдена".into());
        }
        self.entries.remove(index);
        self.save()
    }

    fn save(&mut self) -> Result<(), String> {
        let mut recent = 0;
        self.entries.retain(|entry| {
            entry.starred || {
                recent += 1;
                recent <= 15
            }
        });
        let file = self
            .file
            .as_ref()
            .ok_or("История недоступна. Изменения останутся в памяти до выхода.")?;
        write_atomic(file, &self.entries)
            .map_err(|e| format!("Не удалось сохранить историю в {}. {e}", file.display()))
    }
}

fn write_atomic(file: &Path, entries: &[Entry]) -> io::Result<()> {
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        f.write_all(&serde_json::to_vec(entries)?)?;
        f.sync_all()?;
        fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_favorite_reopens_with_its_sources_only_for_that_branch() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects.json");
        let mut h = History::from_path(file.clone());
        let root = tmp.path().join("catalog");
        let sources = tmp.path().join("code");
        h.remember(sources.clone(), None, "code".into()).unwrap();
        h.star(0).unwrap();
        h.remember_catalog(
            root.clone(),
            "main".into(),
            "api".into(),
            Some(sources.clone()),
        )
        .unwrap();
        h.remember(root.clone(), Some("main".into()), "api".into())
            .unwrap();
        h.remember(root.clone(), Some("other".into()), "api".into())
            .unwrap();
        let h = History::from_path(file);
        assert_eq!(h.entries.len(), 2);
        assert!(h.entries[1].starred);
        assert_eq!(h.entries[1].sources, Some(sources));
        assert_eq!(h.entries[0].sources, None);
    }
    #[test]
    fn invalid_paths_are_never_clickable_and_corruption_is_preserved() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects.json");
        fs::write(
            &file,
            br#"[{"root":"/a/../tmp","branch":null,"opened":1,"name":"X","starred":false},null]"#,
        )
        .unwrap();
        assert!(History::from_path(file.clone()).entries.is_empty());
        fs::write(&file, b"{").unwrap();
        let mut h = History::from_path(file.clone());
        assert!(h.remember(tmp.path().into(), None, "New".into()).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn legacy_reads_only_synapse_history_and_keeps_cyrillic() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("hash/hash/LocalStorage");
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("localstorage.sqlite3");
        let row =
            r#"[{"root":"/tmp/path","branch":"main","opened":11,"name":"Проект","starred":true}]"#;
        let blob = row
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let query = format!(
            "CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value BLOB); INSERT INTO ItemTable VALUES ('other', X'00'), ('synapse.projects.v1', X'{blob}');"
        );
        assert!(
            std::process::Command::new("/usr/bin/sqlite3")
                .args(["-batch", "-init", "/dev/null"])
                .arg(db)
                .arg(query)
                .status()
                .unwrap()
                .success()
        );
        let entries = legacy(tmp.path()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Проект");
        assert!(entries[0].starred);
    }
    #[test]
    fn catalog_and_analysis_are_distinct_and_favorites_survive_eviction() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects.json");
        let mut h = History::from_path(file.clone());
        let root = tmp.path().join("repo");
        h.remember(root.clone(), Some("main".into()), "Old".into())
            .unwrap();
        h.star(0).unwrap();
        h.remember(root.clone(), Some("main".into()), "New".into())
            .unwrap();
        h.remember(root.clone(), None, "scan".into()).unwrap();
        h.remember(root, Some("dev".into()), "Other".into())
            .unwrap();
        assert_eq!(h.entries.len(), 3);
        assert!(h.entries[2].starred);
        for n in 0..18 {
            h.remember(tmp.path().join(n.to_string()), None, n.to_string())
                .unwrap();
        }
        let mut h = History::from_path(file.clone());
        assert_eq!(h.entries.len(), 16);
        assert_eq!(h.entries[15].name, "New");
        h.forget(0).unwrap();
        assert_eq!(History::from_path(file).entries[0].name, "16");
        assert!(h.star(20).is_err());
    }
}
