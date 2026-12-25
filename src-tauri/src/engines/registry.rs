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
    installed: Vec<String>,
    warnings: Vec<String>,
}

pub(super) static ACTIVE: LazyLock<Registry> = LazyLock::new(|| {
    let mut registry = Registry::builtins();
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
