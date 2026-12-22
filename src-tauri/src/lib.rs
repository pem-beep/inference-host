mod command_builder;
mod docker_models;
mod domain;
mod engines;
mod model_catalog;
mod model_targets;
mod performance;
mod preset_store;
mod runtime;
mod timestamp;
mod settings;
mod strata;


use domain::{
    BootstrapData, LaunchPlan, Preset, RuntimeStatus,
};
use preset_store::PresetStore;
use runtime::RuntimeSupervisor;
use settings::AppPaths;
use tauri::{AppHandle, State};

struct AppState {
    paths: AppPaths,
    presets: PresetStore,
    runtime: RuntimeSupervisor,
}

#[tauri::command]
async fn bootstrap(app: AppHandle, state: State<'_, AppState>) -> Result<BootstrapData, String> {
    let status = state.runtime.refresh(&state.paths, app).await?;
    let mut warnings = engines::warnings().to_vec();
    let mut models = model_catalog::discover(&state.paths.model_dir).unwrap_or_else(|error| {
        warnings.push(error);
        engines::registry().keys().map(|id| (id.clone(), Vec::new())).collect()
    });
    let prepared = strata::discover(&state.paths.strata_dir).unwrap_or_else(|error| {
        warnings.push(error);
        Vec::new()
    });
    models.insert(domain::STRATA.into(), prepared);
    let mut presets = state.presets.load()?;
    // Migrate stale model ids: the catalog is the source of truth for the
    // id a model file serves under (ids were once shared across files).
    let mut changed = false;
    for preset in &mut presets {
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
        engine_warnings: warnings,
        no_logs: state.runtime.no_logs().await,
        models,
        capabilities: engines::registry(),
        presets,
        status,
        model_dir: state.paths.model_dir.display().to_string(),
    })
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
    command_builder::launch(&state.paths, &preset, state.runtime.no_logs().await)
}

#[tauri::command]
async fn runtime_status(state: State<'_, AppState>) -> Result<RuntimeStatus, String> {
    Ok(state.runtime.status().await)
}

#[tauri::command]
async fn set_no_logs(enabled: bool, state: State<'_, AppState>) -> Result<(), String> {
    state.runtime.set_no_logs(&state.paths.data_dir, enabled).await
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

/// One sample, requested only by the visible Live Track screen.
#[tauri::command]
async fn gpu_stats() -> Option<runtime::GpuStats> {
    runtime::query_gpu().await
}

#[tauri::command]
async fn refresh_runtime(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    state.runtime.refresh(&state.paths, app).await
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
    if preset.runtime.backend == domain::NINFER {
        docker_models::check_model(&preset.runtime.model).await?;
    }
    state.runtime.start(&state.paths, preset, app).await
}

#[tauri::command]
async fn docker_model_list() -> Result<docker_models::Inventory, String> {
    docker_models::list().await
}

#[tauri::command]
async fn docker_model_pick(state: State<'_, AppState>) -> Result<Option<String>, String> {
    docker_models::pick(&state.paths.model_dir).await
}

async fn storage_idle(state: &AppState, app: AppHandle) -> Result<(), String> {
    let status = state.runtime.refresh(&state.paths, app).await?;
    if !matches!(status.phase.as_str(), "stopped" | "failed") {
        return Err("Stop inference in Control before changing Docker models".into());
    }
    docker_models::ensure_idle().await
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
    docker_models::add(&source, &state.paths.model_dir, app).await
}

#[tauri::command]
async fn docker_model_remove(
    model: docker_models::DockerModel,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let _storage = docker_models::STORAGE_GATE
        .try_lock()
        .map_err(|_| "Another model operation or runtime startup is in progress".to_string())?;
    storage_idle(&state, app.clone()).await?;
    docker_models::remove(model, app).await
}

#[tauri::command]
async fn stop_runtime(app: AppHandle, state: State<'_, AppState>) -> Result<RuntimeStatus, String> {
    state.runtime.stop(&state.paths, app).await
}

#[tauri::command]
async fn clear_stale_ninfer(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.runtime.clear_stale_ninfer(app).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = settings::load();
    let runtime = RuntimeSupervisor::with_logging_preference(&paths.data_dir);
    let presets = PresetStore::new(paths.data_dir.clone());
    tauri::Builder::default()
        .manage(AppState {
            paths,
            presets,
            runtime,
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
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
            set_no_logs,
            gpu_stats,
            refresh_runtime,
            start_runtime,
            stop_runtime,
            clear_stale_ninfer
        ])
        .run(tauri::generate_context!())
        .expect("failed to run LLM Control");
}