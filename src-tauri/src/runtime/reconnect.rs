//! Adopt only verified owners. An unowned endpoint stays read-only.
use std::time::Duration;
use tauri::AppHandle;
use tokio::{
    net::TcpStream,
    time::{sleep, timeout},
};

use super::{
    RuntimeSupervisor, now_iso,
    ownership::{SavedOwner, SavedRuntime, read_saved, remove_saved},
};
use crate::{
    domain::{Preset, RuntimeStatus},
    settings::AppPaths,
};

impl RuntimeSupervisor {
    pub async fn refresh(&self, paths: &AppPaths, app: AppHandle) -> Result<RuntimeStatus, String> {
        self.refresh_inner(paths, app, false).await
    }

    pub async fn reconnect(&self, paths: &AppPaths, app: AppHandle) -> Result<RuntimeStatus, String> {
        self.refresh_inner(paths, app, true).await
    }

    async fn refresh_inner(
        &self,
        paths: &AppPaths,
        app: AppHandle,
        retry: bool,
    ) -> Result<RuntimeStatus, String> {
        let _refresh = self.refresh_gate.lock().await;
        let pending = {
            let inner = self.inner.lock().await;
            if retry && inner.retry_readiness
                && let (Some(owner), Some(preset)) = (&inner.owned, &inner.status.preset)
            {
                Some((inner.generation, owner.clone(), preset.clone()))
            } else if inner.owned.is_some()
                || matches!(inner.status.phase.as_str(), "starting" | "stopping")
            {
                return Ok(inner.status.clone());
            } else {
                None
            }
        };
        if let Some((generation, owner, preset)) = pending {
            if owner.is_running().await != Some(true) {
                return Err("Could not verify the running server. Try Reconnect again.".into());
            }
            if self.inner.lock().await.resume_readiness(generation) {
                self.emit_status(&app).await;
                self.watch_readiness(generation, app, paths.clone(), preset);
            }
            return Ok(self.status().await);
        }

        if let Some(saved) = read_saved(&paths.runtime_state)? {
            // The previous owner can exit and another server can answer the
            // probe. Verify the saved identity last, just before adopting it.
            let runtime = &saved.preset.runtime;
            let ready = super::endpoint::check(&runtime.backend, &runtime.model_id)
                .await
                .is_ok();
            let running = saved.owner.is_running().await;
            if running == Some(true) {
                let generation = {
                    let mut inner = self.inner.lock().await;
                    inner.generation = inner.generation.wrapping_add(1);
                    inner.status = status_for_reconnect(&saved, ready, inner.generation);
                    inner.owned = Some(saved.owner.clone());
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
                self.watch_owner(
                    generation,
                    saved.owner,
                    app.clone(),
                    paths.runtime_state.clone(),
                );
                if !ready {
                    self.watch_readiness(generation, app, paths.clone(), saved.preset);
                }
                return Ok(self.status().await);
            }
            if running == Some(false) {
                remove_saved(&paths.runtime_state);
            }
        }

        if port_ready().await {
            let model = super::endpoint::external_model().await;
            let message = match &model {
                Some(model) => format!(
                    "External runtime detected on port 8080: {model}; this app does not own it"
                ),
                None => "External runtime detected on port 8080; this app does not own it".into(),
            };
            {
                let mut inner = self.inner.lock().await;
                inner.status = RuntimeStatus {
                    launch_id: None,
                    phase: "connected".into(),
                    backend: None,
                    model,
                    message,
                    warnings: Vec::new(),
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

    fn watch_readiness(&self, generation: u64, app: AppHandle, paths: AppPaths, preset: Preset) {
        let supervisor = self.clone();
        tokio::spawn(async move {
            let _ = supervisor
                .finish_start(generation, &app, &paths, &preset, super::StartKind::Reconnected)
                .await;
        });
    }

    // New Docker containers and restored owners have no native Child to wait on.
    pub(super) fn watch_owner(
        &self,
        generation: u64,
        owner: SavedOwner,
        app: AppHandle,
        path: std::path::PathBuf,
    ) {
        let supervisor = self.clone();
        tokio::spawn(async move {
            loop {
                sleep(Duration::from_secs(5)).await;
                let inner = supervisor.inner.lock().await;
                if inner.generation != generation || inner.owned.is_none() {
                    return;
                }
                drop(inner);
                if owner.is_running().await == Some(false) {
                    supervisor
                        .on_exit(generation, &app, &path, "Runtime exited".into())
                        .await;
                    return;
                }
            }
        });
    }
}

fn status_for_reconnect(saved: &SavedRuntime, ready: bool, generation: u64) -> RuntimeStatus {
    RuntimeStatus {
        launch_id: Some(generation),
        phase: if ready { "ready" } else { "starting" }.into(),
        backend: Some(saved.preset.runtime.backend.clone()),
        model: Some(saved.preset.runtime.model.clone()),
        message: if ready {
            "Reconnected to the running runtime on http://127.0.0.1:8080/v1".into()
        } else {
            "Reconnected to the runtime process. Waiting for the model.".into()
        },
        preset: Some(saved.preset.clone()),
        warnings: Vec::new(),
        // The original start time is unknown on reconnect.
        started_at: ready.then(now_iso),
    }
}

pub(super) async fn port_ready() -> bool {
    matches!(
        timeout(
            Duration::from_millis(750),
            TcpStream::connect("127.0.0.1:8080")
        )
        .await,
        Ok(Ok(_))
    )
}
