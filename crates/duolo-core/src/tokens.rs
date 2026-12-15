//! How many tokens the agents on this computer used, read from their own session records (docs/guide.md, "Token
//! usage"): what the desktop's token page and the phone's show.

use serde::{Deserialize, Serialize};

/// Tokens by kind. `input` is what wasn't read from the cache, so the four add up to what the model processed.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    #[serde(default)]
    pub input: u64,
    #[serde(default)]
    pub cache_read: u64,
    #[serde(default)]
    pub cache_write: u64,
    #[serde(default)]
    pub output: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    pub fn add(&mut self, other: &Tokens) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
    }

    pub fn sub(&mut self, other: &Tokens) {
        self.input = self.input.saturating_sub(other.input);
        self.cache_read = self.cache_read.saturating_sub(other.cache_read);
        self.cache_write = self.cache_write.saturating_sub(other.cache_write);
        self.output = self.output.saturating_sub(other.output);
    }
}

/// The token usage of the last `days` days (today included), as the token pages show it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenReport {
    /// When it was put together (Unix milliseconds).
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub days: u32,
    /// The buckets are hours (a one-day report), not days.
    #[serde(default)]
    pub hourly: bool,
    #[serde(default)]
    pub total: Tokens,
    /// Session files with usage in the period.
    #[serde(default)]
    pub sessions: u32,
    /// The agents that used any, the most first.
    #[serde(default)]
    pub agents: Vec<AgentTokens>,
    /// The models that used any, the most first.
    #[serde(default)]
    pub models: Vec<ModelTokens>,
    /// The period hour by hour or day by day, oldest first, each with the total of every agent in `agents`' order.
    #[serde(default)]
    pub buckets: Vec<TokenBucket>,
    /// The phone's request it answers ([`crate::wire::PhoneMessage::TokenUsage`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTokens {
    /// The agent's id (`claude`, `codex`).
    pub agent: String,
    pub name: String,
    /// Its brand color (`#d97757`), when its plugin says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub tokens: Tokens,
    #[serde(default)]
    pub sessions: u32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTokens {
    pub model: String,
    /// The agent that used it.
    pub agent: String,
    pub tokens: Tokens,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenBucket {
    /// Its start (Unix seconds).
    pub start: u64,
    /// The total tokens of each agent, in [`TokenReport::agents`]' order.
    pub agents: Vec<u64>,
}
