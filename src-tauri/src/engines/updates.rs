//! Check a reviewed replacement against the bindings understood by this host.
//! The embedded copy is the compatibility baseline, never a user's preset file.
use super::{Argument, Engine, arguments::valid_flag};
use std::collections::BTreeSet;

impl Engine {
    pub(super) fn validate_update(&self, old: &Self) -> Result<(), String> {
        if self.default_spec != old.default_spec || self.spec_options != old.spec_options {
            return Err("Keep specOptions and defaultSpec for this adapter".into());
        }
        if !old.kv_types.iter().all(|k| self.kv_types.contains(k)) {
            return Err("Keep existing KV formats for saved presets".into());
        }
        if self.generation_efforts != old.generation_efforts {
            return Err("Keep the original reasoning effort levels".into());
        }

        // Engine::validate has already checked the adapter kind for this ID.
        if let (Some(cli), Some(base)) = (&self.cli, &old.cli) {
            if cli.env != base.env || cli.extension != base.extension || cli.metrics != base.metrics
            {
                return Err("Keep the executable key, model extension and metrics adapter".into());
            }
            for (flag, value) in [("--host", "127.0.0.1"), ("--port", "8080")] {
                let mut args = cli.args.iter().enumerate().filter(|(_, arg)| {
                    matches!(arg, Argument::Literal(s) if s.split('=').next() == Some(flag))
                });
                let valid = args.next().is_some_and(|(i, arg)| {
                    matches!(arg, Argument::Literal(s) if s == flag)
                        && matches!(cli.args.get(i+1), Some(Argument::Literal(s)) if s == value)
                });
                if !valid || args.next().is_some() {
                    return Err(format!("Keep the local endpoint binding {flag} {value}"));
                }
            }
            let bindings = |args: &[Argument]| {
                args.iter()
                    .filter(|a| !matches!(a, Argument::Literal(_)))
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let mut remaining = bindings(&cli.args);
            for token in bindings(&base.args) {
                let Some(index) = remaining.iter().position(|a| a == &token) else {
                    return Err(format!("Missing required binding {token:?}"));
                };
                remaining.swap_remove(index);
            }
            if !remaining.is_empty() {
                return Err("Keep required bindings unchanged. Use optionalArgs or controls for new settings".into());
            }
            if !base
                .optional_args
                .iter()
                .all(|(_, token)| cli.optional_args.iter().any(|(_, t)| t == token))
                || (base.kv_pool_flag.is_some() && cli.kv_pool_flag.is_none())
                || !cli.preserves_controls(base)
            {
                return Err(
                    "Keep existing optional bindings, control IDs and supported values".into(),
                );
            }
        }
        if let (Some(args), Some(base)) = (&self.adapter_args, &old.adapter_args) {
            let mut flags = BTreeSet::new();
            if args.len() != base.len()
                || !base
                    .iter()
                    .all(|(_, token)| args.iter().any(|(_, t)| t == token))
                || !args.iter().all(|(flag, _)| {
                    valid_flag(flag)
                        && !matches!(flag.as_str(), "--host" | "--port")
                        && flags.insert(flag)
                })
            {
                return Err("Use one distinct flag for each existing adapter binding".into());
            }
        }
        if let (Some(fields), Some(base)) = (&self.sampling_config, &old.sampling_config) {
            let mut names = BTreeSet::new();
            if fields.keys().ne(base.keys())
                || !fields
                    .values()
                    .all(|key| !key.trim().is_empty() && names.insert(key))
            {
                return Err("Keep the sampling fields and give each a distinct key".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn check(file: &str, field: &str, replacement: Value) -> Result<(), String> {
        let mut def: Value = serde_json::from_str(file).unwrap();
        let old = serde_json::from_value(def["engine"].clone()).unwrap();
        *def["engine"].pointer_mut(field).unwrap() = replacement;
        let updated: Engine = serde_json::from_value(def["engine"].take()).unwrap();
        updated.validate(def["id"].as_str().unwrap())?;
        updated.validate_update(&old)
    }

    #[test]
    fn additive_controls_and_flag_renames_keep_saved_bindings() {
        let basalt = include_str!("../../../engines/basalt.json");
        check(basalt, "/cli/controls/1/flag", json!("--draft-window")).unwrap();
        check(basalt, "/cli/controls/1/max", json!(64)).unwrap();
        for (path, bad) in [
            ("/cli/env", json!("OTHER_SERVER")),
            ("/cli/extension", json!("gguf")),
            ("/cli/args/4", json!("fixed-alias")),
            ("/cli/args/6", json!("0.0.0.0")),
            ("/cli/args/8", json!("9999")),
            ("/cli/optionalArgs", json!([])),
            ("/cli/controls/1/min", json!(8)),
            ("/cli/controls/1/inactiveValue", json!(1)),
            ("/cli/controls/2/id", json!("images")),
            ("/cli/controls/2/options", json!(["off"])),
            (
                "/cli/controls/2/options",
                json!(["off", "dynamic", "cpu", "other"]),
            ),
            ("/kvTypes", json!(["int8"])),
        ] {
            assert!(check(basalt, path, bad).is_err(), "{path}");
        }
    }

    #[test]
    fn new_controls_cannot_emit_flags_for_existing_parent_selections() {
        let basalt = include_str!("../../../engines/basalt.json");
        let mut controls =
            serde_json::from_str::<Value>(basalt).unwrap()["engine"]["cli"]["controls"].take();
        controls.as_array_mut().unwrap().push(json!({
            "id": "newWindow", "type": "integer", "label": "New window", "flag": "--another",
            "when": {"control": "drafter", "notEquals": "off"}, "inactiveValue": 0
        }));
        assert!(check(basalt, "/cli/controls", controls).is_err());
    }

    #[test]
    fn adapter_updates_cannot_drop_or_duplicate_generation_bindings() {
        let ninfer = include_str!("../../../engines/ninfer.json");
        let strata = include_str!("../../../engines/strata.json");
        check(ninfer, "/adapterArgs/0/0", json!("--response-limit")).unwrap();
        assert!(check(ninfer, "/adapterArgs/0/0", json!("--temperature")).is_err());
        assert!(check(ninfer, "/adapterArgs", json!([])).is_err());
        assert!(check(strata, "/samplingConfig/temperature", json!("top_k")).is_err());
    }
}
