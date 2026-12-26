use crate::{Catalog, Decision, Snapshot};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub struct Project {
    root: PathBuf,
    reference: String,
    shared: Option<Snapshot>,
}
pub struct Working {
    yaml: String,
    pub catalog: Catalog,
}

impl Catalog {
    pub fn to_yaml(&self) -> Result<String, String> {
        self.validate()?;
        let mut data = serde_yaml_ng::to_value(self).map_err(|e| e.to_string())?;
        data.as_mapping_mut()
            .ok_or("Ожидался каталог")?
            .remove("decisions");
        serde_yaml_ng::to_string(&data).map_err(|e| e.to_string())
    }
}

const GIT_ERROR: &str =
    "Не удалось прочитать Git. Проверьте локальный репозиторий и установку Git.";

pub(crate) fn git_command(root: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(root)
        .args(["--git-dir=.git", "--no-replace-objects"])
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .stderr(Stdio::null());
    git
}

impl Project {
    pub fn open(root: &Path, branch: &str) -> Result<Self, String> {
        let invalid = "Выберите корневую папку локального клона с .git.";
        let root = root.canonicalize().map_err(|_| invalid)?;
        let git_dir = root.join(".git").symlink_metadata().map_err(|_| invalid)?;
        if !git_dir.is_dir() && !git_dir.is_file() {
            return Err(invalid.into());
        }
        let project = Self {
            root,
            reference: format!("refs/heads/{branch}"),
            shared: None,
        };
        project
            .git(&["check-ref-format", &project.reference])
            .map_err(|_| "Укажите имя локальной ветки, например main.")?;
        Ok(project)
    }

    fn git(&self, args: &[&str]) -> Result<String, String> {
        let output = git_command(&self.root)
            .args(args)
            .output()
            .map_err(|_| GIT_ERROR)?;
        if !output.status.success() {
            return Err(GIT_ERROR.into());
        }
        String::from_utf8(output.stdout).map_err(|_| "Используйте UTF-8 для имён файлов.".into())
    }

    /// The first warning describes local freshness. Further diagnostics may
    /// contain invalid YAML and are for the desktop user only.
    pub fn refresh(&mut self) -> Result<Snapshot, String> {
        match self.read_branch() {
            Ok(snapshot) => {
                self.shared = Some(snapshot.clone());
                Ok(snapshot)
            }
            Err(error) => {
                let Some(mut old) = self.shared.clone() else {
                    return Err(error);
                };
                old.warnings
                    .push(format!("Показан последний корректный снимок. {error}"));
                Ok(old)
            }
        }
    }

    fn read_branch(&self) -> Result<Snapshot, String> {
        let tip = self.git(&[
            "for-each-ref",
            "--format=%(refname)%09%(objectname)%09%(committerdate:iso-strict)",
            &self.reference,
        ])?;
        let mut fields = tip.trim_end().split('\t');
        let (Some(name), Some(version), Some(date)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err("Не найдена локальная ветка с коммитом. Проверьте имя ветки.".into());
        };
        if name != self.reference {
            return Err("Проверьте точное имя локальной ветки.".into());
        }
        if let Some(shared) = &self.shared
            && shared.version == version
        {
            return Ok(shared.clone());
        }

        // Pin both the tree and its blobs to the same commit, even during a checkout.
        let tree = self.git(&["ls-tree", "-rz", version, "--", "catalog.yaml", "decisions"])?;
        let mut blobs = Vec::new();
        for entry in tree.split_terminator('\0') {
            let (meta, path) = entry.split_once('\t').ok_or(GIT_ERROR)?;
            if path == "decisions" {
                return Err("decisions должна быть папкой без ссылок.".into());
            }
            if path != "catalog.yaml" && !is_decision(Path::new(path)) {
                continue;
            }
            if !meta.starts_with("100") {
                return Err(format!("{path} должен быть обычным файлом без ссылок."));
            }
            blobs.push((path, meta.split_whitespace().last().ok_or(GIT_ERROR)?));
        }
        let mut yaml = None;
        let mut files = Vec::new();
        // A single Git process serves all decisions, with one framed reply per blob.
        let mut child = git_command(&self.root)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| GIT_ERROR)?;
        let result = (|| -> Result<(), String> {
            let mut input = child.stdin.take().ok_or(GIT_ERROR)?;
            let mut output = BufReader::new(child.stdout.take().ok_or(GIT_ERROR)?);
            for (path, id) in blobs {
                writeln!(input, "{id}").map_err(|_| GIT_ERROR)?;
                let mut header = String::new();
                output.read_line(&mut header).map_err(|_| GIT_ERROR)?;
                let size: u64 = header
                    .split_whitespace()
                    .nth(2)
                    .and_then(|n| n.parse().ok())
                    .ok_or(GIT_ERROR)?;
                let mut contents = String::new();
                output
                    .by_ref()
                    .take(size)
                    .read_to_string(&mut contents)
                    .map_err(|_| format!("{path} сохраните в UTF-8."))?;
                let mut end = [0];
                output.read_exact(&mut end).map_err(|_| GIT_ERROR)?;
                if path == "catalog.yaml" {
                    yaml = Some(contents);
                } else {
                    files.push((path.to_owned(), contents));
                }
            }
            Ok(())
        })();
        let status = child.wait().map_err(|_| GIT_ERROR)?;
        result?;
        if !status.success() {
            return Err(GIT_ERROR.into());
        }
        let yaml = yaml.ok_or("Добавьте catalog.yaml в корень основной ветки.")?;
        let catalog = Catalog::parse(&yaml, files)?;
        if self
            .shared
            .as_ref()
            .is_some_and(|s| s.catalog.project.id != catalog.project.id)
        {
            return Err("catalog.yaml → project.id изменился. Откройте проект заново.".into());
        }
        Ok(Snapshot {
            catalog,
            version: version.into(),
            date: date.into(),
            draft: false,
            warnings: vec!["Использована локальная ветка. Удалённая версия не проверялась.".into()],
        })
    }

    pub fn create(root: &Path, catalog: &Catalog) -> Result<Self, String> {
        let yaml = catalog.to_yaml()?;
        if !catalog.decisions.is_empty() {
            return Err("Создайте решения отдельно в папке decisions.".into());
        }
        fs::create_dir(root).map_err(|e| format!("Выберите новое имя папки для каталога. {e}"))?;
        let status = git_command(root)
            .args(["init", "-q", "-b", "main"])
            .status()
            .map_err(|_| GIT_ERROR)?;
        if !status.success() {
            return Err(GIT_ERROR.into());
        }
        let p = Self::open(root, "main")?;
        let file = p.stage_yaml(&yaml)?;
        file.persist_noclobber(p.root.join("catalog.yaml"))
            .map_err(|e| e.to_string())?;
        Ok(p)
    }

    fn stage_yaml(&self, yaml: &str) -> Result<tempfile::NamedTempFile, String> {
        let mut f = tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
        f.write_all(yaml.as_bytes())
            .and_then(|_| f.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        Ok(f)
    }

    pub fn write_catalog(&self, before: &Working, catalog: &Catalog) -> Result<(), String> {
        if self.root.canonicalize().ok().as_ref() != Some(&self.root) {
            return Err("Папка каталога изменилась. Откройте проект заново.".into());
        }
        let mut checked = catalog.clone();
        let current = self.working()?;
        if current.catalog.project.id != catalog.project.id || current.yaml != before.yaml {
            return Err(
                "catalog.yaml изменён. Перечитайте рабочую копию и повторите выбор.".into(),
            );
        }
        checked.decisions = current.catalog.decisions;
        let file = self.stage_yaml(&checked.to_yaml()?)?;
        let path = self.root.join("catalog.yaml");
        file.as_file()
            .set_permissions(path.metadata().map_err(|e| e.to_string())?.permissions())
            .map_err(|e| e.to_string())?;
        if self.read_file("catalog.yaml")? != before.yaml {
            return Err("Файл изменился во время сохранения. Повторите сравнение.".into());
        }
        file.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn unpublished(&self) -> bool {
        self.shared.is_none()
            && self
                .git(&["symbolic-ref", "HEAD"])
                .is_ok_and(|head| head.trim() == self.reference)
            && self
                .git(&["for-each-ref", "--count=1", "refs/heads/"])
                .is_ok_and(|refs| refs.is_empty())
    }

    pub fn working(&self) -> Result<Working, String> {
        if self.shared.is_none() && !self.unpublished() {
            return Err("Сначала откройте общую версию.".into());
        }
        let yaml = self.read_file("catalog.yaml")?;
        let mut files = Vec::new();
        let dir = self.root.join("decisions");
        let invalid = "Проверьте папку decisions и права доступа. Символические ссылки запрещены.";
        match dir.symlink_metadata() {
            Ok(meta) if meta.is_dir() => {
                for entry in dir.read_dir().map_err(|_| invalid)? {
                    let name = entry
                        .map_err(|_| invalid)?
                        .file_name()
                        .into_string()
                        .map_err(|_| invalid)?;
                    let path = format!("decisions/{name}");
                    if is_decision(Path::new(&path)) {
                        files.push((path.clone(), self.read_file(&path)?));
                    }
                }
                files.sort_unstable();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(invalid.into()),
        }
        let catalog = Catalog::parse(&yaml, files)?;
        if self
            .shared
            .as_ref()
            .is_some_and(|shared| catalog.project.id != shared.catalog.project.id)
        {
            return Err("catalog.yaml → project.id должен совпадать с общей версией.".into());
        }
        Ok(Working { catalog, yaml })
    }

    pub fn draft(&self) -> Result<Snapshot, String> {
        let catalog = self.working()?.catalog;
        Ok(Snapshot {
            catalog,
            version: self
                .shared
                .as_ref()
                .map_or_else(|| "Нет коммита".into(), |s| s.version.clone()),
            date: self
                .shared
                .as_ref()
                .map(|s| s.date.clone())
                .unwrap_or_default(),
            draft: true,
            warnings: vec![
                "Черновик доступен только локально. Экспорт и MCP используют общую версию.".into(),
            ],
        })
    }

    fn read_file(&self, path: &str) -> Result<String, String> {
        let file = self.root.join(path);
        let invalid = format!("{path} должен быть обычным файлом UTF-8 без ссылок.");
        if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err(invalid);
        }
        fs::read_to_string(file).map_err(|_| invalid)
    }

    pub fn preview(&self, decision: &Decision) -> Result<String, String> {
        let mut draft = self.draft()?.catalog;
        draft.decisions.push(decision.clone());
        draft.validate()?;
        decision.markdown()
    }

    pub fn save(&self, decision: &Decision) -> Result<(), String> {
        let text = self.preview(decision)?;
        let path = format!("decisions/{}.md", decision.id);
        if !is_decision(Path::new(&path)) {
            return Err("Исправьте id решения.".into());
        }
        let mut file = self
            .create_decision(&format!("{}.md", decision.id))
            .map_err(|_| format!("Не удалось создать {path}. Проверьте имя и права доступа."))?;
        file.write_all(text.as_bytes())
            .map_err(|_| format!("Ошибка записи. Проверьте {path}."))
    }

    #[cfg(unix)]
    fn create_decision(&self, name: &str) -> std::io::Result<File> {
        use rustix::fs::{Mode, OFlags, mkdirat, open, openat};
        // Pin both directories: validation cannot prevent a concurrent symlink swap.
        let dir = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let root = open(&self.root, dir, Mode::empty())?;
        if let Err(e) = mkdirat(&root, "decisions", Mode::RWXU)
            && e != rustix::io::Errno::EXIST
        {
            return Err(e.into());
        }
        let decisions = openat(root, "decisions", dir, Mode::empty())?;
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(decisions, name, flags, Mode::RUSR | Mode::WUSR)?.into())
    }

    #[cfg(not(unix))]
    fn create_decision(&self, name: &str) -> std::io::Result<File> {
        let dir = self.root.join("decisions");
        if !dir.is_dir() {
            fs::create_dir(&dir)?;
        }
        File::create_new(dir.join(name))
    }
}

fn is_decision(path: &Path) -> bool {
    path.parent() == Some(Path::new("decisions")) && path.extension().is_some_and(|ext| ext == "md")
}
