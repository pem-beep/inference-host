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
        if !self.path.exists() {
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
        presets.retain(|item| item.name != preset.name || item.runtime.backend != preset.runtime.backend);
        presets.push(preset);
        presets.sort_by(|left, right| left.name.cmp(&right.name));
        self.write(&presets)?;
        Ok(presets)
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
        let parent = self
            .path
            .parent()
            .ok_or_else(|| "Preset path has no parent".to_string())?;
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let content = serde_json::to_string_pretty(presets).map_err(|error| error.to_string())?;
        fs::write(&self.path, content).map_err(|error| error.to_string())
    }
}
