//! Lifecycle of the single supervised server. Every background task carries
//! its launch generation so a late result cannot replace a newer session.
mod endpoint;
mod logs;
mod ownership;
mod process;
mod reconnect;

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tauri::{AppHandle, Emitter};
use tokio::{
    sync::Mutex,
    time::{Instant, sleep_until, timeout_at},
};

use crate::{
    command_builder,
    domain::{Preset, RuntimeStatus, STRATA},
    model_targets,
    settings::AppPaths,
};
use logs::LogBuffer;
use ownership::{SavedOwner, SavedRuntime, remove_saved, write_saved};

const READY_TIMEOUT: Duration = Duration::from_secs(120);

/// Current time as ISO-8601 UTC (second precision).
fn now_iso() -> String {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| crate::timestamp::unix_to_iso(d.as_secs() as i64))
        .unwrap_or_default()
}

#[derive(Default)]
struct RuntimeInner {
    status: RuntimeStatus,
    owned: Option<SavedOwner>,
    logs: LogBuffer,
    generation: u64,
    retry_readiness: bool,
}

impl RuntimeInner {
    fn can_update_clients(&self, generation: u64) -> bool {
        self.generation == generation && self.status.phase == "ready" && self.owned.is_some()
    }

    fn record_exit(&mut self, generation: u64, message: &str) -> bool {
        if self.generation != generation {
            return false;
        }
        self.owned = None;
        self.retry_readiness = false;
        if self.status.phase == "stopping" {
            return false;
        }
        self.status.phase = "failed".into();
        self.status.message = message.into();
        true
    }

    fn transition(&mut self, generation: u64, mut status: RuntimeStatus) -> bool {
        if self.generation != generation
            || self.status.phase == "stopping"
            || (status.phase == "ready" && self.status.phase != "starting")
        {
            return false;
        }
        self.retry_readiness = status.phase == "failed"
            && self.status.phase == "starting"
            && self.owned.is_some();
        status.warnings = std::mem::take(&mut self.status.warnings);
        self.status = status;
        true
    }

    // Keep server output, paths and parser errors out of host notices.
    fn warn(&mut self, generation: u64, warning: String) -> bool {
        if self.generation != generation || self.status.warnings.contains(&warning) {
            return false;
        }
        self.status.warnings.push(warning);
        true
    }

    // Reuse the owner's generation and watcher. An exit during the identity
    // check must win, and only one caller can resume a timed-out start.
    fn resume_readiness(&mut self, generation: u64) -> bool {
        if !self.retry_readiness || self.generation != generation || self.owned.is_none() {
            return false;
        }
        self.retry_readiness = false;
        self.status.phase = "starting".into();
        self.status.message = "Checking the running server for the selected model.".into();
        true
    }
}

enum StartKind {
    New,
    Reconnected,
}

#[derive(Clone, Default)]
pub struct RuntimeSupervisor {
    inner: Arc<Mutex<RuntimeInner>>,
    refresh_gate: Arc<Mutex<()>>,
}

impl RuntimeSupervisor {
    pub fn with_logging_preference(dir: &Path) -> Self {
        let inner = RuntimeInner {
            logs: LogBuffer::from_directory(dir),
            ..Default::default()
        };
        Self {
            inner: Arc::new(Mutex::new(inner)),
            ..Default::default()
        }
    }

    pub async fn status(&self) -> RuntimeStatus {
        self.inner.lock().await.status.clone()
    }

    pub async fn start(
        &self,
        paths: &AppPaths,
        preset: Preset,
        app: AppHandle,
    ) -> Result<RuntimeStatus, String> {
        let refresh = self.refresh_gate.lock().await;
        if reconnect::port_ready().await {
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
                return Err("A runtime is already active in Inference Host.".into());
            }
            inner.generation = inner.generation.wrapping_add(1);
            inner.logs.clear();
            inner.status = RuntimeStatus {
                launch_id: Some(inner.generation),
                phase: "starting".into(),
                backend: Some(preset.runtime.backend.clone()),
                model: Some(preset.runtime.model.clone()),
                message: "Starting runtime".into(),
                warnings: Vec::new(),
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

        let result = self
            .launch_process(
                plan,
                generation,
                app.clone(),
                paths.runtime_state.clone(),
                quiet,
            )
            .await;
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
        if save_result.is_err() {
            self.warn(
                &app,
                generation,
                "Could not save reconnection state. Stop the runtime before closing Inference Host."
                    .into(),
            )
            .await;
        }

        self.finish_start(generation, &app, paths, &preset, StartKind::New)
            .await?;
        Ok(self.status().await)
    }

    async fn finish_start(
        &self,
        generation: u64,
        app: &AppHandle,
        paths: &AppPaths,
        preset: &Preset,
        kind: StartKind,
    ) -> Result<(), String> {
        let message = match kind {
            StartKind::New => "Runtime is ready on http://127.0.0.1:8080/v1",
            StartKind::Reconnected => "Reconnected runtime is ready on http://127.0.0.1:8080/v1",
        };
        let ready = match self.wait_until_ready(generation, preset, &kind).await {
            Ok(ready) => ready,
            Err(error) => {
                self.fail(generation, app, error.clone()).await;
                return Err(error);
            }
        };

        if !self
            .set_status(
                generation,
                app,
                RuntimeStatus {
                    launch_id: Some(generation),
                    phase: "ready".into(),
                    backend: Some(preset.runtime.backend.clone()),
                    model: Some(preset.runtime.model.clone()),
                    message: message.into(),
                    warnings: Vec::new(),
                    preset: Some(preset.clone()),
                    started_at: Some(now_iso()),
                },
            )
            .await
        {
            return Err("Start was cancelled or the runtime exited".into());
        }
        if matches!(kind, StartKind::New) {
            self.push_log(app, "Runtime is ready".into()).await;
        }

        let targets = model_targets::targets(paths);
        if ready == endpoint::Ready::ServerAssigned {
            if !targets.is_empty() {
                self.warn(
                    app,
                    generation,
                    "The server assigned a different model ID. Client updates were skipped.".into(),
                )
                .await;
            }
            return Ok(());
        }
        for target in targets {
            let result = {
                let inner = self.inner.lock().await;
                if !inner.can_update_clients(generation) {
                    return Err("Start was cancelled or the runtime exited".into());
                }
                target.write(preset)
            };
            if result.is_err() {
                self.warn(
                    app,
                    generation,
                    format!(
                        "Could not update {}. Check its model configuration and file permissions.",
                        target.name
                    ),
                )
                .await;
            } else if matches!(kind, StartKind::New) {
                self.push_log(app, format!("Updated {} model configuration", target.name))
                    .await;
            }
        }

        Ok(())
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
            inner.retry_readiness = false;
            inner.status.message = "Stopping runtime".into();
            owned
        };
        drop(refresh);
        self.emit_status(&app).await;

        let result = owned.stop().await;

        let mut inner = self.inner.lock().await;
        // The launcher can exit before all of its workers have stopped.
        if result.is_err() {
            inner.status.phase = "failed".into();
            inner.status.message = "Could not confirm runtime shutdown.".into();
            let generation = inner.generation;
            inner.warn(
                generation,
                "Check for remaining server processes or containers before starting another runtime."
                    .into(),
            );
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

    async fn on_exit(&self, generation: u64, app: &AppHandle, state_path: &Path, message: String) {
        {
            let mut inner = self.inner.lock().await;
            if !inner.record_exit(generation, &message) {
                return;
            }
            remove_saved(state_path);
        }
        self.push_log(app, message).await;
        self.emit_status(app).await;
    }

    async fn wait_until_ready(
        &self,
        generation: u64,
        preset: &Preset,
        kind: &StartKind,
    ) -> Result<endpoint::Ready, String> {
        let deadline = Instant::now() + READY_TIMEOUT;
        let mut reason = "waiting for /v1/models";
        while Instant::now() < deadline {
            {
                let inner = self.inner.lock().await;
                if inner.generation != generation || inner.status.phase == "stopping" {
                    return Err("Start was cancelled".into());
                }
                if inner.status.phase == "failed" {
                    return Err(inner.status.message.clone());
                }
            }
            let probe = endpoint::check(&preset.runtime.backend, &preset.runtime.model_id);
            match timeout_at(deadline, probe).await {
                Ok(Ok(ready)) => {
                    self.verify_ready_owner(generation, kind).await?;
                    return Ok(ready);
                }
                Ok(Err(message)) => reason = message,
                Err(_) => break,
            }
            sleep_until(deadline.min(Instant::now() + Duration::from_millis(250))).await;
        }
        Err(format!("Runtime timed out after 120 seconds: {reason}. Select Reconnect to retry."))
    }

    // A successful endpoint probe can precede the owner's next five-second
    // poll. Only fresh native launches have a Child waiting for immediate exit.
    async fn verify_ready_owner(&self, generation: u64, kind: &StartKind) -> Result<(), String> {
        let owner = {
            let inner = self.inner.lock().await;
            if inner.generation != generation || inner.status.phase != "starting" {
                return Err("Start was cancelled".into());
            }
            inner.owned.clone().ok_or("Runtime exited")?
        };
        if matches!((kind, &owner), (StartKind::New, SavedOwner::Native(_))) {
            return Ok(());
        }
        match owner.is_running().await {
            Some(true) => Ok(()),
            Some(false) => Err("Runtime exited before readiness could be confirmed.".into()),
            None => Err("Could not verify the running container. Select Reconnect to retry.".into()),
        }
    }

    async fn fail(&self, generation: u64, app: &AppHandle, message: String) {
        let current = self.status().await;
        self.set_status(
            generation,
            app,
            RuntimeStatus {
                launch_id: Some(generation),
                phase: "failed".into(),
                backend: current.backend,
                model: current.model,
                message: message.clone(),
                warnings: Vec::new(),
                preset: current.preset,
                started_at: None,
            },
        )
        .await;
        self.push_log(app, format!("Error: {message}")).await;
    }

    async fn set_status(&self, generation: u64, app: &AppHandle, status: RuntimeStatus) -> bool {
        if !self.inner.lock().await.transition(generation, status) {
            return false;
        }
        self.emit_status(app).await;
        true
    }

    async fn warn(&self, app: &AppHandle, generation: u64, warning: String) {
        if self.inner.lock().await.warn(generation, warning) {
            self.emit_status(app).await;
        }
    }

    async fn emit_status(&self, app: &AppHandle) {
        let _ = app.emit("runtime-status", self.status().await);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(phase: &str) -> RuntimeInner {
        RuntimeInner {
            generation: 2,
            status: RuntimeStatus {
                phase: phase.into(),
                ..Default::default()
            },
            owned: Some(SavedOwner::Docker {
                container: "fixture".into(),
            }),
            ..Default::default()
        }
    }

    fn ready() -> RuntimeStatus {
        RuntimeStatus {
            phase: "ready".into(),
            ..Default::default()
        }
    }

    #[test]
    fn old_exit_and_ready_events_cannot_replace_a_new_launch() {
        let mut inner = owned("starting");
        assert!(!inner.record_exit(1, "old process exited"));
        assert!(!inner.transition(1, ready()));
        assert!(inner.owned.is_some());
        assert!(inner.transition(2, ready()));
    }

    #[test]
    fn host_warnings_survive_ready_and_exit_without_log_capture() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("no-logs"), "").unwrap();
        let mut inner = owned("starting");
        inner.logs = LogBuffer::from_directory(dir.path());
        assert!(inner.warn(2, "Reconnection state unavailable".into()));
        assert!(inner.transition(2, ready()));
        assert!(inner.warn(2, "Pi update failed".into()));
        assert!(!inner.warn(2, "Pi update failed".into()));
        assert!(!inner.warn(1, "Old launch".into()));
        assert!(inner.record_exit(2, "exited"));
        assert_eq!(
            inner.status.warnings,
            ["Reconnection state unavailable", "Pi update failed"]
        );
        let status = serde_json::to_value(&inner.status).unwrap();
        assert_eq!(status["warnings"][1], "Pi update failed");
        let stopped = serde_json::to_value(RuntimeStatus::default()).unwrap();
        assert!(stopped.get("warnings").is_none());
    }

    #[test]
    fn reconnect_checks_the_process_even_before_its_exit_watcher_runs() {
        let mut inner = owned("starting");
        inner.owned = Some(
            serde_json::from_str(r#"{"kind":"native","pid":0,"program":"fixture"}"#).unwrap(),
        );
        let supervisor = RuntimeSupervisor {
            inner: Arc::new(Mutex::new(inner)),
            ..Default::default()
        };
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let check = supervisor.verify_ready_owner(2, &StartKind::Reconnected);
        assert!(rt.block_on(check).is_err());
        assert!(!rt.block_on(supervisor.inner.lock()).can_update_clients(2));
    }

    #[test]
    fn client_writes_require_a_current_ready_owner() {
        let mut inner = owned("ready");
        assert!(inner.can_update_clients(2));
        assert!(!inner.can_update_clients(1));
        assert!(!owned("stopping").can_update_clients(2));
        assert!(inner.record_exit(2, "exited"));
        assert!(!inner.can_update_clients(2));
    }

    #[test]
    fn only_one_retry_can_resume_a_timed_out_owner() {
        let mut inner = owned("starting");
        let failed = || RuntimeStatus { phase: "failed".into(), ..Default::default() };
        assert!(inner.transition(2, failed()));
        assert!(!inner.resume_readiness(1));
        assert!(inner.resume_readiness(2));
        assert!(!inner.resume_readiness(2));
        assert!(inner.transition(2, ready()));
        assert!(inner.owned.is_some());

        let mut exited = owned("starting");
        assert!(exited.transition(2, failed()));
        assert!(exited.record_exit(2, "exited during identity check"));
        assert!(!exited.resume_readiness(2));
        assert!(!exited.transition(2, ready()));
        assert!(!owned("failed").resume_readiness(2));
    }

    #[test]
    fn a_requested_stop_owns_the_final_status() {
        let mut inner = owned("stopping");
        assert!(!inner.transition(2, ready()));
        assert!(!inner.record_exit(2, "stopped"));
        assert!(inner.owned.is_none());
        assert_eq!(inner.status.phase, "stopping");
    }

    #[test]
    fn unexpected_exit_during_startup_wins_over_late_readiness() {
        let mut inner = owned("starting");
        assert!(inner.record_exit(2, "exited"));
        assert!(!inner.transition(2, ready()));
        assert!(inner.owned.is_none());
        assert_eq!(inner.status.phase, "failed");
        assert_eq!(inner.status.message, "exited");
    }
}
