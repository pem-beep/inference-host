//! Template and offline preview use only built-ins. Explicit imports use
//! the configured machine paths. None of these commands start a server.
use super::{Argument, Engine, GenerationToken, registry::Registry};
use crate::domain::{GenerationSettings, LaunchPlan, Preset, RuntimeSettings};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: usize = 256 * 1024;

#[derive(Serialize)]
pub(crate) struct Preview {
    pub id: String,
    pub(super) engine: Engine,
    plan: LaunchPlan,
    preset: Preset,
    pub warnings: Vec<String>,
}

pub(super) fn preview(registry: &Registry, source: &str) -> Result<Preview, String> {
    if source.len() > MAX_BYTES {
        return Err("Choose a JSON definition of 256 KiB or less.".into());
    }
    let (id, engine) = registry.parse(source)?;
    let cli = engine.cli.as_ref().ok_or("Missing cli")?;
    let mut warnings = Vec::new();
    if !cli.env.is_empty() {
        let shared = registry
            .engines
            .values()
            .filter_map(|e| e.cli.as_ref())
            .any(|other| other.env == cli.env);
        if shared || matches!(cli.env.as_str(), "FAST_MTP_SERVER" | "INFERNIX_SERVER") {
            warnings.push(format!(
                "{} is shared with another engine. Changing its path affects both.",
                cli.env
            ));
        }
        if cli.args.iter().any(
            |arg| matches!(arg, super::Argument::Literal(s) if s.contains("0.0.0.0") || s == "::"),
        ) {
            warnings.push("This native command may listen on all network interfaces. Use 127.0.0.1 for local access.".into());
        }
    }

    let mut generation: GenerationSettings =
        serde_json::from_str(include_str!("../../../src/generationDefaults.json"))
            .expect("Invalid editor defaults");
    if let Some(efforts) = &engine.generation_efforts {
        // The editor starts at xhigh and falls back to the highest supported level.
        generation.reasoning_effort = ["xhigh", "high", "medium", "low", "none"]
            .into_iter()
            .find(|level| efforts.iter().any(|item| item == level))
            .ok_or("No supported reasoning effort")?
            .into();
    }
    let runtime = RuntimeSettings {
        backend: id.clone(),
        model: format!("Example model.{}", cli.extension),
        model_id: "Example model".into(),
        context: engine.default_context.map_or(65536, |n| n.get()),
        concurrency: engine.default_concurrency.map_or(1, |n| n.get()),
        kv_type: engine.default_kv_type.clone(),
        spec: engine.default_spec.clone(),
        kv_capacity: 0,
        kv_pool: None,
        context_capacity_gib: None,
        vision: false,
        embedding_host: false,
        generation_overrides: Vec::new(),
        controls: cli.control_defaults(),
    };
    let base = Path::new(if cfg!(windows) {
        r"C:\Example"
    } else {
        "/example"
    });
    let model = base.join("models").join(&runtime.model);
    let preset = Preset {
        schema_version: 1,
        name: "Preview".into(),
        runtime,
        generation,
    };
    let plan = match &cli.docker {
        Some(docker) => docker.plan(cli, &model, &preset)?,
        None => {
            let exe = if cfg!(windows) {
                "server.exe"
            } else {
                "server"
            };
            cli.plan(&model, &preset, &base.join("bin").join(exe))?
        }
    };
    Ok(Preview {
        id,
        engine,
        plan,
        preset,
        warnings,
    })
}

pub fn engine_template(id: &str, docker: bool) -> Result<String, String> {
    let example = if docker {
        include_str!("../../../examples/engines/docker.json")
    } else {
        include_str!("../../../examples/engines/example.json")
    };
    let mut json: serde_json::Value = serde_json::from_str(example).expect("Invalid example");
    json["id"] = id.into();
    if !docker {
        let key = id.to_ascii_uppercase().replace(['.', '-'], "_");
        json["engine"]["cli"]["env"] = format!("{key}_SERVER").into();
    }
    let source = json.to_string();
    preview(&Registry::builtins(), &source)?;
    serde_json::to_string_pretty(&json).map_err(|e| e.to_string())
}

pub(super) fn read_json(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err(format!("Choose a JSON file: {}", path.display()));
    }
    let mut source = String::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_string(&mut source))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if source.len() > MAX_BYTES {
        return Err("Choose a JSON file of 256 KiB or less.".into());
    }
    Ok(source)
}

pub fn check_engine(path: &Path) -> Result<String, String> {
    let sample = preview(&Registry::builtins(), &read_json(path)?)?;
    serde_json::to_string_pretty(&sample).map_err(|e| e.to_string())
}

fn offline_paths() -> Result<crate::settings::AppPaths, String> {
    let paths = crate::settings::load();
    if paths
        .runtime_state
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err("Stop the runtime and quit Inference Host before importing.".into());
    }
    Ok(paths)
}

pub fn add_engine(path: &Path) -> Result<String, String> {
    offline_paths()?;
    let source = read_json(path)?;
    let sample = super::installed::inspect(&source)?;
    if !sample.warnings.is_empty() {
        return Err(format!(
            "{} Review in Engines → Add engine.",
            sample.warnings.join(" ")
        ));
    }
    super::installed::update(super::installed::Change::Add(&source))?;
    Ok(serde_json::json!({ "added": sample.id, "restartRequired": true }).to_string())
}

// Reject new imports whose command would change when opened in Runtime.
// Older saved presets still use the editor's existing fallbacks.
fn validate_import_generation(engine: &Engine, preset: &Preset) -> Result<(), String> {
    let overrides = &preset.runtime.generation_overrides;
    let cli = engine.cli.as_ref();
    for token in overrides {
        if !cli.is_some_and(|c| c.optional_args.iter().any(|(_, t)| t == token)) {
            return Err(format!(
                "Remove {} from runtime.generationOverrides. This engine has no such optional argument.",
                serde_json::json!(token)
            ));
        }
    }
    let effort_bound = overrides.contains(&GenerationToken::ReasoningEffort)
        || cli.is_some_and(|c| {
            c.args
                .iter()
                .any(|arg| matches!(arg, Argument::Generation(GenerationToken::ReasoningEffort)))
        });
    if effort_bound {
        let effort = &preset.generation.reasoning_effort;
        // Same fallback as generationEffortsFor in runtimeSettings.ts.
        let supported = match &engine.generation_efforts {
            Some(levels) => levels.contains(effort),
            None => matches!(effort.as_str(), "low" | "medium" | "high" | "xhigh"),
        };
        if !supported {
            return Err(format!(
                "Unsupported generation.reasoningEffort {effort:?} for this engine."
            ));
        }
    }
    Ok(())
}

fn validate_import_model(
    model_dir: &Path,
    strata_dir: &Path,
    runtime: &RuntimeSettings,
) -> Result<(), String> {
    let (models, warnings) =
        crate::model_catalog::catalog(model_dir, strata_dir, Some(&runtime.backend));
    if let Some(error) = warnings.into_iter().next() {
        return Err(error);
    }
    let model = models
        .get(&runtime.backend)
        .and_then(|entries| entries.iter().find(|m| m.file == runtime.model))
        .ok_or("Choose a model listed for this engine in Models.")?;
    if model.id != runtime.model_id {
        return Err(format!(
            "Set runtime.modelId to {:?} for this file.",
            model.id
        ));
    }
    Ok(())
}

pub fn add_preset(path: &Path) -> Result<String, String> {
    let source = read_json(path)?;
    let preset: Preset = serde_json::from_str(source.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Invalid preset: {e}"))?;
    if preset.schema_version != 1 || preset.name.trim().is_empty() || preset.runtime.context == 0 {
        return Err("Use a version 1 preset with a name and positive context.".into());
    }
    let paths = offline_paths()?;
    let runtime = &preset.runtime;
    validate_import_model(&paths.model_dir, &paths.strata_dir, runtime)?;
    validate_import_generation(&super::registry()[&runtime.backend], &preset)?;
    let quiet = paths.data_dir.join("no-logs").try_exists().unwrap_or(true);
    let plan = crate::command_builder::launch(&paths, &preset, quiet)?;
    crate::preset_store::PresetStore::new(paths.data_dir).add(&preset)?;
    Ok(serde_json::json!({ "added": preset.name, "plan": plan }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn template_and_preset_match_the_selected_engine() {
        for docker in [false, true] {
            let text = engine_template("My.Engine-2", docker).unwrap();
            let sample = preview(&Registry::builtins(), &text).unwrap();
            let cli = sample.engine.cli.unwrap();
            assert_eq!(cli.docker.is_some(), docker);
            assert_eq!(cli.env, if docker { "" } else { "MY_ENGINE_2_SERVER" });
            assert_eq!(sample.preset.runtime.backend, "My.Engine-2");
            assert_eq!(sample.preset.runtime.context, 8192);
            assert_eq!(sample.preset.runtime.model, "Example model.gguf");
        }
        assert!(engine_template("bad/name", false).is_err());
        assert!(engine_template("LLAMA.CPP", true).is_err());
    }

    #[test]
    fn preset_import_finds_the_desktop_strata_configuration_without_a_model_folder() {
        use crate::domain::{LLAMA_CPP, STRATA};
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("models");
        let strata = root.path().join("strata");
        fs::create_dir(&strata).unwrap();
        let config = r#"{"model_name":"demo","tokenizer":"tok","exe":"engine","args":[]}"#;
        fs::write(strata.join("strata-test.json"), config).unwrap();

        let (models, warnings) = crate::model_catalog::catalog(&shared, &strata, None);
        assert!(models[LLAMA_CPP].is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains(&shared.display().to_string()));
        let mut runtime = models[STRATA][0].runtime_defaults.clone().unwrap();
        validate_import_model(&shared, &strata, &runtime).unwrap();
        runtime.model_id = "wrong".into();
        let error = validate_import_model(&shared, &strata, &runtime).unwrap_err();
        assert!(error.contains("demo"));

        runtime.backend = LLAMA_CPP.into();
        let error = validate_import_model(&shared, &strata, &runtime).unwrap_err();
        assert_eq!(error, warnings[0]);
        assert!(!shared.exists());
    }

    #[test]
    fn preset_import_checks_only_active_generation_bindings() {
        let text = engine_template("TestEngine", false).unwrap();
        let sample = preview(&Registry::builtins(), &text).unwrap();
        let (mut engine, mut preset) = (sample.engine, sample.preset);
        engine.generation_efforts = Some(vec!["low".into()]);
        preset.generation.reasoning_effort = "high".into();
        preset.runtime.generation_overrides = vec![GenerationToken::Temperature];
        validate_import_generation(&engine, &preset).unwrap();

        preset.runtime.generation_overrides = vec![GenerationToken::ReasoningEffort];
        let err = validate_import_generation(&engine, &preset).unwrap_err();
        assert!(err.contains("generationOverrides"));
        let cli = engine.cli.as_mut().unwrap();
        cli.optional_args = vec![("--effort".into(), GenerationToken::ReasoningEffort)];
        let err = validate_import_generation(&engine, &preset).unwrap_err();
        assert!(err.contains("reasoningEffort"));
        preset.generation.reasoning_effort = "low".into();
        validate_import_generation(&engine, &preset).unwrap();
    }

    #[test]
    fn preset_import_checks_required_effort_with_and_without_explicit_choices() {
        let text = engine_template("TestEngine", true).unwrap();
        let sample = preview(&Registry::builtins(), &text).unwrap();
        let (mut engine, mut preset) = (sample.engine, sample.preset);
        let cli = engine.cli.as_mut().unwrap();
        cli.args
            .push(Argument::Generation(GenerationToken::ReasoningEffort));
        preset.generation.reasoning_effort = "high".into();
        engine.generation_efforts = Some(vec!["low".into()]);
        assert!(validate_import_generation(&engine, &preset).is_err());
        engine.generation_efforts = None;
        validate_import_generation(&engine, &preset).unwrap();
        preset.generation.reasoning_effort = "none".into();
        assert!(validate_import_generation(&engine, &preset).is_err());
    }

    #[test]
    fn adding_a_preset_preserves_existing_entries_and_rejects_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::preset_store::PresetStore::new(dir.path().into());
        let file = dir.path().join("presets.json");
        let text = engine_template("TestEngine", false).unwrap();
        let mut preset = preview(&Registry::builtins(), &text).unwrap().preset;
        store.add(&preset).unwrap();
        let mut existing = serde_json::to_value(&preset).unwrap();
        existing["future"] = true.into();
        fs::write(&file, format!("[{existing}]")).unwrap();
        assert!(store.add(&preset).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), format!("[{existing}]"));
        preset.name = "Second".into();
        store.add(&preset).unwrap();
        assert_eq!(store.load().unwrap().len(), 2);
        assert!(
            fs::read_to_string(&file)
                .unwrap()
                .contains(&existing.to_string())
        );
        fs::write(&file, "broken").unwrap();
        assert!(store.add(&preset).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), "broken");
    }

    #[test]
    fn sample_uses_the_launch_planner_and_editor_defaults() {
        let registry = Registry::builtins();
        let text = include_str!("../../../examples/engines/example.json");
        let sample = preview(&registry, text).unwrap();
        assert!(
            sample
                .plan
                .args
                .iter()
                .any(|a| a.ends_with("Example model.gguf"))
        );
        assert!(
            sample
                .plan
                .args
                .windows(2)
                .any(|pair| pair == ["--ctx-size", "8192"])
        );
        assert!(!sample.plan.args.iter().any(|arg| arg == "--temp"));
        assert!(sample.warnings.is_empty());
        let shared = text.replace("EXAMPLE_SERVER", "LLAMA_SERVER");
        assert_eq!(preview(&registry, &shared).unwrap().warnings.len(), 1);
        let docker = preview(
            &registry,
            include_str!("../../../examples/engines/docker.json"),
        )
        .unwrap();
        assert_eq!(docker.plan.program, "docker");
        assert!(
            docker
                .plan
                .args
                .contains(&"/models/Example model.gguf".to_owned())
        );
        assert!(docker.plan.args.contains(&"--pull=never".to_owned()));
        assert!(docker.warnings.is_empty());
    }

    #[test]
    fn rejects_oversized_sources_and_builtin_ids() {
        let registry = Registry::builtins();
        let text = include_str!("../../../examples/engines/example.json");
        assert!(preview(&registry, &format!("{text}{}", " ".repeat(MAX_BYTES))).is_err());
        assert!(preview(&registry, &text.replace("Example", "llama.cpp")).is_err());
    }
}
