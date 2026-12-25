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
    model_profiles: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    llama_server: Option<PathBuf>,
    fast_mtp_server: Option<PathBuf>,
    infernix_server: Option<PathBuf>,
    strata_dir: Option<PathBuf>,
    pi_models: Option<PathBuf>,
    hermes_config: Option<PathBuf>,
    deepseek_config: Option<PathBuf>,
}

pub(crate) const LOCAL: &str = "settings.local.toml";

// Keep existing launchers working. Reads, imports and setup locks must all
// select the same path, even when both spellings are present.
const PATH_ALIASES: [(&str, &str); 5] = [
    ("INFERENCE_HOST_SETTINGS", "LLM_CONTROL_SETTINGS"),
    ("INFERENCE_HOST_DATA_DIR", "LLM_CONTROL_DATA_DIR"),
    ("INFERENCE_HOST_MODEL_DIR", "LLM_MODEL_DIR"),
    ("INFERENCE_HOST_MODEL_PROFILES", "LLM_MODEL_PROFILES"),
    ("INFERENCE_HOST_ENGINE_DIR", "LLM_ENGINE_DIR"),
];

pub(crate) fn path_override(name: &str) -> Option<PathBuf> {
    // Some shells leave an empty variable behind when clearing an override.
    // Limit this fallback to host paths, leaving client opt-outs intact.
    let value = env::var_os(name);
    if let Some((_, previous)) = PATH_ALIASES.iter().find(|(current, _)| *current == name) {
        return value.filter(|s| !s.is_empty())
            .or_else(|| env::var_os(previous).filter(|s| !s.is_empty()))
            .map(PathBuf::from);
    }
    value.map(PathBuf::from)
}

pub(crate) fn explicit_settings() -> Option<PathBuf> {
    path_override("INFERENCE_HOST_SETTINGS")
}

#[cfg(test)]
pub(crate) fn clear_path_overrides(command: &mut std::process::Command) {
    for (name, previous) in PATH_ALIASES {
        command.env_remove(name).env_remove(previous);
    }
}

pub(crate) fn is_local(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(LOCAL))
}

/// Reading and saving must agree even before a local file exists. A portable
/// app started from another folder must never adopt that folder's settings.
pub(crate) fn settings_path(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return std::path::absolute(path).ok();
    }
    #[cfg(target_os = "linux")]
    return dirs::config_dir().map(|base| base.join("inference-host").join(LOCAL));
    #[cfg(not(target_os = "linux"))]
    env::current_exe().ok().map(|exe| exe.with_file_name(LOCAL))
}

/// Machine settings. Precedence, highest first:
///
/// 1. Environment variables: INFERENCE_HOST_MODEL_DIR, INFERENCE_HOST_DATA_DIR,
///    LLAMA_SERVER, FAST_MTP_SERVER, INFERNIX_SERVER, PI_MODELS_FILE, HERMES_CONFIG_FILE,
///    DEEPSEEK_CONFIG_FILE, and engine-specific *_SERVER variables.
///    INFERENCE_HOST_SETTINGS names an explicit settings file.
/// 2. settings.local.toml (Linux uses the user config directory by default)
/// 3. settings.toml (committed, neutral defaults)
///
/// Relative values resolve against the directory of the settings file that
/// provided them. Only `key = "value"` string lines are parsed; comments (#)
/// and blank lines are ignored.
fn read_settings(explicit: Option<PathBuf>) -> FileSettings {
    let mut file = FileSettings::default();
    let portable = cfg!(windows) && explicit.is_none();
    let Some(path) = settings_path(explicit) else {
        return file;
    };
    let Some(base) = path.parent() else {
        return file;
    };
    // Windows launchers point at settings.local.toml even before the first
    // save. Use the same adjacent template that the setup editor will seed.
    if (portable || (cfg!(windows) && is_local(&path) && !path.exists()))
        && let Ok(text) = fs::read_to_string(base.join("settings.toml"))
    {
        parse(&text, &mut file, base);
    }
    if path.is_file()
        && let Ok(text) = fs::read_to_string(&path)
    {
        parse(&text, &mut file, base);
    }
    // Keep checkout data beside the checkout's local file even with an
    // external Cargo target directory.
    #[cfg(not(target_os = "linux"))]
    if is_local(&path) {
        file.data_dir.get_or_insert_with(|| base.join("data/inference-host"));
    }
    file
}

pub(crate) fn model_profiles_path() -> Option<PathBuf> {
    path_override("INFERENCE_HOST_MODEL_PROFILES")
        .or_else(|| read_settings(explicit_settings()).model_profiles)
}

impl AppPaths {
    pub fn server_path(&self, variable: &str) -> Option<PathBuf> {
        env::var_os(variable)
            .map(PathBuf::from)
            .or_else(|| self.servers.get(variable).cloned())
    }
}

pub fn load() -> AppPaths {
    let file = read_settings(explicit_settings());
    #[cfg(not(target_os = "linux"))]
    let home = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
        .unwrap_or_default();
    #[cfg(not(target_os = "linux"))]
    let (models, data) = (home.join("models"), home.join("data/inference-host"));
    #[cfg(target_os = "linux")]
    let (models, data) = {
        let data = dirs::data_local_dir().unwrap_or_default().join("inference-host");
        (data.join("models"), data)
    };
    let model_dir = env_path("INFERENCE_HOST_MODEL_DIR", file.model_dir, Some(models));
    let data_dir = env_path("INFERENCE_HOST_DATA_DIR", file.data_dir, Some(data));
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
            "model_profiles" => out.model_profiles = Some(path),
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
    path_override(var)
        .or(file)
        .or(fallback)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_path_precedence() {
        const CHILD: &str = "IH_TEST_PATH_ROOT";
        if let Some(root) = env::var_os(CHILD) {
            let root = PathBuf::from(root);
            let paths = load();
            assert_eq!(paths.model_dir, root.join("models"));
            assert_eq!(paths.data_dir, root.join("data"));
            assert_eq!(model_profiles_path(), Some(root.join("profiles.json")));
            assert_eq!(explicit_settings(), Some(root.join(LOCAL)));
            assert_eq!(crate::engines::installed_ids(), ["DockerGGUF"]);
            assert_eq!(paths.llama_server, root.join("server"));
            assert!(crate::setup::locked_keys().iter().any(|key| key == "INFERENCE_HOST_MODEL_DIR"));
            assert!(crate::engines::registry().contains_key("Example"));
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(LOCAL), "llama_server = \"server\"").unwrap();
        fs::create_dir(root.join("engines")).unwrap();
        fs::write(
            root.join("engines/example.json"),
            include_str!("../../examples/engines/example.json"),
        ).unwrap();
        let docker = include_str!("../../examples/engines/docker.json");
        fs::write(
            root.join("installed-engines.local.json"),
            format!(r#"{{"DockerGGUF":{docker}}}"#),
        ).unwrap();
        for use_current in [false, true] {
            let mut child = std::process::Command::new(env::current_exe().unwrap());
            clear_path_overrides(&mut child);
            child.args(["--exact", "settings::tests::host_path_precedence"])
                .env(CHILD, root)
                .env_remove("LLAMA_SERVER");
            let files = [LOCAL, "data", "models", "profiles.json", "engines"];
            for ((current, previous), file) in PATH_ALIASES.iter().zip(files) {
                if use_current {
                    child.env(previous, root.join("unused")).env(current, root.join(file));
                } else {
                    child.env(current, "").env(previous, root.join(file));
                }
            }
            let output = child.output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
        }
    }

    #[test]
    fn parses_values_and_skips_comments_and_blanks() {
        let mut out = FileSettings::default();
        let base = Path::new("/opt");
        parse(
            "\n# a comment\nmodel_dir = \"models\"\n\n   \n  data_dir = 'data/inference-host'  \nunknown_key = \"x\"\n",
            &mut out,
            base,
        );
        assert_eq!(out.model_dir, Some(PathBuf::from("/opt/models")));
        assert!(out.model_profiles.is_none());
        parse("model_profiles = 'profiles.json'", &mut out, base);
        assert_eq!(out.model_profiles, Some(base.join("profiles.json")));
        assert_eq!(out.data_dir, Some(PathBuf::from("/opt/data/inference-host")));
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
    fn explicit_settings_resolve_once_and_replace_defaults() {
        assert_eq!(
            settings_path(Some("checkout/settings.local.toml".into())).unwrap(),
            env::current_dir().unwrap().join("checkout/settings.local.toml")
        );
        let dir = env::temp_dir().join(format!("ih-explicit-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("settings.toml"), "data_dir = 'data'").unwrap();
        let local = dir.join(LOCAL);
        #[cfg(windows)]
        assert_eq!(
            read_settings(Some(local.clone())).data_dir,
            Some(dir.join("data"))
        );
        assert!(read_settings(Some(dir.join("custom.toml"))).data_dir.is_none());
        fs::write(&local, "model_dir = 'models'").unwrap();
        let file = read_settings(Some(local));
        assert_eq!(file.model_dir, Some(dir.join("models")));
        #[cfg(not(target_os = "linux"))]
        assert_eq!(file.data_dir, Some(dir.join("data/inference-host")));
        #[cfg(target_os = "linux")]
        assert!(file.data_dir.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn custom_server_paths_resolve_relative_to_settings() {
        let mut file = FileSettings::default();
        parse(
            "example_server = \"bin/server.exe\"",
            &mut file,
            Path::new("inference-host"),
        );
        assert_eq!(
            file.servers["EXAMPLE_SERVER"],
            PathBuf::from("inference-host/bin/server.exe")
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
