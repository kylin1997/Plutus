use anyhow::{ensure, Context, Result};
use rusqlite::{backup::Backup, Connection};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

pub const DATABASE: &str = "ledger.sqlite";
const PREFERENCES: &str = "preferences.json";
const LOCK: &str = "writer.lock";
const MANAGED_FILES: &[&str] = &[
    DATABASE,
    "ledger.sqlite-wal",
    "ledger.sqlite-shm",
    "ledger.sqlite-journal",
    PREFERENCES,
    LOCK,
];

pub struct Location {
    default_dir: PathBuf,
    selector: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Selection {
    directory: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Preferences {
    hide_amounts: bool,
}

impl Location {
    pub fn new(default_dir: PathBuf, selector: Option<PathBuf>) -> Self {
        Self {
            default_dir,
            selector,
        }
    }

    pub fn mac(home: &Path) -> Self {
        Self::new(
            home.join("Library/Application Support/com.plutus.ledger"),
            Some(home.join("Library/Preferences/com.plutus.ledger.location.json")),
        )
    }

    pub fn default_dir(&self) -> &Path {
        &self.default_dir
    }

    pub fn can_relocate(&self) -> bool {
        self.selector.is_some()
    }

    pub fn active_dir(&self) -> Result<PathBuf, String> {
        self.selected_dir()
            .map(|selected| selected.unwrap_or_else(|| self.default_dir.clone()))
            .map_err(|error| format!("无法读取账本位置。{error:#}"))
    }

    fn selected_dir(&self) -> Result<Option<PathBuf>> {
        let Some(selector) = &self.selector else {
            return Ok(None);
        };
        let Some(selected) = read_json::<Selection>(selector)? else {
            return Ok(None);
        };
        ensure!(selected.directory.is_absolute(), "账本目录必须是绝对路径");
        Ok(Some(selected.directory))
    }
}

pub struct Storage {
    pub db: Connection,
    pub dir: PathBuf,
    _writer: File,
    #[cfg(unix)]
    identity: DirectoryIdentity,
}

#[cfg(unix)]
struct DirectoryIdentity {
    directory: (u64, u64),
    database: (u64, u64),
}

#[cfg(unix)]
impl DirectoryIdentity {
    fn capture(dir: &Path) -> Result<Self> {
        use std::os::unix::fs::MetadataExt;

        let directory = fs::symlink_metadata(dir)?;
        let database = fs::symlink_metadata(dir.join(DATABASE))?;
        ensure!(
            directory.is_dir() && database.is_file(),
            "原目录或账本已变化"
        );
        Ok(Self {
            directory: (directory.dev(), directory.ino()),
            database: (database.dev(), database.ino()),
        })
    }

    fn ensure_current(&self, dir: &Path) -> Result<()> {
        let current = Self::capture(dir)?;
        ensure!(
            self.directory == current.directory && self.database == current.database,
            "原目录或账本已变化"
        );
        Ok(())
    }
}

impl Storage {
    pub fn open(location: &Location) -> Result<Self, String> {
        let selected = location
            .selected_dir()
            .map_err(|error| format!("无法读取账本位置。{error:#}"))?;
        let path = selected.as_deref().unwrap_or(location.default_dir());
        Self::open_dir(path, selected.is_some())
            .map_err(|error| format!("无法打开账本目录 {}。{error:#}", path.display()))
    }

    fn open_dir(path: &Path, require_existing: bool) -> Result<Self> {
        if !require_existing {
            fs::create_dir_all(path)?;
        }
        let dir = canonical_directory(path)?;
        check_managed_files(&dir)?;
        let database = dir.join(DATABASE);
        if require_existing {
            ensure!(database.is_file(), "找不到已配置的账本文件");
        }
        let writer = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(LOCK))?;
        lock_writer(&writer)?;
        let db = if require_existing {
            crate::open_existing(&database)
        } else {
            crate::open(&database)
        }
        .map_err(anyhow::Error::msg)?;
        Self::new(db, dir, writer)
    }

    fn new(db: Connection, dir: PathBuf, writer: File) -> Result<Self> {
        Ok(Self {
            #[cfg(unix)]
            identity: DirectoryIdentity::capture(&dir)?,
            db,
            dir,
            _writer: writer,
        })
    }

    pub fn preferences(&self) -> Result<Option<bool>, String> {
        read_json::<Preferences>(&self.dir.join(PREFERENCES))
            .map(|preferences| preferences.map(|preferences| preferences.hide_amounts))
            .map_err(|error| format!("无法读取应用配置。{error:#}"))
    }

    pub fn set_hidden(&self, hidden: bool) -> Result<(), String> {
        write_json(
            &self.dir.join(PREFERENCES),
            &Preferences {
                hide_amounts: hidden,
            },
        )
        .and_then(|_| sync_directory(&self.dir))
        .map_err(|error| format!("无法写入应用配置。{error:#}"))
    }

    pub fn open_sync_connection(&self) -> Result<Connection, String> {
        #[cfg(unix)]
        self.identity
            .ensure_current(&self.dir)
            .map_err(|error| error.to_string())?;
        crate::open_existing(&self.dir.join(DATABASE))
    }

    pub fn relocate(
        &mut self,
        location: &Location,
        target: &Path,
    ) -> Result<Option<String>, String> {
        self.move_to(location, target)
            .map_err(|error| format!("无法更换账本目录。{error:#}"))
    }

    fn move_to(&mut self, location: &Location, target: &Path) -> Result<Option<String>> {
        let selector = location.selector.as_ref().context("此平台不支持更改目录")?;
        let restoring_default = target == location.default_dir();
        let create = restoring_default && !target.exists();
        let dir = if create {
            let parent = target.parent().context("目录没有上级路径")?;
            fs::create_dir_all(parent)?;
            parent
                .canonicalize()?
                .join(target.file_name().context("目录名称无效")?)
        } else {
            canonical_directory(target)?
        };
        if dir == self.dir {
            return Ok(None);
        }
        ensure!(
            !dir.starts_with(&self.dir) && !self.dir.starts_with(&dir),
            "请选择与当前账本目录互不包含的文件夹"
        );
        let selector_parent = selector.parent().context("位置配置路径无效")?;
        fs::create_dir_all(selector_parent)?;
        let selector_parent = selector_parent.canonicalize()?;
        ensure!(
            !selector_parent.starts_with(&dir) && !selector_parent.starts_with(&self.dir),
            "请选择位置配置目录以外的文件夹"
        );
        #[cfg(unix)]
        self.identity.ensure_current(&self.dir)?;
        check_managed_files(&self.dir)?;
        let preferences = read_json::<Preferences>(&self.dir.join(PREFERENCES))?;
        if create {
            fs::create_dir(&dir)?;
        }
        let mut destination = Destination::prepare(dir, create, restoring_default)?;
        let next = destination.copy(&self.db, preferences.as_ref())?;
        write_json(
            selector,
            &Selection {
                directory: next.dir.clone(),
            },
        )?;
        destination.committed = true;

        let durability = sync_directory(&selector_parent);
        let original = std::mem::replace(self, next);
        match durability {
            Ok(()) => Ok(cleanup_source(original)),
            Err(error) => Ok(Some(format!(
                "已启用新目录，位置配置持久化确认失败，旧文件暂未删除。{error}"
            ))),
        }
    }
}

struct Destination {
    dir: PathBuf,
    writer: Option<File>,
    created_dir: bool,
    created_db: bool,
    created_preferences: bool,
    committed: bool,
}

impl Destination {
    fn prepare(dir: PathBuf, created_dir: bool, restoring_default: bool) -> Result<Self> {
        if restoring_default {
            for filename in MANAGED_FILES {
                ensure!(
                    !check_regular_if_present(&dir.join(filename))?,
                    "默认目录已有 Plutus 文件，请先处理这些文件"
                );
            }
        } else {
            ensure!(
                dir.read_dir()?.next().transpose()?.is_none(),
                "目标文件夹已有内容，请选择空文件夹"
            );
        }
        let writer = create_private(&dir.join(LOCK))?;
        let target = Self {
            dir,
            writer: Some(writer),
            created_dir,
            created_db: false,
            created_preferences: false,
            committed: false,
        };
        lock_writer(target.writer.as_ref().expect("target lock file"))?;
        Ok(target)
    }

    fn copy(&mut self, db: &Connection, preferences: Option<&Preferences>) -> Result<Storage> {
        let path = self.dir.join(DATABASE);
        create_private(&path)?;
        self.created_db = true;
        {
            let mut copy = Connection::open(&path)?;
            copy.execute_batch("PRAGMA synchronous=FULL")?;
            let backup = Backup::new(db, &mut copy)?;
            backup.run_to_completion(100, Duration::from_millis(10), None)?;
            drop(backup);
            let integrity: String =
                copy.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
            ensure!(integrity == "ok", "迁移账本的完整性校验未通过。{integrity}");
            copy.close().map_err(|(_, error)| error)?;
        }
        File::open(&path)?.sync_all()?;
        if let Some(preferences) = preferences {
            let mut file = create_private(&self.dir.join(PREFERENCES))?;
            self.created_preferences = true;
            serde_json::to_writer(&mut file, preferences)?;
            file.sync_all()?;
        }
        let db = crate::open_existing(&path).map_err(anyhow::Error::msg)?;
        sync_directory(&self.dir)?;
        if self.created_dir {
            sync_directory(self.dir.parent().context("目录没有上级路径")?)?;
        }
        Storage::new(
            db,
            self.dir.clone(),
            self.writer.take().context("目标目录写入锁丢失")?,
        )
    }
}

impl Drop for Destination {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        if self.created_db {
            for filename in &MANAGED_FILES[..4] {
                let _ = remove_file_if_present(&self.dir.join(filename));
            }
        }
        if self.created_preferences {
            let _ = remove_file_if_present(&self.dir.join(PREFERENCES));
        }
        let _ = remove_file_if_present(&self.dir.join(LOCK));
        if self.created_dir {
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

fn cleanup_source(original: Storage) -> Option<String> {
    #[cfg(unix)]
    if let Err(error) = original.identity.ensure_current(&original.dir) {
        return Some(format!("已启用新目录，原目录已变化，保留原文件。{error}"));
    }
    let Storage {
        db, dir, _writer, ..
    } = original;
    if let Err((_, error)) = db.close() {
        return Some(format!("已启用新目录，无法关闭旧账本以删除文件。{error}"));
    }
    let mut errors = Vec::new();
    for filename in MANAGED_FILES {
        if let Err(error) = remove_file_if_present(&dir.join(filename)) {
            errors.push(format!("{filename}：{error}"));
        }
    }
    drop(_writer);
    if let Err(error) = fs::remove_dir(&dir) {
        if !matches!(
            error.kind(),
            ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
        ) {
            errors.push(error.to_string());
        }
    }
    if errors.is_empty() {
        return None;
    }
    Some(format!(
        "已启用新目录，但原目录 {} 有文件未能删除。{}",
        dir.display(),
        errors.join("、")
    ))
}

fn canonical_directory(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute(), "请选择绝对路径");
    ensure!(
        fs::symlink_metadata(path)?.file_type().is_dir(),
        "请选择实际文件夹"
    );
    Ok(path.canonicalize()?)
}

fn check_managed_files(dir: &Path) -> Result<()> {
    for filename in MANAGED_FILES {
        check_regular_if_present(&dir.join(filename))?;
    }
    Ok(())
}

fn check_regular_if_present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.file_type().is_file(),
                "{} 不是普通文件",
                path.display()
            );
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn lock_writer(writer: &File) -> Result<()> {
    writer
        .try_lock()
        .map_err(|error| anyhow::anyhow!("无法锁定目录写入权限，账本可能已在其他实例打开。{error}"))
}

fn remove_file_if_present(path: &Path) -> Result<()> {
    if check_regular_if_present(path)? {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !check_regular_if_present(path)? {
        return Ok(None);
    }
    Ok(Some(serde_json::from_reader(File::open(path)?)?))
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    check_regular_if_present(path)?;
    let dir = path.parent().context("配置文件没有上级路径")?;
    let temp = dir.join(format!(".plutus-{}.tmp", Uuid::new_v4()));
    let mut file = create_private(&temp)?;
    let result = (|| {
        serde_json::to_writer(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn create_private(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).read(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
