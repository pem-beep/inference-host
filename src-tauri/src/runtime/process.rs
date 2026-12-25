//! Spawn the selected backend and register it only if the start is still current.
use std::{path::PathBuf, process::Stdio};
use tauri::AppHandle;
use tokio::process::Child;

use super::{RuntimeSupervisor, ownership::SavedOwner};
use crate::{
    domain::LaunchPlan,
    platform::{NativeProcess, hidden_command},
};

impl RuntimeSupervisor {
    pub(super) async fn launch_process(
        &self,
        plan: LaunchPlan,
        generation: u64,
        app: AppHandle,
        state_path: PathBuf,
        quiet: bool,
    ) -> Result<SavedOwner, String> {
        let (owner, child) = if plan.program == "docker" {
            let container = start_docker(plan).await?;
            self.push_log(&app, format!("Docker container: {container}"))
                .await;
            self.follow_container_logs(&container, "all", app.clone())
                .await;
            (SavedOwner::Docker { container }, None)
        } else {
            let (process, mut child) = start_native(plan, quiet).await?;
            self.attach_output(&mut child, app.clone());
            (SavedOwner::Native(process), Some(child))
        };

        {
            let mut inner = self.inner.lock().await;
            if inner.generation != generation {
                drop(inner);
                let _ = owner.stop().await;
                return Err("Start was cancelled".into());
            }
            inner.owned = Some(owner.clone());
        }
        if let Some(child) = child {
            self.watch_child(child, generation, app, state_path);
        } else {
            self.watch_owner(generation, owner.clone(), app, state_path);
        }
        Ok(owner)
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
            supervisor
                .on_exit(generation, &app, &state_path, message)
                .await;
        });
    }
}

async fn start_native(plan: LaunchPlan, quiet: bool) -> Result<(NativeProcess, Child), String> {
    let mut command = hidden_command(&plan.program);
    crate::platform::configure_native(&mut command);
    if let Some(dir) = &plan.working_dir {
        command.current_dir(dir);
    }
    command.args(&plan.args);
    if quiet {
        command
            .env(crate::command_builder::SERVER_NO_LOGS, "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    } else {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not launch {}: {error}", plan.program))?;
    let pid = child
        .id()
        .ok_or_else(|| "The server started without a process ID".to_owned())?;
    let process = match NativeProcess::capture(pid, plan.program) {
        Ok(process) => process,
        Err(error) => {
            let _ = child.kill().await;
            return Err(error);
        }
    };
    Ok((process, child))
}

async fn start_docker(plan: LaunchPlan) -> Result<String, String> {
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
    Ok(container)
}
