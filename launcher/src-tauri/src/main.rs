#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bindings;
mod config;
mod hardware;
mod pcsetup;
mod process;
mod runtimes;
mod settings;
mod updater;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result, ensure};
use config::{Config, LaunchOptions, validate_path};
use serde::Serialize;
use settings::Values;
use tauri::{AppHandle, Manager, State, WindowEvent, async_runtime};

#[derive(Clone)]
struct Launcher {
    base: PathBuf,
    operations: Arc<Mutex<()>>,
    settings_io: Arc<Mutex<()>>,
    runner: process::Runner,
}

type Reply<T> = std::result::Result<T, String>;

fn reply<T>(result: Result<T>) -> Reply<T> {
    result.map_err(|error| format!("{error:#}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    app_version: String,
    config: Config,
    config_path: PathBuf,
    default_launch: LaunchOptions,
    definitions: Vec<settings::Definition>,
    notice: Option<String>,
}

#[tauri::command]
fn bootstrap(state: State<'_, Launcher>) -> Bootstrap {
    let (config, notice) = match Config::load(&state.base) {
        Ok(config) => (config, None),
        Err(error) => (Config::initial(&state.base), Some(format!("{error:#}"))),
    };
    Bootstrap {
        app_version: updater::CURRENT_VERSION.to_owned(),
        config,
        config_path: state.base.join("launcher-config.json"),
        default_launch: LaunchOptions::default(),
        definitions: settings::definitions(),
        notice,
    }
}

#[tauri::command]
fn hardware_info() -> hardware::Hardware {
    hardware::detect()
}

#[tauri::command]
fn check_path(key: String, path: PathBuf) -> Reply<()> {
    reply(validate_path(&key, &path))
}

#[tauri::command]
fn save_config(state: State<'_, Launcher>, config: Config) -> Reply<()> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config.save(&state.base))
}

#[tauri::command]
fn load_settings(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::load(&dir)))
}

#[tauri::command]
fn save_settings(state: State<'_, Launcher>, data_dir: PathBuf, changes: Values) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::save(&dir, &changes)))
}

#[tauri::command]
fn load_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::load(&target))
}

#[tauri::command]
fn save_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
    bindings: bindings::Bindings,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::save(&target, bindings))
}

#[tauri::command]
fn reset_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::save(&target, bindings::Bindings::default()))
}

#[tauri::command]
fn start_process(
    app: AppHandle,
    state: State<'_, Launcher>,
    config: Config,
    kind: process::Kind,
    changes: Values,
) -> Reply<()> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| "Runtime installation is in progress".to_owned())?;
    let _settings = state.settings_io.lock().unwrap();
    reply(state.runner.start(app, &state.base, config, kind, changes))
}

#[tauri::command]
fn stop_process(state: State<'_, Launcher>) -> Reply<()> {
    reply(state.runner.stop())
}

#[tauri::command]
async fn runtime_status(larp_exe: PathBuf) -> Reply<Vec<runtimes::Status>> {
    async_runtime::spawn_blocking(move || {
        let root = process::runtime_dir(&larp_exe).ok();
        runtimes::list(root.as_deref())
    })
    .await
    .map_err(|error| error.to_string())
}

fn runtime_operation(
    state: &Launcher,
    exe: &Path,
    action: impl FnOnce(&Path) -> Result<()>,
) -> Result<Vec<runtimes::Status>> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| anyhow::anyhow!("An installation is already in progress"))?;
    ensure!(
        !state.runner.busy(),
        "Stop the current LARP operation before installing runtimes"
    );
    let root = process::runtime_dir(exe)?;
    action(&root)?;
    Ok(runtimes::list(Some(&root)))
}

#[tauri::command]
async fn install_runtimes(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: Option<String>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            runtimes::install(&app, root, id.as_deref())
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn import_runtime(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: String,
    files: Vec<PathBuf>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            runtimes::import(&app, root, &id, &files)
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn check_update(repo: Option<String>) -> Reply<updater::UpdateInfo> {
    async_runtime::spawn_blocking(move || reply(updater::check_with_repo(repo.as_deref())))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    repo: Option<String>,
) -> Reply<updater::UpdateInfo> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply((|| {
            let _operation = state
                .operations
                .try_lock()
                .map_err(|_| anyhow::anyhow!("Another installation or update is already in progress"))?;
            ensure!(
                !state.runner.busy(),
                "Stop FineWine before installing an update"
            );
            updater::install_and_restart_with_repo(&app, &state.base, &larp_exe, repo.as_deref())
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// External links the launcher may open. Only these fixed URLs are accepted.
const COMMUNITY_LINKS: &[(&str, &str)] = &[
    ("finewine-github", "https://github.com/Ultimatreon/FineWine"),
    ("finewine-releases", "https://github.com/Ultimatreon/FineWine/releases"),
    ("finewine-issues", "https://github.com/Ultimatreon/FineWine/issues"),
    ("larpcity-releases", "https://github.com/larpcity/larp/releases"),
    ("nvidia-driver", "https://www.nvidia.com/en-us/geforce/drivers/"),
];

/// The folder `finewine.exe` runs from (its runtimes, the MFG ini), or the
/// launcher's own folder when finewine.exe is not chosen yet.
fn runtime_root(state: &Launcher, config: &Config) -> PathBuf {
    process::runtime_dir(&config.paths.larp_exe).unwrap_or_else(|_| state.base.clone())
}

fn run_pack_cli(config: &Config, args: &[&str]) -> Result<String> {
    let paths = &config.paths;
    ensure!(
        !config::is_launcher_exe(&paths.larp_exe),
        "FineWine Core points to finewine-launcher.exe instead of finewine.exe"
    );
    config::validate_path("larpExe", &paths.larp_exe)?;
    config::validate_path("cacheDir", &paths.cache_dir)?;
    let out = process::command(&paths.larp_exe)
        .env("LARP_CACHE_DIR", &paths.cache_dir)
        .arg("pack")
        .args(args)
        .output()
        .context("Running FineWine shader pack tool")?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    ensure!(
        out.status.success(),
        "{}",
        if !stderr.is_empty() { stderr } else if !stdout.is_empty() { stdout } else { format!("exit code {:?}", out.status.code()) }
    );
    Ok(stdout)
}

#[tauri::command]
async fn inspect_shader_pack(config: Config, pack: PathBuf) -> Reply<String> {
    async_runtime::spawn_blocking(move || {
        let p = pack.to_string_lossy().into_owned();
        run_pack_cli(&config, &["info", &p])
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(reply)
}

#[tauri::command]
async fn export_shader_pack(config: Config, out: PathBuf, include_pipelines: bool) -> Reply<String> {
    async_runtime::spawn_blocking(move || {
        let o = out.to_string_lossy().into_owned();
        if include_pipelines {
            run_pack_cli(&config, &["export", &o])
        } else {
            run_pack_cli(&config, &["export", "--shaders-only", &o])
        }
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(reply)
}

#[tauri::command]
async fn import_shader_pack(config: Config, pack: PathBuf, overwrite: bool) -> Reply<String> {
    async_runtime::spawn_blocking(move || {
        let p = pack.to_string_lossy().into_owned();
        if overwrite {
            run_pack_cli(&config, &["import", "--overwrite", &p])
        } else {
            run_pack_cli(&config, &["import", &p])
        }
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(reply)
}

#[tauri::command]
async fn pc_checks(state: State<'_, Launcher>, config: Config, console: String, texture: String) -> Reply<Vec<pcsetup::Check>> {
    let root = runtime_root(&state, &config);
    async_runtime::spawn_blocking(move || pcsetup::run_checks(&config, &root, &console, &texture))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn pc_fix(state: State<'_, Launcher>, config: Config, id: String) -> Reply<String> {
    let root = runtime_root(&state, &config);
    let result = async_runtime::spawn_blocking(move || pcsetup::apply(&id, &config, &root))
        .await
        .map_err(|error| error.to_string())?;
    reply(result)
}

#[tauri::command]
fn find_saves(data_dir: PathBuf, extra: Option<PathBuf>) -> Vec<pcsetup::SaveSource> {
    pcsetup::find_saves(&data_dir, extra.as_deref())
}

#[tauri::command]
fn import_saves(state: State<'_, Launcher>, source: PathBuf, data_dir: PathBuf) -> Reply<String> {
    let _settings = state.settings_io.lock().unwrap();
    reply(pcsetup::import_saves(&source, &data_dir))
}

#[tauri::command]
fn open_link(name: String) -> Reply<()> {
    reply((|| {
        let url = COMMUNITY_LINKS
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, url)| *url)
            .context("Unknown link")?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        process::command(explorer)
            .arg(url)
            .spawn()
            .context("Opening the link in your browser")?;
        Ok(())
    })())
}

#[tauri::command]
async fn clear_shader_cache(config: Config) -> Reply<String> {
    let result = async_runtime::spawn_blocking(move || clear_shader_caches(&config))
        .await
        .map_err(|error| error.to_string())?;
    reply(result)
}

fn sweep_cache_dir(dir: &Path, removed_files: &mut usize, freed_bytes: &mut u64, skipped: &mut usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                sweep_cache_dir(&p, removed_files, freed_bytes, skipped);
                if fs::remove_dir(&p).is_err() {
                    *skipped += 1;
                }
            } else {
                let len = meta.len();
                match fs::remove_file(&p) {
                    Ok(()) => {
                        *removed_files += 1;
                        *freed_bytes += len;
                    }
                    Err(_) => *skipped += 1,
                }
            }
        }
    }
}

fn clear_shader_caches(config: &Config) -> Result<String> {
    let mut removed_files = 0usize;
    let mut freed_bytes = 0u64;
    let mut skipped = 0usize;

    if !config.paths.cache_dir.as_os_str().is_empty() && config.paths.cache_dir.is_dir() {
        sweep_cache_dir(&config.paths.cache_dir, &mut removed_files, &mut freed_bytes, &mut skipped);
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for rel in ["AMD/DxCache", "AMD/DxcCache", "D3DSCache"] {
            let dir = local_app_data.join(rel);
            if dir.is_dir() {
                sweep_cache_dir(&dir, &mut removed_files, &mut freed_bytes, &mut skipped);
            }
        }
    }
    let freed_mb = freed_bytes as f64 / (1024.0 * 1024.0);
    if removed_files == 0 && skipped == 0 {
        return Ok("Shader and driver caches are already clean.".into());
    }
    Ok(format!(
        "Cleared {removed_files} cached files ({freed_mb:.1} MB) across FineWine & AMD/D3D shader caches{}.",
        if skipped > 0 { format!(" ({skipped} active/locked items skipped)") } else { String::new() }
    ))
}

#[tauri::command]
fn open_logs(state: State<'_, Launcher>) -> Reply<()> {
    reply((|| {
        let logs = state.base.join("logs");
        fs::create_dir_all(&logs).context("Creating the logs folder")?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        process::command(explorer)
            .arg(logs)
            .spawn()
            .context("Opening the logs folder")?;
        Ok(())
    })())
}

/// The build's identity (`build.rs`), kept in the executable as
/// `FINEWINE-BUILD-ID:<id>;` for scripts/build-release.ps1 to check.
#[used]
static BUILD_ID: &str = concat!("FINEWINE-BUILD-ID:", env!("FINEWINE_BUILD_ID"), ";");

fn main() {
    std::hint::black_box(BUILD_ID);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            updater::cleanup_old_launcher();
            let user_data = Path::new("F:/UserData");
            let portable = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_owned))
                .filter(|dir| dir.join("launcher-config.json").is_file());
            let base = if let Some(dir) = portable {
                dir
            } else if user_data.is_dir() {
                user_data.join("larp-launcher")
            } else {
                app.path().app_config_dir()?
            };
            let webview_data = base.join("webview");
            fs::create_dir_all(&webview_data)?;
            app.manage(Launcher {
                base,
                operations: Arc::default(),
                settings_io: Arc::default(),
                runner: process::Runner::default(),
            });
            let window = &app.config().app.windows[0];
            tauri::WebviewWindowBuilder::from_config(app, window)?
                .data_directory(webview_data)
                .build()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                let _ = window.state::<Launcher>().runner.stop();
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            hardware_info,
            check_path,
            save_config,
            load_settings,
            save_settings,
            load_bindings,
            save_bindings,
            reset_bindings,
            start_process,
            stop_process,
            runtime_status,
            install_runtimes,
            import_runtime,
            check_update,
            install_update,
            clear_shader_cache,
            open_logs,
            open_link,
            pc_checks,
            pc_fix,
            find_saves,
            import_saves,
            inspect_shader_pack,
            export_shader_pack,
            import_shader_pack,
        ])
        .run(tauri::generate_context!())
        .expect("FineWine Launcher failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_cache_dir_removes_files_and_keeps_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let nested = dir.path().join("blobs-win-1002");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("pso.bin"), vec![1u8; 4096]).unwrap();
        fs::write(dir.path().join("manifest.bin"), vec![2u8; 512]).unwrap();

        let (mut files, mut bytes, mut skipped) = (0, 0, 0);
        sweep_cache_dir(dir.path(), &mut files, &mut bytes, &mut skipped);
        assert!(dir.path().is_dir());
        assert_eq!(files, 2);
        assert_eq!(bytes, 4608);
        assert_eq!(skipped, 0);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
