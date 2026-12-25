//! llama.cpp model metadata only. Profiles cannot introduce executables or flags.
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    // Editor hint only. Do not load any referenced documents.
    #[serde(rename = "$schema", default)]
    _schema: String,
    version: u32,
    models: Vec<Profile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub file: String,
    pub alias: Option<String>,
    pub label: Option<String>,
    pub context: Option<u32>,
    pub draft: Option<Draft>,
    pub projector: Option<String>,
    #[serde(skip)]
    custom: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub kind: DraftKind,
    pub file: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DraftKind {
    FastMtp,
    Dflash2,
}

impl Profile {
    pub fn is_custom(&self) -> bool {
        self.custom
    }

    pub fn is_fast_mtp(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| d.kind == DraftKind::FastMtp)
    }

    pub fn supports_dflash2(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| d.kind == DraftKind::Dflash2)
    }

    pub(super) fn id(&self) -> &str {
        self.alias.as_deref().unwrap_or_else(|| {
            Path::new(&self.file)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&self.file)
        })
    }

    fn companions(&self) -> impl Iterator<Item = &str> {
        self.draft
            .iter()
            .map(|d| d.file.as_str())
            .chain(self.projector.as_deref())
    }
}

// Restrict definitions to portable model-root-relative names, even on Unix.
fn validate_path(file: &str) -> Result<(), String> {
    if file.contains(['\\', ':', '*', '?', '<', '>', '"', '|'])
        || file.chars().any(char::is_control)
        || file
            .split('/')
            .any(|s| s.is_empty() || s.ends_with(['.', ' ']))
        || !Path::new(file)
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("gguf"))
    {
        return Err(format!(
            "Expected a relative GGUF path with forward slashes: {file:?}"
        ));
    }
    Ok(())
}

/// Recheck the filesystem at discovery and at launch. Return the original
/// spelling for the CLI, never Windows' canonical verbatim path.
pub fn resolve(dir: &Path, file: &str) -> Result<PathBuf, String> {
    validate_path(file)?;
    let path = dir.join(file);
    if !path.is_file() {
        return Err(format!("File missing: {}", path.display()));
    }
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    if !path
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(root)
    {
        return Err(format!("File is outside the model folder: {file}"));
    }
    Ok(path)
}

fn key(file: &str) -> String {
    if cfg!(windows) {
        file.to_lowercase()
    } else {
        file.to_owned()
    }
}

#[derive(Default)]
pub(super) struct Profiles {
    pub(super) models: BTreeMap<String, Profile>,
    companions: BTreeSet<String>,
    warnings: Vec<String>,
}

impl Profiles {
    pub(super) fn get(&self, file: &str) -> Option<&Profile> {
        self.models.get(&key(file))
    }

    pub(super) fn is_companion(&self, file: &str) -> bool {
        self.companions.contains(&key(file))
    }

    // Validate the whole document first. A broken local file must never
    // partially change discovery, hide targets or replace built-ins.
    fn add(&mut self, source: &str, custom: bool) -> Result<(), String> {
        let doc: Document = serde_json::from_str(source.trim_start_matches('\u{feff}'))
            .map_err(|e| e.to_string())?;
        if doc.version != 1 {
            return Err(format!("Unsupported model profile version {}", doc.version));
        }
        let mut targets: BTreeSet<_> = self.models.keys().cloned().collect();
        let mut ids: BTreeSet<_> = self.models.values().map(Profile::id).collect();
        let mut companions = self.companions.clone();
        for profile in &doc.models {
            validate_path(&profile.file)?;
            if !targets.insert(key(&profile.file)) {
                return Err(format!("Duplicate model profile for {}", profile.file));
            }
            if profile.context == Some(0) {
                return Err(format!("Context must be positive for {}", profile.file));
            }
            for text in profile.alias.iter().chain(&profile.label) {
                if text.trim().is_empty()
                    || text.trim() != text
                    || text.chars().any(char::is_control)
                {
                    return Err(format!("Invalid alias or label for {}", profile.file));
                }
            }
            if !ids.insert(profile.id()) {
                return Err(format!("Choose a unique model alias for {}", profile.file));
            }
            for file in profile.companions() {
                validate_path(file)?;
                companions.insert(key(file));
            }
            if let (Some(draft), Some(projector)) = (&profile.draft, &profile.projector)
                && key(&draft.file) == key(projector)
            {
                return Err(format!(
                    "Draft and projector must be different for {}",
                    profile.file
                ));
            }
        }
        if let Some(file) = targets.intersection(&companions).next() {
            return Err(format!("A companion cannot also be a model target: {file}"));
        }
        self.companions = companions;
        for mut profile in doc.models {
            profile.custom = custom;
            self.models.insert(key(&profile.file), profile);
        }
        Ok(())
    }

    pub(super) fn load(local: Option<&Path>) -> Self {
        let mut profiles = Self::default();
        profiles
            .add(include_str!("../../../src/modelProfiles.json"), false)
            .expect("Invalid built-in model profiles");
        if let Some(path) = local {
            let result = if !path.is_absolute() {
                Err("Use an absolute path for INFERENCE_HOST_MODEL_PROFILES".to_string())
            } else {
                fs::read_to_string(path)
                    .map_err(|e| e.to_string())
                    .and_then(|source| profiles.add(&source, true))
            };
            if let Err(error) = result {
                profiles.warnings.push(format!(
                    "Ignoring model profiles {}: {error}",
                    path.display()
                ));
            }
        }
        profiles
    }
}

pub(super) static ACTIVE: LazyLock<Profiles> =
    LazyLock::new(|| Profiles::load(crate::settings::model_profiles_path().as_deref()));

pub fn warnings() -> &'static [String] {
    &ACTIVE.warnings
}

pub fn find(file: &str) -> Option<&'static Profile> {
    ACTIVE.get(file)
}

#[cfg(test)]
pub fn builtin(kind: DraftKind) -> &'static Profile {
    ACTIVE
        .models
        .values()
        .find(|p| !p.custom && p.draft.as_ref().is_some_and(|d| d.kind == kind))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_documents_never_partially_apply_or_displace_builtins() {
        let mut profiles = Profiles::load(None);
        let target = &builtin(DraftKind::FastMtp).file;
        for row in [
            serde_json::json!({"file": target}),
            serde_json::json!({"file": "other.gguf", "projector": target}),
            serde_json::json!({"file": "other.gguf", "alias": "Muse-Glimmer-1.5-30B"}),
            serde_json::json!({"file": "other.gguf", "alias": " "}),
            serde_json::json!({"file": "other.gguf", "args": ["--help"]}),
            serde_json::json!({"file": "other.gguf", "context": 0}),
            serde_json::json!({"file": "other.gguf", "projector": "other.gguf"}),
            serde_json::json!({"file": "other.gguf", "draft": {"kind": "mtp", "file": "d.gguf"}}),
            serde_json::json!({"file": "other.gguf", "draft": {"kind": "fastMtp", "file": "../d.gguf"}}),
            serde_json::json!({"file": "other.gguf", "projector": "/outside.gguf"}),
        ] {
            let doc = serde_json::json!({"version":1,"models":[{"file":"a.gguf"},row]});
            assert!(profiles.add(&doc.to_string(), true).is_err(), "{doc}");
            assert!(profiles.get("a.gguf").is_none());
            assert!(profiles.get(target).unwrap().is_fast_mtp());
        }
        assert!(profiles.add(r#"{"version":2,"models":[]}"#, true).is_err());
        assert!(
            !Profiles::load(Some(Path::new("relative.json")))
                .warnings
                .is_empty()
        );
    }

    #[test]
    fn only_portable_relative_gguf_paths_are_accepted() {
        for path in [
            "",
            ".gguf",
            "/x.gguf",
            "\\\\server\\x.gguf",
            "x\\y.gguf",
            "C:/x.gguf",
            "../x.gguf",
            "x/../y.gguf",
            "./x.gguf",
            "x//y.gguf",
            "x/.. /y.gguf",
            "x. /y.gguf",
            "x.gguf:stream.gguf",
            "x\0.gguf",
            "x.exe",
        ] {
            assert!(validate_path(path).is_err(), "{path:?}");
        }
        assert!(validate_path("a b/MODEL.GGUF").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_to_files_outside_the_model_folder() {
        let dir = std::env::temp_dir().join(format!("model-link-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let models = dir.join("models");
        fs::create_dir(&models).unwrap();
        fs::write(dir.join("outside.gguf"), []).unwrap();
        std::os::unix::fs::symlink("../outside.gguf", models.join("link.gguf")).unwrap();
        assert!(
            resolve(&models, "link.gguf")
                .unwrap_err()
                .contains("outside")
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
