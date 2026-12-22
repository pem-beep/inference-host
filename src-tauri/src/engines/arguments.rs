//! Template language for both native and Docker engines. Each JSON string
//! becomes exactly one argument. Never split or reinterpret substituted values.
use super::{Cli, Preset};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub(super) enum Argument {
    Token(Token),
    Literal(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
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
}

impl Cli {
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
        if !self
            .args
            .iter()
            .any(|arg| matches!(arg, Argument::Token(Token::Model)))
        {
            return Err("cli.args requires {model}".into());
        }
        Ok(())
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
        self.args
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
                    Argument::Token(Token::MaxTokens) => g.max_tokens.to_string(),
                    Argument::Token(Token::Temperature) => g.temperature.to_string(),
                    Argument::Token(Token::TopK) => g.top_k.to_string(),
                    Argument::Token(Token::TopP) => g.top_p.to_string(),
                    Argument::Token(Token::MinP) => g.min_p.to_string(),
                    Argument::Token(Token::PresencePenalty) => g.presence_penalty.to_string(),
                    Argument::Token(Token::FrequencyPenalty) => g.frequency_penalty.to_string(),
                    Argument::Token(Token::RepeatPenalty) => g.repeat_penalty.to_string(),
                    Argument::Literal(literal) if literal.contains(['{', '}', '\0']) => {
                        return Err(format!("Unknown engine argument: {literal}"));
                    }
                    Argument::Literal(literal) => literal.to_owned(),
                })
            })
            .collect()
    }
}
