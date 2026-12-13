//! Wire types for the JSON that Claude Code pipes to a `statusLine` command.
//!
//! Only the fields `inceptool` renders are modelled; unknown fields are
//! ignored. Claude Code omits some objects and sends `null` for others, so
//! every field tolerates both. Numbers that take part in percentage math are
//! `f64`, which also accepts integer JSON values.
//!
//! See <https://code.claude.com/docs/en/statusline> for the full schema.

use crate::error::ClaudeDriverError;

use serde::Deserialize;

use std::borrow::Cow;

/// A string borrowed from the payload where JSON escaping allows it.
///
/// Exists because serde only borrows an `Option<Cow<str>>` through a newtype.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Text<'a>(#[serde(borrow)] Cow<'a, str>);

impl Text<'_> {
    /// Returns the text as a string slice.
    #[must_use = "returns the borrowed text"]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The payload of one status line refresh.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StatusLineInput<'a> {
    /// Current session identifier.
    #[serde(borrow, default)]
    pub session_id: Option<Text<'a>>,
    /// The model in use.
    #[serde(borrow, default)]
    pub model: Option<Model<'a>>,
    /// Context window usage.
    #[serde(default)]
    pub context_window: Option<ContextWindow>,
    /// Session cost and line counters.
    #[serde(default)]
    pub cost: Option<Cost>,
    /// Subscription or gateway usage windows.
    #[serde(default)]
    pub rate_limits: Option<RateLimits>,
    /// Vim mode, present when vim mode is enabled.
    #[serde(borrow, default)]
    pub vim: Option<Vim<'a>>,
    /// Agent, present when running with `--agent`.
    #[serde(borrow, default)]
    pub agent: Option<Agent<'a>>,
    /// Worktree, present during `--worktree` sessions.
    #[serde(borrow, default)]
    pub worktree: Option<Worktree<'a>>,
}

impl<'a> StatusLineInput<'a> {
    /// Decodes a status line payload.
    ///
    /// # Errors
    ///
    /// Returns [`ClaudeDriverError::Json`] if `json` is not a JSON object or a
    /// modelled field has an unexpected type.
    pub fn from_json(json: &'a str) -> Result<Self, ClaudeDriverError> {
        Ok(serde_json::from_str(json)?)
    }
}

/// The `model` object.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Model<'a> {
    /// Human-readable model name.
    #[serde(borrow, default)]
    pub display_name: Option<Text<'a>>,
}

/// The `context_window` object.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct ContextWindow {
    /// The model's full context window, in tokens.
    #[serde(default)]
    pub context_window_size: Option<f64>,
    /// Usage as a percentage of the auto-compact window, which may be smaller
    /// than `context_window_size`.
    #[serde(default)]
    pub used_percentage: Option<f64>,
    /// Input tokens currently in context, including cache reads and writes.
    #[serde(default)]
    pub total_input_tokens: Option<f64>,
}

/// The `cost` object.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct Cost {
    /// Estimated session cost in US dollars.
    #[serde(default)]
    pub total_cost_usd: Option<f64>,
    /// Lines of code added.
    #[serde(default)]
    pub total_lines_added: Option<u64>,
    /// Lines of code removed.
    #[serde(default)]
    pub total_lines_removed: Option<u64>,
}

/// The `rate_limits` object.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct RateLimits {
    /// The rolling five-hour window.
    #[serde(default)]
    pub five_hour: Option<RateLimitWindow>,
    /// The rolling seven-day window.
    #[serde(default)]
    pub seven_day: Option<RateLimitWindow>,
}

/// One usage window inside `rate_limits`.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct RateLimitWindow {
    /// How much of the window is used, from 0 to 100.
    #[serde(default)]
    pub used_percentage: Option<f64>,
    /// When the window resets, in Unix epoch seconds.
    #[serde(default)]
    pub resets_at: Option<u64>,
}

/// The `vim` object.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Vim<'a> {
    /// Current mode, such as `NORMAL` or `INSERT`.
    #[serde(borrow, default)]
    pub mode: Option<Text<'a>>,
}

/// The `agent` object.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Agent<'a> {
    /// Agent name.
    #[serde(borrow, default)]
    pub name: Option<Text<'a>>,
}

/// The `worktree` object.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Worktree<'a> {
    /// Worktree name.
    #[serde(borrow, default)]
    pub name: Option<Text<'a>>,
    /// Git branch checked out in the worktree.
    #[serde(borrow, default)]
    pub branch: Option<Text<'a>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Driver(#[from] ClaudeDriverError),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    mod from_json {
        use super::*;

        #[rstest]
        #[case::empty_object("{}")]
        #[case::null_objects(
            r#"{"model":null,"context_window":null,"cost":null,"rate_limits":null,"vim":null}"#
        )]
        #[case::null_fields(
            r#"{"session_id":null,"context_window":{"used_percentage":null,"current_usage":null}}"#
        )]
        #[case::unknown_fields(r#"{"version":"2.1.0","prompt_cache":{"warm":true}}"#)]
        fn accepts(#[case] json: &str) -> Result<(), TestError> {
            StatusLineInput::from_json(json)?;
            Ok(())
        }

        #[rstest]
        #[case::not_json("not-json")]
        #[case::truncated(r#"{"broken":"#)]
        #[case::wrong_type(r#"{"cost":{"total_lines_added":"many"}}"#)]
        fn rejects(#[case] json: &str) {
            assert!(StatusLineInput::from_json(json).is_err());
        }

        #[rstest]
        fn borrows_plain_strings() -> Result<(), TestError> {
            let input = StatusLineInput::from_json(r#"{"session_id":"abc"}"#)?;
            let text = input
                .session_id
                .ok_or_else(|| TestError::Failure("session_id missing".to_owned()))?;

            assert!(matches!(text.0, Cow::Borrowed("abc")));
            Ok(())
        }
    }
}
