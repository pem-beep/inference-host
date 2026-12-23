use std::{collections::BTreeMap, fs, path::Path};

use crate::domain::{INFERNIX, LLAMA_CPP, ModelInfo, NINFER};

pub mod profiles;

pub const GLIMMER_MODEL: &str = "Muse-Glimmer-1.5-30B-GGUF/Muse-Glimmer-1.5-30B-INT4-Q4_K.gguf";
pub const GLIMMER_DRAFT: &str = "Muse-Glimmer-1.5-30B-GGUF/dflash-Muse-Glimmer-1.5-30B-INT4-Q4_K.gguf";
pub const GLIMMER_VISION: &str = "Muse-Glimmer-1.5-30B-GGUF/mmproj-Muse-Glimmer-1.5-30B-INT4.gguf";

const FAST_MTP_TARGET: &str = "Qwen3.8-27B-Uncensored-HauhauCS-Aggressive-Q4_K_P.gguf";
const FAST_MTP_DRAFT: &str = "Qwen3.8-27B-Uncensored-HauhauCS-Aggressive-FastMTP-32K.gguf";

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

/// Discovery and saved presets must agree on which files can start a server.
pub fn accepts(id: &str, model: &Path) -> bool {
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
            ext.eq_ignore_ascii_case(&cli.extension)
                && model.file_name().is_some_and(|name| name != FAST_MTP_DRAFT)
        }),
    }
}

pub fn discover(model_dir: &Path) -> Result<BTreeMap<String, Vec<ModelInfo>>, String> {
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
            if !accepts(id, &path) {
                continue;
            }
            let fast = id == LLAMA_CPP && file == FAST_MTP_TARGET;
            let acceleration = match id.as_str() {
                crate::domain::BASALT => basalt_drafters(&path),
                _ if fast => Some("FastMTP".into()),
                _ => None,
            };
            models.push(ModelInfo {
                size_bytes: path.metadata().ok().map(|m| m.len()),
                file: file.clone(),
                id: stem.to_owned(),
                label: if fast { format!("{file} [FastMTP]") } else { file.clone() },
                backend: id.clone(),
                acceleration,
                draft_present: fast.then(|| model_dir.join(FAST_MTP_DRAFT).is_file()),
                runtime_defaults: None,
            });
        }
    }

    // Meta ships the model, projector and draft together. Only the target is selectable.
    if model_dir.join(GLIMMER_MODEL).is_file() {
        let has_draft = model_dir.join(GLIMMER_DRAFT).is_file();
        let id = "Muse-Glimmer-1.5-30B";
        result.get_mut(LLAMA_CPP).unwrap().push(ModelInfo {
            size_bytes: model_dir.join(GLIMMER_MODEL).metadata().ok().map(|m| m.len()),
            file: GLIMMER_MODEL.into(),
            id: id.into(),
            label: "Muse Glimmer 1.5 30B (Q4_K)".into(),
            backend: LLAMA_CPP.into(),
            draft_present: Some(has_draft),
            acceleration: has_draft.then(|| "DFlash2".into()),
            runtime_defaults: Some(crate::domain::RuntimeSettings {
                backend: LLAMA_CPP.into(),
                model: GLIMMER_MODEL.into(),
                model_id: id.into(),
                context: 131072,
                concurrency: 1,
                kv_type: "f16".into(),
                kv_capacity: 0,
                kv_pool: None,
                context_capacity_gib: None,
                spec: if has_draft { "dflash2" } else { "none" }.into(),
                vision: model_dir.join(GLIMMER_VISION).is_file(),
                embedding_host: false,
                generation_overrides: Vec::new(),
                controls: Default::default(),
            }),
        });
    }

    for models in result.values_mut() {
        models.sort_by(|left, right| left.file.cmp(&right.file));
    }
    Ok(result)
}

pub fn fast_mtp_draft() -> &'static str {
    FAST_MTP_DRAFT
}

pub fn is_fast_mtp_target(file: &str) -> bool {
    file == FAST_MTP_TARGET
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_target_alone_does_not_prove_a_draft_exists() {
        let dir = std::env::temp_dir().join(format!("fast-pair-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(FAST_MTP_TARGET), []).unwrap();
        let present = || discover(&dir).unwrap()[LLAMA_CPP][0].draft_present;
        assert_eq!(present(), Some(false));
        fs::write(dir.join(FAST_MTP_DRAFT), []).unwrap();
        assert_eq!(present(), Some(true));
        fs::remove_file(dir.join(FAST_MTP_TARGET)).unwrap();
        fs::remove_file(dir.join(FAST_MTP_DRAFT)).unwrap();
        fs::remove_dir(dir).unwrap();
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
