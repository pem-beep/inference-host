//! Immutable startup snapshot shared by discovery, presets, preview and execution.
use super::Engine;
use crate::domain::{BASALT, INFERNIX, LLAMA_CPP, NINFER, STRATA};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path, sync::LazyLock};

macro_rules! builtin {
    ($id:ident, $file:literal) => {
        ($id, $file, include_str!(concat!("../../../engines/", $file)))
    };
}

const BUILTINS: &[(&str, &str, &str)] = &[
    builtin!(NINFER, "ninfer.json"),
    builtin!(INFERNIX, "infernix.json"),
    builtin!(LLAMA_CPP, "llama.cpp.json"),
    builtin!(STRATA, "strata.json"),
    builtin!(BASALT, "basalt.json"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalFile {
    // Editor hint only. Never fetch a schema or follow paths from the file.
    #[serde(rename = "$schema", default)]
    _schema: String,
    version: u32,
    id: String,
    engine: Engine,
}

#[derive(Default)]
pub(super) struct Registry {
    pub(super) engines: BTreeMap<String, Engine>,
    files: BTreeMap<String, String>,
    installed: Vec<String>,
    warnings: Vec<String>,
}

pub(super) static ACTIVE: LazyLock<Registry> = LazyLock::new(|| {
    let mut registry = Registry::builtins();
    match std::env::current_exe() {
        Ok(exe) => {
            let paths = crate::settings::load();
            registry.load_bundled(
                &exe.with_file_name("engines"),
                &[&paths.model_dir, &paths.strata_dir],
            );
        }
        Err(e) => registry.warnings.push(format!(
            "Cannot locate engine files: {e}. Using built-in definitions."
        )),
    }
    if let Some(dir) = crate::settings::path_override("INFERENCE_HOST_ENGINE_DIR") {
        registry.load_dir(&dir);
    }
    if let Ok(path) = super::installed::path() {
        registry.load_installed(&path);
    }
    registry
});

pub(crate) fn installed_ids() -> &'static [String] {
    &ACTIVE.installed
}

pub(crate) fn engine_files() -> &'static BTreeMap<String, String> {
    &ACTIVE.files
}

pub fn registry() -> &'static BTreeMap<String, Engine> {
    &ACTIVE.engines
}

pub fn warnings() -> &'static [String] {
    &ACTIVE.warnings
}

impl Registry {
    pub(super) fn builtins() -> Self {
        let mut registry = Self::default();
        for &(expected, file, source) in BUILTINS {
            let (id, engine) = registry
                .parse(source)
                .unwrap_or_else(|e| panic!("Embedded engine {file}: {e}"));
            assert_eq!(id, expected, "Unexpected engine ID in {file}");
            registry.engines.insert(id, engine);
        }
        registry
    }

    // Only the known files in the trusted application directory can replace
    // built-ins. Custom IDs still go through explicit import or the manual dir.
    fn load_bundled(&mut self, dir: &Path, model_dirs: &[&Path]) {
        match dir.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Ok(meta) if meta.is_dir() => {}
            _ => {
                self.warnings.push(
                    "Cannot read engines/ as a regular directory. Using built-in definitions."
                        .into(),
                );
                return;
            }
        }
        let safe = dir.canonicalize().is_ok_and(|resolved| {
            resolved.file_name() == dir.file_name()
                && dir.parent().and_then(|p| p.canonicalize().ok()).as_deref() == resolved.parent()
                && !model_dirs
                    .iter()
                    .filter_map(|p| p.canonicalize().ok())
                    .any(|p| resolved.starts_with(p))
        });
        if !safe {
            self.warnings.push("Keep engines/ beside the application and outside model folders. Using built-in definitions.".into());
            return;
        }
        for &(id, name, _) in BUILTINS {
            let path = dir.join(name);
            let relative = format!("engines/{name}");
            let result = match path.symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => Err(e.to_string()),
                Ok(meta) if !meta.is_file() => Err("Expected a regular file".into()),
                Ok(_) => self.read_update(id, &path),
            };
            match result {
                Ok(engine) => {
                    self.engines.insert(id.into(), engine);
                    self.files.insert(id.into(), relative);
                }
                Err(e) => self.warnings.push(format!(
                    "{relative}: {e}. Using the built-in {id} definition."
                )),
            }
        }
    }

    fn read_update(&self, expected: &str, path: &Path) -> Result<Engine, String> {
        let source = super::preview::read_json(path)?;
        let (id, engine) = Self::default().parse(&source)?;
        if id != expected {
            return Err(format!("Expected engine ID {expected}"));
        }
        engine.validate_update(&self.engines[expected])?;
        Ok(engine)
    }

    // Preserve the precedence of built-ins and existing manual definitions.
    pub(super) fn load_installed(&mut self, path: &Path) {
        let entries = match super::installed::read(path) {
            Ok(entries) => entries,
            Err(error) => {
                self.warnings.push(error);
                return;
            }
        };
        for (id, source) in entries {
            match self.parse(&source.to_string()) {
                Ok((key, engine)) if key == id => {
                    self.engines.insert(key, engine);
                    self.installed.push(id);
                }
                Ok(_) => self.warnings.push(format!("Imported engine ID mismatch for {id}")),
                Err(e) => self.warnings.push(format!("Imported engine {id}: {e}")),
            }
        }
    }

    fn load_dir(&mut self, dir: &Path) {
        if !dir.is_absolute() {
            self.warnings
                .push("INFERENCE_HOST_ENGINE_DIR must be an absolute path".into());
            return;
        }
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) => {
                self.warnings.push(format!("{}: {e}", dir.display()));
                return;
            }
        };
        let mut files = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => {
                    let path = entry.path();
                    if path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                    {
                        files.push(path);
                    }
                }
                Err(e) => self.warnings.push(format!("{}: {e}", dir.display())),
            }
        }
        files.sort();
        for path in files {
            if let Err(e) = fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| self.add(&text))
            {
                self.warnings.push(format!("{}: {e}", path.display()));
            }
        }
    }

    pub(super) fn parse(&self, text: &str) -> Result<(String, Engine), String> {
        let LocalFile {
            version,
            id,
            engine,
            ..
        } = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        if version != 1 {
            return Err(format!("Unsupported engine file version {version}"));
        }
        if self
            .engines
            .keys()
            .any(|existing| existing.eq_ignore_ascii_case(&id))
        {
            return Err(format!("Engine {id} already exists. Choose a unique ID"));
        }
        engine.validate(&id)?;
        Ok((id, engine))
    }

    fn add(&mut self, text: &str) -> Result<(), String> {
        let (id, engine) = self.parse(text)?;
        self.engines.insert(id, engine);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../examples/engines/example.json");

    #[test]
    fn bundled_files_preserve_the_embedded_capabilities_and_custom_imports() {
        let dir = tempfile::tempdir().unwrap();
        let mut registry = Registry::builtins();
        let before = serde_json::to_value(&registry.engines).unwrap();
        for &(_, name, source) in BUILTINS {
            fs::write(dir.path().join(name), source).unwrap();
        }
        fs::write(dir.path().join("unrelated.json"), EXAMPLE).unwrap();
        registry.load_bundled(dir.path(), &[]);
        assert!(registry.warnings.is_empty(), "{:?}", registry.warnings);
        assert_eq!(registry.files.len(), 5);
        assert_eq!(serde_json::to_value(&registry.engines).unwrap(), before);
        assert!(registry.add(BUILTINS[0].2).is_err());
        registry.add(EXAMPLE).unwrap();
    }

    #[test]
    fn updated_control_changes_new_selections_without_changing_old_launches() {
        let dir = tempfile::tempdir().unwrap();
        let mut registry = Registry::builtins();
        let mut file: serde_json::Value =
            serde_json::from_str(include_str!("../../../engines/basalt.json")).unwrap();
        file["engine"]["cli"]["controls"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "workers", "label": "Workers", "type": "integer", "default": 4, "flag": "--workers"
        }));
        let path = dir.path().join("basalt.json");
        fs::write(&path, file.to_string()).unwrap();
        registry.load_bundled(dir.path(), &[]);
        assert_eq!(registry.files[BASALT], "engines/basalt.json");
        fs::write(path, "{}").unwrap(); // The startup snapshot stays fixed.
        let cli = registry.engines[BASALT].cli.as_ref().unwrap();
        let mut args = Vec::new();
        cli.append_controls(&BTreeMap::new(), &mut args).unwrap();
        assert!(args.is_empty());
        cli.append_controls(&cli.control_defaults(), &mut args)
            .unwrap();
        assert_eq!(args, ["--workers", "4"]);
    }

    #[test]
    fn broken_or_misplaced_files_fall_back_independently() {
        let dir = tempfile::tempdir().unwrap();
        let mut registry = Registry::builtins();
        registry.load_bundled(&dir.path().join("absent"), &[]);
        assert!(registry.warnings.is_empty());
        let basalt = include_str!("../../../engines/basalt.json");
        fs::write(dir.path().join("basalt.json"), basalt).unwrap();
        fs::write(dir.path().join("strata.json"), basalt).unwrap();
        fs::write(dir.path().join("infernix.json"), "bad JSON").unwrap();
        fs::write(dir.path().join("ninfer.json"), " ".repeat(256 * 1024 + 1)).unwrap();
        registry.load_bundled(dir.path(), &[]);
        assert_eq!(registry.warnings.len(), 3);
        assert_eq!(registry.files.len(), 1);
        assert!(registry.files.contains_key(BASALT));
        assert_eq!(registry.engines.len(), 5);
        assert!(registry.engines[STRATA].sampling_config.is_some());
    }

    #[test]
    fn model_directories_and_non_files_cannot_supply_bundled_definitions() {
        let dir = tempfile::tempdir().unwrap();
        let mut registry = Registry::builtins();
        let path = dir.path().join("basalt.json");
        fs::write(&path, include_str!("../../../engines/basalt.json")).unwrap();
        registry.load_bundled(dir.path(), &[dir.path()]);
        assert!(registry.files.is_empty());
        assert_eq!(registry.warnings.len(), 1);
        fs::create_dir(dir.path().join("strata.json")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, dir.path().join("ninfer.json")).unwrap();
        registry.load_bundled(dir.path(), &[]);
        assert_eq!(registry.files.len(), 1);
        assert_eq!(registry.warnings.len(), if cfg!(unix) { 3 } else { 2 });
    }

    #[test]
    fn editor_schema_is_an_inert_string() {
        let mut file: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        file["$schema"] = "unavailable/engine-v1.schema.json".into();
        Registry::builtins().add(&file.to_string()).unwrap();
        file["$schema"] = true.into();
        assert!(Registry::builtins().add(&file.to_string()).is_err());
    }

    #[test]
    fn multiple_choices_require_their_own_launch_token() {
        for example in [EXAMPLE, include_str!("../../../examples/engines/docker.json")] {
            for (field, extra, token) in [("kvTypes", "q8_0", "{kv}"), ("specOptions", "mtp", "{spec}")] {
                let mut registry = Registry::builtins();
                let mut file: serde_json::Value = serde_json::from_str(example).unwrap();
                file["engine"][field].as_array_mut().unwrap().push(extra.into());
                let error = registry.add(&file.to_string()).unwrap_err();
                for detail in [field, "cli.args", token] {
                    assert!(error.contains(detail), "{error}");
                }
                file["engine"]["cli"]["args"].as_array_mut().unwrap().push(token.into());
                registry.add(&file.to_string()).unwrap();
            }
        }
    }

    #[test]
    fn reservation_requires_one_distinct_flag() {
        let mut file: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        for flag in ["pool", "--pool 123", "--metrics", "--temp", "--kv={kv}"] {
            file["engine"]["cli"]["kvPoolFlag"] = flag.into();
            assert!(Registry::builtins().add(&file.to_string()).unwrap_err().contains("kvPoolFlag"));
        }
        file["engine"]["cli"]["kvPoolFlag"] = "--reserve-tokens".into();
        Registry::builtins().add(&file.to_string()).unwrap();
    }

    #[test]
    fn optional_arguments_must_be_distinct_generation_pairs() {
        use serde_json::json;
        let mut file: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
        file["engine"]["cli"]["args"] = json!(["{model}", "--temp", "{temperature}"]);
        for invalid in [
            json!([["--other", "{temperature}"]]),
            json!([["--temp", "{topK}"]]),
            json!([["--k", "{topK}"], ["--top-k", "{topK}"]]),
            json!([["--k", "{topK}"], ["--k", "{topP}"]]),
            json!([["--flag value", "{topP}"]]),
            json!([["--model", "{model}"]]),
            json!([["--k", "{typo}"]]),
            json!([["--k"]]),
        ] {
            file["engine"]["cli"]["optionalArgs"] = invalid;
            assert!(Registry::builtins().add(&file.to_string()).is_err());
        }
        file["engine"]["cli"]["optionalArgs"] = json!([["--top-k", "{topK}"]]);
        Registry::builtins().add(&file.to_string()).unwrap();
    }

    #[test]
    fn rejects_invalid_files_without_mutating_the_registry() {
        let mut registry = Registry::builtins();
        let count = registry.engines.len();
        for (from, to, reason) in [
            ("Example", "basalt", "already exists"),
            ("Example", "../escape", "Invalid engine ID"),
            ("\"version\": 1", "\"version\": 2", "version"),
            ("{alias}", "{alais}", "Unknown"),
            ("{model}", "model", "requires {model}"),
            ("{alias}", "--alias={alias}", "embedded"),
            ("\"gguf\"", "\".gguf\"", "extension"),
            ("EXAMPLE_SERVER", "PATH", "cli.env"),
            ("llama.cpp", "http://other", "unknown variant"),
            ("defaultSpec", "defaultsSpec", "unknown field"),
            ("[\"f16\"]", "[\"q8_0\"]", "kvTypes"),
        ] {
            let error = registry.add(&EXAMPLE.replace(from, to)).unwrap_err();
            assert!(error.contains(reason), "{from} -> {to}: {error}");
        }
        assert_eq!(registry.engines.len(), count);
        registry.add(EXAMPLE).unwrap();
        assert!(registry.add(EXAMPLE).is_err());
        assert_eq!(registry.engines.len(), count + 1);
    }

    #[test]
    fn docker_definitions_cannot_supply_host_options() {
        let example = include_str!("../../../examples/engines/docker.json");
        let mut registry = Registry::builtins();
        for invalid in ["--privileged", "-v", "image --network host", ""] {
            assert!(
                registry
                    .add(&example.replace("local/llama-server:latest", invalid))
                    .is_err()
            );
        }
        assert!(
            registry
                .add(&example.replace("\"gpu\": true", "\"privileged\": true"))
                .is_err()
        );
        registry.add(example).unwrap();
    }

    #[test]
    fn bad_defaults_and_duplicate_choices_are_rejected() {
        for (key, value) in [
            ("defaultContext", serde_json::json!(0)),
            ("defaultConcurrency", serde_json::json!(65536)),
            ("generationEfforts", serde_json::json!(["unsupported"])),
            ("kvTypes", serde_json::json!(["f16", "f16"])),
            ("specOptions", serde_json::json!(["none", ""])),
            ("defaultSpec", serde_json::json!("missing")),
        ] {
            let mut file: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
            file["engine"][key] = value;
            assert!(
                Registry::builtins().add(&file.to_string()).is_err(),
                "{key}"
            );
        }
    }

    #[test]
    fn local_definitions_handle_bom_and_case_collisions() {
        let mut registry = Registry::builtins();
        registry.add(&format!("\u{feff}{EXAMPLE}")).unwrap();
        let collision = EXAMPLE.replace("Example", "example");
        assert!(
            registry
                .add(&collision)
                .unwrap_err()
                .contains("already exists")
        );
        assert!(registry.engines.contains_key("Example"));
        assert!(!registry.engines.contains_key("example"));
    }

    #[test]
    fn relative_directories_never_load_definitions() {
        let mut registry = Registry::builtins();
        registry.load_dir(Path::new("examples/engines"));
        assert_eq!(registry.warnings.len(), 1);
        assert!(registry.warnings[0].contains("absolute"));
        assert!(!registry.engines.contains_key("Example"));
    }

    #[test]
    fn failed_token_validation_points_to_the_argument() {
        let error = Registry::builtins()
            .add(&EXAMPLE.replace("{alias}", "{alais}"))
            .unwrap_err();
        assert!(error.contains("cli.args[3]"), "{error}");
    }

    #[test]
    fn configured_engine_files_are_valid() {
        assert!(warnings().is_empty(), "{}", warnings().join("\n"));
    }
}
