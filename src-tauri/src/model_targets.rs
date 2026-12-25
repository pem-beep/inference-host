//! Model config writers for the agents Inference Host connects to.
//!
//! After a runtime becomes ready (fresh start or reconnect) the host pushes
//! the active model into each agent's config so the next agent launch picks
//! it up. Targets are plain files:
//!
//! * Pi     -> ~/.pi/agent/models.json (+ settings.json default)
//! * Hermes -> %APPDATA%/hermes/config.yaml (model.default + custom_providers)
//!
//! Adding a new agent means adding a `Kind` variant with its writer; call
//! sites iterate `targets()` and stay unchanged.

use std::{fs, path::Path};

use serde_json::{Value, json};

use crate::{domain::{LLAMA_CPP, Preset}, model_catalog::{is_fast_mtp_target, profiles}, settings::AppPaths};

fn supports_vision(preset: &Preset) -> bool {
    match preset.runtime.backend.as_str() {
        crate::domain::NINFER | crate::domain::INFERNIX => true,
        LLAMA_CPP => profiles::find(&preset.runtime.model).is_some_and(|p| p.projector.is_some()),
        _ => false,
    }
}

const BASE_URL: &str = "http://127.0.0.1:8080/v1";

#[derive(Clone, Copy)]
enum Kind {
    Pi,
    Hermes,
    DeepSeek,
}

pub struct Target {
    pub name: &'static str,
    pub path: std::path::PathBuf,
    kind: Kind,
}

impl Target {
    pub fn write(&self, preset: &Preset) -> Result<(), String> {
        match self.kind {
            Kind::Pi => write_pi(&self.path, preset),
            Kind::Hermes => write_hermes(&self.path, preset),
            Kind::DeepSeek => write_deepseek(&self.path, preset),
        }
    }
}

pub fn targets(paths: &AppPaths) -> Vec<Target> {
    let mut targets = vec![
        Target {
            name: "Pi",
            path: paths.pi_models.clone(),
            kind: Kind::Pi,
        },
        Target {
            name: "Hermes",
            path: paths.hermes_config.clone(),
            kind: Kind::Hermes,
        },
    ];
    targets.retain(|target| !target.path.as_os_str().is_empty());
    if paths.deepseek_config.is_file() {
        targets.push(Target { name: "DeepSeek", path: paths.deepseek_config.clone(), kind: Kind::DeepSeek });
    }
    targets
}

fn backup_file(path: &Path, source: &str) -> Result<(), String> {
    fs::write(backup_path(path), source)
        .map_err(|error| format!("Could not write {}: {error}", backup_path(path).display()))
}

fn backup_path(path: &Path) -> std::path::PathBuf {
    path.with_extension(format!(
        "{}bak",
        path.extension()
            .and_then(|value| value.to_str())
            .map(|value| format!("{value}."))
            .unwrap_or_default()
    ))
}

/// Pi: update providers.llamacpp in models.json and the startup defaults in
/// settings.json, keeping the other files byte-stable apart from the keys we
/// own.
fn write_pi(path: &Path, preset: &Preset) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("Pi models file not found: {}", path.display()));
    }
    let source = fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut root: Value = serde_json::from_str(&source)
        .map_err(|error| format!("Invalid Pi models JSON: {error}"))?;
    let provider = root
        .pointer_mut("/providers/llamacpp")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "Pi provider providers.llamacpp was not found".to_owned())?;

    let compat = provider.entry("compat").or_insert_with(|| json!({}));
    let compat = compat
        .as_object_mut()
        .ok_or_else(|| "Pi provider compat is not an object".to_owned())?;
    compat.insert("supportsUsageInStreaming".into(), true.into());

    let models = provider.entry("models").or_insert_with(|| json!([]))
        .as_array_mut().ok_or("Pi provider models is not an array")?;
    let index = models.iter().position(|m| m["id"].as_str() == Some(&preset.runtime.model_id))
        .unwrap_or_else(|| {
            models.insert(0, json!({
                "reasoning": true,
                "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0}
            }));
            0
        });
    let active = &mut models[index];
    let model = active
        .as_object_mut()
        .ok_or_else(|| "Pi model entry is not an object".to_owned())?;
    let mut name = format!("{}: {}", preset.runtime.backend, preset.runtime.model);
    if preset.runtime.backend == LLAMA_CPP && is_fast_mtp_target(&preset.runtime.model) {
        name.push_str(" [FastMTP]");
    }
    model.insert("id".into(), preset.runtime.model_id.clone().into());
    model.insert("name".into(), name.into());
    model.insert("contextWindow".into(), preset.runtime.context.into());
    model.insert("maxTokens".into(), preset.generation.max_tokens.into());
    let input = if supports_vision(preset) && preset.runtime.vision {
        json!(["text", "image"])
    } else {
        json!(["text"])
    };
    model.insert("input".into(), input);
    let sampling = model.entry("samplingParams").or_insert_with(|| json!({}));
    let sampling = sampling
        .as_object_mut()
        .ok_or_else(|| "Pi samplingParams is not an object".to_owned())?;
    sampling.insert("temperature".into(), preset.generation.temperature.into());

    let output = serde_json::to_string_pretty(&root)
        .map_err(|error| format!("Could not serialize Pi config: {error}"))?;

    let settings_path = path.with_file_name("settings.json");
    if !settings_path.is_file() {
        return Err(format!(
            "Pi settings file not found: {}",
            settings_path.display()
        ));
    }
    let settings_source = fs::read_to_string(&settings_path)
        .map_err(|error| format!("Could not read {}: {error}", settings_path.display()))?;
    let mut settings_root: Value = serde_json::from_str(&settings_source)
        .map_err(|error| format!("Invalid Pi settings JSON: {error}"))?;
    let settings = settings_root
        .as_object_mut()
        .ok_or_else(|| "Pi settings root is not an object".to_owned())?;
    settings.insert("defaultProvider".into(), "llamacpp".into());
    settings.insert(
        "defaultModel".into(),
        preset.runtime.model_id.clone().into(),
    );
    let settings_output = serde_json::to_string_pretty(&settings_root)
        .map_err(|error| format!("Could not serialize Pi config: {error}"))?;

    backup_file(path, &source)?;
    backup_file(&settings_path, &settings_source)?;
    fs::write(&settings_path, format!("{settings_output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", settings_path.display()))?;

    fs::write(path, format!("{output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

/// Hermes: point model.default at the active model and upsert the local
/// custom provider in config.yaml.
fn write_hermes(path: &Path, preset: &Preset) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("Hermes config file not found: {}", path.display()));
    }
    let source = fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut root: serde_yaml_ng::Value = serde_yaml_ng::from_str(&source)
        .map_err(|error| format!("Invalid Hermes config YAML: {error}"))?;
    let root = root
        .as_mapping_mut()
        .ok_or_else(|| "Hermes config root is not a mapping".to_owned())?;

    let model = root
        .get_mut("model")
        .and_then(serde_yaml_ng::Value::as_mapping_mut)
        .ok_or_else(|| "Hermes config model section is not a mapping".to_owned())?;
    model.insert("default".into(), preset.runtime.model_id.clone().into());
    model.insert("base_url".into(), BASE_URL.into());
    model.insert("max_tokens".into(), preset.generation.max_tokens.into());

    let providers = root
        .entry("custom_providers".into())
        .or_insert_with(|| serde_yaml_ng::Value::Sequence(vec![]))
        .as_sequence_mut()
        .ok_or_else(|| "Hermes config custom_providers is not a sequence".to_owned())?;
    let index = providers.iter().position(|entry| {
        entry.get("base_url").and_then(serde_yaml_ng::Value::as_str) == Some(BASE_URL)
    });
    let index = match index {
        Some(index) => index,
        None => {
            providers.push(serde_yaml_ng::Value::Mapping(serde_yaml_ng::Mapping::new()));
            providers.len() - 1
        }
    };
    let entry = providers
        .get_mut(index)
        .and_then(serde_yaml_ng::Value::as_mapping_mut)
        .ok_or_else(|| "Hermes custom provider entry is not a mapping".to_owned())?;
    entry.insert("name".into(), "Local (127.0.0.1:8080)".into());
    entry.insert("base_url".into(), BASE_URL.into());
    entry.insert(
        "key_env".into(),
        "HERMES_CUSTOM_127_0_0_1_8080_API_KEY".into(),
    );
    entry.insert("model".into(), preset.runtime.model_id.clone().into());
    entry.insert("api_mode".into(), "chat_completions".into());
    entry.insert(
        "models".into(),
        serde_yaml_ng::Value::Sequence(vec![preset.runtime.model_id.clone().into()]),
    );

    let output = serde_yaml_ng::to_string(&root)
        .map_err(|error| format!("Could not serialize Hermes config: {error}"))?;

    backup_file(path, &source)?;
    fs::write(path, format!("{output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

/// Update the configured local DeepSeek route without selecting it over a different provider.
fn write_deepseek(path: &Path, preset: &Preset) -> Result<(), String> {
    use serde_yaml_ng::Value as Y;
    let source = fs::read_to_string(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let mut root: Y = serde_yaml_ng::from_str(&source).map_err(|e| format!("Invalid DeepSeek config YAML: {e}"))?;
    let rows = root.as_sequence_mut().ok_or("DeepSeek config root is not a sequence")?;
    let row = rows.iter_mut().find(|r| r.get("id").and_then(Y::as_str) == Some("llm-pi-ai"))
        .ok_or("DeepSeek llm-pi-ai configuration not found")?;
    let local = row.get_mut("config").and_then(|c| c.get_mut("providers")).and_then(|p| p.get_mut("local-llm"))
        .and_then(Y::as_mapping_mut).ok_or("DeepSeek local-llm provider not found")?;
    let models = local.get_mut("models").and_then(Y::as_sequence_mut).ok_or("DeepSeek local-llm models not found")?;
    let model = models.first_mut().and_then(Y::as_mapping_mut).ok_or("DeepSeek local model not found")?;
    let previous_id = model.get("id").and_then(Y::as_str).unwrap_or("").to_owned();
    model.insert("id".into(), preset.runtime.model_id.clone().into());
    model.insert("name".into(), format!("{}: {}", preset.runtime.backend, preset.runtime.model).into());
    model.insert("contextWindow".into(), preset.runtime.context.into());
    model.insert("maxTokens".into(), preset.generation.max_tokens.into());
    let vision = preset.runtime.vision && supports_vision(preset);
    model.insert("input".into(), Y::Sequence(if vision { vec!["text".into(), "image".into()] } else { vec!["text".into()] }));
    if let Some(default) = rows.iter_mut().find(|r| r.get("id").and_then(Y::as_str) == Some("agent-default-model"))
        .and_then(|r| r.get_mut("config")).and_then(Y::as_mapping_mut) {
        if default.get("provider").and_then(Y::as_str) == Some("local-llm") && default.get("model").and_then(Y::as_str) == Some(previous_id.as_str()) {
            default.insert("model".into(), preset.runtime.model_id.clone().into());
        }
    }
    let output = serde_yaml_ng::to_string(&root).map_err(|e| format!("Could not serialize DeepSeek config: {e}"))?;
    backup_file(path, &source)?;
    fs::write(path, output).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{GenerationSettings, RuntimeSettings};
    use std::{env, path::PathBuf};

    fn preset(model_id: &str) -> Preset {
        Preset {
            schema_version: 1,
            name: "test".into(),
            runtime: RuntimeSettings {
                backend: "NInfer".into(),
                model: "new-model.ninfer".into(),
                model_id: model_id.into(),
                context: 131072,
                concurrency: 1,
                kv_type: "int8".into(),
                kv_capacity: 0,
                kv_pool: None,
                context_capacity_gib: None,
                spec: "dflash2".into(),
                vision: false,
                embedding_host: false,
                generation_overrides: Vec::new(),
                controls: Default::default(),
            },
            generation: GenerationSettings {
                max_tokens: 32768,
                temperature: 0.7,
                top_k: 20,
                top_p: 0.95,
                min_p: 0.0,
                presence_penalty: 0.0,
                frequency_penalty: 0.0,
                repeat_penalty: 1.0,
                reasoning_effort: "xhigh".into(),
            },
        }
    }

    #[test]
    fn deepseek_updates_local_model_and_preserves_other_settings() {
        let dir = std::env::temp_dir().join(format!("inference-host-deepseek-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cordis.patch.yml");
        let source = "- id: llm-pi-ai\n  config:\n    providers:\n      local-llm:\n        baseURL: http://127.0.0.1:8080/v1\n        models:\n          - id: old\n            contextWindow: 4096\n      other:\n        baseURL: https://example.com\n- id: agent-default-model\n  config:\n    provider: local-llm\n    model: old\n- id: unrelated\n  config:\n    enabled: true\n";
        fs::write(&path, source).unwrap();
        write_deepseek(&path, &preset("new-model")).unwrap();
        let result: serde_yaml_ng::Value = serde_yaml_ng::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let model = &result[0]["config"]["providers"]["local-llm"]["models"][0];
        assert_eq!(model["id"].as_str(), Some("new-model"));
        assert_eq!(model["contextWindow"].as_u64(), Some(131072));
        assert_eq!(model["maxTokens"].as_u64(), Some(32768));
        assert_eq!(result[1]["config"]["model"].as_str(), Some("new-model"));
        assert_eq!(result[0]["config"]["providers"]["other"]["baseURL"].as_str(), Some("https://example.com"));
        assert_eq!(fs::read_to_string(dir.join("cordis.patch.yml.bak")).unwrap(), source);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn strata_pi_target_preserves_previous_vision_model_and_sets_default() {
        let dir = std::env::temp_dir().join(format!("inference-host-strata-pi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("models.json");
        std::fs::write(
            &path,
            r#"{"providers":{"llamacpp":{"models":[{"id":"previous","input":["text","image"]}]}}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        let mut preset = preset("orca-iq3_xxs");
        preset.runtime.backend = crate::domain::STRATA.into();
        preset.runtime.model = "strata-orca-iq3_xxs.json".into();
        preset.runtime.context = 32768;
        write_pi(&path, &preset).unwrap();
        let models: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(
            models.pointer("/providers/llamacpp/models/0/id"),
            Some(&json!("orca-iq3_xxs"))
        );
        assert_eq!(
            models.pointer("/providers/llamacpp/models/0/input"),
            Some(&json!(["text"]))
        );
        assert_eq!(
            models.pointer("/providers/llamacpp/models/0/contextWindow"),
            Some(&json!(32768))
        );
        let settings: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(settings["defaultModel"], "orca-iq3_xxs");
        assert_eq!(models["providers"]["llamacpp"]["models"][1],
            json!({"id":"previous","input":["text","image"]}));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pi_upsert_preserves_other_entries_and_resets_stale_vision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let original = json!({"id":"keep","input":["text","image"],"custom":42});
        let data = json!({"providers":{"llamacpp":{"models":[original,{"id":"plain","input":["text","image"],"custom":123}]}}});
        fs::write(&path, data.to_string()).unwrap();
        fs::write(dir.path().join("settings.json"), "{}").unwrap();
        for id in ["plain", "new", "plain"] {
            let mut item = preset(id);
            item.runtime.backend = LLAMA_CPP.into();
            item.runtime.model = "plain-test.gguf".into();
            write_pi(&path, &item).unwrap();
        }
        let updated: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let list = updated["providers"]["llamacpp"]["models"].as_array().unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[1], original);
        assert_eq!(list[2]["custom"], 123);
        assert_eq!(list[2]["input"], json!(["text"]));
        assert_eq!(list[0]["input"], json!(["text"]));
        assert!(list[0].get("custom").is_none());
    }

    #[test]
    fn pi_write_updates_model_and_startup_default() {
        let dir = std::env::temp_dir().join(format!("inference-host-pi-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let models_path = dir.join("models.json");
        std::fs::write(
            &models_path,
            r#"{"providers":{"llamacpp":{"compat":{"supportsUsageInStreaming":false},"models":[]}}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("settings.json"),
            r#"{"defaultProvider":"old","defaultModel":"old-model","powerline":{"preset":"default"}}"#,
        )
        .unwrap();

        write_pi(&models_path, &preset("new-model")).unwrap();

        let models: Value =
            serde_json::from_str(&std::fs::read_to_string(&models_path).unwrap()).unwrap();
        assert_eq!(
            models.pointer("/providers/llamacpp/models/0/id"),
            Some(&Value::String("new-model".into()))
        );
        assert_eq!(
            models.pointer("/providers/llamacpp/compat/supportsUsageInStreaming"),
            Some(&Value::Bool(true))
        );
        let settings: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(
            settings.get("defaultProvider"),
            Some(&Value::String("llamacpp".into()))
        );
        assert_eq!(
            settings.get("defaultModel"),
            Some(&Value::String("new-model".into()))
        );
        assert!(settings.get("powerline").is_some());

        let mut vision_preset = preset("new-model");
        vision_preset.runtime.vision = true;
        write_pi(&models_path, &vision_preset).unwrap();
        let models: Value =
            serde_json::from_str(&std::fs::read_to_string(&models_path).unwrap()).unwrap();
        assert_eq!(
            models.pointer("/providers/llamacpp/models/0/input"),
            Some(&json!(["text", "image"]))
        );
        vision_preset.runtime.vision = false;
        write_pi(&models_path, &vision_preset).unwrap();
        let models: Value =
            serde_json::from_str(&std::fs::read_to_string(&models_path).unwrap()).unwrap();
        assert_eq!(
            models.pointer("/providers/llamacpp/models/0/input"),
            Some(&json!(["text"]))
        );

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn hermes_write_updates_default_and_upserts_provider() {
        let dir =
            std::env::temp_dir().join(format!("inference-host-hermes-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("config.yaml");
        std::fs::write(
            &config_path,
            r#"
model:
  default: old-model
  provider: custom
  base_url: http://127.0.0.1:8080/v1
  api_key: ${HERMES_CUSTOM_127_0_0_1_8080_API_KEY}
  api_mode: chat_completions
  context_length: 200000
  max_tokens: 8192
custom_providers:
  - name: Local (127.0.0.1:8080)
    base_url: http://127.0.0.1:8080/v1
    key_env: HERMES_CUSTOM_127_0_0_1_8080_API_KEY
    model: old-model
    api_mode: chat_completions
    models:
      - old-model
telemetry:
  shared_metrics:
    enabled: false
"#,
        )
        .unwrap();

        write_hermes(&config_path, &preset("new-model")).unwrap();

        let updated: serde_yaml_ng::Value =
            serde_yaml_ng::from_str(&std::fs::read_to_string(&config_path).unwrap()).unwrap();
        assert_eq!(
            updated
                .get("model")
                .and_then(|m| m.get("default"))
                .and_then(serde_yaml_ng::Value::as_str),
            Some("new-model")
        );
        assert_eq!(
            updated
                .get("model")
                .and_then(|m| m.get("max_tokens"))
                .and_then(serde_yaml_ng::Value::as_u64),
            Some(32768)
        );
        // Untouched keys survive the round trip.
        assert_eq!(
            updated
                .get("model")
                .and_then(|m| m.get("api_key"))
                .and_then(serde_yaml_ng::Value::as_str),
            Some("${HERMES_CUSTOM_127_0_0_1_8080_API_KEY}")
        );
        assert_eq!(
            updated
                .get("telemetry")
                .and_then(|t| t.get("shared_metrics"))
                .and_then(|m| m.get("enabled"))
                .and_then(serde_yaml_ng::Value::as_bool),
            Some(false)
        );
        let providers = updated
            .get("custom_providers")
            .and_then(serde_yaml_ng::Value::as_sequence)
            .expect("custom_providers sequence");
        assert_eq!(
            providers.len(),
            1,
            "existing provider is updated, not duplicated"
        );
        assert_eq!(
            providers[0]
                .get("model")
                .and_then(serde_yaml_ng::Value::as_str),
            Some("new-model")
        );
        assert_eq!(
            providers[0]
                .get("models")
                .and_then(serde_yaml_ng::Value::as_sequence)
                .map(|models| models.len()),
            Some(1)
        );
        assert_eq!(
            providers[0]
                .get("models")
                .and_then(serde_yaml_ng::Value::as_sequence)
                .and_then(|models| models[0].as_str()),
            Some("new-model")
        );

        // A backup of the original content was written before the update.
        let backup = std::fs::read_to_string(dir.join("config.yaml.bak")).unwrap();
        assert!(backup.contains("default: old-model"));

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    #[ignore = "opt in to testing with a copy of the local Hermes configuration"]
    fn hermes_write_round_trips_real_config() {
        let Some(appdata) = env::var_os("APPDATA") else {
            return;
        };
        let path = PathBuf::from(appdata).join("hermes/config.yaml");
        if !path.is_file() {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("inference-host-hermes-real-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("config.yaml");
        std::fs::copy(&path, &copy).unwrap();

        write_hermes(
            &copy,
            &preset("Qwen3.8-27B-Uncensored-NVFP4-LocalHessian-ActivationHeadroom-NInfer"),
        )
        .unwrap();

        let updated: serde_yaml_ng::Value =
            serde_yaml_ng::from_str(&std::fs::read_to_string(&copy).unwrap()).unwrap();
        assert_eq!(
            updated
                .get("model")
                .and_then(|m| m.get("default"))
                .and_then(serde_yaml_ng::Value::as_str),
            Some("Qwen3.8-27B-Uncensored-NVFP4-LocalHessian-ActivationHeadroom-NInfer")
        );
        assert_eq!(
            updated
                .get("custom_providers")
                .and_then(serde_yaml_ng::Value::as_sequence)
                .map(|providers| providers.len()),
            Some(1)
        );

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn hermes_write_appends_provider_when_missing() {
        let dir =
            std::env::temp_dir().join(format!("inference-host-hermes-test2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("config.yaml");
        std::fs::write(&config_path, "model:\n  default: old-model\n").unwrap();

        write_hermes(&config_path, &preset("new-model")).unwrap();

        let updated: serde_yaml_ng::Value =
            serde_yaml_ng::from_str(&std::fs::read_to_string(&config_path).unwrap()).unwrap();
        let providers = updated
            .get("custom_providers")
            .and_then(serde_yaml_ng::Value::as_sequence)
            .expect("custom_providers created");
        assert_eq!(providers.len(), 1);
        assert_eq!(
            providers[0]
                .get("base_url")
                .and_then(serde_yaml_ng::Value::as_str),
            Some(BASE_URL)
        );

        std::fs::remove_dir_all(dir).ok();
    }
}
