use crate::domain::{LLAMA_CPP, ModelInfo, Preset};
use serde_json::{
    Value,
    value::{RawValue, to_raw_value},
};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Clone)]
pub struct PresetStore {
    path: PathBuf,
}

// Decode each record separately. Keep the original JSON alongside it so unrelated
// edits cannot discard unrecognized fields or rewrite a newer schema.
type Rows = Vec<Box<RawValue>>;

fn decode(row: &RawValue) -> Option<Preset> {
    let mut preset: Preset = serde_json::from_str(row.get()).ok()?;
    if preset.schema_version != 1 || preset.name.trim().is_empty() || !row.get().starts_with('{') {
        return None;
    }
    if preset.runtime.spec.trim().is_empty() {
        preset.runtime.spec = crate::engines::registry()
            .get(&preset.runtime.backend)
            .map(|capability| capability.default_spec.clone())
            .unwrap_or_default();
    }
    Some(preset)
}

fn visible(rows: &Rows) -> Vec<Preset> {
    let mut presets = rows
        .iter()
        .filter_map(|row| decode(row))
        .collect::<Vec<_>>();
    presets.sort_by(|left, right| left.name.cmp(&right.name));
    presets
}

// Only replace known fields on an explicit update. The editor omits cleared
// optional settings from its JSON, so those must also be removed from disk.
fn updated(mut old: Value, preset: &Preset) -> Result<Box<RawValue>, String> {
    let new = serde_json::to_value(preset).map_err(|e| e.to_string())?;
    for field in ["runtime", "generation"] {
        let section = old[field].as_object_mut().ok_or("Invalid preset section")?;
        if field == "runtime" {
            for optional in ["kvPool", "generationOverrides", "controls"] {
                section.remove(optional);
            }
        }
        section.extend(new[field].as_object().unwrap().clone());
    }
    to_raw_value(&old).map_err(|e| e.to_string())
}

impl PresetStore {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            path: data_dir.join("presets.json"),
        }
    }

    fn read(&self) -> Result<Rows, String> {
        let content = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("Could not read {}: {e}", self.path.display())),
        };
        serde_json::from_slice(&content)
            .map_err(|e| format!("Invalid {}: {e}", self.path.display()))
    }

    #[cfg(test)]
    pub fn load(&self) -> Result<Vec<Preset>, String> {
        Ok(visible(&self.read()?))
    }

    pub fn for_desktop(
        &self,
        models: &BTreeMap<String, Vec<ModelInfo>>,
        warnings: &mut Vec<String>,
    ) -> Vec<Preset> {
        let rows = match self.read() {
            Ok(rows) => rows,
            Err(error) => {
                warnings.push(format!("{error}. Repair or restore presets.json and restart. The file was left untouched."));
                return Vec::new();
            }
        };
        // Keep legacy ID migration targeted. llama.cpp aliases belong to the
        // preset and must survive profile changes.
        let mut presets = Vec::new();
        let mut changes = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let Some(mut preset) = decode(row) else {
                continue;
            };
            let r = &mut preset.runtime;
            if r.backend != LLAMA_CPP
                && let Some(model) = models
                    .get(&r.backend)
                    .and_then(|items| items.iter().find(|m| m.file == r.model))
                && r.model_id != model.id
            {
                r.model_id = model.id.clone();
                changes.push((index, &model.id));
            }
            presets.push(preset);
        }
        if presets.len() < rows.len() {
            warnings.push(format!("Skipped {} unreadable or unsupported entries in {}. Repair them and restart. They are preserved on disk.", rows.len() - presets.len(), self.path.display()));
        }
        if !changes.is_empty()
            && let Err(error) = self.edit(|current| {
                for (index, id) in changes {
                    let row = current
                        .get_mut(index)
                        .filter(|r| r.get() == rows[index].get())
                        .ok_or("Presets changed during startup. Reload to retry.")?;
                    let mut value: Value =
                        serde_json::from_str(row.get()).map_err(|e| e.to_string())?;
                    let runtime = value["runtime"]
                        .as_object_mut()
                        .ok_or("Invalid runtime settings")?;
                    runtime.insert("modelId".into(), Value::String(id.clone()));
                    *row = to_raw_value(&value).map_err(|e| e.to_string())?;
                }
                Ok(())
            })
        {
            warnings.push(format!("Could not update saved model IDs. {error}"));
        }
        presets.sort_by(|left, right| left.name.cmp(&right.name));
        presets
    }

    pub fn save(&self, preset: Preset) -> Result<Vec<Preset>, String> {
        self.change(&preset.runtime.backend, &preset.name, Some(&preset), false)
    }

    pub fn add(&self, preset: &Preset) -> Result<(), String> {
        self.change(&preset.runtime.backend, &preset.name, Some(preset), true)
            .map(|_| ())
    }

    pub fn delete(&self, backend: &str, name: &str) -> Result<Vec<Preset>, String> {
        self.change(backend, name, None, false)
    }

    fn change(
        &self,
        backend: &str,
        name: &str,
        preset: Option<&Preset>,
        append_only: bool,
    ) -> Result<Vec<Preset>, String> {
        if name.trim().is_empty() || preset.is_some_and(|p| p.schema_version != 1) {
            return Err("Use a version 1 preset with a name.".into());
        }
        let rows = self.edit(|rows| {
            for (index, row) in rows.iter().enumerate() {
                let old: Value = serde_json::from_str(row.get()).map_err(|e| e.to_string())?;
                if old["name"] != name || old["runtime"]["backend"] != backend {
                    continue;
                }
                if append_only || decode(row).is_none() {
                    return Err("Preset already exists. Choose another name.".into());
                }
                if let Some(preset) = preset {
                    rows[index] = updated(old, preset)?;
                } else {
                    rows.remove(index);
                }
                return Ok(());
            }
            if let Some(preset) = preset {
                rows.push(to_raw_value(preset).map_err(|e| e.to_string())?);
            }
            Ok(())
        })?;
        Ok(visible(&rows))
    }

    fn edit(&self, update: impl FnOnce(&mut Rows) -> Result<(), String>) -> Result<Rows, String> {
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
        let mut rows = self.read()?;
        update(&mut rows)?;
        let content = serde_json::to_vec_pretty(&rows).map_err(|e| e.to_string())?;
        crate::atomic_file::replace(&self.path, &content)
            .map_err(|e| format!("Could not save {}: {e}", self.path.display()))?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        json!({
            "schemaVersion": 1, "name":"Daily", "extra": true,
            "runtime": {"backend":"Basalt", "model":"m.basalt", "modelId":"old",
                "context":8192, "concurrency":1, "kvType":"int8", "kvPool":128,
                "controls":{"threads":4}, "futureRuntime":9},
            "generation": serde_json::from_str::<Value>(include_str!("../../src/generationDefaults.json")).unwrap()
        })
    }

    #[test]
    fn recover_valid_presets_and_preserve_other_records() {
        let dir = tempfile::tempdir().unwrap();
        let store = PresetStore::new(dir.path().into());
        let mut good = fixture();
        good["generation"]["futureSetting"] = json!("kept");
        let mut future = good.clone();
        future["name"] = json!("Future");
        future["schemaVersion"] = json!(2);
        let broken = r#"{"name":"Broken", "runtime":{"backend":"Basalt"}}"#;
        fs::write(&store.path, format!("[{good},{future},{broken}]")).unwrap();
        fs::write(dir.path().join("m.basalt"), []).unwrap();
        let models = crate::model_catalog::discover(dir.path()).unwrap();
        let mut warnings = vec![];
        let mut valid = store.for_desktop(&models, &mut warnings);
        assert_eq!(valid.len(), 1);
        assert!(warnings[0].contains("Skipped 2"));
        let mut p = valid.remove(0);
        assert_eq!(p.runtime.model_id, "m");
        assert_eq!(store.load().unwrap()[0].runtime.model_id, "m");
        p.runtime.controls.clear();
        p.runtime.kv_pool = None;
        store.save(p.clone()).unwrap();
        let rows = store.read().unwrap();
        let saved: Value = serde_json::from_str(rows[0].get()).unwrap();
        assert_eq!(saved["extra"], true);
        assert_eq!(saved["runtime"]["futureRuntime"], 9);
        assert_eq!(saved["generation"]["futureSetting"], "kept");
        assert!(saved["runtime"].get("kvPool").is_none());
        assert!(saved["runtime"].get("controls").is_none());
        for name in ["Future", "Broken"] {
            p.name = name.into();
            assert!(store.save(p.clone()).is_err());
            assert!(store.add(&p).is_err());
            assert!(store.delete("Basalt", name).is_err());
        }
        p.name = "Imported".into();
        store.add(&p).unwrap();
        assert_eq!(store.delete("Basalt", "Daily").unwrap().len(), 1);
        let rows = store.read().unwrap();
        assert_eq!(rows[0].get(), future.to_string());
        assert_eq!(rows[1].get(), broken);
    }

    #[test]
    fn corrupt_list_never_blocks_startup_or_gets_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let store = PresetStore::new(dir.path().into());
        fs::write(&store.path, "[{").unwrap();
        let mut warnings = vec![];
        assert!(
            store
                .for_desktop(&BTreeMap::new(), &mut warnings)
                .is_empty()
        );
        assert!(warnings[0].contains("Repair or restore"));
        assert!(
            store
                .save(serde_json::from_value(fixture()).unwrap())
                .is_err()
        );
        assert!(store.delete("Basalt", "Daily").is_err());
        assert_eq!(fs::read_to_string(&store.path).unwrap(), "[{");
    }
}
