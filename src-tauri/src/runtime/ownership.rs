//! Restart records describe the exact native process or container we own.
use crate::{
    domain::Preset,
    platform::{NativeProcess, hidden_command},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedRuntime {
    pub(super) schema_version: u16,
    pub(super) owner: SavedOwner,
    pub(super) preset: Preset,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum SavedOwner {
    Native(NativeProcess),
    #[serde(alias = "nInfer")]
    Docker {
        container: String,
    },
}

impl SavedOwner {
    pub(super) async fn is_running(&self) -> bool {
        match self {
            Self::Native(process) => process.matches().await,
            Self::Docker { container } => container_running(container).await,
        }
    }

    pub(super) async fn stop(&self) -> Result<(), String> {
        match self {
            Self::Native(process) => process.stop().await,
            Self::Docker { container } => remove_container(container).await,
        }
    }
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

pub(super) fn read_saved(path: &Path) -> Result<Option<SavedRuntime>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let source = fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    serde_json::from_str(&source)
        .map(Some)
        .map_err(|error| format!("Invalid runtime state in {}: {error}", path.display()))
}

pub(super) fn write_saved(path: &Path, saved: &SavedRuntime) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    }
    let output = serde_json::to_string_pretty(saved)
        .map_err(|error| format!("Could not serialize runtime state: {error}"))?;
    fs::write(path, format!("{output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

pub(super) fn remove_saved(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("Could not remove {}: {error}", path.display());
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    #[test]
    fn windows_native_state_preserves_the_flat_wire_format() {
        let legacy = r#"{"kind":"native","pid":42,"program":"server.exe"}"#;
        let saved: SavedOwner = serde_json::from_str(legacy).unwrap();
        let json = serde_json::to_value(saved).unwrap();
        assert_eq!(json["pid"], 42);
        assert_eq!(json["program"], "server.exe");
    }

    #[test]
    fn previous_ninfer_owner_can_reconnect() {
        let legacy = r#"{"kind":"nInfer","container":"legacy-test-container"}"#;
        let owner: SavedOwner = serde_json::from_str(legacy).unwrap();
        assert!(
            matches!(owner, SavedOwner::Docker { container } if container == "legacy-test-container")
        );
    }
}
