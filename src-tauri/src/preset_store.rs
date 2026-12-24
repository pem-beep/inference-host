use std::{fs, path::PathBuf};

use crate::domain::Preset;

#[derive(Clone)]
pub struct PresetStore {
    path: PathBuf,
}

impl PresetStore {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            path: data_dir.join("presets.json"),
        }
    }

    pub fn load(&self) -> Result<Vec<Preset>, String> {
        if !self.path.try_exists().map_err(|error| error.to_string())? {
            return Ok(Vec::new());
        }
        let content = fs::read_to_string(&self.path).map_err(|error| error.to_string())?;
        let mut presets: Vec<Preset> = serde_json::from_str(&content)
            .map_err(|error| format!("Invalid {}: {error}", self.path.display()))?;
        for preset in &mut presets {
            if preset.runtime.spec.trim().is_empty() {
                preset.runtime.spec = crate::engines::registry()
                    .get(&preset.runtime.backend)
                    .map(|capability| capability.default_spec.clone())
                    .unwrap_or_default();
            }
        }
        Ok(presets)
    }

    pub fn save(&self, preset: Preset) -> Result<Vec<Preset>, String> {
        if preset.name.trim().is_empty() {
            return Err("Preset name is required".into());
        }
        let mut presets = self.load()?;
        presets.retain(|item| {
            item.name != preset.name || item.runtime.backend != preset.runtime.backend
        });
        presets.push(preset);
        presets.sort_by(|left, right| left.name.cmp(&right.name));
        self.write(&presets)?;
        Ok(presets)
    }

    /// Offline import is append-only. Validate the existing list, but keep its
    /// original JSON so even fields from a newer host survive this operation.
    pub fn add(&self, preset: &Preset) -> Result<(), String> {
        let dir = self.path.parent().ok_or("Missing data folder")?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(dir.join("presets.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|e| format!("Cannot lock presets: {e}"))?;
        let content = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "[]".into(),
            Err(e) => return Err(e.to_string()),
        };
        let existing: Vec<Preset> = serde_json::from_str(&content)
            .map_err(|e| format!("Invalid {}: {e}", self.path.display()))?;
        if existing
            .iter()
            .any(|p| p.name == preset.name && p.runtime.backend == preset.runtime.backend)
        {
            return Err("Preset already exists. Choose another name.".into());
        }
        let head = content
            .trim_end()
            .strip_suffix(']')
            .ok_or("Expected a preset list")?
            .trim_end();
        let separator = if existing.is_empty() { "" } else { "," };
        let entry = serde_json::to_string_pretty(preset).map_err(|e| e.to_string())?;
        crate::atomic_file::replace(
            &self.path,
            format!("{head}{separator}\n{entry}\n]").as_bytes(),
        )
        .map_err(|e| format!("Could not save {}: {e}", self.path.display()))
    }

    pub fn delete(&self, backend: &str, name: &str) -> Result<Vec<Preset>, String> {
        let mut presets = self.load()?;
        presets.retain(|item| item.name != name || item.runtime.backend != backend);
        self.write(&presets)?;
        Ok(presets)
    }

    /// Persist a full list (used for id migrations).
    pub fn save_all(&self, presets: &[Preset]) -> Result<(), String> {
        self.write(presets)
    }

    fn write(&self, presets: &[Preset]) -> Result<(), String> {
        let content = serde_json::to_vec_pretty(presets).map_err(|error| error.to_string())?;
        crate::atomic_file::replace(&self.path, &content)
            .map_err(|error| format!("Could not save {}: {error}", self.path.display()))
    }
}
