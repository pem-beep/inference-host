//! Template language for both native and Docker engines. Each JSON string
//! becomes exactly one argument. Never split or reinterpret substituted values.
use super::{Cli, Preset};
use crate::domain::KvPool;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub(super) enum Argument {
    Token(Token),
    Generation(GenerationToken),
    Literal(String),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) enum Token {
    #[serde(rename = "{model}")]
    Model,
    #[serde(rename = "{alias}")]
    Alias,
    #[serde(rename = "{context}")]
    Context,
    #[serde(rename = "{totalContext}")]
    TotalContext,
    #[serde(rename = "{concurrency}")]
    Concurrency,
    #[serde(rename = "{kv}")]
    Kv,
    #[serde(rename = "{spec}")]
    Spec,
}

/// The same tokens can be unconditional in args or opt-in in optionalArgs.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum GenerationToken {
    #[serde(rename = "{maxTokens}")]
    MaxTokens,
    #[serde(rename = "{temperature}")]
    Temperature,
    #[serde(rename = "{topK}")]
    TopK,
    #[serde(rename = "{topP}")]
    TopP,
    #[serde(rename = "{minP}")]
    MinP,
    #[serde(rename = "{presencePenalty}")]
    PresencePenalty,
    #[serde(rename = "{frequencyPenalty}")]
    FrequencyPenalty,
    #[serde(rename = "{repeatPenalty}")]
    RepeatPenalty,
    #[serde(rename = "{reasoningEffort}")]
    ReasoningEffort,
}

impl GenerationToken {
    pub(crate) fn render(self, g: &crate::domain::GenerationSettings) -> String {
        match self {
            Self::MaxTokens => g.max_tokens.to_string(),
            Self::Temperature => g.temperature.to_string(),
            Self::TopK => g.top_k.to_string(),
            Self::TopP => g.top_p.to_string(),
            Self::MinP => g.min_p.to_string(),
            Self::PresencePenalty => g.presence_penalty.to_string(),
            Self::FrequencyPenalty => g.frequency_penalty.to_string(),
            Self::RepeatPenalty => g.repeat_penalty.to_string(),
            Self::ReasoningEffort => g.reasoning_effort.clone(),
        }
    }
}

pub(super) fn valid_flag(flag: &str) -> bool {
    flag.starts_with('-') && !flag.trim_start_matches('-').is_empty()
        && !flag.contains(['{', '}', '=']) && !flag.contains(char::is_whitespace) && !flag.contains(char::is_control)
}

impl Cli {
    pub(super) fn binds_session_context(&self) -> bool {
        self.binds(Token::Context) || (self.binds(Token::TotalContext) && self.binds(Token::Concurrency))
    }

    pub(super) fn binds(&self, token: Token) -> bool {
        self.args.iter().any(|arg| matches!(arg, Argument::Token(t) if *t == token))
    }

    pub(super) fn validate_arguments(&self) -> Result<(), String> {
        for (index, arg) in self.args.iter().enumerate() {
            if let Argument::Literal(value) = arg {
                if value.contains(['{', '}', '\0']) {
                    return Err(format!(
                        "cli.args[{index}] Unknown or embedded argument {value:?}. Use whole tokens"
                    ));
                }
            }
        }
        if !self.binds(Token::Model) {
            return Err("cli.args requires {model}".into());
        }
        let mut flags = self.args.iter().filter_map(|arg| match arg {
            Argument::Literal(value) => Some(value.split_once('=').map_or(value.as_str(), |(key, _)| key)),
            _ => None,
        }).collect::<std::collections::BTreeSet<_>>();
        let optional = self.optional_args.iter().map(|(flag, _)| (flag, "cli.optionalArgs"));
        let pool = self.kv_pool_flag.iter().map(|flag| (flag, "cli.kvPoolFlag"));
        let custom = self.controls.iter().map(|control| (&control.flag, "cli.controls"));
        for (flag, field) in optional.chain(pool).chain(custom) {
            if !valid_flag(flag) {
                return Err(format!("{field} requires a single flag"));
            }
            if !flags.insert(flag.as_str()) {
                return Err(format!("{field} repeats {flag}"));
            }
        }
        for (index, (_, token)) in self.optional_args.iter().enumerate() {
            if self.optional_args[..index].iter().any(|(_, t)| t == token)
                || self.args.iter().any(|arg| matches!(arg, Argument::Generation(t) if t == token))
            {
                return Err(format!("cli.optionalArgs[{index}] repeats a generation setting"));
            }
        }
        self.validate_controls()
    }

    pub(crate) fn arguments(&self, model: &Path, preset: &Preset) -> Result<Vec<String>, String> {
        let r = &preset.runtime;
        let g = &preset.generation;
        if !model
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(&self.extension))
        {
            return Err(format!(
                "{} requires a .{} model",
                r.backend, self.extension
            ));
        }
        let mut args = self.args
            .iter()
            .map(|arg| {
                Ok(match arg {
                    Argument::Token(Token::Model) => model.display().to_string(),
                    Argument::Token(Token::Alias) => r.model_id.clone(),
                    Argument::Token(Token::Context) => r.context.to_string(),
                    Argument::Token(Token::TotalContext) => {
                        (u64::from(r.context) * u64::from(r.concurrency)).to_string()
                    }
                    Argument::Token(Token::Concurrency) => r.concurrency.to_string(),
                    Argument::Token(Token::Kv) => r.kv_type.clone(),
                    Argument::Token(Token::Spec) => r.spec.clone(),
                    Argument::Generation(token) => token.render(g),
                    Argument::Literal(literal) if literal.contains(['{', '}', '\0']) => {
                        return Err(format!("Unknown engine argument: {literal}"));
                    }
                    Argument::Literal(literal) => literal.to_owned(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        // Only the reviewed definition supplies flags. A preset can select tokens,
        // never inject arguments, reorder them or enable a new flag by default.
        self.append_controls(&r.controls, &mut args)?;
        if let Some(pool) = r.kv_pool {
            let flag = self.kv_pool_flag.as_ref().ok_or("This engine has no KV reservation setting.")?;
            let total_bound = self.binds(Token::TotalContext)
                || (self.binds(Token::Context) && self.binds(Token::Concurrency));
            let total = u64::from(r.context) * u64::from(r.concurrency);
            let value = match pool {
                KvPool::Full => "full".into(),
                KvPool::Tokens(0) if !total_bound => return Err("Reserve at least one KV token.".into()),
                KvPool::Tokens(n) if n > 0 && (!total_bound || u64::from(n) <= total) => n.to_string(),
                _ => return Err(format!("Reserve between 1 and {total} KV tokens across all slots.")),
            };
            args.extend([flag.clone(), value]);
        }
        for (flag, token) in &self.optional_args {
            if r.generation_overrides.contains(token) {
                args.extend([flag.clone(), token.render(g)]);
            }
        }
        Ok(args)
    }
}
