#[cfg(target_os = "macos")]
use serde_json::json;
use serde_json::Value;

#[tauri::command]
pub fn get_updater_info(app: tauri::AppHandle) -> Option<Value> {
    #[cfg(target_os = "macos")]
    {
        let enabled = mac::public_key().is_ok() && !mac::smoke_requested();
        Some(json!({
            "version": app.package_info().version.to_string(),
            "enabled": enabled,
        }))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        None
    }
}

#[cfg(target_os = "macos")]
pub use mac::UpdateSession;

#[cfg(all(target_os = "macos", feature = "updater-smoke"))]
pub use mac::{smoke_home, start_smoke};

#[cfg(target_os = "macos")]
pub(crate) mod mac {
    use super::{json, Value};
    use std::{
        env,
        ffi::OsStr,
        time::{Duration, Instant},
    };
    use tauri::{async_runtime::Mutex, ipc::Channel, AppHandle, Manager, Url};
    use tauri_plugin_updater::{Update, Updater, UpdaterExt};

    const RELEASE_FEED: &str =
        "https://github.com/kylin1997/Plutus/releases/latest/download/latest.json";
    const UPDATE_TARGET: &str = "macos-universal";

    #[derive(Default)]
    enum Pending {
        #[default]
        None,
        Available(Update),
        Ready {
            update: Update,
            bytes: Vec<u8>,
        },
    }

    #[derive(Default)]
    pub struct UpdateSession(Mutex<Pending>);

    pub fn public_key() -> Result<&'static str, String> {
        option_env!("PLUTUS_UPDATER_PUBKEY")
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .ok_or_else(|| "此安装包尚未配置在线更新密钥".to_owned())
    }

    pub fn smoke_requested() -> bool {
        #[cfg(feature = "updater-smoke")]
        if env::args_os().any(|arg| arg == "--plutus-updater-smoke") {
            return true;
        }
        false
    }

    fn release_feed() -> Result<Url, String> {
        #[cfg(feature = "updater-smoke")]
        let feed = option_env!("PLUTUS_UPDATER_TEST_URL").unwrap_or(RELEASE_FEED);
        #[cfg(not(feature = "updater-smoke"))]
        let feed = RELEASE_FEED;
        let url = Url::parse(feed).map_err(|error| error.to_string())?;
        if url.scheme() != "https" && !is_smoke_loopback(&url) {
            return Err("更新源必须使用 HTTPS".to_owned());
        }
        Ok(url)
    }

    fn is_smoke_loopback(url: &Url) -> bool {
        cfg!(feature = "updater-smoke")
            && url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
    }

    fn describe_update(update: &Update) -> Value {
        json!({"version": update.version, "notes": update.body})
    }

    fn updater(app: &AppHandle) -> Result<Updater, String> {
        app.updater_builder()
            .pubkey(public_key()?)
            .target(UPDATE_TARGET)
            .version_comparator(|current, release| {
                release.version > current && release.version.pre.is_empty()
            })
            .timeout(Duration::from_secs(15))
            .endpoints(vec![release_feed()?])
            .and_then(|builder| builder.build())
            .map_err(|error| format!("无法检查更新。{error}"))
    }

    #[tauri::command]
    pub async fn check_for_update(app: AppHandle) -> Result<Option<Value>, String> {
        let session = app.state::<UpdateSession>();
        let mut pending = session
            .0
            .try_lock()
            .map_err(|_| "正在处理更新，请稍候".to_owned())?;
        if let Pending::Ready { update, .. } = &*pending {
            return Ok(Some(describe_update(update)));
        }

        let Some(mut available) = updater(&app)?
            .check()
            .await
            .map_err(|error| format!("无法检查更新。{error}"))?
        else {
            *pending = Pending::None;
            return Ok(None);
        };

        let url = &available.download_url;
        let https =
            url.scheme() == "https" && url.username().is_empty() && url.password().is_none();
        if !https && !is_smoke_loopback(url) {
            return Err("更新包下载地址无效".to_owned());
        }
        available.timeout = Some(Duration::from_secs(300));
        let summary = describe_update(&available);
        *pending = Pending::Available(available);
        Ok(Some(summary))
    }

    #[tauri::command]
    pub async fn download_update(
        app: AppHandle,
        on_progress: Channel<Value>,
    ) -> Result<(), String> {
        download(&app, |received, total| {
            let _ = on_progress.send(json!({"received": received, "total": total}));
        })
        .await
    }

    async fn download(
        app: &AppHandle,
        mut on_progress: impl FnMut(u64, Option<u64>) + Send,
    ) -> Result<(), String> {
        let session = app.state::<UpdateSession>();
        let mut pending = session
            .0
            .try_lock()
            .map_err(|_| "正在处理更新，请稍候".to_owned())?;
        let update = match &*pending {
            Pending::Available(update) => update,
            Pending::Ready { .. } => return Ok(()),
            Pending::None => return Err("请先检查更新".to_owned()),
        };
        let mut received = 0;
        let mut last_sent = None::<Instant>;
        let bytes = update
            .download(
                |length, total| {
                    received += length as u64;
                    if last_sent.is_none_or(|last| last.elapsed() >= Duration::from_millis(100))
                        || total == Some(received)
                    {
                        on_progress(received, total);
                        last_sent = Some(Instant::now());
                    }
                },
                || {},
            )
            .await
            .map_err(|error| format!("下载或验证更新失败。{error}"))?;
        *pending = Pending::Ready {
            update: update.clone(),
            bytes,
        };
        Ok(())
    }

    fn check_install_location() -> Result<(), String> {
        let executable = env::current_exe().map_err(|error| error.to_string())?;
        let bundle = tauri_plugin_updater::extract_path_from_executable(&executable)
            .map_err(|error| error.to_string())?;
        if bundle.extension() != Some(OsStr::new("app")) {
            return Err("请从已安装的 Plutus.app 运行更新".to_owned());
        }
        let destination = bundle.parent().ok_or("无法确定应用安装位置")?;
        tempfile::NamedTempFile::new_in(destination).map_err(|error| {
            format!("应用安装位置无法写入。请将 Plutus 移到可写的应用程序目录。{error}")
        })?;
        Ok(())
    }

    async fn install(app: &AppHandle) -> Result<(), String> {
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let session = handle.state::<UpdateSession>();
            let pending = session
                .0
                .try_lock()
                .map_err(|_| "正在处理更新，请稍候".to_owned())?;
            let Pending::Ready { update, bytes } = &*pending else {
                return Err("请先下载更新".to_owned());
            };
            check_install_location()?;
            let store = handle.state::<crate::Store>();
            store.install_with_ledger_paused(|| {
                update
                    .install(bytes)
                    .map_err(|error| format!("无法安装更新。{error}"))
            })
        })
        .await
        .map_err(|error| error.to_string())?
    }

    #[tauri::command]
    pub async fn install_update(app: AppHandle) -> Result<(), String> {
        install(&app).await?;
        app.restart()
    }

    #[cfg(feature = "updater-smoke")]
    fn smoke_paths() -> std::io::Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
        let mut args = env::args_os().skip_while(|arg| arg != "--plutus-updater-smoke");
        if args.next().is_none() {
            return Ok(None);
        }
        let mut path = || {
            args.next()
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "--plutus-updater-smoke requires absolute home and report directories",
                    )
                })
        };
        Ok(Some((path()?, path()?)))
    }

    #[cfg(feature = "updater-smoke")]
    pub fn smoke_home() -> std::io::Result<Option<std::path::PathBuf>> {
        Ok(smoke_paths()?.map(|(home, _)| home))
    }

    #[cfg(feature = "updater-smoke")]
    pub fn start_smoke(app: &AppHandle) {
        let Ok(Some((_, reports))) = smoke_paths() else {
            return;
        };
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let version = app.package_info().version.to_string();
            let report = |stage, details: Value| -> std::io::Result<()> {
                let mut marker =
                    json!({"version": version, "stage": stage, "pid": std::process::id()});
                if let Some(details) = details.as_object() {
                    marker
                        .as_object_mut()
                        .expect("report is an object")
                        .extend(details.clone());
                }
                let destination = reports.join(format!("{version}.json"));
                let temp = reports.join(format!("{version}.tmp"));
                std::fs::write(&temp, marker.to_string())?;
                std::fs::rename(temp, destination)
            };
            let result = run_smoke(&app).await;
            match result {
                Ok(Some(offered)) => {
                    if report("install", json!({"offered_version": offered})).is_err() {
                        app.exit(1);
                    } else {
                        app.restart();
                    }
                }
                Ok(None) => app.exit(if report("current", json!({})).is_ok() {
                    0
                } else {
                    1
                }),
                Err((stage, error)) => {
                    let _ = report("error", json!({"failed_stage": stage, "error": error}));
                    app.exit(1);
                }
            }
        });
    }

    #[cfg(feature = "updater-smoke")]
    async fn run_smoke(app: &AppHandle) -> Result<Option<String>, (&'static str, String)> {
        let store = app.state::<crate::Store>();
        store
            .with_storage(|storage| plutus_ledger::snapshot(&storage.db).map(|_| ()))
            .map_err(|error| ("ledger", error))?;
        let Some(offer) = check_for_update(app.clone())
            .await
            .map_err(|error| ("check", error))?
        else {
            return Ok(None);
        };
        let version = offer["version"].as_str().unwrap_or_default().to_owned();
        download(app, |_, _| {})
            .await
            .map_err(|error| ("download", error))?;
        install(app).await.map_err(|error| ("install", error))?;
        Ok(Some(version))
    }
}
