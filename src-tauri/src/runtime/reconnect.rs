//! Adopt only verified owners. An unowned endpoint stays read-only.
use std::time::Duration;
use tauri::AppHandle;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};

use super::{
    RuntimeSupervisor, now_iso,
    ownership::{SavedOwner, SavedRuntime, read_saved, remove_saved},
};
use crate::{domain::RuntimeStatus, settings::AppPaths};

impl RuntimeSupervisor {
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
            let running = saved.owner.is_running().await;
            if running == Some(true) {
                let ready = port_ready().await;
                let generation = {
                    let mut inner = self.inner.lock().await;
                    inner.generation = inner.generation.wrapping_add(1);
                    inner.status = status_for_reconnect(&saved, ready);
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
                    let supervisor = self.clone();
                    let paths = paths.clone();
                    tokio::spawn(async move {
                        let _ = supervisor
                            .finish_start(
                                generation,
                                &app,
                                &paths,
                                &saved.preset,
                                super::StartKind::Reconnected,
                            )
                            .await;
                    });
                }
                return Ok(self.status().await);
            }
            if running == Some(false) {
                remove_saved(&paths.runtime_state);
            }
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

fn status_for_reconnect(saved: &SavedRuntime, ready: bool) -> RuntimeStatus {
    RuntimeStatus {
        phase: if ready { "ready" } else { "starting" }.into(),
        backend: Some(saved.preset.runtime.backend.clone()),
        model: Some(saved.preset.runtime.model.clone()),
        message: if ready {
            "Reconnected to the running runtime on http://127.0.0.1:8080/v1".into()
        } else {
            "Reconnected to the runtime process; waiting for port 8080".into()
        },
        preset: Some(saved.preset.clone()),
        // The original start time is unknown on reconnect.
        started_at: ready.then(now_iso),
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
