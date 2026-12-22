use crate::{
    domain::{INFERNIX, LLAMA_CPP, LaunchPlan, NINFER, Preset, STRATA},
    model_catalog::{GLIMMER_DRAFT, GLIMMER_MODEL, GLIMMER_VISION, fast_mtp_draft, is_fast_mtp_target},
    settings::AppPaths,
};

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
                    if !source.contains("LLM_PANEL_NO_LOGS") {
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
    if !capability.kv_types.contains(&runtime.kv_type) {
        return Err(format!(
            "Unsupported {} KV type: {}",
            runtime.backend, runtime.kv_type
        ));
    }
    let glimmer = runtime.backend == LLAMA_CPP && runtime.model == GLIMMER_MODEL;
    if !capability.spec_options.contains(&runtime.spec) && !(glimmer && runtime.spec == "dflash2") {
        return Err(format!(
            "Unsupported {} spec: {}",
            runtime.backend, runtime.spec
        ));
    }
    if runtime.backend == STRATA {
        return crate::strata::plan(paths, preset);
    }
    let model = paths.model_dir.join(&runtime.model);
    if (!glimmer && model.parent() != Some(paths.model_dir.as_path())) || !model.is_file() {
        return Err(format!("Model is not in {}", paths.model_dir.display()));
    }

    if !crate::model_catalog::accepts(&runtime.backend, &model) {
        return Err(format!("{} cannot start from {}. Select a compatible model in Models.",
            runtime.backend, runtime.model));
    }

    match runtime.backend.as_str() {
        NINFER => {
            paths.ninfer.validate()?;
            Ok(ninfer_plan(preset, &paths.ninfer))
        }
        LLAMA_CPP => llama_plan(paths, preset),
        INFERNIX => infernix_plan(paths, preset),
        id => crate::engines::server_plan(paths, id, &model, preset),
    }
}

fn infernix_plan(paths: &AppPaths, preset: &Preset) -> Result<LaunchPlan, String> {
    let r = &preset.runtime;
    let g = &preset.generation;
    if !paths.infernix_server.is_file() {
        return Err("Infernix executable not found. Set INFERNIX_SERVER or infernix_server in settings.local.toml.".into());
    }
    if r.concurrency == 0 || r.concurrency > 8 {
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
        "--model-id".into(),
        r.model_id.clone(),
        "--max-context".into(),
        r.context.to_string(),
        "--max-concurrency".into(),
        r.concurrency.to_string(),
        "--kv-dtype".into(),
        r.kv_type.clone(),
        "--kv-capacity".into(),
        if r.kv_capacity == 0 {
            "auto".into()
        } else {
            r.kv_capacity.to_string()
        },
        "--default-max-tokens".into(),
        g.max_tokens.to_string(),
        "--temperature".into(),
        g.temperature.to_string(),
        "--top-k".into(),
        g.top_k.to_string(),
        "--top-p".into(),
        g.top_p.to_string(),
        "--min-p".into(),
        g.min_p.to_string(),
        "--presence-penalty".into(),
        g.presence_penalty.to_string(),
        "--frequency-penalty".into(),
        g.frequency_penalty.to_string(),
        "--cors".into(),
    ];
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
    let generation = &preset.generation;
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
        "--model-id".into(),
        runtime.model_id.clone(),
        "--max-context".into(),
        runtime.context.to_string(),
        "--max-concurrency".into(),
        runtime.concurrency.to_string(),
        "--context-capacity".into(),
        match runtime.context_capacity_gib.unwrap_or(6) {
            0 => "auto".into(),
            value => format!("{value}GiB"),
        },
        "--memory-headroom".into(),
        "2GiB".into(),
        "--kv-dtype".into(),
        runtime.kv_type.clone(),
    ];
    if runtime.vision {
        args.push("--vision".into());
    }
    match runtime.spec.as_str() {
        "mtp" => args.extend([
            "--spec".into(),
            "mtp".into(),
            "--draft-tokens".into(),
            "3".into(),
            "--proposal-head".into(),
            "optimized".into(),
        ]),
        "dflash" => args.extend([
            "--spec".into(),
            "dflash".into(),
            "--draft-tokens".into(),
            "7".into(),
            "--proposal-head".into(),
            "optimized".into(),
        ]),
        "dflash2" => args.extend([
            "--spec".into(),
            "dflash2".into(),
            "--draft-tokens".into(),
            "7".into(),
            "--proposal-head".into(),
            "optimized".into(),
        ]),
        _ => {}
    }
    args.extend([
        "--max-tokens".into(),
        generation.max_tokens.to_string(),
        "--temperature".into(),
        generation.temperature.to_string(),
        "--top-k".into(),
        generation.top_k.to_string(),
        "--top-p".into(),
        generation.top_p.to_string(),
        "--min-p".into(),
        generation.min_p.to_string(),
        "--presence-penalty".into(),
        generation.presence_penalty.to_string(),
        "--frequency-penalty".into(),
        generation.frequency_penalty.to_string(),
        "--cors".into(),
    ]);
    LaunchPlan {
        program: "docker".into(),
        args,
        requires_restart: true,
        working_dir: None,
    }
}

fn llama_plan(paths: &AppPaths, preset: &Preset) -> Result<LaunchPlan, String> {
    let runtime = &preset.runtime;
    let fast_mtp = is_fast_mtp_target(&runtime.model);
    let program = if fast_mtp {
        &paths.fast_mtp_server
    } else {
        &paths.llama_server
    };
    if program.as_os_str().is_empty() {
        let variable = if fast_mtp {
            "FAST_MTP_SERVER"
        } else {
            "LLAMA_SERVER"
        };
        let key = if fast_mtp {
            "fast_mtp_server"
        } else {
            "llama_server"
        };
        return Err(format!(
            "llama-server is not configured. Set the {variable} environment variable or {key} in settings.local.toml."
        ));
    }
    if !program.is_file() {
        return Err(format!(
            "Server executable not found: {}",
            program.display()
        ));
    }
    let mut plan = crate::engines::cli(LLAMA_CPP)?
        .plan(&paths.model_dir.join(&runtime.model), preset, program)?;
    let args = &mut plan.args;
    if runtime.model == GLIMMER_MODEL {
        if runtime.vision {
            let projector = paths.model_dir.join(GLIMMER_VISION);
            if !projector.is_file() {
                return Err(format!("Glimmer projector missing: {}", projector.display()));
            }
            args.extend([
                "--mmproj".into(),
                projector.display().to_string(),
                "--image-max-tokens".into(),
                "4096".into(),
            ]);
        } else {
            args.push("--no-mmproj".into());
        }
        if runtime.spec == "dflash2" {
            let draft = paths.model_dir.join(GLIMMER_DRAFT);
            if !draft.is_file() {
                return Err(format!("Glimmer draft missing: {}", draft.display()));
            }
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
        }
    }
    if fast_mtp {
        let draft = paths.model_dir.join(fast_mtp_draft());
        if !draft.is_file() {
            return Err(format!("FastMTP draft not found: {}", draft.display()));
        }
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
        const CHILD: &str = "LLM_PANEL_TEST_ENGINE_CHILD";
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
            let mut docker = restored;
            docker.runtime.backend = "DockerGGUF".into();
            let plan = launch(&paths, &docker, true).unwrap();
            assert_eq!(plan.program, "docker");
            assert_eq!(plan.args[1], "--log-driver=none");
            assert!(plan.args.contains(&"--pull=never".into()));
            assert!(plan.args.contains(&"127.0.0.1:8080:8080".into()));
            assert!(plan.args.contains(&"--gpus".into()));
            assert!(plan.args.contains(&format!("type=bind,source={},target=/models/my model.GGUF,readonly",dir.join("my model.GGUF").display())));
            assert!(plan.args.windows(3).any(|w| w == ["local/llama-server:latest","--model","/models/my model.GGUF"]));
            return;
        }
        let dir = env::temp_dir().join(format!("panel engine test {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let definitions = dir.join("definitions");
        fs::create_dir(&definitions).unwrap();
        fs::write(definitions.join("ok.json"), include_str!("../../examples/engines/example.json")).unwrap();
        fs::write(definitions.join("docker.json"), include_str!("../../examples/engines/docker.json")).unwrap();
        fs::write(definitions.join("broken.json"), "{").unwrap();
        fs::write(dir.join("fake.exe"), "").unwrap();
        fs::write(dir.join("my model.GGUF"), "").unwrap();
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "command_builder::tests::local_engine_round_trip"])
            .env(CHILD, &dir)
            .env("LLM_ENGINE_DIR", &definitions)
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
                "{repeatPenalty}","{alias}","a literal with spaces"]
        }"#).unwrap();
        let model = Path::new("my model.GGUF");
        let plan = cli.plan(model, &p, Path::new("server.exe")).unwrap();
        assert_eq!(plan.args, [
            "serve", "my model.GGUF", "local & {model}", "4096", "12288",
            "3", "int8", "draft", "32768", "0.7", "20", "0.95", "0", "-0.5",
            "0.25", "1.2", "local & {model}", "a literal with spaces"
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
    fn saved_models_follow_discovery_rules() {
        let dir = std::env::temp_dir().join(format!("model-rules-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let paths = paths_with_model(&dir);
        std::fs::write(&paths.infernix_server, b"").unwrap();
        let mut p = preset(0, "none");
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
    fn infernix_launch_uses_native_server_and_release_flags() {
        let dir = std::env::temp_dir().join(format!("infernix-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = paths_with_model(&dir);
        std::fs::write(&paths.infernix_server, b"").unwrap();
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
        preset.runtime.kv_capacity = 32768;
        assert!(build(&paths, &preset).unwrap_err().contains("must be at least"));
        std::fs::remove_file(&paths.infernix_server).unwrap();
        std::fs::remove_file(dir.join("qwen3_8_27b.ninfer")).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn glimmer_bundle_only_exposes_target_and_respects_optional_files() {
        let dir = std::env::temp_dir().join(format!("glimmer-panel-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(GLIMMER_MODEL).parent().unwrap()).unwrap();
        let paths = paths_with_model(&dir);
        for path in [paths.llama_server.clone(), dir.join(GLIMMER_MODEL), dir.join(GLIMMER_DRAFT), dir.join(GLIMMER_VISION)] {
            std::fs::write(path, b"").unwrap();
        }
        let catalog = crate::model_catalog::discover(&dir).unwrap();
        assert_eq!(catalog[LLAMA_CPP].len(), 1);
        let mut config = preset(0, "none");
        config.runtime = catalog[LLAMA_CPP][0].runtime_defaults.clone().unwrap();
        let plan = build(&paths, &config).unwrap();
        assert!(plan.args.windows(2).any(|p| p == ["--spec-type", "draft-dflash2"]));
        assert!(plan.args.contains(&"--mmproj".into()));
        std::fs::remove_file(dir.join(GLIMMER_DRAFT)).unwrap();
        assert!(build(&paths, &config).is_err());
        config.runtime.spec = "none".into();
        config.runtime.vision = false;
        let args = build(&paths, &config).unwrap().args;
        assert!(args.contains(&"--no-mmproj".into()));
        assert!(!args.contains(&"--model-draft".into()));
        config.runtime.model = format!("./{GLIMMER_MODEL}");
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
                context_capacity_gib: None,
                spec: spec.into(),
                vision: false,
                embedding_host: false,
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
        let dir = std::env::temp_dir().join(format!("llm-panel-test-{}", std::process::id()));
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

        let args = build(&paths, &preset(0, "none")).unwrap().args.join(" ");
        assert!(!args.contains("--spec"), "{args}");
        assert!(!args.contains("--draft-tokens"), "{args}");

        assert!(build(&paths, &preset(0, "bogus")).is_err());

        std::fs::remove_dir_all(&dir).ok();
    }
}
