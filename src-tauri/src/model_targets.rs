//! Model config writers for the agents Inference Host connects to.
//!
//! After a runtime becomes ready (fresh start or reconnect) the host pushes
//! the active model into each agent's config so the next agent launch picks
//! it up. Targets are plain files:
//!
//! * Pi     -> ~/.pi/agent/models.json (+ settings.json default)
//! * Hermes -> config.yaml (providers.inference-host or legacy local provider)
//! * DeepSeek -> cordis.patch.yml (local-llm route)
//!
//! Adding a new agent means adding a `Kind` variant with its writer; call
//! sites iterate `targets()` and stay unchanged.

use std::{fs, path::Path};

use serde_json::{Value, json};

use crate::{domain::{LLAMA_CPP, Preset}, model_catalog::{is_fast_mtp_target, profiles}, settings::AppPaths};

fn vision_enabled(preset: &Preset) -> bool {
    let runtime = &preset.runtime;
    match runtime.backend.as_str() {
        crate::domain::BASALT => matches!(
            runtime.controls.get("vision").and_then(Value::as_str),
            Some("dynamic" | "cpu")
        ),
        crate::domain::NINFER | crate::domain::INFERNIX => runtime.vision,
        LLAMA_CPP => {
            runtime.vision && profiles::find(&runtime.model).is_some_and(|p| p.projector.is_some())
        }
        _ => false,
    }
}

const BASE_URL: &str = "http://127.0.0.1:8080/v1";

fn is_local_endpoint(url: &str) -> bool {
    matches!(url.trim_end_matches('/'), BASE_URL | "http://localhost:8080/v1")
}

// A saved context is only meaningful when the engine actually receives it.
fn client_limits(preset: &Preset) -> Option<(u32, u32)> {
    let context = preset.runtime.context;
    (context > 0 && crate::engines::binds_context(&preset.runtime.backend))
        .then_some((context, context.min(preset.generation.max_tokens)))
}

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
        Target {
            name: "DeepSeek",
            path: paths.deepseek_config.clone(),
            kind: Kind::DeepSeek,
        },
    ];
    targets.retain(|target| !target.path.as_os_str().is_empty());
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

/// Keep an existing local selection when both the generated and legacy provider exist.
fn write_pi(path: &Path, preset: &Preset) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("Pi models file not found: {}", path.display()));
    }
    let source = fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut root: Value = serde_json::from_str(&source)
        .map_err(|error| format!("Invalid Pi models JSON: {error}"))?;
    let settings_path = path.with_file_name("settings.json");
    if !settings_path.is_file() {
        return Err(format!("Pi settings file not found: {}", settings_path.display()));
    }
    let settings_source = fs::read_to_string(&settings_path)
        .map_err(|error| format!("Could not read {}: {error}", settings_path.display()))?;
    let mut settings_root: Value = serde_json::from_str(&settings_source)
        .map_err(|error| format!("Invalid Pi settings JSON: {error}"))?;
    let settings = settings_root
        .as_object_mut()
        .ok_or_else(|| "Pi settings root is not an object".to_owned())?;

    let mut candidates = ["inference-host", "llamacpp"];
    if settings.get("defaultProvider").and_then(Value::as_str) == Some("llamacpp") {
        candidates.reverse();
    }
    let key = candidates.into_iter().find(|key| {
        root["providers"][*key]["baseUrl"].as_str().is_some_and(is_local_endpoint)
    }).ok_or("Pi needs an inference-host or llamacpp provider at the local endpoint")?;
    let provider = root["providers"][key].as_object_mut().ok_or("Invalid Pi provider")?;

    let compat = provider.entry("compat").or_insert_with(|| json!({}));
    let compat = compat
        .as_object_mut()
        .ok_or_else(|| "Pi provider compat is not an object".to_owned())?;
    compat.entry("supportsUsageInStreaming").or_insert(true.into());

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
    if let Some((context, output)) = client_limits(preset) {
        model.insert("contextWindow".into(), context.into());
        model.insert("maxTokens".into(), output.into());
    }
    let input = if vision_enabled(preset) {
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

    settings.insert("defaultProvider".into(), key.into());
    settings.insert(
        "defaultModel".into(),
        preset.runtime.model_id.clone().into(),
    );
    let settings_output = serde_json::to_string_pretty(&settings_root)
        .map_err(|error| format!("Could not serialize Pi config: {error}"))?;

    backup_file(path, &source)?;
    backup_file(&settings_path, &settings_source)?;
    // A failed model update must never select a missing default in Pi.
    fs::write(path, format!("{output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))?;
    fs::write(&settings_path, format!("{settings_output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", settings_path.display()))
}

fn update_hermes_model(entry: &mut serde_yaml_ng::Mapping, key: &str, preset: &Preset) {
    let changed = entry.get(key).and_then(serde_yaml_ng::Value::as_str)
        != Some(preset.runtime.model_id.as_str());
    entry.insert(key.into(), preset.runtime.model_id.clone().into());
    if let Some((context, output)) = client_limits(preset) {
        entry.insert("context_length".into(), context.into());
        if key == "default" || entry.contains_key("max_tokens") {
            entry.insert("max_tokens".into(), output.into());
        }
    } else if changed {
        entry.remove("context_length");
        entry.remove("max_tokens");
    }
}

fn write_hermes(path: &Path, preset: &Preset) -> Result<(), String> {
    use serde_yaml_ng::Value as Y;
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

    let generated = root.get_mut("providers")
        .and_then(|providers| providers.get_mut("inference-host"))
        .and_then(Y::as_mapping_mut)
        .filter(|entry| entry.get("api").and_then(Y::as_str).is_some_and(is_local_endpoint));
    let has_local_recipe = generated.is_some();
    if let Some(entry) = generated {
        update_hermes_model(entry, "default_model", preset);
    }

    // Only infer a legacy route without a URL when a single local custom provider
    // unambiguously matches the selected model.
    let custom = root.get("custom_providers").and_then(Y::as_sequence)
        .filter(|entries| entries.len() == 1)
        .and_then(|entries| entries.first())
        .filter(|entry| entry.get("base_url").and_then(Y::as_str).is_some_and(is_local_endpoint));
    let selected_custom = custom.is_some_and(|entry| {
        let current = root.get("model").and_then(|model| model.get("default")).and_then(Y::as_str);
        current.is_some() && current == entry.get("model").and_then(Y::as_str)
    });
    let mut legacy = false;
    if let Some(model) = root.get_mut("model").and_then(Y::as_mapping_mut) {
        let provider = model.get("provider").and_then(Y::as_str);
        let endpoint = model.get("base_url");
        let linked = has_local_recipe && provider == Some("inference-host")
            && endpoint.is_none_or(|url| url.as_str().is_some_and(is_local_endpoint));
        legacy = matches!(provider, None | Some("custom"))
            && endpoint.map_or(selected_custom, |url| url.as_str().is_some_and(is_local_endpoint));
        if linked || legacy {
            update_hermes_model(model, "default", preset);
        }
    }
    if legacy {
        update_hermes_custom(root, preset)?;
    } else if !has_local_recipe {
        return Err("Hermes needs a provider at the local endpoint".into());
    }

    let output = serde_yaml_ng::to_string(&root)
        .map_err(|error| format!("Could not serialize Hermes config: {error}"))?;
    backup_file(path, &source)?;
    fs::write(path, format!("{output}\n"))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

fn update_hermes_custom(root: &mut serde_yaml_ng::Mapping, preset: &Preset) -> Result<(), String> {
    let providers = root
        .entry("custom_providers".into())
        .or_insert_with(|| serde_yaml_ng::Value::Sequence(vec![]))
        .as_sequence_mut()
        .ok_or_else(|| "Hermes config custom_providers is not a sequence".to_owned())?;
    let index = providers.iter().position(|entry| {
        entry.get("base_url").and_then(serde_yaml_ng::Value::as_str).is_some_and(is_local_endpoint)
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
    entry.entry("name".into()).or_insert("Local (127.0.0.1:8080)".into());
    entry.entry("base_url".into()).or_insert(BASE_URL.into());
    entry.entry("key_env".into()).or_insert("HERMES_CUSTOM_127_0_0_1_8080_API_KEY".into());
    entry.entry("api_mode".into()).or_insert("chat_completions".into());
    let active = serde_yaml_ng::Value::String(preset.runtime.model_id.clone());
    let previous = entry.insert("model".into(), active.clone());
    let models = entry.entry("models".into())
        .or_insert_with(|| serde_yaml_ng::Value::Sequence(vec![]))
        .as_sequence_mut().ok_or("Hermes custom provider models is not a sequence")?;
    if !models.contains(&active) {
        if let Some(index) = models.iter().position(|id| previous.as_ref() == Some(id)) {
            models[index] = active;
        } else {
            models.insert(0, active);
        }
    }

    Ok(())
}

/// Update the configured local DeepSeek route without selecting it over a different provider.
fn write_deepseek(path: &Path, preset: &Preset) -> Result<(), String> {
    use serde_yaml_ng::Value as Y;
    if !path.is_file() {
        return Err(format!("DeepSeek config file not found: {}", path.display()));
    }
    let source = fs::read_to_string(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let mut root: Y = serde_yaml_ng::from_str(&source).map_err(|e| format!("Invalid DeepSeek config YAML: {e}"))?;
    let rows = root.as_sequence_mut().ok_or("DeepSeek config root is not a sequence")?;
    let row = rows.iter_mut().find(|r| r.get("id").and_then(Y::as_str) == Some("llm-pi-ai"))
        .ok_or("DeepSeek llm-pi-ai configuration not found")?;
    let local = row.get_mut("config").and_then(|c| c.get_mut("providers")).and_then(|p| p.get_mut("local-llm"))
        .and_then(Y::as_mapping_mut).ok_or("DeepSeek local-llm provider not found")?;
    if !local.get("baseURL").and_then(Y::as_str).is_some_and(is_local_endpoint) {
        return Err("DeepSeek local-llm needs the local endpoint".into());
    }
    let models = local.get_mut("models").and_then(Y::as_sequence_mut).ok_or("DeepSeek local-llm models not found")?;
    // A single slot follows the runtime. In a multi-model list only edit an
    // exact match, so the other local models and their options survive.
    let id = preset.runtime.model_id.as_str();
    let index = if models.len() == 1 { 0 } else {
        models.iter().position(|m| m.get("id").and_then(Y::as_str) == Some(id))
            .ok_or("DeepSeek needs a matching local model or a single local slot")?
    };
    let model = models[index].as_mapping_mut().ok_or("DeepSeek local model not found")?;
    let previous_id = model.get("id").and_then(Y::as_str).unwrap_or("").to_owned();
    model.insert("id".into(), preset.runtime.model_id.clone().into());
    model.insert("name".into(), format!("{}: {}", preset.runtime.backend, preset.runtime.model).into());
    if let Some((context, output)) = client_limits(preset) {
        model.insert("contextWindow".into(), context.into());
        model.insert("maxTokens".into(), output.into());
    } else if previous_id != preset.runtime.model_id {
        // This entry is reused for each model. Don't carry over another model's limits.
        model.remove("contextWindow");
        model.remove("maxTokens");
    }
    let vision = vision_enabled(preset);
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
    fn basalt_pi_and_deepseek_inputs_follow_the_vision_mode() {
        let dir = tempfile::tempdir().unwrap();
        let pi = dir.path().join("models.json");
        let deepseek = dir.path().join("cordis.patch.yml");
        let data = json!({"providers":{"inference-host":{"baseUrl":BASE_URL,"models":[]}}});
        fs::write(&pi, data.to_string()).unwrap();
        fs::write(dir.path().join("settings.json"), "{}").unwrap();
        let route = json!([{"id":"llm-pi-ai","config":{"providers":{
            "local-llm":{"baseURL":BASE_URL,"models":[{"id":"old"}]}
        }}}]);
        fs::write(&deepseek, serde_yaml_ng::to_string(&route).unwrap()).unwrap();

        let mut active = preset("selected");
        active.runtime.backend = crate::domain::BASALT.into();
        for (mode, legacy, expected) in [
            (None, true, json!(["text"])),
            (Some("dynamic"), false, json!(["text", "image"])),
            (Some("off"), true, json!(["text"])),
            (Some("cpu"), false, json!(["text", "image"])),
            (Some("unknown"), true, json!(["text"])),
        ] {
            active.runtime.vision = legacy;
            if let Some(mode) = mode {
                active.runtime.controls.insert("vision".into(), json!(mode));
            }
            write_pi(&pi, &active).unwrap();
            write_deepseek(&deepseek, &active).unwrap();
            let models: Value = serde_json::from_slice(&fs::read(&pi).unwrap()).unwrap();
            let rows: Value = serde_yaml_ng::from_slice(&fs::read(&deepseek).unwrap()).unwrap();
            let pi_model = &models["providers"]["inference-host"]["models"][0];
            let ds_model = &rows[0]["config"]["providers"]["local-llm"]["models"][0];
            assert_eq!(pi_model["input"], expected, "Pi: {mode:?}");
            assert_eq!(ds_model["input"], expected, "DeepSeek: {mode:?}");
        }
    }

    #[test]
    fn basalt_vision_modes_do_not_override_other_engines() {
        let mut active = preset("selected");
        active.runtime.controls.insert("vision".into(), json!("cpu"));
        for backend in [crate::domain::NINFER, crate::domain::INFERNIX] {
            active.runtime.backend = backend.into();
            active.runtime.vision = false;
            assert!(!vision_enabled(&active));
            active.runtime.vision = true;
            assert!(vision_enabled(&active));
        }
        active.runtime.backend = crate::domain::STRATA.into();
        assert!(!vision_enabled(&active));
    }

    #[test]
    fn configured_missing_deepseek_is_reported_without_creating_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            servers: Default::default(),
            ninfer: Default::default(),
            model_dir: PathBuf::new(),
            data_dir: PathBuf::new(),
            llama_server: PathBuf::new(),
            fast_mtp_server: PathBuf::new(),
            infernix_server: PathBuf::new(),
            strata_dir: PathBuf::new(),
            pi_models: PathBuf::new(),
            hermes_config: PathBuf::new(),
            deepseek_config: dir.path().join("cordis.patch.yml"),
            runtime_state: PathBuf::new(),
        };
        let configured = targets(&paths);
        assert_eq!(configured.len(), 1);
        assert_eq!(configured[0].name, "DeepSeek");
        assert!(configured[0].write(&preset("new")).unwrap_err().contains("not found"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn yaml_writers_skip_other_endpoints_without_backups() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        for (kind, source) in [
            (Kind::Hermes, "model: {provider: remote, default: old}"),
            (Kind::Hermes, "model: {default: unrelated}"),
            (Kind::Hermes, "providers: {inference-host: {api: 'https://example.org/v1'}}"),
            (Kind::Hermes, "model: {provider: custom, base_url: 'https://example.org/v1'}"),
            (Kind::DeepSeek, "- id: llm-pi-ai\n  config:\n    providers:\n      local-llm:\n        baseURL: https://example.org/v1\n        models: [{id: old}]"),
        ] {
            fs::write(&path, source).unwrap();
            let target = Target { name: "test", path: path.clone(), kind };
            assert!(target.write(&preset("new")).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), source);
            assert!(!backup_path(&path).exists());
        }
    }

    #[test]
    fn deepseek_multi_model_routes_only_update_the_matching_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cordis.patch.yml");
        let source = "- id: llm-pi-ai\n  config:\n    providers:\n      local-llm:\n        baseURL: http://127.0.0.1:8080/v1\n        models: [{id: keep, maxTokens: 42}, {id: selected}]";
        fs::write(&path, source).unwrap();
        assert!(write_deepseek(&path, &preset("missing")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        write_deepseek(&path, &preset("selected")).unwrap();
        let updated: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&fs::read(path).unwrap()).unwrap();
        let models = &updated[0]["config"]["providers"]["local-llm"]["models"];
        assert_eq!(models[0]["id"].as_str(), Some("keep"));
        assert_eq!(models[0]["maxTokens"].as_u64(), Some(42));
        assert_eq!(models[1]["maxTokens"].as_u64(), Some(32768));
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
        let mut unbound = preset("other");
        unbound.runtime.backend = "UnboundCustom".into();
        write_deepseek(&path, &unbound).unwrap();
        let result: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&fs::read(&path).unwrap()).unwrap();
        let model = &result[0]["config"]["providers"]["local-llm"]["models"][0];
        assert_eq!(model["id"].as_str(), Some("other"));
        assert!(model.get("contextWindow").is_none());
        assert!(model.get("maxTokens").is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn strata_pi_target_preserves_previous_vision_model_and_sets_default() {
        let dir = std::env::temp_dir().join(format!("inference-host-strata-pi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("models.json");
        std::fs::write(
            &path,
            r#"{"providers":{"llamacpp":{"baseUrl":"http://localhost:8080/v1/","models":[{"id":"previous","input":["text","image"]}]}}}"#,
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
    fn pi_generated_provider_caps_output_and_leaves_remote_provider_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let settings = dir.path().join("settings.json");
        let remote = json!({"baseUrl":"https://example.org/v1", "models":[]});
        let data = json!({"providers":{
            "llamacpp":remote,
            "inference-host":{"baseUrl":BASE_URL,"api":"openai-completions","apiKey":"local",
                              "models":[{"id":"test","name":"Inference Host"}]}
        }});
        fs::write(&path, data.to_string()).unwrap();
        fs::write(&settings, r#"{"defaultProvider":"llamacpp"}"#).unwrap();
        let mut active = preset("test");
        active.runtime.context = 4096;
        write_pi(&path, &active).unwrap();
        let result: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let defaults: Value = serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
        assert_eq!(defaults["defaultProvider"], "inference-host");
        assert_eq!(result["providers"]["llamacpp"], remote);
        let model = &result["providers"]["inference-host"]["models"][0];
        assert_eq!(model["contextWindow"], 4096);
        assert_eq!(model["maxTokens"], 4096);
    }

    #[test]
    fn pi_prefers_active_local_provider_and_omits_unbound_context() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let local = json!({"baseUrl":BASE_URL, "models":[]});
        let data = json!({"providers":{"llamacpp":local,"inference-host":local}});
        fs::write(&path, data.to_string()).unwrap();
        fs::write(dir.path().join("settings.json"), r#"{"defaultProvider":"llamacpp"}"#).unwrap();
        let mut active = preset("other");
        active.runtime.backend = "UnboundCustom".into();
        write_pi(&path, &active).unwrap();
        let result: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(result["providers"]["inference-host"], local);
        let model = &result["providers"]["llamacpp"]["models"][0];
        assert_eq!(model["id"], "other");
        assert!(model.get("contextWindow").is_none());
        assert!(model.get("maxTokens").is_none());
    }

    #[test]
    fn pi_does_not_modify_mismatched_or_unverified_providers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let settings = dir.path().join("settings.json");
        let data = json!({"providers":{
            "inference-host":{"baseUrl":"http://127.0.0.1:8081/v1"},
            "llamacpp":{"models":[]},
            "other":{"baseUrl":BASE_URL}
        }}).to_string();
        fs::write(&path, &data).unwrap();
        fs::write(&settings, "{}").unwrap();
        assert!(write_pi(&path, &preset("new")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), data);
        assert_eq!(fs::read_to_string(&settings).unwrap(), "{}");
        assert!(!backup_path(&path).exists());
        assert!(!backup_path(&settings).exists());
    }

    #[test]
    fn pi_upsert_preserves_other_entries_and_resets_stale_vision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let original = json!({"id":"keep","input":["text","image"],"custom":42});
        let data = json!({"providers":{"llamacpp":{"baseUrl":BASE_URL,"models":[original,{"id":"plain","input":["text","image"],"custom":123}]}}});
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
            r#"{"providers":{"llamacpp":{"baseUrl":"http://127.0.0.1:8080/v1","compat":{"supportsUsageInStreaming":false},"models":[]}}}"#,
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
            Some(&Value::Bool(false))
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
    fn hermes_recipe_syncs_local_defaults_without_changing_remote_selection() {
        use serde_yaml_ng::Value as Y;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        let recipe = "providers:\n  inference-host:\n    api: http://127.0.0.1:8080/v1\n    transport: chat_completions\n    default_model: old\n    context_length: 8192\n";
        for selection in ["", "model: {provider: inference-host, default: old}",
                          "model: {provider: remote, default: remote-model}"] {
            fs::write(&path, format!("{recipe}{selection}")).unwrap();
            write_hermes(&path, &preset("new")).unwrap();
            let result: Y = serde_yaml_ng::from_slice(&fs::read(&path).unwrap()).unwrap();
            let local = &result["providers"]["inference-host"];
            assert_eq!(local["default_model"].as_str(), Some("new"));
            assert_eq!(local["context_length"].as_u64(), Some(131072));
            assert!(result.get("custom_providers").is_none());
            match result.get("model") {
                None => assert!(selection.is_empty()),
                Some(model) if model["provider"].as_str() == Some("remote") => {
                    assert_eq!(model["default"].as_str(), Some("remote-model"));
                    assert!(model.get("max_tokens").is_none());
                }
                Some(model) => assert_eq!(model["default"].as_str(), Some("new")),
            }
        }
        let mut unbound = preset("other");
        unbound.runtime.backend = "UnboundCustom".into();
        write_hermes(&path, &unbound).unwrap();
        let result: Y = serde_yaml_ng::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(result["providers"]["inference-host"].get("context_length").is_none());
    }

    #[test]
    fn hermes_legacy_route_preserves_other_models_and_provider_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        fs::write(&path, "model: {provider: custom, default: old}
custom_providers:
  - base_url: http://localhost:8080/v1/
    api_mode: custom-mode
    model: old
    models: [old, keep]").unwrap();
        write_hermes(&path, &preset("new")).unwrap();
        let result: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&fs::read(path).unwrap()).unwrap();
        let provider = &result["custom_providers"][0];
        assert_eq!(provider["models"][0].as_str(), Some("new"));
        assert_eq!(provider["models"][1].as_str(), Some("keep"));
        assert_eq!(provider["api_mode"].as_str(), Some("custom-mode"));
        assert_eq!(provider["base_url"].as_str(), Some("http://localhost:8080/v1/"));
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
        std::fs::write(&config_path, "model:\n  default: old-model\n  base_url: http://127.0.0.1:8080/v1\n").unwrap();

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
