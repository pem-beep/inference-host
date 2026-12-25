use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const BASALT: &str = "Basalt";
pub const NINFER: &str = "NInfer";
pub const INFERNIX: &str = "Infernix";
pub const LLAMA_CPP: &str = "llama.cpp";
pub const STRATA: &str = "Strata";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub size_bytes: Option<u64>,
    pub file: String,
    pub id: String,
    pub label: String,
    pub backend: String,
    pub acceleration: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_select_drafter: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_present: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projector_present: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_defaults: Option<RuntimeSettings>,
}

/// Minimum KV allocation at startup. A reservation can be smaller than one context.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum KvPool {
    #[serde(rename = "full")]
    Full,
    #[serde(untagged)]
    Tokens(u32),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSettings {
    pub backend: String,
    pub model: String,
    pub model_id: String,
    pub context: u32,
    pub concurrency: u16,
    pub kv_type: String,
    /// Shared Main Text KV capacity in tokens; `0` means `auto`.
    #[serde(default)]
    pub kv_capacity: u32,
    /// Absent keeps the engine's dynamic pool and omits the launch flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv_pool: Option<KvPool>,
    /// NInfer shared context budget in GiB; absent uses the tested 6 GiB, zero selects auto.
    #[serde(default)]
    pub context_capacity_gib: Option<u32>,
    /// Speculative backend: `none`, or backend-specific (`mtp`, `dflash`, `dflash2`).
    #[serde(default)]
    pub spec: String,
    /// Load Vision resources and accept media input (NInfer only).
    #[serde(default)]
    pub vision: bool,
    /// Infernix: keep token embeddings in pinned host RAM instead of VRAM.
    #[serde(default)]
    pub embedding_host: bool,
    /// Omitted in v1 presets that predate optional server defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub generation_overrides: Vec<crate::engines::GenerationToken>,
    /// Explicit per-engine values. Validate against the active definition at launch
    /// so a stale selection in one preset does not block loading the others.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub controls: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationSettings {
    pub max_tokens: u32,
    pub temperature: f32,
    pub top_k: u32,
    pub top_p: f32,
    pub min_p: f32,
    pub presence_penalty: f32,
    pub frequency_penalty: f32,
    pub repeat_penalty: f32,
    pub reasoning_effort: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub schema_version: u16,
    pub name: String,
    pub runtime: RuntimeSettings,
    pub generation: GenerationSettings,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    /// In-memory launch generation, independent of the model being edited.
    pub launch_id: Option<u64>,
    pub phase: String,
    pub backend: Option<String>,
    pub model: Option<String>,
    pub message: String,
    /// Host notices for this launch, independent of raw server log capture.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub preset: Option<Preset>,
    /// When the host last brought the runtime to "ready" (ISO-8601 UTC).
    /// Requests served before this time cannot be attributed to this preset.
    pub started_at: Option<String>,
}

impl Default for RuntimeStatus {
    fn default() -> Self {
        Self {
            launch_id: None,
            phase: "stopped".into(),
            backend: None,
            model: None,
            message: "Runtime is offline".into(),
            warnings: Vec::new(),
            preset: None,
            started_at: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnginePath {
    pub path: String,
    pub exists: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapData {
    pub model_dir_exists: bool,
    pub locked_keys: Vec<String>,
    pub ninfer_docker: Option<crate::settings::NinferDocker>,
    pub engine_warnings: Vec<String>,
    pub engine_files: &'static BTreeMap<String, String>,
    pub installed_engines: &'static [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_engines: Option<Vec<String>>,
    pub engine_paths: BTreeMap<String, EnginePath>,
    pub no_logs: bool,
    pub pi_configured: bool,
    pub models: BTreeMap<String, Vec<ModelInfo>>,
    pub capabilities: &'static BTreeMap<String, crate::engines::Engine>,
    pub presets: Vec<Preset>,
    pub status: RuntimeStatus,
    pub model_dir: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub requires_restart: bool,
    pub working_dir: Option<String>,
}
