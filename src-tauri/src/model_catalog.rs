use std::{collections::BTreeMap, fs, path::Path};

use crate::domain::{INFERNIX, LLAMA_CPP, ModelInfo, NINFER};

pub mod profiles;

// Basalt v2/v3 uses a 64 KiB section directory. Read only that directory,
// never the weights. A section indicates availability, not a runtime choice.
fn basalt_drafters(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0u8; 64];
    file.read_exact(&mut header).ok()?;
    let version = u32::from_le_bytes(header[8..12].try_into().ok()?);
    let count = u32::from_le_bytes(header[12..16].try_into().ok()?);
    if &header[..8] != b"BASALTMF" || !matches!(version, 2 | 3) || count > 511 {
        return None;
    }
    let len = file.metadata().ok()?.len();
    let mut table = vec![0; count as usize * 128];
    file.read_exact(&mut table).ok()?;
    let (mut dflash, mut mtp) = (false, false);
    for entry in table.chunks_exact(128) {
        let offset = u64::from_le_bytes(entry[64..72].try_into().ok()?);
        let size = u64::from_le_bytes(entry[72..80].try_into().ok()?);
        if size == 0 || offset < 65536 || offset.checked_add(size)? > len || entry[112] != 0 {
            continue;
        }
        match entry[..64].split(|b| *b == 0).next()? {
            b"dflash2" => dflash = true,
            b"mtp/dense" => mtp = true,
            _ => {}
        }
    }
    match (dflash, mtp) {
        (true, true) => Some("DFlash2 + MTP".into()),
        (true, false) => Some("DFlash2".into()),
        (false, true) => Some("MTP".into()),
        _ => None,
    }
}

/// Compare model-root-relative names, just as saved presets do.
pub fn accepts(id: &str, model: &Path) -> bool {
    matches_file(id, model, &profiles::ACTIVE)
}

fn matches_file(id: &str, model: &Path, profiles: &profiles::Profiles) -> bool {
    let Some(file) = model.to_str() else { return false };
    if file.contains(['/', '\\', ':']) {
        return id == LLAMA_CPP && profiles.get(file).is_some();
    }
    let Some(ext) = model.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    let ninfer = ext.eq_ignore_ascii_case("ninfer");
    match id {
        NINFER => ninfer,
        INFERNIX => {
            // Multi-part artifacts are opened through their first shard.
            let later_shard = model.file_stem()
                .and_then(|s| s.to_str())
                .and_then(|stem| stem.rsplit_once("-of-"))
                .and_then(|(left, _)| left.rsplit_once('-'))
                .and_then(|(_, n)| n.parse::<u32>().ok())
                .is_some_and(|n| n > 1);
            (ninfer || ext.eq_ignore_ascii_case("infernix")) && !later_shard
        }
        _ => crate::engines::registry().get(id).and_then(|engine| engine.cli.as_ref()).is_some_and(|cli| {
            ext.eq_ignore_ascii_case(&cli.extension) && !profiles.is_companion(file)
        }),
    }
}

pub fn discover(model_dir: &Path) -> Result<BTreeMap<String, Vec<ModelInfo>>, String> {
    discover_with(model_dir, &profiles::ACTIVE)
}

fn discover_with(model_dir: &Path, profiles: &profiles::Profiles) -> Result<BTreeMap<String, Vec<ModelInfo>>, String> {
    let mut result: BTreeMap<String, Vec<ModelInfo>> = crate::engines::registry()
        .keys().map(|id| (id.clone(), Vec::new())).collect();
    let entries = fs::read_dir(model_dir)
        .map_err(|error| format!("Cannot read {}: {error}", model_dir.display()))?;

    for entry in entries {
        let path = entry.map_err(|error| error.to_string())?.path();
        if !path.is_file() {
            continue;
        }
        let Some(file) = path
            .file_name()
            .and_then(|value| value.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(&file);
        for (id, models) in &mut result {
            if !matches_file(id, Path::new(&file), profiles)
                || (id == LLAMA_CPP && profiles.get(&file).is_some())
            {
                continue;
            }
            models.push(ModelInfo {
                size_bytes: path.metadata().ok().map(|m| m.len()),
                file: file.clone(),
                id: stem.to_owned(),
                label: file.clone(),
                backend: id.clone(),
                acceleration: if id == crate::domain::BASALT { basalt_drafters(&path) } else { None },
                draft_present: None,
                projector_present: None,
                runtime_defaults: None,
            });
        }
    }

    // Only declared targets can appear below the root. Never recurse into model folders.
    result.get_mut(LLAMA_CPP).unwrap().extend(
        profiles.models.values().filter_map(|profile| profile_model(model_dir, profile))
    );
    for models in result.values_mut() {
        models.sort_by(|left, right| left.file.cmp(&right.file));
    }
    Ok(result)
}

fn profile_model(dir: &Path, profile: &profiles::Profile) -> Option<ModelInfo> {
    let path = profiles::resolve(dir, &profile.file).ok()?;
    let draft_present = profile.draft.as_ref().map(|d| profiles::resolve(dir, &d.file).is_ok());
    let projector_present = profile.projector.as_ref().map(|p| profiles::resolve(dir, p).is_ok());
    let fast = profile.is_fast_mtp();
    let dflash2 = profile.supports_dflash2() && draft_present == Some(true);
    let engine = &crate::engines::registry()[LLAMA_CPP];
    // Preserve the original FastMTP preset. A new, removable profile must
    // record that server choice so removal cannot silently switch servers.
    let has_defaults = !fast || profile.is_custom();
    Some(ModelInfo {
        size_bytes: path.metadata().ok().map(|m| m.len()),
        file: profile.file.clone(),
        id: profile.id().into(),
        label: profile.label.clone().unwrap_or_else(|| {
            if fast { format!("{} [FastMTP]", profile.file) } else { profile.file.clone() }
        }),
        backend: LLAMA_CPP.into(),
        draft_present,
        projector_present,
        acceleration: if fast { Some("FastMTP".into()) } else { dflash2.then(|| "DFlash2".into()) },
        runtime_defaults: has_defaults.then(|| crate::domain::RuntimeSettings {
            backend: LLAMA_CPP.into(),
            model: profile.file.clone(),
            model_id: profile.id().into(),
            context: profile.context.or_else(|| engine.default_context.map(|n| n.get())).unwrap_or(65536),
            concurrency: engine.default_concurrency.map(|n| n.get()).unwrap_or(1),
            kv_type: engine.default_kv_type.clone(),
            kv_capacity: 0,
            kv_pool: None,
            context_capacity_gib: None,
            spec: if fast {
                "fastMtp".into()
            } else if dflash2 {
                "dflash2".into()
            } else {
                engine.default_spec.clone()
            },
            vision: projector_present == Some(true),
            embedding_host: false,
            generation_overrides: Vec::new(),
            controls: Default::default(),
        }),
    })
}

pub fn is_fast_mtp_target(file: &str) -> bool {
    profiles::find(file).is_some_and(profiles::Profile::is_fast_mtp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_target_alone_does_not_prove_a_draft_exists() {
        let dir = std::env::temp_dir().join(format!("fast-pair-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let profile = profiles::builtin(profiles::DraftKind::FastMtp);
        let draft = &profile.draft.as_ref().unwrap().file;
        fs::write(dir.join(&profile.file), []).unwrap();
        let model = discover(&dir).unwrap()[LLAMA_CPP][0].clone();
        assert_eq!(model.draft_present, Some(false));
        assert_eq!(model.acceleration.as_deref(), Some("FastMTP"));
        assert_eq!(model.id, "Qwen3.8-27B-Uncensored-HauhauCS-Aggressive-Q4_K_P");
        assert_eq!(model.label, format!("{}.gguf [FastMTP]", model.id));
        assert!(model.runtime_defaults.is_none());
        fs::write(dir.join(draft), []).unwrap();
        let catalog = discover(&dir).unwrap();
        assert_eq!(catalog[LLAMA_CPP].len(), 1);
        assert_eq!(catalog[LLAMA_CPP][0].draft_present, Some(true));
        assert!(!accepts(LLAMA_CPP, Path::new(draft)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn glimmer_preserves_the_alias_and_only_defaults_to_available_components() {
        let dir = std::env::temp_dir().join(format!("glimmer-pair-{}", std::process::id()));
        let profile = profiles::builtin(profiles::DraftKind::Dflash2);
        let path = dir.join(&profile.file);
        fs::create_dir(&dir).unwrap();
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(path, []).unwrap();
        let model = || discover(&dir).unwrap()[LLAMA_CPP][0].clone();
        let base = model();
        assert_eq!(base.id, "Muse-Glimmer-1.5-30B");
        assert_eq!(base.label, "Muse Glimmer 1.5 30B (Q4_K)");
        assert_eq!(base.acceleration, None);
        assert_eq!((base.draft_present, base.projector_present), (Some(false), Some(false)));
        let runtime = base.runtime_defaults.unwrap();
        assert_eq!(runtime.spec, "none");
        assert!(!runtime.vision);
        assert_eq!(runtime.context, 131072);
        fs::write(dir.join(&profile.draft.as_ref().unwrap().file), []).unwrap();
        fs::write(dir.join(profile.projector.as_ref().unwrap()), []).unwrap();
        let full = model();
        assert_eq!(full.acceleration.as_deref(), Some("DFlash2"));
        assert_eq!((full.draft_present, full.projector_present), (Some(true), Some(true)));
        let runtime = full.runtime_defaults.unwrap();
        assert_eq!(runtime.spec, "dflash2");
        assert!(runtime.vision);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_profiles_are_explicit_and_do_not_expose_companions_or_siblings() {
        let dir = std::env::temp_dir().join(format!("local-profiles-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("nested")).unwrap();
        for name in ["a.gguf", "draft.gguf", "nested/b.gguf", "nested/unlisted.gguf", "projector.gguf"] {
            fs::write(dir.join(name), []).unwrap();
        }
        let file = dir.join("model-profiles.local.json");
        fs::write(&file, r#"{"version":1,"models":[
            {"file":"a.gguf","alias":"small","label":"Small model","context":8192,
             "draft":{"kind":"dflash2","file":"draft.gguf"}},
            {"file":"nested/b.gguf","projector":"projector.gguf"}
        ]}"#).unwrap();
        let plain = discover_with(&dir, &profiles::Profiles::load(None)).unwrap();
        assert_eq!(plain[LLAMA_CPP].len(), 3);
        assert_eq!(plain[LLAMA_CPP][0].id, "a");
        let profiles = profiles::Profiles::load(Some(&file));
        let catalog = discover_with(&dir, &profiles).unwrap();
        let [a, b] = catalog[LLAMA_CPP].as_slice() else { panic!("Expected exactly two targets") };
        assert_eq!(a.id, "small");
        assert_eq!(a.label, "Small model");
        assert_eq!(a.draft_present, Some(true));
        assert_eq!(a.projector_present, None);
        assert_eq!(a.runtime_defaults.as_ref().unwrap().context, 8192);
        assert_eq!(a.runtime_defaults.as_ref().unwrap().spec, "dflash2");
        assert_eq!(b.file, "nested/b.gguf");
        assert_eq!(b.id, "b");
        assert_eq!(b.draft_present, None);
        assert_eq!(b.projector_present, Some(true));
        assert!(b.runtime_defaults.as_ref().unwrap().vision);
        assert!(matches_file(LLAMA_CPP, Path::new(&b.file), &profiles));
        assert!(!matches_file(INFERNIX, Path::new(&b.file), &profiles));
        assert!(!matches_file(LLAMA_CPP, Path::new("nested/unlisted.gguf"), &profiles));
        assert!(!matches_file(LLAMA_CPP, Path::new("projector.gguf"), &profiles));
        // Persist this server choice even while its required file is absent.
        fs::write(&file, r#"{"version":1,"models":[
            {"file":"a.gguf","draft":{"kind":"fastMtp","file":"missing.gguf"}}
        ]}"#).unwrap();
        let fast = profiles::Profiles::load(Some(&file));
        let catalog = discover_with(&dir, &fast).unwrap();
        let model = &catalog[LLAMA_CPP][0];
        assert_eq!(model.draft_present, Some(false));
        assert_eq!(model.runtime_defaults.as_ref().unwrap().spec, "fastMtp");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn basalt_reports_only_declared_nonempty_drafters() {
        let path = std::env::temp_dir().join(format!("pack-{}.basalt", std::process::id()));
        let mut bytes = vec![0u8; 65538];
        bytes[..8].copy_from_slice(b"BASALTMF");
        bytes[8] = 2;
        bytes[12] = 2;
        for (i, name) in ["mtp/dense", "dflash2"].iter().enumerate() {
            let base = 64 + i * 128;
            bytes[base..base+name.len()].copy_from_slice(name.as_bytes());
            bytes[base+64..base+72].copy_from_slice(&(65536u64 + i as u64).to_le_bytes());
            bytes[base+72] = 1;
        }
        fs::write(&path, &bytes).unwrap();
        assert_eq!(basalt_drafters(&path).as_deref(), Some("DFlash2 + MTP"));
        fs::write(&path, &bytes[..65537]).unwrap();
        assert_eq!(basalt_drafters(&path).as_deref(), Some("MTP"));
        fs::write(&path, &bytes[..80]).unwrap();
        assert_eq!(basalt_drafters(&path), None);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn infernix_discovers_compatible_models_and_only_first_shard() {
        let dir = std::env::temp_dir().join(format!("infernix-catalog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let names = [
            "base.NINFER",
            "large-00001-of-00003.INFERNIX",
            "large-00002-of-00003.infernix",
            "large-00003-of-00003.infernix",
            "other.gguf",
        ];
        for name in names {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let catalog = discover(&dir).unwrap();
        let files: Vec<_> = catalog[INFERNIX].iter().map(|m| m.file.as_str()).collect();
        assert_eq!(files, ["base.NINFER", "large-00001-of-00003.INFERNIX"]);
        assert_eq!(catalog[NINFER].len(), 1);
        for name in names {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        std::fs::remove_dir(&dir).unwrap();
    }
}
