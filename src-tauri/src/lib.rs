use plutus_ledger::{
    self as ledger,
    storage::{Location, Storage},
    sync,
};
use serde_json::{json, Value};
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

mod updater;

struct Store {
    location: Location,
    storage: Mutex<Option<Storage>>,
    sync_lock: Mutex<()>,
    #[cfg(target_os = "macos")]
    installing_update: AtomicBool,
}

impl Store {
    fn with_storage<T>(
        &self,
        use_storage: impl FnOnce(&mut Storage) -> Result<T, String>,
    ) -> Result<T, String> {
        #[cfg(target_os = "macos")]
        self.check_update_lock()?;
        let mut current = self
            .storage
            .lock()
            .map_err(|_| "账本暂不可用，请重新启动应用".to_owned())?;
        #[cfg(target_os = "macos")]
        self.check_update_lock()?;
        let storage = match current.as_mut() {
            Some(storage) => storage,
            None => current.insert(Storage::open(&self.location)?),
        };
        use_storage(storage)
    }

    #[cfg(target_os = "macos")]
    fn check_update_lock(&self) -> Result<(), String> {
        if self.installing_update.load(Ordering::Acquire) {
            Err("正在安装更新，账本操作暂不可用".to_owned())
        } else {
            Ok(())
        }
    }

    #[cfg(target_os = "macos")]
    fn install_with_ledger_paused(
        &self,
        install: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let _sync = self
            .sync_lock
            .try_lock()
            .map_err(|_| "请在同步或目录迁移完成后再安装更新".to_owned())?;
        {
            let _storage = self
                .storage
                .try_lock()
                .map_err(|_| "请在当前账本操作完成后再安装更新".to_owned())?;
            self.check_update_lock()?;
            self.installing_update.store(true, Ordering::Release);
        }
        let result = install();
        if result.is_err() {
            self.installing_update.store(false, Ordering::Release);
        } else {
            let open_ledger = self
                .storage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            drop(open_ledger);
        }
        result
    }
}

#[tauri::command]
fn load_ledger(store: State<'_, Store>) -> Result<Value, String> {
    store.with_storage(|storage| {
        let hidden_amounts = storage.preferences()?;
        let tx = storage
            .db
            .transaction()
            .map_err(|error| error.to_string())?;
        let mut snapshot = ledger::snapshot(&tx)?;
        snapshot["conflicts"] = sync::conflicts(&tx)?;
        snapshot["cloud"] = json!(cfg!(feature = "cloudkit"));
        snapshot["storage"] = json!({
            "directory": storage.dir,
            "default_directory": store.location.default_dir(),
            "can_relocate": store.location.can_relocate(),
            "hidden_amounts": hidden_amounts,
        });
        Ok(snapshot)
    })
}

#[tauri::command]
fn save_changes(
    store: State<'_, Store>,
    changes: Value,
    operation_id: String,
) -> Result<(), String> {
    store.with_storage(|storage| ledger::save(&mut storage.db, changes, &operation_id))
}

#[tauri::command]
fn set_amount_visibility(store: State<'_, Store>, hidden: bool) -> Result<(), String> {
    store.with_storage(|storage| storage.set_hidden(hidden))
}

#[tauri::command]
async fn pick_data_directory(app: AppHandle) -> Result<Option<PathBuf>, String> {
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title("选择 Plutus 数据目录")
                .blocking_pick_folder()
                .map(|file| file.into_path().map_err(|error| error.to_string()))
                .transpose()
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Ok(None)
    }
}

#[tauri::command]
async fn relocate_data_directory(app: AppHandle, directory: PathBuf) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Store>();
        let _sync = store
            .sync_lock
            .try_lock()
            .map_err(|_| "请在当前同步完成后再更改目录")?;
        store.with_storage(|storage| {
            let cleanup_warning = storage.relocate(&store.location, &directory)?;
            Ok(json!({"directory": storage.dir, "cleanup_warning": cleanup_warning}))
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn synchronize(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Store>();
        let Ok(_guard) = store.sync_lock.try_lock() else {
            return Ok(());
        };
        let mut db = store.with_storage(|storage| storage.open_sync_connection())?;
        sync::run(&mut db)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn resolve_conflict(store: State<'_, Store>, id: String, choice: String) -> Result<(), String> {
    store.with_storage(|storage| sync::resolve(&mut storage.db, &id, &choice))
}

#[tauri::command]
fn validate_import(store: State<'_, Store>, changes: Value) -> Result<(), String> {
    store.with_storage(|storage| ledger::validate_import(&mut storage.db, changes))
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
        let bytes = store.with_storage(|storage| {
            let tx = storage
                .db
                .transaction()
                .map_err(|error| error.to_string())?;
            ledger::export(&tx, ext)
        })?;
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

#[tauri::command]
fn loan_schedule(loan: ledger::loan::Loan) -> Result<ledger::loan::Schedule, String> {
    ledger::loan::schedule(&loan).map_err(|e| e.to_string())
}

#[tauri::command]
fn loan_simulate(
    loan: ledger::loan::Loan,
    scenario: ledger::loan::Scenario,
) -> Result<ledger::loan::Simulation, String> {
    ledger::loan::simulate(&loan, &scenario).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::UpdateSession::default());
    builder
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            let location = Location::mac(&app.path().home_dir()?);
            #[cfg(all(target_os = "macos", feature = "updater-smoke"))]
            let location = updater::smoke_home()?
                .map(|home| Location::mac(&home))
                .unwrap_or(location);
            #[cfg(not(target_os = "macos"))]
            let location = Location::new(app.path().app_data_dir()?, None);
            app.manage(Store {
                location,
                storage: Mutex::new(None),
                sync_lock: Mutex::new(()),
                #[cfg(target_os = "macos")]
                installing_update: AtomicBool::new(false),
            });
            #[cfg(all(target_os = "macos", feature = "updater-smoke"))]
            updater::start_smoke(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            loan_schedule,
            loan_simulate,
            load_ledger,
            save_changes,
            set_amount_visibility,
            pick_data_directory,
            relocate_data_directory,
            synchronize,
            resolve_conflict,
            validate_import,
            export_ledger,
            updater::get_updater_info,
            #[cfg(target_os = "macos")]
            updater::mac::check_for_update,
            #[cfg(target_os = "macos")]
            updater::mac::download_update,
            #[cfg(target_os = "macos")]
            updater::mac::install_update
        ])
        .run(tauri::generate_context!())
        .expect("Plutus 启动失败");
}
