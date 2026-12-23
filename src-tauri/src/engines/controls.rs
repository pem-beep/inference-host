//! Definitions own the flags and their order. A preset holds only selected values.
use super::Cli;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Integer,
    Number,
    Choice,
    Boolean,
}

// Omitted fields have no effect. Reject explicit nulls instead of silently
// turning a malformed default or constraint into an omitted one.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Control {
    id: String,
    label: String,
    pub(super) flag: String,
    #[serde(rename = "type")]
    kind: Kind,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    min: Option<f64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    max: Option<f64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    options: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    default: Option<Value>,
}

fn safe_integer(n: f64) -> bool {
    n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0
}

impl Control {
    fn validate(&self) -> Result<(), String> {
        if !self.id.starts_with(|c: char| c.is_ascii_alphabetic())
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            || matches!(self.id.as_str(), "constructor" | "prototype")
        {
            return Err("invalid id".into());
        }
        if self.label.trim().is_empty() || self.label.contains(char::is_control) {
            return Err("expected a nonempty label".into());
        }
        if self.min.is_some() || self.max.is_some() {
            if !matches!(self.kind, Kind::Integer | Kind::Number) {
                return Err("only numeric controls accept min and max".into());
            }
            if matches!(self.kind, Kind::Integer)
                && self.min.into_iter().chain(self.max).any(|n| !safe_integer(n))
            {
                return Err("min and max must be safe integers".into());
            }
            if matches!((self.min, self.max), (Some(min), Some(max)) if min > max) {
                return Err("min exceeds max".into());
            }
        }
        if matches!(self.kind, Kind::Choice) {
            let options = self.options.as_deref().unwrap_or_default();
            if options.is_empty()
                || options.iter().collect::<BTreeSet<_>>().len() != options.len()
                || options.iter().any(|s| {
                    s.is_empty()
                        || s.starts_with('-')
                        || s.contains(['{', '}'])
                        || s.contains(char::is_whitespace)
                        || s.contains(char::is_control)
                })
            {
                return Err("expected unique, nonempty options without flags, braces or whitespace".into());
            }
        } else if self.options.is_some() {
            return Err("only choice controls accept options".into());
        }
        if let Some(value) = &self.default {
            self.append(value, &mut Vec::new())
                .map_err(|e| format!("invalid default: {e}"))?;
        }
        Ok(())
    }

    fn append(&self, value: &Value, out: &mut Vec<String>) -> Result<(), String> {
        let rendered = match self.kind {
            Kind::Boolean => {
                if value.as_bool().ok_or("expected a boolean")? {
                    out.push(self.flag.clone());
                }
                return Ok(());
            }
            Kind::Choice => {
                let selected = value.as_str().ok_or("expected a choice")?;
                self.options
                    .iter()
                    .flatten()
                    .find(|s| *s == selected)
                    .ok_or("choose one of the available options")?
                    .clone()
            }
            Kind::Integer | Kind::Number => {
                let n = value
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or("expected a finite number")?;
                if matches!(self.kind, Kind::Integer) && !safe_integer(n) {
                    return Err("expected a safe integer".into());
                }
                if let Some(min) = self.min
                    && n < min
                {
                    return Err(format!("minimum is {min}"));
                }
                if let Some(max) = self.max
                    && n > max
                {
                    return Err(format!("maximum is {max}"));
                }
                n.to_string()
            }
        };
        out.extend([self.flag.clone(), rendered]);
        Ok(())
    }
}

impl Cli {
    pub(super) fn validate_controls(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for (index, control) in self.controls.iter().enumerate() {
            if !ids.insert(&control.id) {
                return Err(format!("cli.controls[{index}] repeats id {}", control.id));
            }
            control
                .validate()
                .map_err(|e| format!("cli.controls[{index}] ({}): {e}", control.id))?;
        }
        Ok(())
    }

    // Used only for a fresh preview. An older saved preset never acquires new flags.
    pub(super) fn control_defaults(&self) -> BTreeMap<String, Value> {
        self.controls
            .iter()
            .filter_map(|c| Some((c.id.clone(), c.default.clone()?)))
            .collect()
    }

    pub(super) fn append_controls(
        &self,
        values: &BTreeMap<String, Value>,
        out: &mut Vec<String>,
    ) -> Result<(), String> {
        if let Some(id) = values
            .keys()
            .find(|id| !self.controls.iter().any(|c| &c.id == *id))
        {
            return Err(format!("Unknown engine control {id}. Remove it from the preset."));
        }
        for control in &self.controls {
            if let Some(value) = values.get(&control.id) {
                control
                    .append(value, out)
                    .map_err(|e| format!("{} ({}): {e}", control.label, control.id))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Preset;
    use serde_json::json;
    use std::path::Path;

    fn controls() -> Value {
        json!([
            {"id":"threads","label":"Threads","type":"integer","min":0,"max":16,"default":4,"flag":"--threads"},
            {"id":"ratio","label":"Ratio","type":"number","min":0,"max":1,"flag":"--ratio"},
            {"id":"mode","label":"Mode","type":"choice","options":["fast","slow"],"flag":"--mode"},
            {"id":"flash","label":"Flash","type":"boolean","flag":"--flash"}
        ])
    }

    fn cli(controls: Value) -> Result<Cli, String> {
        let cli: Cli = serde_json::from_value(json!({
            "args":["--model","{model}","--fixed=foo"], "env":"EXAMPLE_SERVER", "extension":"gguf",
            "optionalArgs":[["--temp","{temperature}"]], "kvPoolFlag":"--pool", "controls":controls
        }))
        .map_err(|e| e.to_string())?;
        cli.validate_arguments()?;
        Ok(cli)
    }

    #[test]
    fn old_presets_omit_defaults_and_explicit_values_follow_definition_order() {
        let cli = cli(controls()).unwrap();
        let mut p: Preset = serde_json::from_value(json!({
            "schemaVersion":1, "name":"Old", "runtime":{
                "backend":"Example","model":"m.gguf","modelId":"m","context":8192,"concurrency":1,"kvType":"f16"
            }, "generation":serde_json::from_str::<Value>(include_str!("../../../src/generationDefaults.json")).unwrap()
        })).unwrap();
        let run = |p: &Preset| cli.arguments(Path::new("m.gguf"), p).unwrap();
        assert_eq!(run(&p), ["--model", "m.gguf", "--fixed=foo"]);
        assert!(
            serde_json::to_value(&p.runtime)
                .unwrap()
                .get("controls")
                .is_none()
        );
        p.runtime.controls = cli.control_defaults();
        assert_eq!(&run(&p)[3..], ["--threads", "4"]);
        p.runtime.controls = serde_json::from_value(json!({
            "flash":true,"mode":"fast","threads":0,"ratio":0.5
        }))
        .unwrap();
        assert_eq!(
            &run(&p)[3..],
            ["--threads", "0", "--ratio", "0.5", "--mode", "fast", "--flash"]
        );
        p.runtime.controls.insert("flash".into(), false.into());
        assert!(!run(&p).iter().any(|arg| arg == "--flash"));
    }

    #[test]
    fn stale_or_malformed_values_identify_the_offending_control() {
        let cli = cli(controls()).unwrap();
        for (key, value) in [
            ("removed", json!(1)),
            ("threads", json!(0.5)),
            ("threads", json!(17)),
            ("threads", json!("2")),
            ("ratio", json!(-0.01)),
            ("ratio", Value::Null),
            ("mode", json!("--host")),
            ("mode", json!(["fast"])),
            ("flash", json!(1)),
        ] {
            let values = BTreeMap::from([(key.into(), value)]);
            let err = cli.append_controls(&values, &mut vec![]).unwrap_err();
            assert!(err.contains(key), "{err}");
        }
    }

    #[test]
    fn reject_ambiguous_flags_and_invalid_definitions() {
        for flag in [
            "--model",
            "--fixed",
            "--temp",
            "--pool",
            "--flash",
            "--bad flag",
            "--x=1",
        ] {
            let mut c = controls();
            c[0]["flag"] = json!(flag);
            assert!(cli(c).unwrap_err().contains("cli.controls"), "{flag}");
        }
        for (index, field, invalid) in [
            (0, "id", json!("ratio")),
            (0, "id", json!("constructor")),
            (0, "max", json!(-2)),
            (0, "min", json!(0.5)),
            (0, "max", json!(9_007_199_254_740_992i64)),
            (0, "default", json!(22)),
            (1, "default", Value::Null),
            (1, "options", json!([])),
            (2, "options", json!(["slow", "slow"])),
            (2, "options", json!(["--host"])),
            (2, "options", json!([])),
            (2, "default", json!("other")),
            (3, "min", json!(0)),
            (3, "type", json!("text")),
            (3, "args", json!(["--anything"])),
        ] {
            let mut c = controls();
            c[index][field] = invalid.clone();
            assert!(cli(c).is_err(), "{field}={invalid}");
        }
    }
}
