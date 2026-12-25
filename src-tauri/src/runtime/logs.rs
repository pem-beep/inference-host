//! Bounded, in-memory diagnostics. Disabled capture never starts Docker log collection.
use super::RuntimeSupervisor;
use crate::platform::hidden_command;
use std::{collections::VecDeque, path::Path, process::Stdio};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Child,
};

const LOG_LIMIT: usize = 1000;

#[derive(Default)]
pub(super) struct LogBuffer {
    disabled: bool,
    lines: VecDeque<String>,
}

impl LogBuffer {
    pub(super) fn from_directory(dir: &Path) -> Self {
        Self {
            disabled: dir.join("no-logs").try_exists().unwrap_or(true),
            ..Self::default()
        }
    }

    pub(super) fn clear(&mut self) {
        self.lines.clear();
    }

    // Only a retained line may also be forwarded to the UI.
    fn record(&mut self, line: &str) -> bool {
        if self.disabled {
            return false;
        }
        if self.lines.len() == LOG_LIMIT {
            self.lines.pop_front();
        }
        self.lines.push_back(line.to_owned());
        true
    }
}

impl RuntimeSupervisor {
    pub async fn no_logs(&self) -> bool {
        self.inner.lock().await.logs.disabled
    }

    pub async fn logs(&self) -> Vec<String> {
        self.inner.lock().await.logs.lines.iter().cloned().collect()
    }

    pub(super) async fn push_log(&self, app: &AppHandle, line: String) {
        if self.inner.lock().await.logs.record(&line) {
            let _ = app.emit("runtime-log", line);
        }
    }

    pub(super) async fn follow_container_logs(&self, container: &str, tail: &str, app: AppHandle) {
        if self.no_logs().await {
            return;
        }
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

    pub(super) fn attach_output(&self, child: &mut Child, app: AppHandle) {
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
}

#[cfg(test)]
mod privacy_tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_captured_lines_are_retained_and_eligible_for_events() {
        let mut logs = LogBuffer {
            disabled: true,
            ..Default::default()
        };
        assert!(!logs.record("ignored"));
        assert!(logs.lines.is_empty());
        logs.disabled = false;
        for i in 0..=LOG_LIMIT {
            assert!(logs.record(&i.to_string()));
        }
        assert_eq!(logs.lines.len(), LOG_LIMIT);
        assert_eq!(logs.lines.front().unwrap(), "1");
        logs.clear();
        assert!(logs.lines.is_empty());
    }

    #[test]
    fn local_marker_disables_capture_on_startup() {
        let dir = std::env::temp_dir().join(format!("inference-host-logging-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                let runtime = RuntimeSupervisor::with_logging_preference(&dir);
                assert!(!runtime.no_logs().await);
                let marker = dir.join("no-logs");
                fs::write(&marker, "").unwrap();
                let reopened = RuntimeSupervisor::with_logging_preference(&dir);
                assert!(reopened.no_logs().await);
                fs::remove_file(marker).unwrap();
                assert!(
                    !RuntimeSupervisor::with_logging_preference(&dir)
                        .no_logs()
                        .await
                );
            });
        fs::remove_dir(dir).unwrap();
    }
}
