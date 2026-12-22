use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NinferDocker {
    pub image: String,
    pub volume: String,
    pub helper_image: String,
}

impl NinferDocker {
    pub fn validate(&self) -> Result<(), String> {
        use crate::engines::docker::validate_image;
        if validate_image(&self.image).is_err() || validate_image(&self.helper_image).is_err()
            || !self.volume.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !self.volume.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        {
            return Err("Set ninfer_image, ninfer_volume and ninfer_helper_image in settings.local.toml and restart Inference Host. Use local image references and a named Docker volume.".into());
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct AppPaths {
    pub servers: std::collections::BTreeMap<String, PathBuf>,
    pub ninfer: NinferDocker,
    pub model_dir: PathBuf,
    pub data_dir: PathBuf,
    pub llama_server: PathBuf,
    pub fast_mtp_server: PathBuf,
    pub infernix_server: PathBuf,
    pub strata_dir: PathBuf,
    pub pi_models: PathBuf,
    pub hermes_config: PathBuf,
    pub deepseek_config: PathBuf,
    pub runtime_state: PathBuf,
}

#[derive(Default)]
struct FileSettings {
    ninfer: NinferDocker,
    servers: std::collections::BTreeMap<String, PathBuf>,
    model_dir: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    llama_server: Option<PathBuf>,
    fast_mtp_server: Option<PathBuf>,
    infernix_server: Option<PathBuf>,
    strata_dir: Option<PathBuf>,
    pi_models: Option<PathBuf>,
    hermes_config: Option<PathBuf>,
    deepseek_config: Option<PathBuf>,
}

#[cfg(target_os = "linux")]
pub(crate) fn linux_config() -> Option<PathBuf> {
    dirs::config_dir().map(|base| base.join("inference-host/settings.local.toml"))
}

/// Machine settings. Precedence, highest first:
///
/// 1. Environment variables: LLM_MODEL_DIR, LLM_CONTROL_DATA_DIR,
///    LLAMA_SERVER, FAST_MTP_SERVER, INFERNIX_SERVER, PI_MODELS_FILE, HERMES_CONFIG_FILE,
///    DEEPSEEK_CONFIG_FILE, and engine-specific *_SERVER variables.
///    LLM_CONTROL_SETTINGS names an explicit settings file.
/// 2. settings.local.toml (Linux uses the user config directory by default)
/// 3. settings.toml (committed, neutral defaults)
///
/// Windows looks in the working directory and beside the executable. A parent
/// directory must never implicitly select an engine or client settings.
/// Relative values resolve against the directory of the settings file that
/// provided them. Only `key = "value"` string lines are parsed; comments (#)
/// and blank lines are ignored.
fn read_settings() -> FileSettings {
    let mut file = FileSettings::default();

    let names: Vec<String> = match env::var("LLM_CONTROL_SETTINGS") {
        Ok(explicit) => vec![explicit],
        #[cfg(target_os = "linux")]
        Err(_) => linux_config().and_then(|p| p.into_os_string().into_string().ok()).into_iter().collect(),
        #[cfg(not(target_os = "linux"))]
        Err(_) => vec!["settings.toml".into(), "settings.local.toml".into()],
    };
    for name in &names {
        let Some(path) = find_settings_file(name) else {
            continue;
        };
        let base = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        parse(&text, &mut file, &base);
    }

    file
}

impl AppPaths {
    pub fn server_path(&self, variable: &str) -> Option<PathBuf> {
        env::var_os(variable)
            .map(PathBuf::from)
            .or_else(|| self.servers.get(variable).cloned())
    }
}

pub fn load() -> AppPaths {
    let file = read_settings();
    #[cfg(not(target_os = "linux"))]
    let home = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
        .unwrap_or_default();
    #[cfg(not(target_os = "linux"))]
    let (models, data) = (home.join("models"), home.join("data/llm-control-panel"));
    #[cfg(target_os = "linux")]
    let (models, data) = {
        let data = dirs::data_local_dir().unwrap_or_default().join("inference-host");
        (data.join("models"), data)
    };
    let model_dir = env_path("LLM_MODEL_DIR", file.model_dir, Some(models));
    let data_dir = env_path("LLM_CONTROL_DATA_DIR", file.data_dir, Some(data));
    AppPaths {
        servers: file.servers,
        ninfer: file.ninfer,
        model_dir,
        data_dir: data_dir.clone(),
        llama_server: env_path("LLAMA_SERVER", file.llama_server, None),
        fast_mtp_server: env_path("FAST_MTP_SERVER", file.fast_mtp_server, None),
        strata_dir: env_path("STRATA_DIR", file.strata_dir, None),
        infernix_server: env_path("INFERNIX_SERVER", file.infernix_server, None),
        pi_models: env_path("PI_MODELS_FILE", file.pi_models, None),
        hermes_config: env_path("HERMES_CONFIG_FILE", file.hermes_config, None),
        deepseek_config: env_path("DEEPSEEK_CONFIG_FILE", file.deepseek_config, None),
        runtime_state: data_dir.join("runtime.json"),
    }
}

fn settings_candidates(name: &str, cwd: &Path, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = vec![cwd.join(name)];
    if let Some(dir) = exe_dir {
        candidates.push(dir.join(name));
    }
    candidates
}

pub(crate) fn find_settings_file(name: &str) -> Option<PathBuf> {
    let cwd = env::current_dir().ok()?;
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()));
    settings_candidates(name, &cwd, exe_dir.as_deref())
        .into_iter()
        .find(|path| path.is_file())
}

// Quoted paths can contain #. Preserve the comment suffix for local setup edits.
pub(crate) fn assignment(line: &str) -> Option<(&str, &str, &str)> {
    let (key, raw) = line.trim_start_matches('\u{feff}').split_once('=')?;
    if key.trim_start().starts_with('#') {
        return None;
    }
    let value = raw.trim_start();
    let (value, suffix) = if let Some(quote @ ('"' | '\'')) = value.chars().next() {
        value[1..].split_once(quote)?
    } else if let Some((head, _)) = value.split_once(" #") {
        (head, &value[head.len()..])
    } else {
        (value.trim_end(), "")
    };
    Some((key.trim(), value, suffix))
}

fn parse(text: &str, out: &mut FileSettings, base: &Path) {
    for line in text.lines() {
        let Some((key, value, _)) = assignment(line) else {
            continue;
        };
        if value.is_empty() {
            continue;
        }
        let path = PathBuf::from(value);
        let path = if path.is_absolute() {
            path
        } else {
            base.join(path)
        };
        if key.ends_with("_server") {
            out.servers.insert(key.to_ascii_uppercase(), path.clone());
        }
        match key {
            "ninfer_image" => out.ninfer.image = value.into(),
            "ninfer_volume" => out.ninfer.volume = value.into(),
            "ninfer_helper_image" => out.ninfer.helper_image = value.into(),
            "model_dir" => out.model_dir = Some(path),
            "data_dir" => out.data_dir = Some(path),
            "llama_server" => out.llama_server = Some(path),
            "fast_mtp_server" => out.fast_mtp_server = Some(path),
            "strata_dir" => out.strata_dir = Some(path),
            "infernix_server" => out.infernix_server = Some(path),
            "pi_models" => out.pi_models = Some(path),
            "hermes_config" => out.hermes_config = Some(path),
            "deepseek_config" => out.deepseek_config = Some(path),
            _ => {}
        }
    }
}

fn env_path(var: &str, file: Option<PathBuf>, fallback: Option<PathBuf>) -> PathBuf {
    env::var_os(var)
        .map(PathBuf::from)
        .or(file)
        .or(fallback)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values_and_skips_comments_and_blanks() {
        let mut out = FileSettings::default();
        let base = Path::new("/opt");
        parse(
            "\n# a comment\nmodel_dir = \"models\"\n\n   \n  data_dir = 'data/panel'  \nunknown_key = \"x\"\n",
            &mut out,
            base,
        );
        assert_eq!(out.model_dir, Some(PathBuf::from("/opt/models")));
        assert_eq!(out.data_dir, Some(PathBuf::from("/opt/data/panel")));
        assert_eq!(out.llama_server, None);
        assert_eq!(out.pi_models, None);
    }

    #[test]
    fn docker_references_are_not_paths_or_command_options() {
        let mut file = FileSettings::default();
        assert!(file.ninfer.validate().is_err());
        parse(r#"ninfer_image = "registry:5000/team/server:v2"
ninfer_volume = "weights_2"
ninfer_helper_image = "tools:python""#, &mut file, Path::new("/opt"));
        let mut config = file.ninfer;
        config.validate().unwrap();
        assert_eq!(config.image, "registry:5000/team/server:v2");
        for value in ["", "-v", "foo:/host", "a,b", "../weights", "a b"] {
            config.volume = value.into();
            assert!(config.validate().is_err());
        }
        config.volume = "weights".into();
        config.helper_image = "--privileged".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn absolute_paths_are_not_rebased() {
        let mut out = FileSettings::default();
        let path = if cfg!(windows) { "D:/Models" } else { "/opt/models" };
        parse(&format!("model_dir = '{path}'"), &mut out, Path::new("/other"));
        assert_eq!(out.model_dir, Some(PathBuf::from(path)));
    }

    #[test]
    fn candidates_are_limited_to_cwd_and_exe_dir() {
        let release = Path::new("/repo/build/app/release");
        let candidates =
            settings_candidates("settings.toml", Path::new("/elsewhere"), Some(release));
        assert_eq!(candidates[0], PathBuf::from("/elsewhere/settings.toml"));
        assert_eq!(
            candidates[1],
            PathBuf::from("/repo/build/app/release/settings.toml")
        );
        assert_eq!(candidates.len(), 2);
        assert_eq!(
            settings_candidates("settings.toml", Path::new("/elsewhere"), None).len(),
            1
        );
    }

    #[test]
    fn custom_server_paths_resolve_relative_to_settings() {
        let mut file = FileSettings::default();
        parse(
            "example_server = \"bin/server.exe\"",
            &mut file,
            Path::new("panel"),
        );
        assert_eq!(
            file.servers["EXAMPLE_SERVER"],
            PathBuf::from("panel/bin/server.exe")
        );
    }

    #[test]
    fn inline_comments_do_not_become_paths() {
        let mut file = FileSettings::default();
        parse("\u{feff}model_dir = \"my#models\" # local\n# ignored_server = foo\n", &mut file, Path::new("base"));
        assert_eq!(file.model_dir, Some(PathBuf::from("base/my#models")));
        assert!(file.servers.is_empty());
    }

    #[test]
    fn empty_values_are_ignored() {
        let mut out = FileSettings::default();
        parse("llama_server = \"\"\n", &mut out, Path::new("/opt"));
        assert_eq!(out.llama_server, None);
    }

    #[test]
    fn later_file_overrides_earlier() {
        let mut out = FileSettings::default();
        parse("model_dir = \"a\"\n", &mut out, Path::new("/t"));
        parse("model_dir = \"b\"\n", &mut out, Path::new("/l"));
        assert_eq!(out.model_dir, Some(PathBuf::from("/l/b")));
    }
}
