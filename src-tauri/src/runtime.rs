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

    fn transition(&mut self, generation: u64, status: RuntimeStatus) -> bool {
        if self.generation != generation
            || self.status.phase == "stopping"
            || (status.phase == "ready" && self.status.phase != "starting")
        {
            return false;
        }
        self.retry_readiness = status.phase == "failed"
            && self.status.phase == "starting"
            && self.owned.is_some();
        self.status = status;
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
        if let Err(error) = save_result {
            self.push_log(
                &app,
                format!("Warning: runtime reconnection state was not saved: {error}"),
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
        let ready = match self.wait_until_ready(generation, preset).await {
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

        if ready == endpoint::Ready::ServerAssigned {
            self.push_log(
                app,
                "Server uses its own model ID. Skipped client updates.".into(),
            )
            .await;
            return Ok(());
        }
        for target in model_targets::targets(paths) {
            if let Err(error) = target.write(preset) {
                self.push_log(
                    app,
                    format!(
                        "Warning: {} model config was not updated: {error}",
                        target.name
                    ),
                )
                .await;
            } else if matches!(kind, StartKind::New) {
                self.push_log(app, format!("Updated {}", target.path.display()))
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
        if let Err(error) = result {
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
                Ok(Ok(ready)) => return Ok(ready),
                Ok(Err(message)) => reason = message,
                Err(_) => break,
            }
            sleep_until(deadline.min(Instant::now() + Duration::from_millis(250))).await;
        }
        Err(format!("Runtime timed out after 120 seconds: {reason}. Select Reconnect to retry."))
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
