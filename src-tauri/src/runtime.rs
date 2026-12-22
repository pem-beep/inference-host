use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::{Child, Command},
    sync::Mutex,
    time::{sleep, timeout},
};

use crate::{
    command_builder,
    domain::{LaunchPlan, Preset, RuntimeStatus, STRATA},
    model_targets,
    settings::AppPaths,
};

const LOG_LIMIT: usize = 1000;
const READY_ATTEMPTS: usize = 480;
const NINFER_CONTAINER: &str = "llm-control-ninfer";

/// Current time as ISO-8601 UTC (second precision).
fn now_iso() -> String {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| crate::timestamp::unix_to_iso(d.as_secs() as i64))
        .unwrap_or_default()
}
const GPU_QUERY: &str = "name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw";

/// Live GPU telemetry from `nvidia-smi` (GPU 0). `None` when the tool is
/// unavailable or the query fails (non-NVIDIA hardware, driver issues).
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuStats {
    pub name: String,
    pub utilization: Option<f64>,
    pub vram_used_mib: Option<f64>,
    pub vram_total_mib: Option<f64>,
    pub temperature_c: Option<f64>,
    pub power_w: Option<f64>,
}

pub async fn query_gpu() -> Option<GpuStats> {
    let output = timeout(
        Duration::from_secs(2),
        hidden_command("nvidia-smi")
            .kill_on_drop(true)
            .arg(format!("--query-gpu={GPU_QUERY}"))
            .arg("--format=csv,noheader,nounits")
            .output(),
    )
    .await
    .ok()?;
    let output = output.ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().next()?;
    let mut fields = line.split(',');
    let name = fields.next()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let rest: Vec<f64> = fields
        .map(|value| value.trim().parse())
        .collect::<Result<Vec<f64>, _>>()
        .ok()?;
    if rest.len() < 5 {
        return None;
    }
    let [util, used, total, temp, power] = [rest[0], rest[1], rest[2], rest[3], rest[4]];
    Some(GpuStats {
        name,
        utilization: Some(util),
        vram_used_mib: Some(used),
        vram_total_mib: Some(total),
        temperature_c: Some(temp),
        power_w: Some(power),
    })
}

#[derive(Default)]
struct RuntimeInner {
    status: RuntimeStatus,
    owned: Option<OwnedRuntime>,
    logs: VecDeque<String>,
    no_logs: bool,
    generation: u64,
}

#[derive(Clone)]
enum OwnedRuntime {
    Native { pid: u32 },
    Docker { container: String },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedRuntime {
    schema_version: u16,
    owner: SavedOwner,
    preset: Preset,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum SavedOwner {
    Native { pid: u32, program: String },
    #[serde(alias = "nInfer")]
    Docker { container: String },
}

#[derive(Clone, Default)]
pub struct RuntimeSupervisor {
    inner: Arc<Mutex<RuntimeInner>>,
    refresh_gate: Arc<Mutex<()>>,
}

impl RuntimeSupervisor {
    pub fn with_logging_preference(dir: &Path) -> Self {
        let inner = RuntimeInner {
            no_logs: dir.join("no-logs").try_exists().unwrap_or(true),
            ..Default::default()
        };
        Self { inner: Arc::new(Mutex::new(inner)), ..Default::default() }
    }

    pub async fn no_logs(&self) -> bool {
        self.inner.lock().await.no_logs
    }

    pub async fn set_no_logs(&self, dir: &Path, enabled: bool) -> Result<(), String> {
        let _gate = self.refresh_gate.lock().await;
        let marker = dir.join("no-logs");
        if enabled {
            fs::create_dir_all(dir).and_then(|_| fs::write(marker, b"")).map_err(|e| e.to_string())?;
        } else if let Err(e) = fs::remove_file(marker) {
            if e.kind() != std::io::ErrorKind::NotFound { return Err(e.to_string()); }
        }
        let mut inner = self.inner.lock().await;
        inner.no_logs = enabled;
        if enabled { inner.logs.clear(); }
        Ok(())
    }

    pub async fn status(&self) -> RuntimeStatus {
        self.inner.lock().await.status.clone()
    }

    pub async fn logs(&self) -> Vec<String> {
        self.inner.lock().await.logs.iter().cloned().collect()
    }

    pub async fn refresh(&self, paths: &AppPaths, app: AppHandle) -> Result<RuntimeStatus, String> {
        let _refresh = self.refresh_gate.lock().await;
        {
            let inner = self.inner.lock().await;
            if inner.owned.is_some()
                || matches!(inner.status.phase.as_str(), "starting" | "stopping")
            {
                return Ok(inner.status.clone());
            }
        }

        if let Some(saved) = read_saved(&paths.runtime_state)? {
            let restored = match &saved.owner {
                SavedOwner::Native { pid, program } => process_matches(*pid, program).await,
                SavedOwner::Docker { container } => container_running(container).await,
            };
            if restored {
                let ready = port_ready().await;
                let generation = {
                    let mut inner = self.inner.lock().await;
                    inner.generation = inner.generation.wrapping_add(1);
                    inner.status = RuntimeStatus {
                        phase: if ready { "ready" } else { "starting" }.into(),
                        backend: Some(saved.preset.runtime.backend.clone()),
                        model: Some(saved.preset.runtime.model.clone()),
                        message: if ready {
                            "Reconnected to the running runtime on http://127.0.0.1:8080/v1".into()
                        } else {
                            "Reconnected to the runtime process; waiting for port 8080".into()
                        },
                        preset: Some(saved.preset.clone()),
                        // Pi's config is (re)written at reconnect, so this
                        // preset is only attributable from now on.
                        started_at: ready.then(now_iso),
                    };
                    inner.owned = Some(match &saved.owner {
                        SavedOwner::Native { pid, .. } => OwnedRuntime::Native { pid: *pid },
                        SavedOwner::Docker { container } => OwnedRuntime::Docker {
                            container: container.clone(),
                        },
                    });
                    inner.generation
                };
                if let SavedOwner::Docker { container } = &saved.owner {
                    self.follow_container_logs(container, "120", app.clone())
                        .await;
                } else {
                    self.push_log(
                        &app,
                        "Reconnected to native runtime; logs from before reopening are unavailable"
                            .into(),
                    )
                    .await;
                }
                self.emit_status(&app).await;
                self.monitor_adopted(generation, paths.clone(), saved, app.clone(), ready);
                return Ok(self.status().await);
            }
            remove_saved(&paths.runtime_state);
        }

        if port_ready().await {
            let model = fetch_model_id().await;
            let message = match &model {
                Some(model) => format!(
                    "External runtime detected on port 8080: {model}; this app does not own it"
                ),
                None => "External runtime detected on port 8080; this app does not own it".into(),
            };
            {
                let mut inner = self.inner.lock().await;
                inner.status = RuntimeStatus {
                    phase: "connected".into(),
                    backend: None,
                    model,
                    message,
                    preset: None,
                    started_at: None,
                };
            }
            self.push_log(
                &app,
                "Connected read-only to an externally launched runtime".into(),
            )
            .await;
        } else {
            self.inner.lock().await.status = RuntimeStatus::default();
        }
        self.emit_status(&app).await;
        Ok(self.status().await)
    }

    pub async fn start(
        &self,
        paths: &AppPaths,
        preset: Preset,
        app: AppHandle,
    ) -> Result<RuntimeStatus, String> {
        let refresh = self.refresh_gate.lock().await;
        if TcpStream::connect("127.0.0.1:8080").await.is_ok() {
            return Err(
                "Port 8080 is already in use. Stop the existing local server first.".into(),
            );
        }

        let quiet = self.no_logs().await;
        let plan = command_builder::launch(paths, &preset, quiet)?;
        let generation = {
            let mut inner = self.inner.lock().await;
            if inner.owned.is_some()
                || matches!(
                    inner.status.phase.as_str(),
                    "starting" | "ready" | "stopping"
                )
            {
                return Err("A runtime is already active in this control panel.".into());
            }
            inner.generation = inner.generation.wrapping_add(1);
            inner.logs.clear();
            inner.status = RuntimeStatus {
                phase: "starting".into(),
                backend: Some(preset.runtime.backend.clone()),
                model: Some(preset.runtime.model.clone()),
                message: "Starting runtime".into(),
                preset: Some(preset.clone()),
                started_at: None,
            };
            inner.generation
        };
        // Only the accepted start may rewrite the generated Strata config.
        if preset.runtime.backend == STRATA
            && let Err(error) = crate::strata::prepare(paths, &preset)
        {
            self.fail(generation, &app, error.clone()).await;
            return Err(error);
        }
        drop(refresh);
        self.emit_status(&app).await;
        self.push_log(
            &app,
            format!(
                "Starting {} with {}",
                preset.runtime.backend, preset.runtime.model
            ),
        )
        .await;

        let result = if plan.program == "docker" {
            self.start_docker(plan, generation, app.clone()).await
        } else {
            self.start_native(plan, generation, app.clone(), paths.runtime_state.clone(), quiet)
                .await
        };
        let owner = match result {
            Ok(owner) => owner,
            Err(error) => {
                self.fail(generation, &app, error.clone()).await;
                return Err(error);
            }
        };
        let saved = SavedRuntime {
            schema_version: 1,
            owner,
            preset: preset.clone(),
        };
        let save_result = {
            let inner = self.inner.lock().await;
            if inner.generation != generation || inner.owned.is_none() {
                return Err("Start was cancelled or the runtime exited".into());
            }
            write_saved(&paths.runtime_state, &saved)
        };
        if let Err(error) = save_result {
            self.push_log(
                &app,
                format!("Warning: runtime reconnection state was not saved: {error}"),
            )
            .await;
        }

        if let Err(error) = self.wait_until_ready(generation).await {
            self.fail(generation, &app, error.clone()).await;
            return Err(error);
        }

        if !self
            .set_status(
                generation,
                &app,
                RuntimeStatus {
                    phase: "ready".into(),
                    backend: Some(preset.runtime.backend.clone()),
                    model: Some(preset.runtime.model.clone()),
                    message: "Runtime is ready on http://127.0.0.1:8080/v1".into(),
                    preset: Some(preset.clone()),
                    started_at: Some(now_iso()),
                },
            )
            .await
        {
            return Err("Start was cancelled or the runtime exited".into());
        }
        self.push_log(&app, "Runtime is ready".into()).await;

        for target in model_targets::targets(&paths) {
            if let Err(error) = target.write(&preset) {
                self.push_log(
                    &app,
                    format!(
                        "Warning: {} model config was not updated: {error}",
                        target.name
                    ),
                )
                .await;
            } else {
                self.push_log(&app, format!("Updated {}", target.path.display()))
                    .await;
            }
        }

        Ok(self.status().await)
    }

    pub async fn stop(&self, paths: &AppPaths, app: AppHandle) -> Result<RuntimeStatus, String> {
        let refresh = self.refresh_gate.lock().await;
        let owned = {
            let mut inner = self.inner.lock().await;
            if inner.status.phase == "stopping" {
                return Err("The runtime is already stopping".into());
            }
            let Some(owned) = inner.owned.clone() else {
                if inner.status.phase == "connected" {
                    return Err(
                        "The external runtime is not owned by this app; stop it from its original launcher"
                            .into(),
                    );
                }
                inner.generation = inner.generation.wrapping_add(1);
                inner.status = RuntimeStatus::default();
                drop(inner);
                self.emit_status(&app).await;
                return Ok(self.status().await);
            };
            inner.status.phase = "stopping".into();
            inner.status.message = "Stopping runtime".into();
            owned
        };
        drop(refresh);
        self.emit_status(&app).await;

        let result = match owned {
            OwnedRuntime::Native { pid } => stop_native(pid).await,
            OwnedRuntime::Docker { container } => remove_container(&container).await,
        };

        let mut inner = self.inner.lock().await;
        if let Err(error) = result
            && inner.owned.is_some()
        {
            inner.status.phase = "failed".into();
            inner.status.message = format!("Could not stop runtime: {error}");
            let message = inner.status.message.clone();
            drop(inner);
            self.emit_status(&app).await;
            return Err(message);
        }
        inner.generation = inner.generation.wrapping_add(1);
        inner.owned = None;
        inner.status = RuntimeStatus::default();
        remove_saved(&paths.runtime_state);
        drop(inner);
        self.push_log(&app, "Runtime stopped".into()).await;
        self.emit_status(&app).await;
        Ok(self.status().await)
    }

    pub async fn clear_stale_ninfer(&self, app: AppHandle) -> Result<(), String> {
        let output = hidden_command("docker")
            .args(["rm", NINFER_CONTAINER])
            .output()
            .await
            .map_err(|error| format!("Could not clear NInfer container: {error}"))?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if !message.contains("No such container") {
                return Err(message);
            }
        }
        self.push_log(&app, "Cleared stale NInfer container".into())
            .await;
        Ok(())
    }

    async fn start_native(
        &self,
        plan: LaunchPlan,
        generation: u64,
        app: AppHandle,
        state_path: PathBuf,
        quiet: bool,
    ) -> Result<SavedOwner, String> {
        let mut command = hidden_command(&plan.program);
        if let Some(dir) = &plan.working_dir {
            command.current_dir(dir);
        }
        command.args(&plan.args);
        if quiet {
            command.env("LLM_PANEL_NO_LOGS", "1").stdout(Stdio::null()).stderr(Stdio::null());
        } else {
            command.stdout(Stdio::piped()).stderr(Stdio::piped());
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("Could not launch {}: {error}", plan.program))?;
        let pid = child
            .id()
            .ok_or_else(|| "The server started without a process ID".to_owned())?;
        self.attach_output(&mut child, app.clone());
        {
            let mut inner = self.inner.lock().await;
            if inner.generation != generation {
                drop(inner);
                let _ = child.kill().await;
                return Err("Start was cancelled".into());
            }
            inner.owned = Some(OwnedRuntime::Native { pid });
        }
        self.watch_child(child, generation, app, state_path);
        Ok(SavedOwner::Native {
            pid,
            program: plan.program,
        })
    }

    async fn start_docker(
        &self,
        plan: LaunchPlan,
        generation: u64,
        app: AppHandle,
    ) -> Result<SavedOwner, String> {
        let output = hidden_command(&plan.program)
            .args(&plan.args)
            .output()
            .await
            .map_err(|error| format!("Could not launch Docker: {error}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        // Always operate on the ID returned by this run, never a reusable name.
        let container = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if container.len() != 64 || !container.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("Docker did not return a valid container ID".into());
        }
        self.push_log(&app, format!("Docker container: {container}")).await;
        self.follow_container_logs(&container, "all", app)
            .await;
        let mut inner = self.inner.lock().await;
        if inner.generation != generation {
            drop(inner);
            let _ = remove_container(&container).await;
            return Err("Start was cancelled".into());
        }
        inner.owned = Some(OwnedRuntime::Docker {
            container: container.clone(),
        });
        Ok(SavedOwner::Docker {
            container,
        })
    }

    async fn follow_container_logs(&self, container: &str, tail: &str, app: AppHandle) {
        if self.no_logs().await { return; }
        let mut command = hidden_command("docker");
        command.kill_on_drop(true);
        command
            .args(["logs", "-f", "--tail", tail, container])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                self.push_log(&app, format!("Could not follow Docker logs: {error}"))
                    .await;
                return;
            }
        };
        self.attach_output(&mut child, app);
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
    }

    fn monitor_adopted(
        &self,
        generation: u64,
        paths: AppPaths,
        saved: SavedRuntime,
        app: AppHandle,
        initially_ready: bool,
    ) {
        let supervisor = self.clone();
        tokio::spawn(async move {
            if !initially_ready {
                if let Err(error) = supervisor.wait_until_ready(generation).await {
                    supervisor.fail(generation, &app, error).await;
                    return;
                }
                if !supervisor
                    .set_status(
                        generation,
                        &app,
                        RuntimeStatus {
                            phase: "ready".into(),
                            backend: Some(saved.preset.runtime.backend.clone()),
                            model: Some(saved.preset.runtime.model.clone()),
                            message: "Reconnected runtime is ready on http://127.0.0.1:8080/v1"
                                .into(),
                            preset: Some(saved.preset.clone()),
                            started_at: Some(now_iso()),
                        },
                    )
                    .await
                {
                    return;
                }
                for target in model_targets::targets(&paths) {
                    if let Err(error) = target.write(&saved.preset) {
                        supervisor
                            .push_log(
                                &app,
                                format!(
                                    "Warning: {} model config was not updated: {error}",
                                    target.name
                                ),
                            )
                            .await;
                    }
                }
            }

            loop {
                sleep(Duration::from_secs(5)).await;
                let alive = match &saved.owner {
                    SavedOwner::Native { pid, program } => process_matches(*pid, program).await,
                    SavedOwner::Docker { container } => container_running(container).await,
                };
                let mut inner = supervisor.inner.lock().await;
                if inner.generation != generation {
                    return;
                }
                if alive {
                    continue;
                }
                inner.owned = None;
                if inner.status.phase == "stopping" {
                    return;
                }
                inner.status.phase = "failed".into();
                inner.status.message = "Reconnected runtime exited".into();
                remove_saved(&paths.runtime_state);
                drop(inner);
                supervisor
                    .push_log(&app, "Reconnected runtime exited".into())
                    .await;
                supervisor.emit_status(&app).await;
                return;
            }
        });
    }

    fn attach_output(&self, child: &mut Child, app: AppHandle) {
        if let Some(stdout) = child.stdout.take() {
            self.read_lines(stdout, app.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            self.read_lines(stderr, app);
        }
    }

    fn read_lines<R>(&self, stream: R, app: AppHandle)
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
    {
        let supervisor = self.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                supervisor.push_log(&app, line).await;
            }
        });
    }

    fn watch_child(&self, mut child: Child, generation: u64, app: AppHandle, state_path: PathBuf) {
        let supervisor = self.clone();
        tokio::spawn(async move {
            let result = child.wait().await;
            let message = match result {
                Ok(status) if status.success() => "Runtime exited".to_owned(),
                Ok(status) => format!("Runtime exited with {status}"),
                Err(error) => format!("Could not monitor runtime: {error}"),
            };
            let mut inner = supervisor.inner.lock().await;
            if inner.generation != generation {
                return;
            }
            inner.owned = None;
            if inner.status.phase == "stopping" {
                return;
            }
            inner.status.phase = "failed".into();
            inner.status.message = message.clone();
            remove_saved(&state_path);
            drop(inner);
            supervisor.push_log(&app, message).await;
            supervisor.emit_status(&app).await;
        });
    }

    async fn wait_until_ready(&self, generation: u64) -> Result<(), String> {
        for _ in 0..READY_ATTEMPTS {
            {
                let inner = self.inner.lock().await;
                if inner.generation != generation || inner.status.phase == "stopping" {
                    return Err("Start was cancelled".into());
                }
                if inner.status.phase == "failed" {
                    return Err(inner.status.message.clone());
                }
            }
            if TcpStream::connect("127.0.0.1:8080").await.is_ok() {
                return Ok(());
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err("The runtime did not open port 8080 within 120 seconds".into())
    }

    async fn fail(&self, generation: u64, app: &AppHandle, message: String) {
        let current = self.status().await;
        self.set_status(
            generation,
            app,
            RuntimeStatus {
                phase: "failed".into(),
                backend: current.backend,
                model: current.model,
                message: message.clone(),
                preset: current.preset,
                started_at: None,
            },
        )
        .await;
        self.push_log(app, format!("Error: {message}")).await;
    }

    async fn set_status(&self, generation: u64, app: &AppHandle, status: RuntimeStatus) -> bool {
        let mut inner = self.inner.lock().await;
        if inner.generation != generation
            || inner.status.phase == "stopping"
            || (status.phase == "ready" && inner.status.phase != "starting")
        {
            return false;
        }
        inner.status = status;
        drop(inner);
        self.emit_status(app).await;
        true
    }

    async fn push_log(&self, app: &AppHandle, line: String) {
        let mut inner = self.inner.lock().await;
        if inner.no_logs { return; }
        if inner.logs.len() == LOG_LIMIT {
            inner.logs.pop_front();
        }
        inner.logs.push_back(line.clone());
        let _ = app.emit("runtime-log", line);
    }

    async fn emit_status(&self, app: &AppHandle) {
        let _ = app.emit("runtime-status", self.status().await);
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    #[test]
    fn previous_ninfer_owner_can_reconnect() {
        let legacy = r#"{"kind":"nInfer","container":"llm-control-ninfer"}"#;
        let owner: SavedOwner = serde_json::from_str(legacy).unwrap();
        assert!(matches!(owner, SavedOwner::Docker { container } if container == NINFER_CONTAINER));
    }
}

fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command
}

async fn remove_container(container: &str) -> Result<(), String> {
    let output = hidden_command("docker")
        .args(["rm", "-f", container])
        .output()
        .await
        .map_err(|error| format!("Could not remove Docker container: {error}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if !message.contains("No such container") {
            return Err(message);
        }
    }
    Ok(())
}

fn read_saved(path: &Path) -> Result<Option<SavedRuntime>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let source = fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    serde_json::from_str(&source)
        .map(Some)
        .map_err(|error| format!("Invalid runtime state in {}: {error}", path.display()))
}

fn write_saved(path: &Path, saved: &SavedRuntime) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    }
    let output = serde_json::to_string_pretty(saved)
        .map_err(|error| format!("Could not serialize runtime state: {error}"))?;
    fs::write(path, format!("{output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

fn remove_saved(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("Could not remove {}: {error}", path.display());
    }
}

async fn port_ready() -> bool {
    matches!(
        timeout(
            Duration::from_millis(750),
            TcpStream::connect("127.0.0.1:8080")
        )
        .await,
        Ok(Ok(_))
    )
}

async fn process_matches(pid: u32, program: &str) -> bool {
    let expected = Path::new(program)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if expected.is_empty() {
        return false;
    }
    let filter = format!("PID eq {pid}");
    let Ok(output) = hidden_command("tasklist")
        .args(["/fi", filter.as_str(), "/fo", "csv", "/nh"])
        .output()
        .await
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    stdout.contains(&format!("\"{expected}\"")) && stdout.contains(&format!("\"{pid}\""))
}

async fn container_running(container: &str) -> bool {
    let Ok(output) = hidden_command("docker")
        .args(["inspect", "--format", "{{.State.Running}}", container])
        .output()
        .await
    else {
        return false;
    };
    output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "true"
}

async fn fetch_model_id() -> Option<String> {
    let mut stream = timeout(Duration::from_secs(2), TcpStream::connect("127.0.0.1:8080"))
        .await
        .ok()?
        .ok()?;
    let request = b"GET /v1/models HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nAccept: application/json\r\nConnection: close\r\n\r\n";
    timeout(Duration::from_secs(2), stream.write_all(request))
        .await
        .ok()?
        .ok()?;
    let mut response = Vec::new();
    timeout(
        Duration::from_secs(2),
        stream.take(64 * 1024).read_to_end(&mut response),
    )
    .await
    .ok()?
    .ok()?;
    let start = response.iter().position(|byte| *byte == b'{')?;
    let end = response.iter().rposition(|byte| *byte == b'}')?;
    let payload: serde_json::Value = serde_json::from_slice(&response[start..=end]).ok()?;
    payload
        .pointer("/data/0/id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

/// Stop the owned native server and its engine children together.
pub(crate) async fn stop_native(pid: u32) -> Result<(), String> {
    let output = hidden_command("taskkill")
        .args(["/pid", &pid.to_string(), "/t", "/f"])
        .output()
        .await
        .map_err(|error| format!("Could not stop process {pid}: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod privacy_tests {
    use super::*;

    #[test]
    fn disabling_logs_clears_buffer_and_survives_reopen() {
        let dir = std::env::temp_dir().join(format!("panel-logging-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let runtime = RuntimeSupervisor::with_logging_preference(&dir);
            assert!(!runtime.no_logs().await);
            runtime.inner.lock().await.logs.push_back("old".into());
            runtime.set_no_logs(&dir, true).await.unwrap();
            assert!(runtime.logs().await.is_empty());
            let reopened = RuntimeSupervisor::with_logging_preference(&dir);
            assert!(reopened.no_logs().await);
            reopened.set_no_logs(&dir, false).await.unwrap();
            assert!(!RuntimeSupervisor::with_logging_preference(&dir).no_logs().await);
        });
        fs::remove_dir(dir).unwrap();
    }
}
