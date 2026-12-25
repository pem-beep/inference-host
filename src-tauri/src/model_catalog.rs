use std::{collections::BTreeMap, fs, path::Path};

use crate::domain::{BASALT, INFERNIX, LLAMA_CPP, ModelInfo, NINFER, RuntimeSettings, STRATA};

pub mod profiles;

// gguf_kv can contain megabytes of tokenizer data. Read only a bounded JSON
// prefix and recognize general.architecture at its actual nesting level.
fn basalt_arch(file: &mut fs::File, offset: u64, size: u64) -> Option<String> {
    use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};
    use std::io::{Read, Seek, SeekFrom};

    struct Find<'a>(&'static str, &'a mut Option<String>);
    impl<'de> DeserializeSeed<'de> for Find<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<(), D::Error> {
            de.deserialize_map(self)
        }
    }
    impl<'de> Visitor<'de> for Find<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("Basalt metadata object")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
            while let Some(key) = map.next_key::<String>()? {
                if key != self.0 {
                    map.next_value::<IgnoredAny>()?;
                } else if key == "gguf_kv" {
                    map.next_value_seed(Find("general.architecture", self.1))?;
                } else {
                    *self.1 = Some(map.next_value()?);
                }
            }
            Ok(())
        }
    }

    const LIMIT: u64 = 64 * 1024;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0; size.min(LIMIT) as usize];
    file.read_exact(&mut bytes).ok()?;
    let mut arch = None;
    let mut de = serde_json::Deserializer::from_slice(&bytes);
    let result = Find("gguf_kv", &mut arch).deserialize(&mut de).and_then(|_| de.end());
    // Only our read limit can justify an incomplete object after a complete field.
    if result.is_err_and(|error| size <= LIMIT || !error.is_eof()) {
        return None;
    }
    arch.filter(|name| !name.is_empty() && name.len() <= 64)
}

#[derive(Default)]
struct BasaltPack {
    arch: Option<String>,
    dflash: bool,
    mtp: bool,
}

impl BasaltPack {
    fn can_select_drafter(&self) -> bool {
        self.arch.as_deref() == Some("qwen4exp") && self.dflash && self.mtp
    }

    fn acceleration(&self) -> Option<String> {
        match (self.dflash, self.mtp) {
            (true, true) => Some("DFlash2 + MTP".into()),
            (true, false) => Some("DFlash2".into()),
            (false, true) => Some("MTP".into()),
            _ => None,
        }
    }
}

// Basalt v2/v3 uses a 64 KiB section directory. Only read metadata in the
// selected part. A draft section indicates availability, not a runtime choice.
fn basalt_pack(path: &Path) -> Option<BasaltPack> {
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
    let mut pack = BasaltPack::default();
    let mut meta = None;
    for entry in table.chunks_exact(128) {
        let offset = u64::from_le_bytes(entry[64..72].try_into().ok()?);
        let size = u64::from_le_bytes(entry[72..80].try_into().ok()?);
        if size == 0 || offset < 65536 || offset.checked_add(size)? > len || entry[112] != 0 {
            continue;
        }
        match entry[..64].split(|b| *b == 0).next()? {
            b"dflash2" => pack.dflash = true,
            b"mtp/dense" => pack.mtp = true,
            b"meta" => meta = Some((offset, size)),
            _ => {}
        }
    }
    pack.arch = meta.and_then(|(offset, size)| basalt_arch(&mut file, offset, size));
    Some(pack)
}

pub fn validate_basalt_drafter(runtime: &RuntimeSettings, model: &Path) -> Result<(), String> {
    if runtime.backend != BASALT
        || !matches!(runtime.controls.get("drafter").and_then(|v| v.as_str()), Some("dflash2" | "mtp"))
    {
        return Ok(());
    }
    if !basalt_pack(model).is_some_and(|p| p.can_select_drafter()) {
        return Err("Choosing a Basalt drafter requires a Qwen4-Exp pack with both DFlash2 and MTP. Choose Automatic or Off.".into());
    }
    Ok(())
}

/// Native servers can open sibling shards. Discovery offers the first shard
/// during a partial download and launch checks that its siblings exist.
fn check_shards(id: &str, file: &str, dir: Option<&Path>) -> Result<(), String> {
    let Some((stem, ext)) = file.rsplit_once('.') else { return Ok(()) };
    let gguf = ext.eq_ignore_ascii_case("gguf");
    if !gguf && id != INFERNIX {
        return Ok(());
    }
    let Some((prefix, count)) = stem.rsplit_once("-of-") else { return Ok(()) };
    let Some((base, index)) = prefix.rsplit_once('-') else { return Ok(()) };
    if ![index, count].iter().all(|s| s.len() == 5 && s.bytes().all(|b| b.is_ascii_digit())) {
        return Ok(());
    }
    let count: u32 = count.parse().unwrap();
    if count < 2 {
        return Ok(());
    }
    if gguf && crate::engines::cli(id)?.docker.is_some() {
        return Err(format!("{id} mounts one model file. Choose a single-file GGUF."));
    }
    if index != "00001" {
        return Err(format!("Select the first model shard: {base}-00001-of-{count:05}.{ext}"));
    }
    let Some(dir) = dir else { return Ok(()) };
    // Infernix can also open .ninfer files. Keep their existing launch policy.
    if ext.eq_ignore_ascii_case("ninfer") {
        return Ok(());
    }
    // Bound filesystem work on untrusted filenames. Include the last shard even for huge sets.
    const MAX_SHARD_CHECKS: usize = 128;
    for i in (2..count).take(MAX_SHARD_CHECKS - 2).chain(std::iter::once(count)) {
        let name = format!("{base}-{i:05}-of-{count:05}.{ext}");
        if !dir.join(&name).is_file() {
            return Err(format!("Missing model shard: {name}. Place all parts in the same folder."));
        }
    }
    Ok(())
}

pub fn validate_model(id: &str, file: &str, dir: &Path) -> Result<(), String> {
    if !matches_file(id, Path::new(file), &profiles::ACTIVE) {
        return Err(format!("{id} cannot start from {file}. Select a compatible model in Models."));
    }
    check_shards(id, file, Some(dir))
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
        INFERNIX => ninfer || ext.eq_ignore_ascii_case("infernix"),
        _ => crate::engines::registry().get(id).and_then(|engine| engine.cli.as_ref()).is_some_and(|cli| {
            ext.eq_ignore_ascii_case(&cli.extension) && !profiles.is_companion(file)
        }),
    }
}

/// Desktop scans both sources independently. Preset imports only need the
/// selected engine's source, so a missing shared folder cannot block Strata.
pub fn catalog(
    model_dir: &Path,
    strata_dir: &Path,
    backend: Option<&str>,
) -> (BTreeMap<String, Vec<ModelInfo>>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut models = if backend == Some(STRATA) {
        BTreeMap::new()
    } else {
        discover(model_dir).unwrap_or_else(|error| {
            warnings.push(error);
            crate::engines::registry().keys().map(|id| (id.clone(), Vec::new())).collect()
        })
    };
    if matches!(backend, None | Some(STRATA)) {
        let prepared = crate::strata::discover(strata_dir).unwrap_or_else(|error| {
            warnings.push(error);
            Vec::new()
        });
        models.insert(STRATA.into(), prepared);
    }
    (models, warnings)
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
                || check_shards(id, &file, None).is_err()
            {
                continue;
            }
            let pack = if id == BASALT { basalt_pack(&path) } else { None };
            models.push(ModelInfo {
                size_bytes: path.metadata().ok().map(|m| m.len()),
                file: file.clone(),
                id: stem.to_owned(),
                label: file.clone(),
                backend: id.clone(),
                acceleration: pack.as_ref().and_then(BasaltPack::acceleration),
                can_select_drafter: pack.as_ref().map(BasaltPack::can_select_drafter),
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
    check_shards(LLAMA_CPP, &profile.file, None).ok()?;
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
        can_select_drafter: None,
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
        assert!(validate_model(LLAMA_CPP, draft, &dir).is_err());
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
        let pack = basalt_pack(&path).unwrap();
        assert_eq!(pack.acceleration().as_deref(), Some("DFlash2 + MTP"));
        assert_eq!(pack.arch, None);
        fs::write(&path, &bytes[..65537]).unwrap();
        assert_eq!(basalt_pack(&path).unwrap().acceleration().as_deref(), Some("MTP"));
        fs::write(&path, &bytes[..80]).unwrap();
        assert!(basalt_pack(&path).is_none());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn discovery_and_launch_agree_on_split_files() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        for ext in ["GGUF", "INFERNIX", "NINFER"] {
            for stem in ["mix-v2-00001-of-00002", "mix-v2-00002-of-00002", "series-2-of-3"] {
                fs::write(dir.join(format!("{stem}.{ext}")), []).unwrap();
            }
        }
        let catalog = discover(dir).unwrap();
        for (id, ext) in [
            (LLAMA_CPP, "GGUF"),
            (INFERNIX, "INFERNIX"),
            (INFERNIX, "NINFER"),
            (NINFER, "NINFER"),
        ] {
            for (stem, expected) in [
                ("mix-v2-00001-of-00002", true),
                ("mix-v2-00002-of-00002", id == NINFER),
                ("series-2-of-3", true),
            ] {
                let file = format!("{stem}.{ext}");
                assert_eq!(catalog[id].iter().any(|m| m.file == file), expected, "{id} {file}");
                assert_eq!(validate_model(id, &file, dir).is_ok(), expected, "{id} {file}");
            }
        }
    }

    #[test]
    fn explicit_profiles_cannot_reintroduce_later_shards() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        fs::create_dir(dir.join("nested")).unwrap();
        fs::write(dir.join("nested/model-00002-of-00002.gguf"), []).unwrap();
        let file = dir.join("profiles.json");
        fs::write(&file, r#"{"version":1,"models":[{"file":"nested/model-00002-of-00002.gguf"}]}"#).unwrap();
        let profiles = profiles::Profiles::load(Some(&file));
        assert!(profiles.get("nested/model-00002-of-00002.gguf").is_some());
        assert!(discover_with(dir, &profiles).unwrap()[LLAMA_CPP].is_empty());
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
