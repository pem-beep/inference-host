//! Preview the actual argument vector without opening a model, probing an
//! executable, reading machine settings or contacting Docker.
use super::{Engine, registry::Registry};
use crate::domain::{GenerationSettings, LaunchPlan, Preset, RuntimeSettings};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: usize = 256 * 1024;

#[derive(Serialize)]
pub(crate) struct Preview {
    pub id: String,
    pub(super) engine: Engine,
    plan: LaunchPlan,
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
        warnings,
    })
}

/// Standalone checks are reproducible on machines with different local engines.
pub fn check_engine(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err(format!("Choose a JSON file: {}", path.display()));
    }
    let mut source = String::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_string(&mut source))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let sample = preview(&Registry::builtins(), &source)?;
    serde_json::to_string_pretty(&sample).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
