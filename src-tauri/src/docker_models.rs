use serde::{Deserialize, Serialize};
use std::{path::Path, process::Stdio, time::Duration};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::Mutex,
    time::timeout,
};

const SCRIPT: &str = include_str!("docker_models.py");
const VOLUME: &str = "ninfer-models";
// Small utility image already used by the documented conversion workflow.
// --pull=never ensures the manager never downloads or updates images implicitly.
const IMAGE: &str = "python:3.11-slim";
const HELPER: &str = "llm-control-model-storage";
// Shared with runtime startup so a copy/delete cannot race a panel launch.
pub static STORAGE_GATE: Mutex<()> = Mutex::const_new(());

#[derive(Clone, Serialize, Deserialize)]
pub struct DockerModel {
    pub name: String,
    pub size: u64,
    pub stamp: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub models: Vec<DockerModel>,
    pub consumers: Vec<String>,
}

fn command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.kill_on_drop(true);
    cmd
}

async fn docker(args: &[&str]) -> Result<String, String> {
    let output = timeout(
        Duration::from_secs(45),
        command("docker").args(args).output(),
    )
    .await
    .map_err(|_| "Docker did not respond within 45 seconds".to_string())?
    .map_err(|e| format!("Cannot run Docker: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub async fn require_volume() -> Result<(), String> {
    docker(&["volume", "inspect", VOLUME]).await
        .map_err(|e| format!("Cannot access existing ninfer-models volume. Check Docker's context and disk location. {e}"))?;
    Ok(())
}

pub async fn consumers() -> Result<Vec<String>, String> {
    let text = docker(&[
        "ps",
        "--filter",
        "volume=ninfer-models",
        "--format",
        "{{.Names}} ({{.Status}})",
    ])
    .await?;
    Ok(text
        .lines()
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .collect())
}

pub async fn ensure_idle() -> Result<(), String> {
    require_volume().await?;
    let running = consumers().await?;
    if !running.is_empty() {
        return Err(format!(
            "Stop model-volume consumers first: {}",
            running.join(", ")
        ));
    }
    Ok(())
}

pub async fn list() -> Result<Inventory, String> {
    require_volume().await?;
    let consumers = consumers().await?;
    let text = docker(&[
        "run",
        "--rm",
        "--pull=never",
        "--network",
        "none",
        "--mount",
        "type=volume,source=ninfer-models,target=/models,readonly",
        "--entrypoint",
        "python3",
        IMAGE,
        "-c",
        SCRIPT,
        "list",
    ])
    .await?;
    let models =
        serde_json::from_str(&text).map_err(|e| format!("Invalid Docker model listing: {e}"))?;
    Ok(Inventory { models, consumers })
}

pub async fn check_model(name: &str) -> Result<(), String> {
    validate_name(name)?;
    require_volume().await?;
    let helpers = docker(&[
        "ps",
        "--filter",
        "name=^/llm-control-model-storage$",
        "--format",
        "{{.Names}}",
    ])
    .await?;
    if !helpers.is_empty() {
        return Err("Wait for the Docker model operation to finish".into());
    }
    docker(&[
        "run",
        "--rm",
        "--pull=never",
        "--network",
        "none",
        "--mount",
        "type=volume,source=ninfer-models,target=/models,readonly",
        "--entrypoint",
        "python3",
        IMAGE,
        "-c",
        SCRIPT,
        "check",
        name,
    ])
    .await
    .map_err(|e| {
        format!("Docker copy is unavailable. Add this model in Docker Models first. {e}")
    })?;
    Ok(())
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.chars().any(|c| c.is_control() || "/\\:".contains(c))
        || !name.to_ascii_lowercase().ends_with(".ninfer")
    {
        return Err("Select a file with a plain .ninfer filename".into());
    }
    Ok(())
}

// Docker's --mount CSV syntax cannot safely represent these paths unquoted.
fn mount_path(path: &Path) -> Result<String, String> {
    let value = path.to_str().ok_or("Path is not valid Unicode")?;
    if value.contains([',', '"', '\n', '\r']) {
        return Err("Move the artifact to a path without commas, quotes or newlines".into());
    }
    Ok(value.to_string())
}

async fn mutate(args: Vec<String>, app: AppHandle) -> Result<(), String> {
    let mut child = command("docker")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stderr = child.stderr.take().ok_or("Missing Docker stderr")?;
    let errors = tokio::spawn(async move {
        let mut text = String::new();
        BufReader::new(stderr)
            .read_to_string(&mut text)
            .await
            .map(|_| text)
    });
    let mut lines = BufReader::new(child.stdout.take().ok_or("Missing Docker stdout")?).lines();
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        if let Ok(progress) = serde_json::from_str::<serde_json::Value>(&line) {
            let _ = app.emit("docker-model-progress", progress);
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let error = errors
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!(
            "Docker model operation failed: {}. Any .copying files are retained for inspection; existing models are not overwritten.",
            error.trim()
        ));
    }
    Ok(())
}

fn mutation_args() -> Vec<String> {
    [
        "run",
        "--rm",
        "--pull=never",
        "--name",
        HELPER,
        "--network",
        "none",
        "--mount",
        "type=volume,source=ninfer-models,target=/models",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

pub async fn add(source: &str, model_dir: &Path, app: AppHandle) -> Result<(), String> {
    let source = Path::new(source);
    if !source.is_absolute() || !source.is_file() {
        return Err("Choose an existing local .ninfer file".into());
    }
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid filename")?;
    validate_name(name)?;
    if !model_dir.is_dir() {
        return Err("The configured Windows model folder does not exist".into());
    }
    let mut args = mutation_args();
    args.extend([
        "--mount".into(),
        format!(
            "type=bind,source={},target=/source/artifact,readonly",
            mount_path(source)?
        ),
        "--mount".into(),
        format!(
            "type=bind,source={},target=/windows",
            mount_path(model_dir)?
        ),
        "--entrypoint".into(),
        "python3".into(),
        IMAGE.into(),
        "-u".into(),
        "-c".into(),
        SCRIPT.into(),
        "add".into(),
        name.into(),
    ]);
    mutate(args, app).await
}

pub async fn remove(model: DockerModel, app: AppHandle) -> Result<(), String> {
    validate_name(&model.name)?;
    let mut args = mutation_args();
    args.extend([
        "--entrypoint".into(),
        "python3".into(),
        IMAGE.into(),
        "-u".into(),
        "-c".into(),
        SCRIPT.into(),
        "remove".into(),
        model.name,
        model.size.to_string(),
        model.stamp,
    ]);
    mutate(args, app).await
}

pub async fn pick(model_dir: &Path) -> Result<Option<String>, String> {
    let script = r#"Add-Type -AssemblyName System.Windows.Forms
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$dialog = New-Object System.Windows.Forms.OpenFileDialog
$dialog.Filter = 'NInfer models (*.ninfer)|*.ninfer'
$dialog.Title = 'Add model to Docker'
$dialog.InitialDirectory = $env:LLM_PICK_MODEL_DIR
try { if ($dialog.ShowDialog() -eq 'OK') { [Console]::Write($dialog.FileName) } } finally { $dialog.Dispose() }
"#;
    let output = command("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", script])
        .env("LLM_PICK_MODEL_DIR", model_dir)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }
    let path = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    Ok((!path.is_empty()).then_some(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_traversal_and_non_models() {
        for name in [
            "../x.ninfer",
            "a\\b.ninfer",
            "C:x.ninfer",
            "x.gguf",
            "x.ninfer\n",
            "",
        ] {
            assert!(validate_name(name).is_err(), "{name}");
        }
        assert!(validate_name("model with spaces.ninfer").is_ok());
    }
}
