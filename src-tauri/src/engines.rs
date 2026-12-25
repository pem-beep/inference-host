use crate::domain::{BASALT, INFERNIX, LaunchPlan, NINFER, Preset, STRATA};
use serde::{Deserialize, Serialize};
use std::path::Path;
use crate::settings::AppPaths;
use crate::platform::valid_executable;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Engine {
    summary: String,
    pub(crate) default_context: Option<std::num::NonZeroU32>,
    pub(crate) default_concurrency: Option<std::num::NonZeroU16>,
    generation_efforts: Option<Vec<String>>,
    // Built-in adapters expose the same bindings they actually send.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) adapter_args: Option<Vec<(String, GenerationToken)>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sampling_config: Option<std::collections::BTreeMap<String, String>>,
    // Accept older v1 definitions without exposing retired fields to the UI.
    #[serde(rename = "benchmarkEfforts", skip_serializing)]
    _legacy_efforts: Option<serde::de::IgnoredAny>,
    pub kv_types: Vec<String>,
    pub default_kv_type: String,
    pub spec_options: Vec<String>,
    pub default_spec: String,
    pub cli: Option<Cli>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cli {
    pub extension: String,
    pub metrics: Option<Metrics>,
    #[serde(default)]
    pub(crate) env: String,
    pub docker: Option<docker::Docker>,
    working_dir: Option<WorkingDir>,
    args: Vec<Argument>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    optional_args: Vec<(String, GenerationToken)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kv_pool_flag: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    controls: Vec<controls::Control>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum Metrics {
    #[serde(rename = "basalt")]
    Basalt,
    #[serde(rename = "llama.cpp")]
    LlamaCpp,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum WorkingDir {
    Parent,
    Bin,
}

impl Engine {
    fn validate(&self, id: &str) -> Result<(), String> {
        if !id.starts_with(|c: char| c.is_ascii_alphabetic())
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
            || matches!(id, "constructor" | "prototype")
        {
            return Err(format!("Invalid engine ID {id:?}"));
        }
        if self.summary.trim().is_empty() {
            return Err("Missing summary".into());
        }
        if let Some(efforts) = &self.generation_efforts {
            if efforts.is_empty()
                || efforts
                    .iter()
                    .any(|v| !matches!(v.as_str(), "none" | "low" | "medium" | "high" | "xhigh"))
            {
                return Err("Expected a nonempty list of reasoning efforts (none, low, medium, high, xhigh)".into());
            }
        }
        for (name, choices, default) in [
            ("kvTypes", &self.kv_types, &self.default_kv_type),
            ("specOptions", &self.spec_options, &self.default_spec),
        ] {
            if !choices.contains(default)
                || choices.iter().any(|v| v.trim().is_empty())
                || choices
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != choices.len()
            {
                return Err(format!(
                    "{name} must contain unique, nonempty values including {default:?}"
                ));
            }
        }
        if self.adapter_args.is_some() != matches!(id, NINFER | INFERNIX)
            || self.sampling_config.is_some() != (id == STRATA)
        {
            return Err("adapterArgs and samplingConfig are reserved for built-in adapters".into());
        }
        if matches!(id, NINFER | INFERNIX | STRATA) {
            return if self.cli.is_none() {
                Ok(())
            } else {
                Err("Custom adapter cannot use cli".into())
            };
        }
        let cli = self.cli.as_ref().ok_or("Missing cli")?;
        if cli.extension.is_empty()
            || !cli
                .extension
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            return Err("cli.extension must be lowercase letters or digits, without a dot".into());
        }
        if let Some(docker) = &cli.docker {
            if !cli.env.is_empty()
                || cli.working_dir.is_some()
                || id == crate::domain::LLAMA_CPP
                || id == BASALT
            {
                return Err(
                    "Docker cannot be combined with a native executable or working directory"
                        .into(),
                );
            }
            docker.validate()?;
        } else if !cli.env.ends_with("_SERVER")
            || !cli
                .env
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        {
            return Err("cli.env must be an uppercase variable ending in _SERVER".into());
        }
        cli.validate_arguments()?;
        if self.kv_types.len() > 1 && !cli.binds(Token::Kv) {
            return Err("Multiple kvTypes require {kv} in cli.args".into());
        }
        if self.spec_options.len() > 1 && !cli.binds(Token::Spec) {
            return Err("Multiple specOptions require {spec} in cli.args".into());
        }
        Ok(())
    }
}

mod arguments;
mod controls;
use arguments::{Argument, Token};
pub use arguments::GenerationToken;
#[cfg(test)]
mod contract;
pub(crate) mod docker;
pub(crate) mod installed;
pub(crate) mod preview;
mod registry;
pub(crate) use registry::{installed_ids, registry, warnings};

/// Only expose engine paths. Never serialize client settings or arbitrary env values.
pub fn configured_paths(paths: &crate::settings::AppPaths) -> std::collections::BTreeMap<String, crate::domain::EnginePath> {
    use crate::domain::EnginePath;
    let mut result = std::collections::BTreeMap::new();
    for (key, path) in [
        ("LLAMA_SERVER", &paths.llama_server),
        ("FAST_MTP_SERVER", &paths.fast_mtp_server),
        ("INFERNIX_SERVER", &paths.infernix_server),
        ("STRATA_DIR", &paths.strata_dir),
    ] {
        if !path.as_os_str().is_empty() {
            result.insert(key.to_owned(), EnginePath {
                path: path.display().to_string(),
                exists: if key == "STRATA_DIR" { path.is_dir() } else { valid_executable(path) },
            });
        }
    }
    for engine in registry().values() {
        let Some(cli) = &engine.cli else { continue };
        if cli.docker.is_none() && !result.contains_key(&cli.env) {
            if let Some(path) = paths.server_path(&cli.env) {
                result.insert(cli.env.clone(), EnginePath {
                    path: path.display().to_string(),
                    exists: valid_executable(&path),
                });
            }
        }
    }
    result
}

pub fn sets_model_id(id: &str) -> bool {
    matches!(id, INFERNIX | NINFER | STRATA)
        || cli(id).is_ok_and(|definition| definition.binds(Token::Alias))
}

pub(crate) fn binds_context(id: &str) -> bool {
    matches!(id, INFERNIX | NINFER | STRATA)
        || cli(id).is_ok_and(|cli| cli.binds(Token::Context) || cli.binds(Token::TotalContext))
}

pub fn cli(id: &str) -> Result<&'static Cli, String> {
    registry()
        .get(id)
        .and_then(|e| e.cli.as_ref())
        .ok_or_else(|| format!("No CLI command defined for {id}"))
}

pub fn server_plan(paths: &AppPaths, id: &str, model: &Path, preset: &Preset) -> Result<LaunchPlan, String> {
    let definition = cli(id)?;
    match &definition.docker {
        Some(docker) => docker.plan(definition, model, preset),
        None => definition.plan(model, preset, &definition.executable(paths, id)?),
    }
}

impl Cli {
    fn executable(&self, paths: &AppPaths, id: &str) -> Result<std::path::PathBuf, String> {
        paths.server_path(&self.env)
            .filter(|path| valid_executable(path))
            .ok_or_else(|| format!("Choose an existing {id} executable in Local setup ({}).", self.env))
    }

    pub fn plan(&self, model: &Path, preset: &Preset, exe: &Path) -> Result<LaunchPlan, String> {
        let working_dir = match self.working_dir {
            Some(WorkingDir::Parent) => exe.parent().and_then(Path::parent),
            Some(WorkingDir::Bin) => exe.parent(),
            None => None,
        };
        Ok(LaunchPlan {
            program: exe.display().to_string(),
            args: self.arguments(model, preset)?,
            requires_restart: true,
            working_dir: working_dir.map(|p| p.display().to_string()),
        })
    }
}

#[cfg(test)]
mod compatibility {
    use super::Engine;

    #[test]
    fn local_definitions_cannot_claim_adapter_bindings() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../examples/engines/example.json")).unwrap();
        for (key, value) in [
            ("adapterArgs", serde_json::json!([["--temp", "{temperature}"]])),
            ("samplingConfig", serde_json::json!({"temperature": "temperature"})),
        ] {
            let mut definition = file["engine"].clone();
            definition[key] = value;
            let engine: Engine = serde_json::from_value(definition).unwrap();
            assert!(engine.validate("Example").unwrap_err().contains("reserved"));
        }
    }

    #[test]
    fn legacy_efforts_do_not_change_generation_or_reach_the_ui() {
        let mut file: serde_json::Value =
            serde_json::from_str(include_str!("../../examples/engines/example.json")).unwrap();
        file["engine"]["benchmarkEfforts"] = serde_json::json!(["high"]);
        let engine: Engine = serde_json::from_value(file["engine"].take()).unwrap();
        engine.validate("Example").unwrap();
        let ui = serde_json::to_value(engine).unwrap();
        assert_eq!(ui["generationEfforts"], serde_json::json!(["none"]));
        assert!(ui.get("benchmarkEfforts").is_none());
    }
}
