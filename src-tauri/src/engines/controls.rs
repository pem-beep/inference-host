//! Definitions own the flags and their order. A preset holds only selected values.
use super::Cli;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged, deny_unknown_fields, rename_all_fields = "camelCase")]
enum Condition {
    Equals { control: String, equals: Value },
    NotEquals { control: String, not_equals: Value },
}

impl Condition {
    fn validate(&self, earlier: &[Control]) -> Result<(), String> {
        let (id, expected) = match self {
            Self::Equals { control, equals } => (control, equals),
            Self::NotEquals {
                control,
                not_equals,
            } => (control, not_equals),
        };
        let parent = earlier
            .iter()
            .find(|c| {
                &c.id == id && c.when.is_none() && matches!(c.kind, Kind::Boolean | Kind::Choice)
            })
            .ok_or("when.control must reference an earlier unconditional boolean or choice")?;
        parent
            .append(expected, &mut Vec::new())
            .map_err(|e| format!("invalid condition on {id}: {e}"))
    }

    fn matches(&self, values: &BTreeMap<String, Value>) -> bool {
        match self {
            Self::Equals { control, equals } => values.get(control) == Some(equals),
            Self::NotEquals {
                control,
                not_equals,
            } => values.get(control) != Some(not_equals),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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
    omit: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    when: Option<Condition>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    inactive_value: Option<Value>,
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
    fn validate(&self, earlier: &[Control]) -> Result<(), String> {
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
                && self
                    .min
                    .into_iter()
                    .chain(self.max)
                    .any(|n| !safe_integer(n))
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
                return Err(
                    "expected unique, nonempty options without flags, braces or whitespace".into(),
                );
            }
            if self.omit.as_ref().is_some_and(|s| !options.contains(s)) {
                return Err("omit must be a listed option".into());
            }
        } else if self.options.is_some() || self.omit.is_some() {
            return Err("only choice controls accept options and omit".into());
        }
        if let Some(condition) = &self.when {
            condition.validate(earlier)?;
        }
        if let Some(value) = &self.inactive_value {
            // Only an explicit parent selection may add an argument to an old preset.
            if !matches!(self.kind, Kind::Integer | Kind::Number)
                || !matches!(self.when, Some(Condition::NotEquals { .. }))
            {
                return Err("inactiveValue requires a numeric control with when.notEquals".into());
            }
            self.numeric_value(value)
                .map_err(|e| format!("invalid inactiveValue: {e}"))?;
        }
        if let Some(value) = &self.default {
            self.append(value, &mut Vec::new())
                .map_err(|e| format!("invalid default: {e}"))?;
        }
        Ok(())
    }

    fn numeric_value(&self, value: &Value) -> Result<f64, String> {
        let n = value
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or("expected a finite number")?;
        if matches!(self.kind, Kind::Integer) && !safe_integer(n) {
            return Err("expected a safe integer".into());
        }
        Ok(n)
    }

    fn append_selected(
        &self,
        values: &BTreeMap<String, Value>,
        out: &mut Vec<String>,
    ) -> Result<(), String> {
        if self
            .when
            .as_ref()
            .is_some_and(|condition| !condition.matches(values))
        {
            // The definition's literal may be outside the selectable range.
            if let Some(value) = &self.inactive_value {
                out.extend([self.flag.clone(), self.numeric_value(value)?.to_string()]);
            }
        } else if let Some(value) = values.get(&self.id) {
            self.append(value, out)?;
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
                if self.omit.as_deref() == Some(selected) {
                    return Ok(());
                }
                self.options
                    .iter()
                    .flatten()
                    .find(|s| *s == selected)
                    .ok_or("choose one of the available options")?
                    .clone()
            }
            Kind::Integer | Kind::Number => {
                let n = self.numeric_value(value)?;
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
    // A replacement may rename flags or add controls. Existing saved values
    // must still have the same meaning, including when they are inactive.
    pub(super) fn preserves_controls(&self, original: &Cli) -> bool {
        // A new field must not start emitting a fallback flag just because
        // an older preset already selected its parent (e.g. drafting off).
        for new in &self.controls {
            if new.inactive_value.is_some()
                && let Some(Condition::NotEquals { control, .. }) = &new.when
                && original.controls.iter().any(|old| &old.id == control)
                && !original.controls.iter().any(|old| old.id == new.id)
            {
                return false;
            }
        }
        original.controls.iter().all(|old| {
            self.controls.iter().any(|new| {
                new.id == old.id
                    && new.kind == old.kind
                    && new.when == old.when
                    && new.omit == old.omit
                    && new.inactive_value == old.inactive_value
                    && new.min.unwrap_or(f64::MIN) <= old.min.unwrap_or(f64::MIN)
                    && new.max.unwrap_or(f64::MAX) >= old.max.unwrap_or(f64::MAX)
                    // Bundled choices can drive host behavior such as vision
                    // in client configs. A new meaning needs host support.
                    && new.options == old.options
            })
        })
    }

    pub(super) fn validate_controls(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for (index, control) in self.controls.iter().enumerate() {
            if !ids.insert(&control.id) {
                return Err(format!("cli.controls[{index}] repeats id {}", control.id));
            }
            control
                .validate(&self.controls[..index])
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
            return Err(format!(
                "Unknown engine control {id}. Remove it from the preset."
            ));
        }
        for control in &self.controls {
            control
                .append_selected(values, out)
                .map_err(|e| format!("{} ({}): {e}", control.label, control.id))?;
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

    fn conditional_controls() -> Value {
        json!([
            {"id":"drafter","label":"Drafter","type":"choice","flag":"--drafter",
             "options":["off","dflash2","mtp"],"omit":"off","default":"off"},
            {"id":"draftWindow","label":"Window","type":"integer","flag":"--spec","min":2,
             "when":{"control":"drafter","notEquals":"off"},"inactiveValue":0,"default":4},
            {"id":"flash","label":"Flash","type":"boolean","flag":"--flash"},
            {"id":"ratio","label":"Ratio","type":"number","flag":"--ratio","max":1,
             "when":{"control":"flash","equals":true}},
            {"id":"fast","label":"Fast","type":"boolean","flag":"--fast",
             "when":{"control":"drafter","equals":"mtp"}}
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
            [
                "--threads",
                "0",
                "--ratio",
                "0.5",
                "--mode",
                "fast",
                "--flash"
            ]
        );
        p.runtime.controls.insert("flash".into(), false.into());
        assert!(!run(&p).iter().any(|arg| arg == "--flash"));
    }

    #[test]
    fn only_explicit_selections_trigger_inactive_values_and_omitted_choices_still_match() {
        let cli = cli(conditional_controls()).unwrap();
        let run = |values: &BTreeMap<String, Value>| {
            let mut args = Vec::new();
            cli.append_controls(values, &mut args).unwrap();
            args
        };
        let mut values = BTreeMap::new();
        assert!(run(&values).is_empty());
        values.insert("drafter".into(), json!("off"));
        assert_eq!(run(&values), ["--spec", "0"]);
        values = cli.control_defaults();
        assert_eq!(run(&values), ["--spec", "0"]);
        values.insert("fast".into(), json!(true));
        values.insert("ratio".into(), json!(0.5));
        values.remove("drafter");
        assert_eq!(run(&values), ["--spec", "4"]);
        values.insert("drafter".into(), json!("mtp"));
        values.insert("flash".into(), json!(true));
        assert_eq!(
            run(&values),
            [
                "--drafter",
                "mtp",
                "--spec",
                "4",
                "--flash",
                "--ratio",
                "0.5",
                "--fast"
            ]
        );
        values.insert("drafter".into(), json!("off"));
        values.insert("flash".into(), json!(false));
        assert_eq!(run(&values), ["--spec", "0"]);
        values.insert("drafter".into(), json!("dflash2"));
        assert_eq!(run(&values), ["--drafter", "dflash2", "--spec", "4"]);
    }

    #[test]
    fn inactive_saved_values_are_ignored_until_reactivated() {
        let cli = cli(conditional_controls()).unwrap();
        let mut values = cli.control_defaults();
        values.insert("draftWindow".into(), json!(0));
        values.insert("ratio".into(), json!("invalid"));
        let mut args = Vec::new();
        cli.append_controls(&values, &mut args).unwrap();
        assert_eq!(args, ["--spec", "0"]);
        values.insert("drafter".into(), json!("mtp"));
        let err = cli.append_controls(&values, &mut vec![]).unwrap_err();
        assert!(err.contains("draftWindow"), "{err}");
        values.remove("draftWindow");
        values.insert("flash".into(), json!(true));
        let err = cli.append_controls(&values, &mut vec![]).unwrap_err();
        assert!(err.contains("ratio"), "{err}");
    }

    #[test]
    fn numeric_inactive_value_round_trips_and_can_exceed_the_active_range() {
        let mut c = conditional_controls();
        c[3]["when"] = json!({"control":"flash","notEquals":false});
        c[3]["inactiveValue"] = json!(1.5);
        let cli = cli(c.clone()).unwrap();
        let serialized = serde_json::to_value(&cli.controls).unwrap();
        assert_eq!(serialized[3]["when"], c[3]["when"]);
        assert_eq!(serialized[3]["inactiveValue"], c[3]["inactiveValue"]);
        let mut args = Vec::new();
        let values = BTreeMap::from([("flash".into(), json!(false))]);
        cli.append_controls(&values, &mut args).unwrap();
        assert_eq!(args, ["--ratio", "1.5"]);
    }

    #[test]
    fn reject_invalid_conditions_and_inactive_values() {
        for invalid in [
            Value::Null,
            json!(["flash", true]),
            json!({"control":"flash"}),
            json!({"control":"flash","equals":true,"notEquals":false}),
            json!({"control":"flash","equals":true,"extra":false}),
            json!({"control":"flash","equals":null}),
            json!({"control":"flash","notEquals":"true"}),
            json!({"control":"drafter","equals":true}),
            json!({"control":"drafter","notEquals":"unknown"}),
            json!({"control":"missing","equals":true}),
            json!({"control":"draftWindow","equals":4}),
            json!({"control":"fast","equals":true}),
        ] {
            let mut c = conditional_controls();
            c[3]["when"] = invalid.clone();
            assert!(cli(c).is_err(), "{invalid}");
        }
        for (index, field, invalid) in [
            (0, "omit", Value::Null),
            (0, "omit", json!("missing")),
            (1, "omit", json!("off")),
            (1, "when", json!({"control":"drafter","equals":"mtp"})),
            (1, "inactiveValue", Value::Null),
            (1, "inactiveValue", json!("0")),
            (1, "inactiveValue", json!(0.5)),
            (1, "inactiveValue", json!(9_007_199_254_740_992i64)),
            (2, "when", json!({"control":"drafter","equals":"mtp"})),
        ] {
            let mut c = conditional_controls();
            c[index][field] = invalid.clone();
            assert!(cli(c).is_err(), "{field}={invalid}");
        }
        let mut c = controls();
        c[0]["inactiveValue"] = json!(0);
        assert!(cli(c).is_err());
        let mut c = controls();
        c[3]["when"] = json!({"control":"threads","equals":4});
        assert!(cli(c).is_err());
        let mut c = conditional_controls();
        c[4]["when"] = json!({"control":"drafter","notEquals":"off"});
        c[4]["inactiveValue"] = json!(0);
        assert!(cli(c).is_err());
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
