//! Only explicit imports go here. Never derive a file name from an engine ID,
//! scan model folders or write to LLM_ENGINE_DIR.
use super::{
    preview::{Preview, preview},
    registry::{ACTIVE, Registry},
};
use crate::settings;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const FILE: &str = "installed-engines.local.json";
type Entries = BTreeMap<String, serde_json::Value>;

pub(super) fn path() -> Result<PathBuf, String> {
    let settings =
        settings::settings_path(std::env::var_os("LLM_CONTROL_SETTINGS").map(PathBuf::from))
            .filter(|p| settings::is_local(p))
            .ok_or("Use settings.local.toml or configure a trusted folder with LLM_ENGINE_DIR.")?;
    Ok(settings.with_file_name(FILE))
}

pub(super) fn read(path: &Path) -> Result<Entries, String> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Entries::new()),
        Ok(info) if !info.is_file() => return Err(format!("{FILE} must be a regular file.")),
        Err(e) => return Err(format!("Cannot inspect {FILE}: {e}")),
        _ => {}
    }
    let data = fs::read(path).map_err(|e| format!("Cannot open {FILE}: {e}"))?;
    serde_json::from_slice(&data)
        .map_err(|e| format!("Cannot read {FILE}: {e}. The file was left untouched."))
}

fn review(active: &Registry, entries: &Entries, source: &str) -> Result<Preview, String> {
    let mut sample = preview(active, source)?;
    if entries.keys().any(|id| id.eq_ignore_ascii_case(&sample.id)) {
        return Err(format!(
            "{} is already installed. Choose a unique ID.",
            sample.id
        ));
    }
    let cli = sample.engine.cli.as_ref().ok_or("Missing cli")?;
    if !cli.env.is_empty()
        && entries.iter().any(|(id, entry)| {
            !active.engines.contains_key(id) && entry["engine"]["cli"]["env"] == cli.env
        })
    {
        sample.warnings.push(format!(
            "Another pending import also uses {}. The two engines will share an executable path.",
            cli.env
        ));
    }
    Ok(sample)
}

pub(crate) fn inspect(source: &str) -> Result<Preview, String> {
    review(&ACTIVE, &read(&path()?)?, source)
}

pub(crate) enum Change<'a> {
    Add(&'a str),
    Remove(&'a str),
}

pub(crate) fn update(change: Change<'_>) -> Result<Vec<String>, String> {
    edit(&ACTIVE, &path()?, change)
}

fn edit(active: &Registry, path: &Path, change: Change<'_>) -> Result<Vec<String>, String> {
    // Only one writer can own the staging file from read through atomic rename.
    let dir = path.parent().ok_or("Missing settings folder")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stage = dir.join("installed-engines.pending.local.json");
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut temp = options
        .open(&stage)
        .map_err(|e| format!("Cannot create {}: {e}", stage.display()))?;
    let result = (|| {
        let mut entries = read(path)?;
        match change {
            Change::Add(source) => {
                let sample = review(active, &entries, source)?;
                let json = serde_json::from_str(source.trim_start_matches('\u{feff}'))
                    .map_err(|e| e.to_string())?;
                entries.insert(sample.id, json);
            }
            Change::Remove(id) => {
                if entries.remove(id).is_none() {
                    return Err(format!("{id} is not an imported engine."));
                }
            }
        }
        serde_json::to_writer_pretty(&mut temp, &entries).map_err(|e| e.to_string())?;
        temp.flush()
            .and_then(|_| temp.sync_all())
            .map_err(|e| e.to_string())?;
        drop(temp);
        fs::rename(&stage, path).map_err(|e| format!("Cannot save {FILE}: {e}"))?;
        Ok(entries.into_keys().collect())
    })();
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Change::*, *};

    const EXAMPLE: &str = include_str!("../../../examples/engines/example.json");
    const DOCKER: &str = include_str!("../../../examples/engines/docker.json");

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ih-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir.join(FILE)
    }

    #[test]
    fn import_and_remove_survive_restarts_without_touching_setup_or_presets() {
        let path = fixture("imports");
        let dir = path.parent().unwrap();
        for name in ["settings.local.toml", "presets.json", "original.json"] {
            fs::write(dir.join(name), "keep this file").unwrap();
        }
        let active = Registry::builtins();
        assert!(review(&active, &read(&path).unwrap(), EXAMPLE).is_ok());
        assert!(!path.exists());
        assert_eq!(edit(&active, &path, Add(EXAMPLE)).unwrap(), ["Example"]);
        assert!(!active.engines.contains_key("Example"));
        let other = EXAMPLE.replace("Example", "Other");
        assert!(
            !review(&active, &read(&path).unwrap(), &other)
                .unwrap()
                .warnings
                .is_empty()
        );
        assert!(edit(&active, &path, Add(&EXAMPLE.replace("Example", "example"))).is_err());
        edit(&active, &path, Add(DOCKER)).unwrap();
        let mut restarted = Registry::builtins();
        restarted.load_installed(&path);
        assert!(restarted.engines.contains_key("Example"));
        assert!(restarted.engines.contains_key("DockerGGUF"));
        assert_eq!(
            edit(&restarted, &path, Remove("Example")).unwrap(),
            ["DockerGGUF"]
        );
        assert!(restarted.engines.contains_key("Example"));
        let mut after = Registry::builtins();
        after.load_installed(&path);
        assert!(!after.engines.contains_key("Example"));
        assert!(after.engines.contains_key("DockerGGUF"));
        edit(&after, &path, Add(EXAMPLE)).unwrap();
        for name in ["settings.local.toml", "presets.json", "original.json"] {
            assert_eq!(
                fs::read_to_string(dir.join(name)).unwrap(),
                "keep this file"
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_updates_and_conflicts_leave_files_untouched() {
        let path = fixture("reject");
        let dir = path.parent().unwrap();
        let mut registry = Registry::builtins();
        registry
            .engines
            .insert("Manual".into(), registry.parse(EXAMPLE).unwrap().1);
        for id in ["Basalt", "MANUAL", "../name"] {
            assert!(edit(&registry, &path, Add(&EXAMPLE.replace("Example", id))).is_err());
            assert!(edit(&registry, &path, Remove(id)).is_err());
        }
        assert!(!path.exists());
        fs::write(&path, "bad json").unwrap();
        assert!(edit(&registry, &path, Add(EXAMPLE)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "bad json");
        let pending = dir.join("installed-engines.pending.local.json");
        fs::write(&pending, "other writer").unwrap();
        assert!(edit(&registry, &path, Add(EXAMPLE)).is_err());
        assert_eq!(fs::read_to_string(pending).unwrap(), "other writer");
        fs::remove_dir_all(dir).unwrap();
    }
}
