use plutus_ledger::{self as ledger, sync};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

struct Store {
    db: Mutex<Connection>,
    path: PathBuf,
    _writer: File,
    sync_lock: Mutex<()>,
}

impl Store {
    fn connection(&self) -> Result<MutexGuard<'_, Connection>, String> {
        self.db
            .lock()
            .map_err(|_| "账本暂不可用，请重新启动应用".to_owned())
    }
}

#[tauri::command]
fn load_ledger(store: State<'_, Store>) -> Result<Value, String> {
    let mut db = store.connection()?;
    let tx = db.transaction().map_err(|error| error.to_string())?;
    let mut snapshot = ledger::snapshot(&tx)?;
    snapshot["conflicts"] = sync::conflicts(&tx)?;
    snapshot["cloud"] = json!(cfg!(feature = "cloudkit"));
    Ok(snapshot)
}

#[tauri::command]
fn save_changes(
    store: State<'_, Store>,
    changes: Value,
    operation_id: String,
) -> Result<(), String> {
    let mut db = store.connection()?;
    ledger::save(&mut db, changes, &operation_id)
}

#[tauri::command]
async fn synchronize(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Store>();
        let Ok(_guard) = store.sync_lock.try_lock() else {
            return Ok(());
        };
        let mut db = ledger::open(&store.path)?;
        sync::run(&mut db)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn resolve_conflict(store: State<'_, Store>, id: String, choice: String) -> Result<(), String> {
    let mut db = store.connection()?;
    sync::resolve(&mut db, &id, &choice)
}

#[tauri::command]
fn validate_import(store: State<'_, Store>, changes: Value) -> Result<(), String> {
    let mut db = store.connection()?;
    ledger::validate_import(&mut db, changes)
}

#[tauri::command]
async fn export_ledger(app: AppHandle, format: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (ext, label) = match format.as_str() {
            "json" => ("json", "JSON"),
            "csv" => ("csv", "CSV"),
            _ => return Err("导出格式无效".into()),
        };
        let Some(file) = app
            .dialog()
            .file()
            .set_file_name(format!("Plutus.{ext}"))
            .add_filter(label, &[ext])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file.into_path().map_err(|error| error.to_string())?;
        if path.extension().and_then(|ext| ext.to_str()) != Some(ext) {
            return Err(format!("请选择 .{ext} 文件"));
        }
        let store = app.state::<Store>();
        let bytes = {
            let mut db = store.connection()?;
            let tx = db.transaction().map_err(|error| error.to_string())?;
            ledger::export(&tx, ext)?
        };
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效路径")?)
            .map_err(|error| error.to_string())?;
        use std::io::Write;
        temp.write_all(&bytes).map_err(|error| error.to_string())?;
        temp.persist(path).map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));
    builder
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            fs::create_dir_all(&dir)?;
            let writer = File::create(dir.join("writer.lock"))?;
            writer.try_lock().map_err(|_| "账本已由另一实例打开")?;
            let path = dir.join("ledger.sqlite");
            let db = ledger::open(&path)?;
            app.manage(Store {
                db: Mutex::new(db),
                path,
                _writer: writer,
                sync_lock: Mutex::new(()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_ledger,
            save_changes,
            synchronize,
            resolve_conflict,
            validate_import,
            export_ledger
        ])
        .run(tauri::generate_context!())
        .expect("Plutus 启动失败");
}
