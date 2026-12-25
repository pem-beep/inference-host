mod atomic_file;
mod command_builder;
mod desktop;
mod docker_models;
mod domain;
mod editor;
mod engines;
mod gpu;
mod model_catalog;
mod model_targets;
mod performance;
mod platform;
mod preset_store;
mod runtime;
mod timestamp;
mod settings;
mod setup;
mod strata;
mod tray;

pub use engines::preview::{add_engine, add_preset, check_engine, engine_template};

use domain::{
    BootstrapData, LaunchPlan, Preset, RuntimeStatus,
};
use preset_store::PresetStore;
use runtime::RuntimeSupervisor;
use settings::AppPaths;
use tauri::{AppHandle, State};

struct AppState {
    paths: tokio::sync::RwLock<AppPaths>,
    presets: PresetStore,
    runtime: RuntimeSupervisor,
    // The registry stays fixed until quit, even as the window comes and goes.
    pending_engines: std::sync::Mutex<Option<Vec<String>>>,
}

#[tauri::command]
async fn bootstrap(app: AppHandle, state: State<'_, AppState>) -> Result<BootstrapData, String> {
    let paths = state.paths.read().await;
    let status = state.runtime.refresh(&paths, app).await?;
    let mut warnings = engines::warnings().to_vec();
    warnings.extend_from_slice(model_catalog::profiles::warnings());
    let mut models = model_catalog::discover(&paths.model_dir).unwrap_or_else(|error| {
        warnings.push(error);
        engines::registry().keys().map(|id| (id.clone(), Vec::new())).collect()
    });
    let prepared = strata::discover(&paths.strata_dir).unwrap_or_else(|error| {
        warnings.push(error);
        Vec::new()
    });
    models.insert(domain::STRATA.into(), prepared);
    let mut presets = state.presets.load()?;
    // Migrate legacy shared ids. For llama.cpp the alias is a launch argument
    // saved in the preset. Adding or removing a profile must not rewrite it.
    let mut changed = false;
    for preset in &mut presets {
        if preset.runtime.backend == domain::LLAMA_CPP {
            continue;
        }
        if let Some(entry) = models
            .get(&preset.runtime.backend)
            .and_then(|list| list.iter().find(|model| model.file == preset.runtime.model))
            && entry.id != preset.runtime.model_id
        {
            preset.runtime.model_id = entry.id.clone();
            changed = true;
        }
    }
    if changed {
        state.presets.save_all(&presets)?;
    }
    Ok(BootstrapData {
        model_dir_exists: paths.model_dir.is_dir(),
        locked_keys: setup::locked_keys(),
        ninfer_docker: paths.ninfer.validate().ok().map(|_| paths.ninfer.clone()),
        engine_warnings: warnings,
        installed_engines: engines::installed_ids(),
        engine_paths: engines::configured_paths(&paths),
        no_logs: state.runtime.no_logs().await,
        pending_engines: state.pending_engines.lock().unwrap().clone(),
        pi_configured: !paths.pi_models.as_os_str().is_empty(),
        models,
        capabilities: engines::registry(),
        presets,
        status,
        model_dir: paths.model_dir.display().to_string(),
    })
}

#[tauri::command]
fn preview_engine_import(source: String) -> Result<engines::preview::Preview, String> {
    engines::installed::inspect(&source)
}

async fn change_engine(
    state: State<'_, AppState>, change: engines::installed::Change<'_>,
) -> Result<Vec<String>, String> {
    if !matches!(state.runtime.status().await.phase.as_str(), "stopped" | "failed") {
        return Err("Stop the runtime before changing installed engines.".into());
    }
    let mut pending = state.pending_engines.lock().unwrap();
    let ids = engines::installed::update(change)?;
    *pending = Some(ids.clone());
    Ok(ids)
}

#[tauri::command]
async fn install_engine(state: State<'_, AppState>, source: String) -> Result<Vec<String>, String> {
    change_engine(state, engines::installed::Change::Add(&source)).await
}

#[tauri::command]
async fn remove_engine(state: State<'_, AppState>, id: String) -> Result<Vec<String>, String> {
    change_engine(state, engines::installed::Change::Remove(&id)).await
}

#[tauri::command]
async fn pick_setup_path(app: AppHandle, folder: bool) -> Result<Option<String>, String> {
    setup::pick(app, if folder { setup::Pick::Folder } else { setup::Pick::Server }).await
}

#[tauri::command]
async fn save_setup(
    changes: std::collections::BTreeMap<String, String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let _gate = docker_models::STORAGE_GATE.try_lock()
        .map_err(|_| "Wait for startup or Docker storage operations to finish")?;
    if !matches!(state.runtime.status().await.phase.as_str(), "stopped" | "failed") {
        return Err("Stop the server before changing local paths.".into());
    }
    let mut paths = state.paths.write().await;
    setup::save(changes)?;
    // Keep the preset store, logging policy and client integrations bound to
    // the original session. Only engine and model paths are editable here.
    let updated = settings::load();
    paths.model_dir = updated.model_dir;
    paths.llama_server = updated.llama_server;
    paths.fast_mtp_server = updated.fast_mtp_server;
    paths.infernix_server = updated.infernix_server;
    paths.strata_dir = updated.strata_dir;
    paths.servers = updated.servers;
    Ok(())
}

#[tauri::command]
fn save_preset(preset: Preset, state: State<'_, AppState>) -> Result<Vec<Preset>, String> {
    state.presets.save(preset)
}

#[tauri::command]
fn delete_preset(
    backend: String,
    name: String,
    state: State<'_, AppState>,
) -> Result<Vec<Preset>, String> {
    state.presets.delete(&backend, &name)
}

#[tauri::command]
async fn preview_launch(preset: Preset, state: State<'_, AppState>) -> Result<LaunchPlan, String> {
    let paths = state.paths.read().await.clone();
    let quiet = state.runtime.no_logs().await;
    // Probing file metadata on a network drive must not stall the IPC runtime.
    tokio::task::spawn_blocking(move || command_builder::launch(&paths, &preset, quiet))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn runtime_status(state: State<'_, AppState>) -> Result<RuntimeStatus, String> {
    Ok(state.runtime.status().await)
}

#[tauri::command]
async fn runtime_performance(state: State<'_, AppState>) -> Result<Option<performance::Sample>, String> {
    let status = state.runtime.status().await;
    if status.phase != "ready" { return Ok(None); }
    Ok(performance::read(status.backend.as_deref().unwrap_or_default()).await)
}

#[tauri::command]
async fn runtime_logs(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(state.runtime.logs().await)
}

/// One sample, requested only by the visible Monitor tab.
#[tauri::command]
async fn gpu_stats() -> Option<gpu::GpuStats> {
    gpu::query().await
}

#[tauri::command]
async fn refresh_runtime(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    let paths = state.paths.read().await;
    state.runtime.reconnect(&paths, app).await
}

#[tauri::command]
async fn start_runtime(
    preset: Preset,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    let _storage = docker_models::STORAGE_GATE.try_lock().map_err(|_| {
        "Wait for the Docker model operation or runtime startup to finish".to_string()
    })?;
    let paths = state.paths.read().await;
    if preset.runtime.backend == domain::NINFER {
        docker_models::check_model(&paths.ninfer, &preset.runtime.model).await?;
    }
    state.runtime.start(&paths, preset, app).await
}

#[tauri::command]
async fn docker_model_list(state: State<'_, AppState>) -> Result<docker_models::Inventory, String> {
    docker_models::list(&state.paths.read().await.ninfer).await
}

#[tauri::command]
async fn docker_model_pick(app: AppHandle, state: State<'_, AppState>) -> Result<Option<String>, String> {
    let dir = state.paths.read().await.model_dir.clone();
    setup::pick(app, setup::Pick::Model(dir)).await
}

async fn storage_idle(state: &AppState, app: AppHandle) -> Result<(), String> {
    let paths = state.paths.read().await;
    let status = state.runtime.refresh(&paths, app).await?;
    if !matches!(status.phase.as_str(), "stopped" | "failed") {
        return Err("Stop inference in Runtime before changing Docker models".into());
    }
    docker_models::ensure_idle(&paths.ninfer).await
}

#[tauri::command]
async fn docker_model_add(
    source: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let _storage = docker_models::STORAGE_GATE
        .try_lock()
        .map_err(|_| "Another model operation or runtime startup is in progress".to_string())?;
    storage_idle(&state, app.clone()).await?;
    let paths = state.paths.read().await;
    docker_models::add(&paths.ninfer, &source, &paths.model_dir, app).await
}

#[tauri::command]
async fn docker_model_remove(
    model: docker_models::DockerModel,
    confirmation: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    model.confirm_removal(&confirmation)?;
    let _storage = docker_models::STORAGE_GATE
        .try_lock()
        .map_err(|_| "Another model operation or runtime startup is in progress".to_string())?;
    storage_idle(&state, app.clone()).await?;
    docker_models::remove(&state.paths.read().await.ninfer, model, app).await
}

#[tauri::command]
async fn stop_runtime(app: AppHandle, state: State<'_, AppState>) -> Result<RuntimeStatus, String> {
    let paths = state.paths.read().await;
    state.runtime.stop(&paths, app).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = settings::load();
    let runtime = RuntimeSupervisor::with_logging_preference(&paths.data_dir);
    let presets = PresetStore::new(paths.data_dir.clone());
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| desktop::show(app)))
        .plugin(tauri_plugin_dialog::init())
        .manage(desktop::Desktop::default())
        .setup(desktop::setup)
        .on_window_event(desktop::on_window_event)
        .manage(editor::Editor::default())
        .manage(AppState {
            paths: tokio::sync::RwLock::new(paths),
            presets,
            runtime,
            pending_engines: Default::default(),
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            editor::open_editor,
            editor::remember_editor,
            preview_engine_import,
            install_engine,
            remove_engine,
            pick_setup_path,
            save_setup,
            docker_model_list,
            docker_model_pick,
            docker_model_add,
            docker_model_remove,
            save_preset,
            delete_preset,
            preview_launch,
            runtime_status,
            runtime_performance,
            runtime_logs,
            gpu_stats,
            refresh_runtime,
            start_runtime,
            stop_runtime,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Inference Host");
}
