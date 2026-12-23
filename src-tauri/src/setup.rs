//! Settings written by the path picker. The frontend can select paths only,
//! never the file to edit or an arbitrary setting.
use crate::settings::{LOCAL, assignment, is_local, settings_path};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

fn keys() -> BTreeMap<String, &'static str> {
    let mut keys = BTreeMap::from([("model_dir".into(), "LLM_MODEL_DIR")]);
    let native = crate::engines::registry()
        .values()
        .filter_map(|engine| engine.cli.as_ref())
        .filter(|cli| cli.docker.is_none())
        .map(|cli| cli.env.as_str());
    for name in native.chain([
        "STRATA_DIR",
        "LLAMA_SERVER",
        "FAST_MTP_SERVER",
        "INFERNIX_SERVER",
    ]) {
        keys.insert(name.to_ascii_lowercase(), name);
    }
    keys
}

fn destination(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    let path = settings_path(explicit)
        .ok_or_else(|| "Could not locate the settings folder.".to_string())?;
    if !is_local(&path) {
        return Err("LLM_CONTROL_SETTINGS selects a custom file. Edit that file directly.".into());
    }
    Ok(path)
}

fn target() -> Result<PathBuf, String> {
    destination(env::var_os("LLM_CONTROL_SETTINGS").map(PathBuf::from))
}

pub fn locked_keys() -> Vec<String> {
    let mut locked: Vec<_> = keys()
        .into_values()
        .filter(|name| env::var_os(name).is_some())
        .map(String::from)
        .collect();
    if target().is_err() {
        locked.push("LLM_CONTROL_SETTINGS".into());
    }
    locked
}

fn validate(changes: &BTreeMap<String, String>, locked: &[String]) -> Result<(), String> {
    let allowed = keys();
    for (key, value) in changes {
        let &var = allowed.get(key).ok_or("Unknown setup field.")?;
        if locked.iter().any(|item| item == var) {
            return Err(format!("{var} is set in the environment. Update it there."));
        }
        let path = Path::new(value);
        if !path.is_absolute() || value.contains('"') || value.chars().any(char::is_control) {
            return Err(format!("Use a full path for {key}."));
        }
        if key.ends_with("_dir") {
            fs::read_dir(path).map_err(|e| format!("Cannot open {key}: {e}"))?;
        } else if !crate::platform::valid_executable(path) {
            return Err(format!("Choose an executable file for {key}."));
        }
    }
    Ok(())
}

fn edit(text: &str, changes: BTreeMap<String, String>) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut result = String::new();
    let mut seen = std::collections::BTreeSet::new();
    if text.starts_with('\u{feff}') {
        result.push('\u{feff}');
    }
    let text = text.trim_start_matches('\u{feff}');
    for line in text.lines() {
        if let Some((key, _, comment)) = assignment(line)
            && let Some(path) = changes.get(key)
        {
            seen.insert(key);
            result.push_str(&format!("{key} = \"{path}\"{comment}"));
        } else {
            result.push_str(line);
        }
        result.push_str(newline);
    }
    for (key, path) in changes {
        if seen.contains(key.as_str()) {
            continue;
        }
        result.push_str(&format!("{key} = \"{path}\"{newline}"));
    }
    result
}

// Existing installations can point run.bat at the local file exclusively.
// Seed new local files with the adjacent template so those defaults survive.
fn persist(path: &Path, changes: BTreeMap<String, String>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_file_name(format!("settings.local.{}.toml", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut temp = options.open(&temporary)?;
    let result = (|| {
        if path.is_symlink() {
            return Err(io::Error::other("Edit the linked settings file directly."));
        }
        let template = path.with_file_name("settings.toml");
        let source = if path.try_exists()? { path } else { &template };
        let text = if source.try_exists()? {
            fs::read_to_string(source)?
        } else {
            String::new()
        };
        let updated = edit(&text, changes);
        temp.write_all(updated.as_bytes())?;
        temp.sync_all()?;
        drop(temp);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

pub fn save(changes: BTreeMap<String, String>) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let path = target()?;
    validate(&changes, &locked_keys())?;
    #[cfg(windows)]
    let changes = changes
        .into_iter()
        .map(|(key, value)| (key, value.replace('\\', "/")))
        .collect();
    persist(&path, changes).map_err(|e| {
        if e.kind() == io::ErrorKind::PermissionDenied {
            format!("Could not save {LOCAL}. Check write access to {}.", path.display())
        } else {
            format!("Could not save {LOCAL}: {e}")
        }
    })
}

pub enum Pick {
    Folder,
    Server,
    Model(PathBuf),
}

pub async fn pick(app: tauri::AppHandle, kind: Pick) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tokio::task::spawn_blocking(move || {
        let dialog = app.dialog().file();
        let chosen = match kind {
            Pick::Folder => dialog.set_title("Choose a folder").blocking_pick_folder(),
            Pick::Server => {
                #[cfg(windows)]
                let dialog = dialog.add_filter("Windows executables", &["exe"]);
                dialog
                    .set_title("Choose an inference server")
                    .blocking_pick_file()
            }
            Pick::Model(dir) => dialog
                .set_title("Add model to Docker")
                .set_directory(dir)
                .add_filter("NInfer models", &["ninfer"])
                .blocking_pick_file(),
        };
        chosen
            .map(|file| {
                let path = file.into_path().map_err(|e| e.to_string())?;
                path.into_os_string()
                    .into_string()
                    .map_err(|_| "Choose a Unicode path.".to_string())
            })
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_setup_round_trip() {
        // Use a child process so no test can change another test's settings or
        // accidentally read the developer's working directory.
        const CHILD: &str = "IH_TEST_SETUP_ROOT";
        if let Some(root) = env::var_os(CHILD) {
            let dir = PathBuf::from(root);
            #[cfg(windows)]
            {
                assert_eq!(target().unwrap(), dir.join(LOCAL));
                assert_eq!(
                    crate::settings::load().data_dir,
                    dir.join("data/inference-host")
                );
            }
            #[cfg(target_os = "linux")]
            {
                assert_eq!(
                    target().unwrap(),
                    dir.join("config/inference-host/settings.local.toml")
                );
                assert_eq!(
                    crate::settings::load().data_dir,
                    dir.join("state/inference-host")
                );
            }
            let before = crate::settings::load();
            assert!(before.server_path("BASALT_SERVER").is_none());
            let server = dir.join("server.exe");
            crate::platform::test_executable(&server);
            fs::write(dir.join("sample.basalt"), b"").unwrap();
            save(BTreeMap::from([
                ("model_dir".into(), dir.display().to_string()),
                ("basalt_server".into(), server.display().to_string()),
            ]))
            .unwrap();
            let after = crate::settings::load();
            assert_eq!(after.model_dir, dir);
            assert_eq!(after.server_path("BASALT_SERVER").unwrap(), server);
            assert!(crate::engines::configured_paths(&after)["BASALT_SERVER"].exists);
            let models = crate::model_catalog::discover(&after.model_dir).unwrap();
            assert_eq!(models["Basalt"][0].file, "sample.basalt");
            let saved = fs::read(target().unwrap()).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(target().unwrap()).unwrap().permissions().mode();
                assert_eq!(mode & 0o077, 0);
            }
            assert!(save(BTreeMap::from([("model_dir".into(), "relative".into())])).is_err());
            assert_eq!(fs::read(target().unwrap()).unwrap(), saved);
            return;
        }
        let dir = env::temp_dir().join(format!("host-setup-roundtrip-{}", std::process::id()));
        let cwd = dir.join("other folder");
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&cwd).unwrap();
        let unrelated = "basalt_server = 'unrelated.exe'";
        fs::write(cwd.join(LOCAL), unrelated).unwrap();
        fs::write(cwd.join("settings.toml"), "data_dir = 'unrelated'").unwrap();
        let exe = env::current_exe().unwrap();
        // Start a Windows binary with no adjacent settings or launcher, as
        // if it had just been extracted from the portable archive.
        #[cfg(not(target_os = "linux"))]
        let exe = {
            let portable = dir.join("inference-host.exe");
            fs::copy(exe, &portable).unwrap();
            portable
        };
        let mut command = std::process::Command::new(exe);
        #[cfg(target_os = "linux")]
        command
            .env("XDG_CONFIG_HOME", dir.join("config"))
            .env("XDG_DATA_HOME", dir.join("state"));
        let status = command
            .args(["--exact", "setup::tests::local_setup_round_trip"])
            .current_dir(&cwd)
            .env(CHILD, &dir)
            .env_remove("LLM_CONTROL_SETTINGS")
            .env_remove("LLM_CONTROL_DATA_DIR")
            .env_remove("LLM_MODEL_DIR")
            .env_remove("BASALT_SERVER")
            .env_remove("LLM_ENGINE_DIR")
            .status()
            .unwrap();
        assert_eq!(fs::read_to_string(cwd.join(LOCAL)).unwrap(), unrelated);
        fs::remove_dir_all(dir).unwrap();
        assert!(status.success());
    }

    #[test]
    fn only_local_settings_are_writable() {
        for name in ["settings.toml", "custom.toml", "settings.local.toml.bak"] {
            assert!(destination(Some(name.into())).is_err());
        }
        let path = env::temp_dir().join(LOCAL);
        assert_eq!(destination(Some(path.clone())).unwrap(), path);
    }

    #[test]
    fn preserve_comments_and_unrelated_values() {
        let old = "\u{feff}model_dir = \"old\" # keep\r\n# old\r\ndata_dir = 'data'\r\n";
        let changes = BTreeMap::from([
            ("model_dir".into(), "model #2".into()),
            ("basalt_server".into(), "app.exe".into()),
        ]);
        assert_eq!(
            edit(old, changes),
            "\u{feff}model_dir = \"model #2\" # keep\r\n# old\r\ndata_dir = 'data'\r\nbasalt_server = \"app.exe\"\r\n"
        );
    }

    #[test]
    fn restrict_keys_and_verify_paths_before_writing() {
        let check = |key: &str, path: &str, locks: &[String]| {
            validate(&BTreeMap::from([(key.into(), path.into())]), locks)
        };
        let temp = env::temp_dir();
        let dir = temp.to_str().unwrap();
        let exe = env::current_exe().unwrap();
        check("model_dir", dir, &[]).unwrap();
        check("strata_dir", dir, &[]).unwrap();
        check("basalt_server", exe.to_str().unwrap(), &[]).unwrap();
        for key in [
            "data_dir",
            "settings",
            "pi_models",
            "unknown_server",
            "LLAMA_SERVER",
            "ninfer_image",
        ] {
            assert!(check(key, dir, &[]).is_err());
        }
        assert!(check("model_dir", dir, &["LLM_MODEL_DIR".into()]).is_err());
        assert!(check("model_dir", "relative", &[]).is_err());
        assert!(check("model_dir", exe.to_str().unwrap(), &[]).is_err());
        assert!(check("llama_server", dir, &[]).is_err());
        assert!(check("model_dir", &format!("{dir}\npi_models=\"bad\""), &[]).is_err());
    }

    #[test]
    fn seed_once_and_preserve_local_changes_on_update() {
        let folder = env::temp_dir().join(format!("host-setup-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let local = folder.join(LOCAL);
        let template = folder.join("settings.toml");
        let original = "model_dir = \"models\"\ndata_dir = \"data\"\n";
        fs::write(&template, original).unwrap();
        persist(
            &local,
            BTreeMap::from([("model_dir".into(), "local".into())]),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&template).unwrap(), original);
        let changes = BTreeMap::from([("llama_server".into(), "server.exe".into())]);
        persist(&local, changes.clone()).unwrap();
        assert_eq!(
            fs::read_to_string(&local).unwrap(),
            "model_dir = \"local\"\ndata_dir = \"data\"\nllama_server = \"server.exe\"\n"
        );
        fs::write(&local, [0xff]).unwrap();
        assert!(persist(&local, changes).is_err());
        assert_eq!(fs::read(&local).unwrap(), [0xff]);
        fs::remove_dir_all(folder).unwrap();
    }
}
