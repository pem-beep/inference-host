use std::path::Path;

use crate::{
    domain::{INFERNIX, LLAMA_CPP, LaunchPlan, NINFER, Preset, STRATA},
    model_catalog::profiles::{self, DraftKind, Profile},
    settings::AppPaths,
};

// Existing patched servers look for this exact variable before suppressing logs.
pub(crate) const SERVER_NO_LOGS: &str = "LLM_PANEL_NO_LOGS";

pub fn launch(paths: &AppPaths, preset: &Preset, quiet: bool) -> Result<LaunchPlan, String> {
    let mut plan = build(paths, preset)?;
    if quiet {
        match preset.runtime.backend.as_str() {
            _ if plan.program == "docker" => plan.args.insert(1, "--log-driver=none".into()),
            crate::domain::BASALT => {
                let root = std::path::Path::new(&plan.program).parent().and_then(std::path::Path::parent)
                    .ok_or("Cannot locate Basalt server")?;
                for file in ["engine/modelfile.py", "util/logbuf.py", "service_finish.py", "monitor.py"] {
                    let source = std::fs::read_to_string(root.join("serve").join(file)).unwrap_or_default();
                    if !source.contains(SERVER_NO_LOGS) {
                        return Err("Your local logging policy requires a compatible Basalt installation. Startup cancelled.".into());
                    }
                }
                plan.args.extend(["--totals-file".into(), "off".into()]);
            }
            _ => {}
        }
    }
    Ok(plan)
}

pub fn build(paths: &AppPaths, preset: &Preset) -> Result<LaunchPlan, String> {
    let runtime = &preset.runtime;
    let capability = crate::engines::registry()
        .get(&runtime.backend)
        .ok_or_else(|| format!("Unsupported backend: {}", runtime.backend))?;
    if capability.cli.is_none() && !runtime.controls.is_empty() {
        return Err(format!("{} does not support custom controls. Remove them from this preset.", runtime.backend));
    }
    if runtime.concurrency == 0 {
        return Err("Choose at least one concurrent slot.".into());
    }
    if runtime.model.trim().is_empty() || runtime.model_id.trim().is_empty() {
        return Err("Select a model in Models to set the served model ID.".into());
    }
    if !capability.kv_types.contains(&runtime.kv_type) {
        return Err(format!(
            "Unsupported {} KV type: {}",
            runtime.backend, runtime.kv_type
        ));
    }
    let profile = if runtime.backend == LLAMA_CPP { profiles::find(&runtime.model) } else { None };
    // Only the original built-in FastMTP binding chose a server implicitly.
    // A new profile must never redirect an existing ordinary GGUF preset.
    let custom_fast = profile.is_some_and(|p| p.is_custom() && p.is_fast_mtp());
    if runtime.backend == LLAMA_CPP && custom_fast != (runtime.spec == "fastMtp") {
        return Err("The FastMTP profile changed. Reselect the model to review its server and draft.".into());
    }
    let profiled_spec = custom_fast || (runtime.spec == "dflash2" && profile.is_some_and(Profile::supports_dflash2));
    if !capability.spec_options.contains(&runtime.spec) && !profiled_spec {
        return Err(format!(
            "Unsupported {} spec: {}",
            runtime.backend, runtime.spec
        ));
    }
    if runtime.backend == STRATA {
        return crate::strata::plan(paths, preset);
    }
    if !paths.model_dir.is_dir() {
        return Err("Choose an existing model folder in Local setup.".into());
    }
    if profile.is_none() && runtime.model.contains(['/', '\\', ':']) {
        return Err("Select a file directly inside the model folder.".into());
    }
    let model = paths.model_dir.join(&runtime.model);
    if !model.is_file() {
        return Err(format!("Model file missing: {}. Rescan Models and select an available file.",
            model.display()));
    }
    if profile.is_some() {
        profiles::resolve(&paths.model_dir, &runtime.model)?;
    }
    crate::model_catalog::validate_model(&runtime.backend, &runtime.model, &paths.model_dir)?;
    crate::model_catalog::validate_basalt_drafter(runtime, &model)?;

    match runtime.backend.as_str() {
        NINFER => {
            paths.ninfer.validate()?;
            Ok(ninfer_plan(preset, &paths.ninfer))
        }
        LLAMA_CPP => llama_plan(paths, preset, profile),
        INFERNIX => infernix_plan(paths, preset),
        id => crate::engines::server_plan(paths, id, &model, preset),
    }
}

fn require_server(path: &Path, key: &str) -> Result<(), String> {
    if !crate::platform::valid_executable(path) {
        return Err(format!("Choose a server executable in Local setup ({key})."));
    }
    Ok(())
}

// NInfer and Infernix share per-request context and sampling flags. Capacity
// units and the meaning of omitted speculation flags differ between them.
fn append_model_options(args: &mut Vec<String>, r: &crate::domain::RuntimeSettings) {
    args.extend([
        "--model-id".into(),
        r.model_id.clone(),
        "--max-context".into(),
        r.context.to_string(),
        "--max-concurrency".into(),
        r.concurrency.to_string(),
    ]);
}

fn append_server_defaults(args: &mut Vec<String>, preset: &Preset) {
    let engine = &crate::engines::registry()[&preset.runtime.backend];
    for (flag, token) in engine.adapter_args.as_ref().expect("server adapter bindings") {
        args.extend([flag.clone(), token.render(&preset.generation)]);
    }
    args.push("--cors".into());
}

fn infernix_plan(paths: &AppPaths, preset: &Preset) -> Result<LaunchPlan, String> {
    let r = &preset.runtime;
    require_server(&paths.infernix_server, "infernix_server")?;
    if r.concurrency > 8 {
        return Err("Infernix supports 1 to 8 concurrent slots".into());
    }
    if r.kv_capacity > 0 && r.kv_capacity < r.context {
        return Err(format!(
            "Infernix KV capacity ({}) must be at least Context / session ({}). Increase KV capacity or lower context.",
            r.kv_capacity, r.context
        ));
    }
    let mut args = vec![
        paths.model_dir.join(&r.model).display().to_string(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        "8080".into(),
    ];
    append_model_options(&mut args, r);
    args.extend([
        "--kv-dtype".into(),
        r.kv_type.clone(),
        "--kv-capacity".into(),
        if r.kv_capacity == 0 {
            "auto".into()
        } else {
            r.kv_capacity.to_string()
        },
    ]);
    append_server_defaults(&mut args, preset);
    if r.vision {
        args.push("--vision".into());
    }
    if r.embedding_host {
        args.push("--embedding-host".into());
    }
    // Omission selects this release's automatic drafter, so OFF must be explicit.
    args.extend([
        "--spec".into(),
        if r.spec == "none" { "off".into() } else { r.spec.clone() },
    ]);
    if r.spec != "none" {
        args.extend([
            "--draft-tokens".into(),
            "auto".into(),
            "--lm-head-draft".into(),
        ]);
    }
    Ok(LaunchPlan {
        program: paths.infernix_server.display().to_string(),
        args,
        requires_restart: true,
        working_dir: paths
            .infernix_server
            .parent()
            .map(|p| p.display().to_string()),
    })
}

fn ninfer_plan(preset: &Preset, docker: &crate::settings::NinferDocker) -> LaunchPlan {
    let runtime = &preset.runtime;
    let mut args: Vec<String> = vec![
        "run".into(),
        "--pull=never".into(),
        "-d".into(),
        "--rm".into(),
        "--gpus".into(),
        "all".into(),
        "-p".into(),
        "127.0.0.1:8080:8080".into(),
        "-v".into(),
        format!("{}:/models:ro", docker.volume),
        docker.image.clone(),
        "ninfer-serve".into(),
        format!("/models/{}", runtime.model),
        "--host".into(),
        "0.0.0.0".into(),
    ];
    append_model_options(&mut args, runtime);
    args.extend([
        "--context-capacity".into(),
        match runtime.context_capacity_gib.unwrap_or(6) {
            0 => "auto".into(),
            value => format!("{value}GiB"),
        },
        "--memory-headroom".into(),
        "2GiB".into(),
        "--kv-dtype".into(),
        runtime.kv_type.clone(),
    ]);
    if runtime.vision {
        args.push("--vision".into());
    }
    let draft_tokens = match runtime.spec.as_str() {
        "mtp" => Some("3"),
        "dflash" | "dflash2" => Some("7"),
        _ => None,
    };
    if let Some(tokens) = draft_tokens {
        args.extend([
            "--spec".into(),
            runtime.spec.clone(),
            "--draft-tokens".into(),
            tokens.into(),
            "--proposal-head".into(),
            "optimized".into(),
        ]);
    }
    append_server_defaults(&mut args, preset);
    LaunchPlan {
        program: "docker".into(),
        args,
        requires_restart: true,
        working_dir: None,
    }
}

fn llama_plan(paths: &AppPaths, preset: &Preset, profile: Option<&Profile>) -> Result<LaunchPlan, String> {
    let runtime = &preset.runtime;
    let (program, key) = if profile.is_some_and(Profile::is_fast_mtp) {
        (&paths.fast_mtp_server, "fast_mtp_server")
    } else {
        (&paths.llama_server, "llama_server")
    };
    require_server(program, key)?;
    let mut plan = crate::engines::cli(LLAMA_CPP)?
        .plan(&paths.model_dir.join(&runtime.model), preset, program)?;
    let args = &mut plan.args;
    if let Some(file) = profile.and_then(|p| p.projector.as_deref()) {
        if runtime.vision {
            let projector = profiles::resolve(&paths.model_dir, file)
                .map_err(|e| format!("Vision projector missing or unavailable. {e}"))?;
            args.extend([
                "--mmproj".into(),
                projector.display().to_string(),
                "--image-max-tokens".into(),
                "4096".into(),
            ]);
        } else {
            args.push("--no-mmproj".into());
        }
    } else if runtime.vision {
        return Err("Vision requires a llama.cpp model profile with a projector.".into());
    }
    let Some(binding) = profile.and_then(|p| p.draft.as_ref()) else { return Ok(plan) };
    if binding.kind == DraftKind::Dflash2 {
        if runtime.spec != "dflash2" { return Ok(plan) }
        let draft = profiles::resolve(&paths.model_dir, &binding.file)
            .map_err(|e| format!("DFlash2 draft missing or unavailable. {e}"))?;
        args.extend([
            "--model-draft".into(),
            draft.display().to_string(),
            "--spec-type".into(),
            "draft-dflash2".into(),
            "--spec-draft-n-max".into(),
            "7".into(),
            "-ngld".into(),
            "999".into(),
        ]);
    } else {
        let draft = profiles::resolve(&paths.model_dir, &binding.file)
            .map_err(|e| format!("FastMTP draft missing or unavailable. {e}"))?;
        args.extend([
            "--spec-draft-model".into(),
            draft.display().to_string(),
            "--spec-draft-ngl".into(),
            "all".into(),
            "--spec-type".into(),
            "draft-mtp".into(),
            "--spec-draft-n-max".into(),
            "3".into(),
            "--spec-draft-p-min".into(),
            "0".into(),
            "--spec-draft-type-k".into(),
            runtime.kv_type.clone(),
            "--spec-draft-type-v".into(),
            runtime.kv_type.clone(),
            "--split-mode".into(),
            "none".into(),
            "--load-mode".into(),
            "none".into(),
        ]);
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{GenerationSettings, RuntimeSettings};

    fn test_docker() -> crate::settings::NinferDocker {
        crate::settings::NinferDocker {
            image: "team/server:v2".into(),
            volume: "weights_2".into(),
            helper_image: "tools:python".into(),
        }
    }

    fn paths_with_model(dir: &std::path::Path) -> AppPaths {
        std::fs::write(dir.join("qwen3_8_27b.ninfer"), b"").expect("create dummy model file");
        AppPaths {
            servers: Default::default(),
            ninfer: test_docker(),
            model_dir: dir.to_path_buf(),
            data_dir: dir.to_path_buf(),
            llama_server: dir.join("llama-server.exe"),
            fast_mtp_server: dir.join("fast-mtp.exe"),
            infernix_server: dir.join("infernix-serve.exe"),
            strata_dir: dir.join("strata"),
            pi_models: dir.join("models.json"),
            hermes_config: dir.join("config.yaml"),
            deepseek_config: dir.join("cordis.patch.yml"),
            runtime_state: dir.join("runtime.json"),
        }
    }

    // A child process isolates startup environment and the immutable registry
    // from parallel tests. Never run the dummy executable.
    #[test]
    fn local_engine_round_trip() {
        use std::{env, fs, process::Command};
        const CHILD: &str = "INFERENCE_HOST_TEST_ENGINE_CHILD";
        if let Some(dir) = env::var_os(CHILD) {
            let dir = std::path::PathBuf::from(dir);
            let paths = paths_with_model(&dir);
            let warnings = crate::engines::warnings();
            assert_eq!(warnings.len(), 1, "{warnings:?}");
            assert!(warnings[0].contains("broken.json"));
            let models = crate::model_catalog::discover(&dir).unwrap();
            let model = &models["Example"][0];
            assert_eq!(model.id, "my model");
            assert_eq!(models[LLAMA_CPP][0].file, model.file);
            let caps = crate::engines::registry();
            let ui = serde_json::to_value(&caps["Example"]).unwrap();
            assert_eq!(ui["cli"]["args"][1], "{model}");
            assert!(ui.get("setupError").is_none());
            assert_eq!(ui["defaultContext"], 8192);
            assert_eq!(ui["cli"]["metrics"], "llama.cpp");
            assert!(matches!(crate::engines::cli("DockerGGUF").unwrap().metrics,
                Some(crate::engines::Metrics::LlamaCpp)));
            let mut p = preset(0, "none");
            p.runtime.backend = "Example".into();
            p.runtime.model = model.file.clone();
            p.runtime.model_id = model.id.clone();
            p.runtime.kv_type = caps["Example"].default_kv_type.clone();
            p.runtime.context = 4096;
            p.runtime.concurrency = 2;
            let store = crate::preset_store::PresetStore::new(dir.clone());
            store.save(p).unwrap();
            let restored = store.load().unwrap().remove(0);
            let plan = launch(&paths, &restored, false).unwrap();
            assert_eq!(plan.program, dir.join("fake.exe").display().to_string());
            assert_eq!(plan.args[1], dir.join("my model.GGUF").display().to_string());
            assert_eq!(&plan.args[2..], ["--alias", "my model", "--host", "127.0.0.1", "--port", "8080", "--ctx-size", "8192", "--parallel", "2", "--metrics"]);
            let mut greedy = restored.clone();
            greedy.generation.temperature = 0.0;
            greedy.runtime.generation_overrides.push(crate::engines::GenerationToken::Temperature);
            let explicit = launch(&paths, &greedy, false).unwrap();
            assert_eq!(&explicit.args[plan.args.len()..], ["--temp", "0"]);
            greedy.runtime.generation_overrides.clear();
            assert_eq!(launch(&paths, &greedy, false).unwrap().args, plan.args);
            let mut docker = restored.clone();
            docker.runtime.backend = "DockerGGUF".into();
            let plan = launch(&paths, &docker, true).unwrap();
            assert_eq!(plan.program, "docker");
            assert_eq!(plan.args[1], "--log-driver=none");
            assert!(plan.args.contains(&"--pull=never".into()));
            assert!(plan.args.contains(&"127.0.0.1:8080:8080".into()));
            assert!(plan.args.contains(&"--gpus".into()));
            assert!(plan.args.contains(&format!("type=bind,source={},target=/models/my model.GGUF,readonly",dir.join("my model.GGUF").display())));
            assert!(plan.args.windows(3).any(|w| w == ["local/llama-server:latest","--model","/models/my model.GGUF"]));

            // A custom native GGUF server can open sibling shards. The Docker
            // adapter mounts a single file, even when all parts exist locally.
            let first = "split-00001-of-00002.GGUF";
            let second = "split-00002-of-00002.GGUF";
            let mut native = restored;
            native.runtime.model = first.into();
            fs::write(dir.join(first), []).unwrap();
            assert!(launch(&paths, &native, false).unwrap_err().contains(second));
            fs::write(dir.join(second), []).unwrap();
            let catalog = crate::model_catalog::discover(&dir).unwrap();
            let files = |id: &str| catalog[id].iter().map(|m| m.file.as_str()).collect::<Vec<_>>();
            assert_eq!(files("Example"), ["my model.GGUF", first]);
            assert_eq!(files("DockerGGUF"), ["my model.GGUF"]);
            assert!(launch(&paths, &native, false).is_ok());
            native.runtime.model = second.into();
            assert!(launch(&paths, &native, false).unwrap_err().contains(first));
            docker.runtime.model = first.into();
            assert!(launch(&paths, &docker, false).unwrap_err().contains("single-file GGUF"));
            return;
        }
        let dir = env::temp_dir().join(format!("inference-host engine test {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let definitions = dir.join("definitions");
        fs::create_dir(&definitions).unwrap();
        fs::write(definitions.join("ok.json"), include_str!("../../examples/engines/example.json")).unwrap();
        fs::write(definitions.join("docker.json"), include_str!("../../examples/engines/docker.json")).unwrap();
        fs::write(definitions.join("broken.json"), "{").unwrap();
        crate::platform::test_executable(dir.join("fake.exe"));
        fs::write(dir.join("my model.GGUF"), "").unwrap();
        let mut test = Command::new(env::current_exe().unwrap());
        crate::settings::clear_path_overrides(&mut test);
        let output = test
            .args(["--exact", "command_builder::tests::local_engine_round_trip"])
            .env(CHILD, &dir)
            .env("INFERENCE_HOST_ENGINE_DIR", &definitions)
            .env("EXAMPLE_SERVER", dir.join("fake.exe"))
            .output().unwrap();
        let saved = dir.join("presets.json").exists();
        fs::remove_dir_all(&dir).unwrap();
        assert!(output.status.success() && saved, "{} {}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    fn all_template_values_are_independent_single_arguments() {
        use std::path::Path;
        let mut p = preset(0, "draft");
        p.runtime.model_id = "local & {model}".into();
        p.runtime.context = 4096;
        p.runtime.concurrency = 3;
        p.generation.presence_penalty = -0.5;
        p.generation.frequency_penalty = 0.25;
        p.generation.repeat_penalty = 1.2;
        let cli: crate::engines::Cli = serde_json::from_str(r#"{
            "extension":"gguf","env":"EXAMPLE_SERVER",
            "args":["serve","{model}","{alias}","{context}","{totalContext}",
                "{concurrency}","{kv}","{spec}","{maxTokens}","{temperature}",
                "{topK}","{topP}","{minP}","{presencePenalty}","{frequencyPenalty}",
                "{repeatPenalty}","{reasoningEffort}","{alias}","a literal with spaces"]
        }"#).unwrap();
        let model = Path::new("my model.GGUF");
        let plan = cli.plan(model, &p, Path::new("server.exe")).unwrap();
        assert_eq!(plan.args, [
            "serve", "my model.GGUF", "local & {model}", "4096", "12288",
            "3", "int8", "draft", "32768", "0.7", "20", "0.95", "0", "-0.5",
            "0.25", "1.2", "xhigh", "local & {model}", "a literal with spaces"
        ]);
    }

    #[test]
    fn total_context_does_not_wrap_at_32_bits() {
        let mut p = preset(0, "none");
        p.runtime.context = u32::MAX;
        p.runtime.concurrency = 2;
        let cli: crate::engines::Cli = serde_json::from_str(r#"{
            "extension":"bin","env":"TEST_SERVER","args":["{model}","{totalContext}"]
        }"#).unwrap();
        assert_eq!(cli.arguments("model.bin".as_ref(), &p).unwrap()[1], "8589934590");
    }

    #[test]
    fn native_working_directory_is_relative_to_the_executable() {
        let p = preset(0, "none");
        for (mode, expected) in [(None, None), (Some("bin"), Some("root/bin")), (Some("parent"), Some("root"))] {
            let cli: crate::engines::Cli = serde_json::from_value(serde_json::json!({
                "extension":"bin", "env":"TEST_SERVER", "args":["{model}"], "workingDir":mode,
            })).unwrap();
            let plan = cli.plan("model.bin".as_ref(), &p, "root/bin/server.exe".as_ref()).unwrap();
            assert_eq!(plan.working_dir.as_deref(), expected);
        }
    }

    #[test]
    fn direct_planning_rejects_wrong_formats_and_unknown_tokens() {
        let p = preset(0, "none");
        let invalid: crate::engines::Cli = serde_json::from_str(r#"{
            "extension":"gguf","env":"EXAMPLE_SERVER","args":["{model}","{typo}"]
        }"#).unwrap();
        assert!(invalid.arguments("other.bin".as_ref(), &p).unwrap_err().contains(".gguf"));
        assert!(invalid.arguments("model.gguf".as_ref(), &p).unwrap_err().contains("{typo}"));
    }

    #[test]
    fn basalt_catalog_and_launch() {
        let dir = std::env::temp_dir().join(format!("basalt-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = paths_with_model(&dir);
        std::fs::write(dir.join("compact.basalt"), b"").unwrap();
        let catalog = crate::model_catalog::discover(&dir).unwrap();
        use crate::domain::BASALT;
        let model = &catalog[BASALT][0];
        assert_eq!(model.id, "compact");
        let mut p = preset(0, "none");
        p.runtime.backend = BASALT.into();
        p.runtime.context = 8192;
        assert!(build(&paths, &p).is_err());
        p.runtime.model = model.file.clone();
        p.runtime.model_id = model.id.clone();
        let plan = crate::engines::cli(BASALT).unwrap().plan(&paths.model_dir.join(&model.file), &p, &dir.join("bin/basalt.exe")).unwrap();
        assert_eq!(plan.args[0], "serve");
        assert_eq!(plan.working_dir, Some(dir.display().to_string()));
        for pair in [["--kv", "int8"], ["--max-context", "8192"], ["--alias", "compact"]] {
            assert!(plan.args.windows(2).any(|args| args == pair));
        }
        std::fs::remove_file(dir.join("compact.basalt")).unwrap();
        std::fs::remove_file(dir.join("qwen3_8_27b.ninfer")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn basalt_rechecks_the_selected_pack_before_forcing_a_drafter() {
        use crate::domain::BASALT;
        let dir = tempfile::tempdir().unwrap();
        let mut paths = paths_with_model(dir.path());
        let exe = dir.path().join("bin/basalt.exe");
        std::fs::create_dir(exe.parent().unwrap()).unwrap();
        crate::platform::test_executable(&exe);
        paths.servers.insert("BASALT_SERVER".into(), exe);
        let mut p = preset(0, "none");
        p.runtime.backend = BASALT.into();
        p.runtime.model = "sample.basalt".into();
        let model = dir.path().join(&p.runtime.model);
        let write_pack = |meta: &str, dflash: bool, mtp: bool| {
            let mut bytes = vec![0u8; 65536];
            bytes[..8].copy_from_slice(b"BASALTMF");
            bytes[8] = 3;
            bytes[12] = 3;
            let sections = [
                ("meta", meta),
                ("dflash2", if dflash { "d" } else { "" }),
                ("mtp/dense", if mtp { "m" } else { "" }),
            ];
            for (i, (name, data)) in sections.iter().enumerate() {
                let base = 64 + i * 128;
                let offset = bytes.len() as u64;
                bytes[base..base + name.len()].copy_from_slice(name.as_bytes());
                bytes[base + 64..base + 72].copy_from_slice(&offset.to_le_bytes());
                bytes[base + 72..base + 80].copy_from_slice(&(data.len() as u64).to_le_bytes());
                bytes.extend_from_slice(data.as_bytes());
            }
            std::fs::write(&model, bytes).unwrap();
        };
        let meta = r#"{"gguf_kv":{"general.architecture":"qwen4exp"}}"#;
        let large = serde_json::json!({
            "gguf_kv": {"general.architecture": "qwen4exp", "tokens": "x".repeat(70_000)}
        }).to_string();
        write_pack(&large, true, true);
        let catalog = crate::model_catalog::discover(dir.path()).unwrap();
        let info = serde_json::to_value(&catalog[BASALT][0]).unwrap();
        assert_eq!(info["canSelectDrafter"], true);
        assert_eq!(info["acceleration"], "DFlash2 + MTP");
        for drafter in ["dflash2", "mtp"] {
            p.runtime.controls.insert("drafter".into(), drafter.into());
            let plan = build(&paths, &p).unwrap();
            assert!(plan.args.windows(2).any(|args| args == ["--drafter", drafter]));
        }
        let late = format!("{}{meta}", " ".repeat(70_000));
        for (data, dflash, mtp) in [
            (meta, true, false),
            (meta, false, true),
            (r#"{"gguf_kv":{"general.architecture":"other"}}"#, true, true),
            (r#"{"other":{"general.architecture":"qwen4exp"}}"#, true, true),
            (&late, true, true),
            (&meta[..meta.len() - 1], true, true),
            ("invalid", true, true),
        ] {
            write_pack(data, dflash, mtp);
            for drafter in ["dflash2", "mtp"] {
                p.runtime.controls.insert("drafter".into(), drafter.into());
                assert!(build(&paths, &p).unwrap_err().contains("Automatic or Off"));
            }
            p.runtime.controls.clear();
            assert!(build(&paths, &p).is_ok());
            p.runtime.controls.insert("drafter".into(), "off".into());
            assert!(build(&paths, &p).is_ok());
        }
    }

    #[test]
    fn basalt_v1_keeps_auto_and_off_preserves_the_selected_window() {
        use crate::domain::BASALT;
        let cli = crate::engines::cli(BASALT).unwrap();
        let mut fresh = preset(0, "none");
        fresh.runtime.backend = BASALT.into();
        fresh.runtime.model = "sample.basalt".into();
        let model = Path::new(&fresh.runtime.model);
        let old = serde_json::to_value(&fresh).unwrap();
        assert_eq!(old["schemaVersion"], 1);
        assert!(old["runtime"].get("controls").is_none());
        let mut p: Preset = serde_json::from_value(old).unwrap();
        let base = cli.arguments(model, &p).unwrap();
        let engine = &crate::engines::registry()[BASALT];
        fresh.runtime.kv_type = engine.default_kv_type.clone();
        fresh.runtime.spec = engine.default_spec.clone();
        assert_eq!(base, cli.arguments(model, &fresh).unwrap());
        assert!(base.windows(2).any(|args| args == ["--kv", "int8"]));
        for flag in ["--drafter", "--spec", "--vision", "--reasoning-budget-tokens"] {
            assert!(!base.iter().any(|arg| arg == flag));
        }
        let extra = |p: &Preset| {
            let args = cli.arguments(model, p).unwrap();
            args.strip_prefix(base.as_slice()).unwrap().to_vec()
        };
        for drafter in ["dflash2", "mtp"] {
            p.runtime.controls.insert("drafter".into(), drafter.into());
            assert_eq!(extra(&p), ["--drafter", drafter]);
        }
        p.runtime.controls.insert("drafter".into(), "off".into());
        assert_eq!(extra(&p), ["--spec", "0"]);
        p.runtime.controls.insert("draftWindow".into(), 8.into());
        let saved = serde_json::to_value(&p).unwrap();
        let mut restored: Preset = serde_json::from_value(saved).unwrap();
        assert_eq!(extra(&restored), ["--spec", "0"]);
        assert_eq!(restored.runtime.controls["draftWindow"], 8);
        for drafter in ["dflash2", "mtp"] {
            restored.runtime.controls.insert("drafter".into(), drafter.into());
            assert_eq!(extra(&restored), ["--drafter", drafter, "--spec", "8"]);
        }
        restored.runtime.controls.remove("drafter");
        assert_eq!(extra(&restored), ["--spec", "8"]);
        restored.runtime.controls.remove("draftWindow");
        assert_eq!(cli.arguments(model, &restored).unwrap(), base);
    }

    #[test]
    fn basalt_validates_kv_vision_budget_and_draft_settings_before_launch() {
        use crate::domain::BASALT;
        let dir = tempfile::tempdir().unwrap();
        let mut paths = paths_with_model(dir.path());
        let exe = dir.path().join("basalt.exe");
        crate::platform::test_executable(&exe);
        paths.servers.insert("BASALT_SERVER".into(), exe);
        let mut p = preset(0, "none");
        p.runtime.backend = BASALT.into();
        p.runtime.model = "sample.basalt".into();
        std::fs::write(dir.path().join(&p.runtime.model), b"").unwrap();
        for (kv, vision, budget) in [
            ("int8", "off", 0), ("fp16", "cpu", 512), ("nvfp4", "dynamic", 4096),
        ] {
            p.runtime.kv_type = kv.into();
            p.runtime.controls.insert("vision".into(), vision.into());
            p.runtime.controls.insert("reasoningBudget".into(), budget.into());
            let saved: Preset = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
            let args = build(&paths, &saved).unwrap().args;
            assert!(args.windows(2).any(|args| args == ["--kv", kv]));
            assert_eq!(args[args.len() - 4..], [
                "--vision", vision, "--reasoning-budget-tokens", &budget.to_string(),
            ]);
        }
        p.runtime.controls.clear();
        for (key, value) in [
            ("drafter", "auto".into()), ("draftWindow", 0.into()), ("draftWindow", 1.into()),
            ("draftWindow", 33.into()), ("vision", "on".into()), ("reasoningBudget", (-1).into()),
            ("reasoningBudget", 1.5.into()),
        ] {
            p.runtime.controls.insert(key.into(), value);
            assert!(build(&paths, &p).unwrap_err().contains(key));
            p.runtime.controls.clear();
        }
        p.runtime.kv_type = "f16".into();
        assert!(build(&paths, &p).unwrap_err().contains("KV type"));
    }

    #[test]
    fn kv_reservations_are_optional_and_span_the_requested_slots() {
        use crate::domain::{BASALT, KvPool};
        let cli = crate::engines::cli(BASALT).unwrap();
        let model = Path::new("sample.basalt");
        let mut p = preset(0, "none");
        p.runtime.backend = BASALT.into();
        p.runtime.context = 65536;
        p.runtime.concurrency = 2;
        let old = serde_json::to_value(&p).unwrap();
        assert!(old["runtime"].get("kvPool").is_none());
        let base = cli.arguments(model, &p).unwrap();
        assert!(!base.iter().any(|arg| arg == "--kv-pool"));
        for (pool, value) in [
            (KvPool::Tokens(12000), "12000"),
            (KvPool::Tokens(131072), "131072"),
            (KvPool::Full, "full"),
        ] {
            p.runtime.kv_pool = Some(pool);
            let saved = serde_json::to_value(&p).unwrap();
            let reloaded: Preset = serde_json::from_value(saved).unwrap();
            let args = cli.arguments(model, &reloaded).unwrap();
            assert!(args.starts_with(&base));
            assert_eq!(&args[base.len()..], ["--kv-pool", value]);
        }
        for n in [0, 131073] {
            p.runtime.kv_pool = Some(KvPool::Tokens(n));
            assert!(cli.arguments(model, &p).unwrap_err().contains("131072"));
        }
        let fixed: crate::engines::Cli = serde_json::from_value(serde_json::json!({
            "extension": "basalt", "args": ["{model}", "--ctx", "262144"], "kvPoolFlag": "--pool"
        })).unwrap();
        assert!(fixed.arguments(model, &p).unwrap().ends_with(&["--pool".into(), "131073".into()]));
        p.runtime.kv_pool = Some(KvPool::Tokens(0));
        assert!(fixed.arguments(model, &p).is_err());
        p.runtime.kv_pool = Some(KvPool::Full);
        assert!(crate::engines::cli(LLAMA_CPP).unwrap().arguments(Path::new("model.gguf"), &p).is_err());
        let mut malformed = old;
        malformed["runtime"]["kvPool"] = serde_json::json!("--other");
        assert!(serde_json::from_value::<Preset>(malformed).is_err());
    }

    #[test]
    fn optional_defaults_round_trip_without_changing_existing_launches() {
        use crate::domain::BASALT;
        use crate::engines::GenerationToken::*;
        let mut p = preset(0, "none");
        p.runtime.backend = BASALT.into();
        let cli = crate::engines::cli(BASALT).unwrap();
        let model = Path::new("sample.basalt");
        let old = serde_json::to_value(&p).unwrap();
        assert!(old["runtime"].get("generationOverrides").is_none());
        let mut restored: Preset = serde_json::from_value(old).unwrap();
        let baseline = cli.arguments(model, &restored).unwrap();
        for flag in ["--temperature", "--reasoning-effort", "--max-tokens", "--spec", "--drafter"] {
            assert!(!baseline.iter().any(|arg| arg == flag));
        }
        assert!(baseline.iter().any(|arg| arg == "--fit-max-tokens"));

        restored.runtime.generation_overrides = vec![ReasoningEffort, Temperature, Temperature];
        let saved = serde_json::to_string(&restored).unwrap();
        let mut reloaded: Preset = serde_json::from_str(&saved).unwrap();
        let selected = cli.arguments(model, &reloaded).unwrap();
        assert_eq!(selected[..baseline.len()], baseline);
        assert_eq!(selected[baseline.len()..], ["--temperature", "0.7", "--reasoning-effort", "xhigh"]);
        reloaded.runtime.generation_overrides = vec![TopK, TopP, MinP, PresencePenalty, FrequencyPenalty, RepeatPenalty];
        let other = cli.arguments(model, &reloaded).unwrap();
        assert_eq!(other[baseline.len()..], [
            "--top-k", "20", "--top-p", "0.95", "--min-p", "0",
            "--presence-penalty", "0", "--frequency-penalty", "0", "--repetition-penalty", "1",
        ]);
        reloaded.runtime.generation_overrides.clear();
        assert_eq!(cli.arguments(model, &reloaded).unwrap(), baseline);
    }

    #[test]
    fn llama_effort_does_not_change_slot_math_or_existing_sampling() {
        use crate::engines::GenerationToken;
        let mut p = preset(0, "none");
        p.runtime.backend = LLAMA_CPP.into();
        p.runtime.context = 4096;
        p.runtime.concurrency = 3;
        p.runtime.kv_type = "f16".into();
        p.generation.top_k = 64;
        let cli = crate::engines::cli(LLAMA_CPP).unwrap();
        let model = Path::new("sample.gguf");
        let mut expected = cli.arguments(model, &p).unwrap();
        for pair in [["--ctx-size", "12288"], ["--parallel", "3"], ["-ctk", "f16"],
            ["-ctv", "f16"], ["--top-k", "64"], ["--repeat-penalty", "1"]] {
            assert!(expected.windows(2).any(|args| args == pair));
        }
        assert!(!expected.iter().any(|arg| arg == "--reasoning-effort"));
        p.runtime.generation_overrides.push(GenerationToken::ReasoningEffort);
        expected.extend(["--reasoning-effort".into(), "xhigh".into()]);
        assert_eq!(cli.arguments(model, &p).unwrap(), expected);
    }

    #[test]
    fn launch_rechecks_native_paths_and_preset_values_without_running_the_server() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("native-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut paths = paths_with_model(&dir);
        let mut p = preset(0, "none");
        p.runtime.backend = INFERNIX.into();
        assert!(launch(&paths, &p, false).unwrap_err().contains("infernix_server"));
        crate::platform::test_executable(&paths.infernix_server);
        assert!(launch(&paths, &p, false).is_ok());
        p.runtime.concurrency = 0;
        assert!(launch(&paths, &p, false).unwrap_err().contains("slot"));
        p.runtime.concurrency = 1;
        p.runtime.model_id.clear();
        assert!(launch(&paths, &p, false).unwrap_err().contains("model ID"));
        p.runtime.model_id = "local".into();
        p.runtime.backend = LLAMA_CPP.into();
        p.runtime.kv_type = "f16".into();
        p.runtime.model = "model-00001.gguf".into();
        fs::write(dir.join(&p.runtime.model), []).unwrap();
        paths.llama_server = Default::default();
        assert!(launch(&paths, &p, false).unwrap_err().contains("llama_server"));
        paths.llama_server = dir.join("wrong.txt");
        fs::write(&paths.llama_server, []).unwrap();
        assert!(launch(&paths, &p, false).unwrap_err().contains("executable"));
        paths.llama_server = paths.infernix_server.clone();
        assert!(launch(&paths, &p, false).is_ok());
        fs::remove_file(dir.join(&p.runtime.model)).unwrap();
        assert!(launch(&paths, &p, false).unwrap_err().contains("model-00001.gguf"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn split_models_require_the_first_shard_and_its_companions() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("split-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let paths = paths_with_model(&dir);
        crate::platform::test_executable(&paths.llama_server);
        crate::platform::test_executable(&paths.infernix_server);
        for (backend, ext, kv) in [(LLAMA_CPP, "gguf", "f16"), (INFERNIX, "infernix", "int8")] {
            let mut p = preset(0, "none");
            p.runtime.backend = backend.into();
            p.runtime.kv_type = kv.into();
            p.runtime.model = format!("model-00001-of-00003.{ext}");
            fs::write(dir.join(&p.runtime.model), []).unwrap();
            let second = format!("model-00002-of-00003.{ext}");
            let third = format!("model-00003-of-00003.{ext}");
            assert!(launch(&paths, &p, false).unwrap_err().contains(&second));
            fs::write(dir.join(&second), []).unwrap();
            assert!(launch(&paths, &p, false).unwrap_err().contains(&third));
            fs::write(dir.join(&third), []).unwrap();
            launch(&paths, &p, false).unwrap();
            p.runtime.model = third;
            assert!(launch(&paths, &p, false).unwrap_err().contains("first model shard"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn strata_preview_validates_prepared_files_without_writing_runtime_config() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("strata-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let paths = paths_with_model(&dir);
        let mut p = preset(0, "mtp4");
        p.runtime.backend = STRATA.into();
        p.runtime.model = "strata-check.json".into();
        assert!(launch(&paths, &p, false).unwrap_err().contains("Strata directory"));
        let py = if cfg!(windows) { ".venv/Scripts/python.exe" } else { ".venv/bin/python" };
        let root = &paths.strata_dir;
        fs::create_dir_all(root.join(py).parent().unwrap()).unwrap();
        crate::platform::test_executable(root.join(py));
        let cfg = serde_json::json!({
            "model_name": p.runtime.model_id,
            "tokenizer": "tokenizer",
            "exe": "engine.exe",
            "args": ["--pack", "pack", "--native", "weights.gguf",
                     "--ple-gguf", "weights.gguf", "--mtp", "draft"]
        });
        fs::write(root.join(&p.runtime.model), cfg.to_string()).unwrap();
        fs::create_dir(root.join("pack")).unwrap();
        crate::platform::test_executable(root.join("engine.exe"));
        for name in ["tokenizer", "weights.gguf"] {
            fs::write(root.join(name), []).unwrap();
        }
        assert!(launch(&paths, &p, false).unwrap_err().contains("--mtp"));
        fs::create_dir(root.join("draft")).unwrap();
        launch(&paths, &p, false).unwrap();
        assert!(!paths.data_dir.join("strata-runtime.json").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saved_models_follow_discovery_rules() {
        let dir = std::env::temp_dir().join(format!("model-rules-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let paths = paths_with_model(&dir);
        crate::platform::test_executable(&paths.infernix_server);
        let mut p = preset(0, "none");
        std::fs::write(dir.join("first-00002-of-00002.INFERNIX"), b"").unwrap();
        for (backend, file, accepted) in [
            (NINFER, "base.NINFER", true),
            (NINFER, "other.gguf", false),
            (INFERNIX, "first-00001-of-00002.INFERNIX", true),
            (INFERNIX, "first-00002-of-00002.INFERNIX", false),
        ] {
            std::fs::write(dir.join(file), b"").unwrap();
            p.runtime.backend = backend.into();
            p.runtime.model = file.into();
            assert_eq!(build(&paths, &p).is_ok(), accepted, "{backend} {file}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ninfer_and_infernix_preserve_distinct_launch_contracts() {
        let dir = std::env::temp_dir().join(format!("shared-flags-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let paths = paths_with_model(&dir);
        crate::platform::test_executable(&paths.infernix_server);
        let mut p = preset(98304, "none");
        p.runtime.model_id = "test alias".into();
        p.runtime.context = 49152;
        p.runtime.concurrency = 2;
        p.runtime.context_capacity_gib = Some(9);
        p.generation = GenerationSettings {
            max_tokens: 1234, temperature: 0.6, top_k: 17, top_p: 0.91, min_p: 0.04,
            presence_penalty: -0.3, frequency_penalty: 0.7, repeat_penalty: 1.2,
            reasoning_effort: "high".into(),
        };
        let model = ["--model-id", "test alias", "--max-context", "49152", "--max-concurrency", "2"];
        let defaults = [
            "1234", "--temperature", "0.6", "--top-k", "17", "--top-p", "0.91", "--min-p", "0.04",
            "--presence-penalty", "-0.3", "--frequency-penalty", "0.7", "--cors",
        ];

        // The exact vectors also guard against forwarding unbound preset fields.
        let docker = build(&paths, &p).unwrap();
        let mut expected = vec![
            "run", "--pull=never", "-d", "--rm", "--gpus", "all", "-p", "127.0.0.1:8080:8080",
            "-v", "weights_2:/models:ro", "team/server:v2", "ninfer-serve", "/models/qwen3_8_27b.ninfer",
            "--host", "0.0.0.0",
        ];
        expected.extend(model);
        expected.extend([
            "--context-capacity", "9GiB", "--memory-headroom", "2GiB", "--kv-dtype", "int8", "--max-tokens",
        ]);
        expected.extend(defaults);
        assert_eq!(docker.args, expected);
        assert_eq!(docker.working_dir, None);

        p.runtime.backend = INFERNIX.into();
        let native = build(&paths, &p).unwrap();
        let file = dir.join(&p.runtime.model).display().to_string();
        let mut expected = vec![file.as_str(), "--host", "127.0.0.1", "--port", "8080"];
        expected.extend(model);
        expected.extend(["--kv-dtype", "int8", "--kv-capacity", "98304", "--default-max-tokens"]);
        expected.extend(defaults);
        expected.extend(["--spec", "off"]);
        assert_eq!(native.args, expected);
        assert_eq!(native.working_dir, Some(dir.display().to_string()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn infernix_launch_uses_native_server_and_release_flags() {
        let dir = std::env::temp_dir().join(format!("infernix-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = paths_with_model(&dir);
        crate::platform::test_executable(&paths.infernix_server);
        let mut preset = preset(65536, "dflash2");
        preset.runtime.backend = INFERNIX.into();
        preset.runtime.context = 65536;
        preset.runtime.vision = true;
        let plan = build(&paths, &preset).unwrap();
        assert_eq!(plan.program, paths.infernix_server.display().to_string());
        assert!(
            plan.args
                .windows(2)
                .any(|p| p == ["--kv-capacity", "65536"])
        );
        assert!(
            plan.args
                .windows(2)
                .any(|p| p == ["--default-max-tokens", "32768"])
        );
        assert!(plan.args.windows(2).any(|p| p == ["--spec", "dflash2"]));
        assert!(plan.args.contains(&"--lm-head-draft".to_string()));
        assert!(plan.args.contains(&"--vision".to_string()));
        for spec in ["none", "mtp", "dflash", "dflash2"] {
            for host in [false, true] {
                preset.runtime.spec = spec.into();
                preset.runtime.embedding_host = host;
                let plan = build(&paths, &preset).unwrap();
                let expected = if spec == "none" { "off" } else { spec };
                assert!(plan.args.windows(2).any(|p| p == ["--spec", expected]));
                assert_eq!(plan.args.iter().filter(|arg| *arg == "--spec").count(), 1);
                assert_eq!(plan.args.contains(&"--embedding-host".into()), host);
                assert_eq!(plan.args.contains(&"--draft-tokens".into()), spec != "none");
                assert_eq!(plan.args.contains(&"--lm-head-draft".into()), spec != "none");
            }
        }
        preset.runtime.kv_capacity = 90000;
        let args = build(&paths, &preset).unwrap().args;
        assert!(args.windows(2).any(|pair| pair == ["--kv-capacity", "90000"]));
        preset.runtime.kv_capacity = 32768;
        assert!(build(&paths, &preset).unwrap_err().contains("must be at least"));
        std::fs::remove_file(&paths.infernix_server).unwrap();
        std::fs::remove_file(dir.join("qwen3_8_27b.ninfer")).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn local_companions_follow_the_saved_protocol_and_alias() {
        use std::{env, fs, process::Command};
        const CHILD: &str = "IH_PROFILE_TEST_DIR";
        // Use isolated registry and settings for both the installed and removed cases.
        if let Some(dir) = env::var_os(CHILD) {
            let dir = std::path::PathBuf::from(dir);
            let paths = paths_with_model(&dir);
            let store = crate::preset_store::PresetStore::new(dir.clone());
            assert!(profiles::warnings().is_empty());
            if env::var_os("INFERENCE_HOST_MODEL_PROFILES").is_none() {
                let saved = store.load().unwrap();
                assert_eq!(saved.len(), 1);
                assert!(build(&paths, &saved[0]).unwrap_err().contains("FastMTP profile changed"));
                return;
            }
            crate::platform::test_executable(&paths.llama_server);
            crate::platform::test_executable(&paths.fast_mtp_server);
            let catalog = crate::model_catalog::discover(&dir).unwrap();
            let models = &catalog[LLAMA_CPP];
            assert_eq!(models.len(), 2);
            let mut config = preset(0, "none");
            config.runtime = models.iter().find(|m| m.id == "quick").unwrap().runtime_defaults.clone().unwrap();
            let plan = build(&paths, &config).unwrap();
            assert_eq!(plan.program, paths.fast_mtp_server.display().to_string());
            assert!(plan.args.windows(2).any(|p| p == ["--spec-type", "draft-mtp"]));
            assert!(plan.args.contains(&dir.join("draft file.gguf").display().to_string()));
            store.save(config.clone()).unwrap();
            fs::remove_file(dir.join("draft file.gguf")).unwrap();
            assert!(build(&paths, &config).unwrap_err().contains("FastMTP draft missing"));
            config.runtime.spec = "none".into();
            assert!(build(&paths, &config).unwrap_err().contains("FastMTP profile changed"));

            config.runtime = models.iter().find(|m| m.id == "images").unwrap().runtime_defaults.clone().unwrap();
            config.runtime.model_id = "saved-id".into();
            let plan = build(&paths, &config).unwrap();
            assert_eq!(plan.program, paths.llama_server.display().to_string());
            assert!(plan.args.windows(2).any(|p| p == ["--alias", "saved-id"]));
            assert!(plan.args.contains(&dir.join("nested/vision.gguf").display().to_string()));
            assert!(plan.args.windows(2).any(|p| p == ["--spec-type", "draft-dflash2"]));
            config.runtime.model = "nested/vision.gguf".into();
            config.runtime.spec = "none".into();
            config.runtime.vision = false;
            assert!(build(&paths, &config).is_err());
            return;
        }
        let dir = env::temp_dir().join(format!("ih-profiles-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("nested")).unwrap();
        for file in ["main.gguf", "draft file.gguf", "nested/model.gguf", "nested/vision.gguf", "dflash.gguf"] {
            fs::write(dir.join(file), []).unwrap();
        }
        let profiles = dir.join("profiles.local.json");
        fs::write(&profiles, r#"{"version":1,"models":[
            {"file":"main.gguf","alias":"quick","draft":{"kind":"fastMtp","file":"draft file.gguf"}},
            {"file":"nested/model.gguf","alias":"images","projector":"nested/vision.gguf",
             "draft":{"kind":"dflash2","file":"dflash.gguf"}}
        ]}"#).unwrap();
        for installed in [true, false] {
            let mut test = Command::new(env::current_exe().unwrap());
            crate::settings::clear_path_overrides(&mut test);
            test.args(["--exact", "command_builder::tests::local_companions_follow_the_saved_protocol_and_alias"])
                .env(CHILD, &dir).env("INFERENCE_HOST_SETTINGS", dir.join("empty.toml"));
            if installed { test.env("INFERENCE_HOST_MODEL_PROFILES", &profiles); }
            let output = test.output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn glimmer_bundle_only_exposes_target_and_respects_optional_files() {
        let profile = profiles::builtin(DraftKind::Dflash2);
        let target = &profile.file;
        let draft = &profile.draft.as_ref().unwrap().file;
        let projector = profile.projector.as_ref().unwrap();
        let dir = std::env::temp_dir().join(format!("inference-host-glimmer-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(target).parent().unwrap()).unwrap();
        let paths = paths_with_model(&dir);
        crate::platform::test_executable(&paths.llama_server);
        for path in [dir.join(target), dir.join(draft), dir.join(projector)] {
            std::fs::write(path, b"").unwrap();
        }
        let catalog = crate::model_catalog::discover(&dir).unwrap();
        assert_eq!(catalog[LLAMA_CPP].len(), 1);
        let mut config = preset(0, "none");
        config.runtime = catalog[LLAMA_CPP][0].runtime_defaults.clone().unwrap();
        let plan = build(&paths, &config).unwrap();
        assert!(plan.args.windows(2).any(|p| p == ["--spec-type", "draft-dflash2"]));
        assert!(plan.args.contains(&"--mmproj".into()));
        std::fs::remove_file(dir.join(draft)).unwrap();
        assert!(launch(&paths, &config, false).unwrap_err().contains("draft missing"));
        config.runtime.spec = "none".into();
        std::fs::remove_file(dir.join(projector)).unwrap();
        assert!(launch(&paths, &config, false).unwrap_err().contains("projector missing"));
        config.runtime.vision = false;
        let args = build(&paths, &config).unwrap().args;
        assert!(args.contains(&"--no-mmproj".into()));
        assert!(!args.contains(&"--model-draft".into()));
        config.runtime.model = format!("./{target}");
        assert!(build(&paths, &config).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn preset(kv_capacity: u32, spec: &str) -> Preset {
        Preset {
            schema_version: 1,
            name: "test".into(),
            runtime: RuntimeSettings {
                backend: NINFER.into(),
                model: "qwen3_8_27b.ninfer".into(),
                model_id: "qwen3.8-27b".into(),
                context: 131072,
                concurrency: 1,
                kv_type: "int8".into(),
                kv_capacity,
                kv_pool: None,
                context_capacity_gib: None,
                spec: spec.into(),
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
    fn vision_is_opt_in_and_old_presets_remain_text_only() {
        let mut preset = preset(0, "dflash2");
        let mut old = serde_json::to_value(&preset).unwrap();
        old["runtime"].as_object_mut().unwrap().remove("vision");
        old["runtime"].as_object_mut().unwrap().remove("embeddingHost");
        let restored: Preset = serde_json::from_value(old).unwrap();
        assert!(!restored.runtime.vision);
        assert!(!restored.runtime.embedding_host);
        assert!(!ninfer_plan(&restored, &test_docker()).args.contains(&"--vision".into()));
        preset.runtime.vision = true;
        preset.runtime.embedding_host = true;
        let restored: Preset =
            serde_json::from_str(&serde_json::to_string(&preset).unwrap()).unwrap();
        assert!(ninfer_plan(&restored, &test_docker()).args.contains(&"--vision".into()));
        assert!(ninfer_plan(&restored, &test_docker()).args.contains(&"dflash2".into()));
        assert!(restored.runtime.embedding_host);
    }

    #[test]
    fn ninfer_plan_carries_kv_capacity_and_spec() {
        let dir = std::env::temp_dir().join(format!("inference-host-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = paths_with_model(&dir);

        let mut missing = paths.clone();
        missing.ninfer = Default::default();
        assert!(build(&missing, &preset(32768, "dflash2")).err().unwrap().contains("ninfer_image"));
        let plan = launch(&paths, &preset(32768, "dflash2"), true).unwrap();
        assert!(plan.args.join(" ").contains("-v weights_2:/models:ro team/server:v2 ninfer-serve"));
        assert!(plan.args.contains(&"--rm".into()));
        assert!(!plan.args.contains(&"--name".into()));
        assert!(plan.args.contains(&"--log-driver=none".into()));
        let args = build(&paths, &preset(32768, "dflash2"))
            .unwrap()
            .args
            .join(" ");
        assert!(
            args.contains("--context-capacity 6GiB --memory-headroom 2GiB"),
            "{args}"
        );
        assert!(
            args.contains("--spec dflash2 --draft-tokens 7 --proposal-head optimized"),
            "{args}"
        );

        let args = build(&paths, &preset(0, "dflash2")).unwrap().args.join(" ");
        assert!(args.contains("--context-capacity 6GiB"), "{args}");
        let mut auto = preset(0, "dflash2");
        auto.runtime.context_capacity_gib = Some(0);
        assert!(
            build(&paths, &auto)
                .unwrap()
                .args
                .join(" ")
                .contains("--context-capacity auto")
        );

        let args = build(&paths, &preset(0, "mtp")).unwrap().args.join(" ");
        assert!(
            args.contains("--spec mtp --draft-tokens 3 --proposal-head optimized"),
            "{args}"
        );

        let args = build(&paths, &preset(0, "dflash")).unwrap().args.join(" ");
        assert!(args.contains("--spec dflash --draft-tokens 7 --proposal-head optimized"));
        let args = build(&paths, &preset(0, "none")).unwrap().args.join(" ");
        assert!(!args.contains("--spec"), "{args}");
        assert!(!args.contains("--draft-tokens"), "{args}");

        assert!(build(&paths, &preset(0, "bogus")).is_err());

        std::fs::remove_dir_all(&dir).ok();
    }
}
