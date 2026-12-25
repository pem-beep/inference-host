use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use serde_json::{Value, json};

use crate::{
    domain::{LaunchPlan, ModelInfo, Preset, RuntimeSettings, STRATA},
    settings::AppPaths,
};

fn config_path(dir: &Path, file: &str) -> Result<PathBuf, String> {
    let path = Path::new(file);
    if path.components().count() != 1
        || !matches!(path.components().next(), Some(Component::Normal(_)))
        || !file.starts_with("strata-")
        || !file.ends_with(".json")
    {
        return Err(
            "Select a prepared strata-*.json configuration from the Strata directory".into(),
        );
    }
    Ok(dir.join(path))
}

fn read_config(dir: &Path, file: &str) -> Result<Value, String> {
    let path = config_path(dir, file)?;
    let text =
        fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let cfg: Value =
        serde_json::from_str(&text).map_err(|e| format!("Invalid {}: {e}", path.display()))?;
    if !cfg["exe"].is_string()
        || !cfg["tokenizer"].is_string()
        || !cfg["model_name"].is_string()
        || cfg["args"]
            .as_array()
            .is_none_or(|args| args.iter().any(|a| !a.is_string()))
    {
        return Err(format!(
            "{} is not a prepared Strata engine configuration",
            path.display()
        ));
    }
    Ok(cfg)
}

fn arg<'a>(cfg: &'a Value, flag: &str) -> Option<&'a str> {
    cfg["args"]
        .as_array()?
        .windows(2)
        .find(|p| p[0].as_str() == Some(flag))?[1]
        .as_str()
}

pub fn discover(dir: &Path) -> Result<Vec<ModelInfo>, String> {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut models = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if !file.starts_with("strata-") || !file.ends_with(".json") || !entry.path().is_file() {
            continue;
        }
        let Ok(cfg) = read_config(dir, &file) else {
            continue;
        };
        let id = cfg["model_name"].as_str().unwrap().to_owned();
        let low_ram = cfg["args"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| matches!(a.as_str(), Some("--resident-experts" | "--mmap-experts")));
        models.push(ModelInfo {
            size_bytes: None,
            file: file.clone(),
            id: id.clone(),
            label: format!("{} [{}]", id, if low_ram { "Low RAM" } else { "Full RAM" }),
            backend: STRATA.into(),
            acceleration: None,
            can_select_drafter: None,
            draft_present: None,
            projector_present: None,
            runtime_defaults: Some(RuntimeSettings {
                backend: STRATA.into(),
                model: file,
                model_id: id,
                context: arg(&cfg, "--max-context")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(32768),
                concurrency: 1,
                kv_type: arg(&cfg, "--kv").unwrap_or("int8").into(),
                kv_capacity: 0,
                kv_pool: None,
                context_capacity_gib: None,
                spec: "mtp4".into(),
                vision: false,
                embedding_host: false,
                generation_overrides: Vec::new(),
                controls: Default::default(),
            }),
        });
    }
    models.sort_by(|a, b| a.file.cmp(&b.file));
    // Full-RAM configurations appear first; the user's selected mode remains in presets.
    models.sort_by_key(|m| m.label.ends_with("[Low RAM]"));
    Ok(models)
}

fn python(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join(".venv/Scripts/python.exe")
    } else {
        dir.join(".venv/bin/python")
    }
}

pub fn plan(paths: &AppPaths, preset: &Preset) -> Result<LaunchPlan, String> {
    let runtime = &preset.runtime;
    if runtime.concurrency != 1 || runtime.vision || runtime.kv_capacity != 0 {
        return Err("Strata supports one text request at a time; use one slot, text only, and automatic KV capacity".into());
    }
    if runtime.context == 0 {
        return Err("Strata context must be greater than zero".into());
    }
    if !paths.strata_dir.is_dir() {
        return Err("Choose a prepared Strata directory in Local setup.".into());
    }
    let cfg = read_config(&paths.strata_dir, &runtime.model)?;
    if cfg["model_name"].as_str() != Some(&runtime.model_id) {
        return Err("Strata model ID does not match the selected configuration; select the configuration again".into());
    }
    let py = python(&paths.strata_dir);
    if !crate::platform::valid_executable(&py) {
        return Err(format!(
            "Strata Python environment is missing: {}",
            py.display()
        ));
    }
    let cwd = cfg["cwd"]
        .as_str()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| paths.strata_dir.clone());
    for key in ["exe", "tokenizer"] {
        let value = cfg[key].as_str().unwrap();
        let path = cwd.join(value);
        let present = if key == "exe" { crate::platform::valid_executable(&path) } else { path.exists() };
        if value.trim().is_empty() || !present {
            return Err(format!(
                "Strata {key} is missing: {}",
                path.display()
            ));
        }
    }
    for flag in ["--pack", "--native", "--ple-gguf", "--mtp"] {
        let value =
            arg(&cfg, flag).ok_or_else(|| format!("Strata configuration is missing {flag}"))?;
        if value.trim().is_empty() || !cwd.join(value).exists() {
            return Err(format!(
                "Strata {flag} path is missing: {}",
                cwd.join(value).display()
            ));
        }
    }
    Ok(LaunchPlan {
        program: py.display().to_string(),
        args: vec![
            "-u".into(),
            "-m".into(),
            "serve.server".into(),
            "--engine".into(),
            "strata".into(),
            "--config".into(),
            paths
                .data_dir
                .join("strata-runtime.json")
                .display()
                .to_string(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            "8080".into(),
        ],
        working_dir: Some(paths.strata_dir.display().to_string()),
        requires_restart: true,
    })
}

fn replace_arg(cfg: &mut Value, flag: &str, value: String) {
    let args = cfg["args"].as_array_mut().unwrap();
    if let Some(i) = args.iter().position(|a| a.as_str() == Some(flag)) {
        if i + 1 < args.len() {
            args[i + 1] = value.into();
            return;
        }
    }
    args.extend([Value::String(flag.into()), Value::String(value)]);
}

pub fn prepare(paths: &AppPaths, preset: &Preset) -> Result<(), String> {
    plan(paths, preset)?;
    let mut cfg = read_config(&paths.strata_dir, &preset.runtime.model)?;
    let cwd = cfg["cwd"]
        .as_str()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| paths.strata_dir.clone());
    cfg["cwd"] = cwd.display().to_string().into();
    cfg["tokenizer"] = cwd
        .join(cfg["tokenizer"].as_str().unwrap())
        .display()
        .to_string()
        .into();
    cfg["host"] = "127.0.0.1".into();
    cfg["port"] = 8080.into();
    // Do not create a second, persistent copy of engine diagnostics.
    cfg["log"] = if cfg!(windows) { "NUL" } else { "/dev/null" }.into();
    // Only the desktop app's known origins are permitted for API access.
    cfg["cors_origins"] = json!([
        "http://tauri.localhost",
        "https://tauri.localhost",
        "tauri://localhost",
        "http://localhost:1420"
    ]);
    cfg["trusted_origins"] = cfg["cors_origins"].clone();
    replace_arg(
        &mut cfg,
        "--max-context",
        preset.runtime.context.to_string(),
    );
    replace_arg(&mut cfg, "--kv", preset.runtime.kv_type.clone());
    replace_arg(&mut cfg, "--spec", "4".into());
    cfg["sampling"] = sampling_defaults(&preset.generation);
    fs::create_dir_all(&paths.data_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    fs::write(paths.data_dir.join("strata-runtime.json"), text).map_err(|e| e.to_string())
}

fn sampling_defaults(g: &crate::domain::GenerationSettings) -> Value {
    let fields = crate::engines::registry()[STRATA].sampling_config.as_ref().expect("Strata bindings");
    let values = json!(g);
    let mut sampling = json!({});
    for (field, key) in fields {
        sampling[key] = values[field].clone();
    }
    sampling
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bound_generation_values_reach_the_server_configuration() {
        let settings = crate::domain::GenerationSettings {
            temperature: 0.5, top_k: 37, top_p: 0.875, min_p: 0.125,
            presence_penalty: 0.25, frequency_penalty: 0.75, repeat_penalty: 1.25,
            max_tokens: 512, reasoning_effort: "high".into(),
        };
        assert_eq!(sampling_defaults(&settings), json!({
            "temperature": 0.5, "top_k": 37, "top_p": 0.875, "min_p": 0.125,
            "presence_penalty": 0.25, "frequency_penalty": 0.75, "repetition_penalty": 1.25,
        }));
    }

    #[test]
    fn configuration_selection_cannot_escape_strata_directory() {
        let dir = Path::new("/strata");
        assert!(config_path(dir, "strata-orca.json").is_ok());
        for file in [
            "../strata-orca.json",
            "/strata-orca.json",
            "strata-../outside.json",
            "model.gguf",
        ] {
            assert!(config_path(dir, file).is_err(), "{file}");
        }
    }
    #[test]
    fn config_discovery_distinguishes_memory_modes_and_ignores_unprepared_files() {
        let dir = std::env::temp_dir().join(format!("strata-discovery-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut cfg = json!({"exe":"strata.exe", "tokenizer":"pack/tokenizer", "model_name":"orca", "args":["--max-context","32768","--kv","int8"]});
        fs::write(dir.join("strata-orca.json"), cfg.to_string()).unwrap();
        cfg["args"]
            .as_array_mut()
            .unwrap()
            .push("--resident-experts".into());
        fs::write(dir.join("strata-orca-lowram.json"), cfg.to_string()).unwrap();
        fs::write(dir.join("strata-broken.json"), "{}").unwrap();
        let models = discover(&dir).unwrap();
        assert_eq!(models.len(), 2);
        assert!(models[0].label.ends_with("[Full RAM]"));
        assert!(models[1].label.ends_with("[Low RAM]"));
        assert_eq!(models[0].runtime_defaults.as_ref().unwrap().context, 32768);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn setting_context_preserves_native_shard_and_memory_mode() {
        let mut cfg = json!({"args":["--native","shard-1.gguf","--resident-experts","--max-context","32768"]});
        replace_arg(&mut cfg, "--max-context", "8192".into());
        replace_arg(&mut cfg, "--kv", "q4_0".into());
        assert_eq!(arg(&cfg, "--native"), Some("shard-1.gguf"));
        assert_eq!(arg(&cfg, "--max-context"), Some("8192"));
        assert!(
            cfg["args"]
                .as_array()
                .unwrap()
                .contains(&json!("--resident-experts"))
        );
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpStream,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    fn request(method: &str, path: &str, body: &str) -> Result<String, String> {
        let mut stream = TcpStream::connect("127.0.0.1:8080").map_err(|e| e.to_string())?;
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        write!(stream, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nOrigin: http://tauri.localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).map_err(|e| e.to_string())?;
        let mut reply = String::new();
        stream
            .read_to_string(&mut reply)
            .map_err(|e| e.to_string())?;
        Ok(reply)
    }

    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                if let Ok(process) = crate::platform::NativeProcess::capture(self.0.id(), String::new()) {
                    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                    let _ = rt.block_on(process.stop());
                }
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }

    #[test]
    #[ignore = "loads the prepared local Orca model and uses port 8080"]
    fn local_strata_start_response_and_stop() {
        assert!(
            TcpStream::connect("127.0.0.1:8080").is_err(),
            "Stop the current server before this test"
        );
        let paths = crate::settings::load();
        let model = discover(&paths.strata_dir)
            .unwrap()
            .into_iter()
            .find(|m| m.label.ends_with("[Full RAM]"))
            .expect("Prepared full-RAM Strata config");
        let preset = Preset {
            schema_version: 1,
            name: "Strata lifecycle check".into(),
            runtime: model.runtime_defaults.unwrap(),
            generation: crate::domain::GenerationSettings {
                max_tokens: 128,
                temperature: 0.0,
                top_k: 20,
                top_p: 0.95,
                min_p: 0.0,
                presence_penalty: 0.0,
                frequency_penalty: 0.0,
                repeat_penalty: 1.0,
                reasoning_effort: "high".into(),
            },
        };
        let plan = crate::command_builder::build(&paths, &preset).unwrap();
        prepare(&paths, &preset).unwrap();
        let mut command = Command::new(&plan.program);
        #[cfg(target_os = "linux")]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command
            .args(&plan.args)
            .current_dir(plan.working_dir.as_ref().unwrap())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut server = Server(command.spawn().unwrap());
        let started = Instant::now();
        loop {
            assert!(
                server.0.try_wait().unwrap().is_none(),
                "Strata exited before becoming ready"
            );
            if let Ok(health) = request("GET", "/health", "") {
                if health.contains("\"loaded\": true") {
                    break;
                }
            }
            assert!(
                started.elapsed() < Duration::from_secs(180),
                "Startup exceeded 180 seconds"
            );
            std::thread::sleep(Duration::from_secs(1));
        }
        let body = json!({"model":preset.runtime.model_id, "messages":[{"role":"user","content":"What is 17 + 25? Answer with just the number."}], "max_tokens":32, "temperature":0, "reasoning_effort":"none"}).to_string();
        let reply = request("POST", "/v1/chat/completions", &body).unwrap();
        assert!(
            reply.starts_with("HTTP/1.1 200") || reply.starts_with("HTTP/1.0 200"),
            "{reply}"
        );
        assert!(
            reply.contains("Access-Control-Allow-Origin: http://tauri.localhost"),
            "{reply}"
        );
        let data: Value = serde_json::from_str(reply.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(
            data["choices"][0]["message"]["content"]
                .as_str()
                .unwrap()
                .trim(),
            "42"
        );
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let owner = crate::platform::NativeProcess::capture(server.0.id(), plan.program).unwrap();
        rt.block_on(owner.stop()).unwrap();
        server.0.wait().unwrap();
        for _ in 0..20 {
            if TcpStream::connect("127.0.0.1:8080").is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        assert!(
            TcpStream::connect("127.0.0.1:8080").is_err(),
            "Stop must also terminate the engine and release port 8080"
        );
        println!(
            "STRATA LIFECYCLE OK: full-RAM start, loaded health, correct response, desktop CORS, and process-tree stop"
        );
    }
}
