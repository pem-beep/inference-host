//! Host contract for any folder of local definitions. The Node runner supplies
//! throwaway models and presets generated with the real TypeScript defaults.
use super::{cli, registry, warnings};
use crate::{command_builder, model_catalog, preset_store::PresetStore, settings};

#[test]
#[ignore = "run via npm run check:engines with isolated fixtures"]
fn editor_presets_plan_without_launching() {
    let work = std::env::var_os("INFERENCE_HOST_FIXTURE").expect("Use npm run check:engines");
    assert!(warnings().is_empty(), "{}", warnings().join("\n"));
    let paths = settings::load();
    assert_eq!(paths.data_dir, std::path::Path::new(&work));
    assert_eq!(paths.model_dir, paths.data_dir);
    let presets = PresetStore::new(paths.data_dir.clone()).load().unwrap();
    assert!(!presets.is_empty());
    let models = model_catalog::discover(&paths.model_dir).unwrap();

    for preset in presets {
        let runtime = &preset.runtime;
        let id = &runtime.backend;
        let engine = &registry()[id];
        let definition = cli(id).unwrap();
        // An option list that never reaches the command is a misleading binding.
        let ui = serde_json::to_value(engine).unwrap();
        let args = ui["cli"]["args"].as_array().unwrap();
        for (choices, token) in [(&engine.kv_types, "{kv}"), (&engine.spec_options, "{spec}")] {
            assert!(
                choices.len() <= 1 || args.iter().any(|arg| arg == token),
                "{id} advertises multiple choices but cli.args omits {token}"
            );
        }
        let model = models[id]
            .iter()
            .find(|m| m.file == runtime.model)
            .unwrap_or_else(|| panic!("{id} did not discover its test model"));
        assert_eq!(model.id, runtime.model_id, "{id} alias");
        assert_eq!(runtime.kv_type, engine.default_kv_type, "{id} KV type");
        assert_eq!(runtime.spec, engine.default_spec, "{id} speculation");
        assert_eq!(
            runtime.context,
            engine.default_context.map_or(65536, |n| n.get()),
            "{id} context"
        );
        assert_eq!(
            runtime.concurrency,
            engine.default_concurrency.map_or(1, |n| n.get()),
            "{id} slots"
        );

        let plan = |quiet| {
            command_builder::launch(&paths, &preset, quiet)
                .unwrap_or_else(|e| panic!("{id} could not build a launch plan: {e}"))
        };
        let normal = plan(false);
        let quiet = plan(true);
        // The setup skill must round-trip through the same planner as the UI.
        let file = paths.data_dir.join("new-preset.json");
        let mut imported = preset.clone();
        imported.name = "Skill import".into();
        std::fs::write(&file, serde_json::to_vec(&imported).unwrap()).unwrap();
        let output = super::preview::add_preset(&file).unwrap();
        let result: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(result["plan"], serde_json::to_value(&normal).unwrap());
        assert!(super::preview::add_preset(&file).is_err());
        let (kind, target) = if definition.docker.is_some() {
            assert_eq!(normal.program, "docker");
            let mut expected = normal.args.clone();
            expected.insert(1, "--log-driver=none".into());
            assert_eq!(quiet.args, expected, "{id} Docker privacy flags");
            ("Docker", format!("/models/{}", model.file))
        } else {
            assert_eq!(
                normal.program,
                paths.model_dir.join("fake.exe").display().to_string()
            );
            assert_eq!(normal.args, quiet.args, "{id} native arguments");
            (
                "native",
                paths.model_dir.join(&model.file).display().to_string(),
            )
        };
        assert!(
            normal.args.contains(&target),
            "{id} must pass the model as a single argument"
        );
        if let Some(flag) = &definition.kv_pool_flag {
            assert!(!normal.args.contains(flag), "{id} reserved KV by default");
            let mut selected = preset.clone();
            selected.runtime.kv_pool = Some(crate::domain::KvPool::Full);
            let args = command_builder::launch(&paths, &selected, false).unwrap().args;
            assert_eq!(&args[normal.args.len()..], [flag.as_str(), "full"]);
        }
        // Opting in to one value must leave all other optional flags out.
        for (flag, token) in &definition.optional_args {
            assert!(!normal.args.contains(flag), "{id} sent {flag} by default");
            let mut selected = preset.clone();
            selected.runtime.generation_overrides = vec![*token];
            let args = command_builder::launch(&paths, &selected, false).unwrap().args;
            assert_eq!(args.len(), normal.args.len() + 2, "{id} {flag}");
            assert!(args.starts_with(&normal.args), "{id} changed fixed arguments");
            assert_eq!(&args[normal.args.len()], flag);
        }
        println!(
            "Verified {id} ({kind}) with {} launch arguments",
            normal.args.len()
        );
    }
}
