//! Assembles the segments into lines and connects them to stdin and stdout.

use super::segment::{
    AgentName, ContextUsed, LinesChanged, ModelName, ResetsIn, SessionCost, SessionId, TokensLeft,
    Usage, VimMode, WorktreeName,
};
use super::style::{Color, Joiner, Painted};

use inceptool_driver_claude::statusline::StatusLineInput;

use miette::{IntoDiagnostic as _, Result};

use std::fmt;
use std::io::{self, Read as _, Write as _};
use std::time::{SystemTime, UNIX_EPOCH};

/// One status line refresh, rendered through [`fmt::Display`].
#[derive(Debug, Clone, Copy)]
pub struct StatusLine<'a> {
    input: &'a StatusLineInput<'a>,
    now: u64,
}

impl<'a> StatusLine<'a> {
    /// Pairs a payload with the current time in Unix epoch seconds.
    #[must_use = "returns a renderable value; nothing is written until displayed"]
    pub const fn new(input: &'a StatusLineInput<'a>, now: u64) -> Self {
        Self { input, now }
    }
}

impl fmt::Display for StatusLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let input = self.input;
        let window = input.context_window.unwrap_or_default();

        let mut summary = Joiner::new(f, "");
        summary.push(Some(ModelName::new(input.model.as_ref())))?;
        summary.push(ContextUsed::new(window))?;
        summary.push(Some(TokensLeft::new(window)))?;
        summary.push(Usage::new(input.rate_limits))?;
        summary.push(ResetsIn::new(input.rate_limits, self.now))?;
        summary.push(SessionCost::new(input.cost))?;
        summary.push(LinesChanged::new(input.cost))?;
        summary.push(SessionId::new(input.session_id.as_ref()))?;

        let mut extras = Joiner::new(f, "\n");
        extras.push(VimMode::new(input.vim.as_ref()))?;
        extras.push(AgentName::new(input.agent.as_ref()))?;
        extras.push(WorktreeName::new(input.worktree.as_ref()))
    }
}

/// Reads the payload from stdin and prints the status line.
///
/// # Errors
///
/// Returns an error if stdin cannot be read or stdout cannot be written. A
/// malformed payload is reported on stdout instead.
pub fn run() -> Result<()> {
    let mut json = String::new();
    io::stdin().read_to_string(&mut json).into_diagnostic()?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let mut stdout = io::stdout();

    match StatusLineInput::from_json(&json) {
        Ok(input) => writeln!(stdout, "{}", StatusLine::new(&input, now)),
        Err(err) => {
            tracing::error!(error = %err, "invalid status line payload");
            let message = format_args!("Claude # Error: {err}");
            writeln!(stdout, "{}", Painted::new(Color::Red, message))
        }
    }
    .into_diagnostic()
}

#[cfg(test)]
mod tests {
    use super::*;

    use inceptool_driver_claude::error::ClaudeDriverError;

    use rstest::rstest;

    const NOW: u64 = 1_000_000;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Driver(#[from] ClaudeDriverError),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Drops ANSI SGR sequences, leaving the visible text.
    fn strip_ansi(text: &str) -> String {
        let mut in_escape = false;

        text.chars()
            .filter(|&c| {
                if c == '\u{1b}' {
                    in_escape = true;
                }
                let keep = !in_escape;
                if in_escape && c == 'm' {
                    in_escape = false;
                }
                keep
            })
            .collect()
    }

    /// Renders `json` as of [`NOW`], colors included.
    fn render(json: &str) -> Result<String, TestError> {
        let input = StatusLineInput::from_json(json)?;

        Ok(StatusLine::new(&input, NOW).to_string())
    }

    /// Returns visible line `index` of the rendered output.
    fn line(json: &str, index: usize) -> Result<String, TestError> {
        strip_ansi(&render(json)?)
            .lines()
            .nth(index)
            .map(str::to_owned)
            .ok_or_else(|| TestError::Failure("line missing".to_owned()))
    }

    mod status_line {
        use super::*;

        #[rstest]
        #[case::defaults("{}", "Claude | 0% used | ~200.0k left")]
        #[case::null_model(r#"{"model":null}"#, "Claude | 0% used | ~200.0k left")]
        #[case::null_context(r#"{"context_window":null}"#, "Claude | 0% used | ~200.0k left")]
        #[case::model_name(
            r#"{"model":{"display_name":"Opus"}}"#,
            "Opus | 0% used | ~200.0k left"
        )]
        #[case::fractional_pct(
            r#"{"context_window":{"used_percentage":42.5,"context_window_size":200000}}"#,
            "Claude | 42.5% used | ~115.0k left"
        )]
        #[case::whole_pct(
            r#"{"context_window":{"used_percentage":50.0}}"#,
            "Claude | 50% used | ~100.0k left"
        )]
        #[case::full(r#"{"context_window":{"used_percentage":100}}"#, "Claude | ~0 left")]
        #[case::below_one_k(
            r#"{"context_window":{"used_percentage":99,"context_window_size":1000}}"#,
            "Claude | 99% used | ~10 left"
        )]
        #[case::one_k(
            r#"{"context_window":{"context_window_size":1000}}"#,
            "Claude | 0% used | ~1.0k left"
        )]
        #[case::one_million(
            r#"{"context_window":{"context_window_size":1000000}}"#,
            "Claude | 0% used | ~1.0M left"
        )]
        #[case::two_decimals(
            r#"{"context_window":{"context_window_size":1250000}}"#,
            "Claude | 0% used | ~1.25M left"
        )]
        #[case::exact_from_tokens(
            r#"{"context_window":{"used_percentage":8,"context_window_size":200000,"total_input_tokens":15500}}"#,
            "Claude | 8% used | ~184.5k left"
        )]
        #[case::auto_compact_window(
            r#"{"context_window":{"used_percentage":75,"context_window_size":1000000,"total_input_tokens":150000}}"#,
            "Claude | 75% used | ~50.0k left"
        )]
        #[case::tokens_without_pct(
            r#"{"context_window":{"used_percentage":0,"context_window_size":200000,"total_input_tokens":500}}"#,
            "Claude | 0% used | ~199.5k left"
        )]
        #[case::session_id(
            r#"{"session_id":"xyz123"}"#,
            "Claude | 0% used | ~200.0k left | xyz123"
        )]
        #[case::empty_session_id(r#"{"session_id":""}"#, "Claude | 0% used | ~200.0k left")]
        #[case::cost_cents(
            r#"{"cost":{"total_cost_usd":0.01}}"#,
            "Claude | 0% used | ~200.0k left | $0.01"
        )]
        #[case::cost_padded(
            r#"{"cost":{"total_cost_usd":1.0}}"#,
            "Claude | 0% used | ~200.0k left | $1.00"
        )]
        #[case::cost_zero(
            r#"{"cost":{"total_cost_usd":0,"total_lines_added":0,"total_lines_removed":0}}"#,
            "Claude | 0% used | ~200.0k left"
        )]
        #[case::lines_added(
            r#"{"cost":{"total_lines_added":156}}"#,
            "Claude | 0% used | ~200.0k left | +156"
        )]
        #[case::lines_removed(
            r#"{"cost":{"total_lines_removed":23}}"#,
            "Claude | 0% used | ~200.0k left | -23"
        )]
        #[case::lines_both(
            r#"{"cost":{"total_lines_added":5,"total_lines_removed":3}}"#,
            "Claude | 0% used | ~200.0k left | +5 -3"
        )]
        #[case::resets_in_hours(
            r#"{"rate_limits":{"five_hour":{"resets_at":1014820}}}"#,
            "Claude | 0% used | ~200.0k left | \u{21ba} 4h07m"
        )]
        #[case::resets_in_minutes(
            r#"{"rate_limits":{"five_hour":{"resets_at":1002850}}}"#,
            "Claude | 0% used | ~200.0k left | \u{21ba} 47m30s"
        )]
        #[case::resets_in_seconds(
            r#"{"rate_limits":{"five_hour":{"resets_at":1000005}}}"#,
            "Claude | 0% used | ~200.0k left | \u{21ba} 0m05s"
        )]
        #[case::reset_passed(
            r#"{"rate_limits":{"five_hour":{"resets_at":999999}}}"#,
            "Claude | 0% used | ~200.0k left"
        )]
        #[case::five_hour_hidden(
            r#"{"rate_limits":{"five_hour":{"used_percentage":19.9}}}"#,
            "Claude | 0% used | ~200.0k left"
        )]
        #[case::five_hour_shown(
            r#"{"rate_limits":{"five_hour":{"used_percentage":20}}}"#,
            "Claude | 0% used | ~200.0k left | 5h 20%"
        )]
        #[case::week_hidden(
            r#"{"rate_limits":{"seven_day":{"used_percentage":39}}}"#,
            "Claude | 0% used | ~200.0k left"
        )]
        #[case::week_shown(
            r#"{"rate_limits":{"seven_day":{"used_percentage":40}}}"#,
            "Claude | 0% used | ~200.0k left | 7d 40%"
        )]
        #[case::both_merged(
            r#"{"rate_limits":{"five_hour":{"used_percentage":23.5},"seven_day":{"used_percentage":41.2}}}"#,
            "Claude | 0% used | ~200.0k left | 23.5/41.2%"
        )]
        #[case::only_five_hour_due(
            r#"{"rate_limits":{"five_hour":{"used_percentage":50},"seven_day":{"used_percentage":10}}}"#,
            "Claude | 0% used | ~200.0k left | 5h 50%"
        )]
        #[case::only_week_due(
            r#"{"rate_limits":{"five_hour":{"used_percentage":5},"seven_day":{"used_percentage":90}}}"#,
            "Claude | 0% used | ~200.0k left | 7d 90%"
        )]
        #[case::usage_before_countdown(
            r#"{"rate_limits":{"five_hour":{"used_percentage":80,"resets_at":1002850}}}"#,
            "Claude | 0% used | ~200.0k left | 5h 80% | \u{21ba} 47m30s"
        )]
        fn first_line(#[case] json: &str, #[case] expected: &str) -> Result<(), TestError> {
            assert_eq!(line(json, 0)?, expected);
            Ok(())
        }

        #[rstest]
        #[case::vim(r#"{"vim":{"mode":"VISUAL LINE"}}"#, "VISUAL LINE")]
        #[case::agent(r#"{"agent":{"name":"reviewer"}}"#, "agent: reviewer")]
        #[case::worktree(r#"{"worktree":{"name":"feat"}}"#, "worktree: feat")]
        #[case::worktree_branch(
            r#"{"worktree":{"name":"feat","branch":"wt-feat"}}"#,
            "worktree: feat (wt-feat)"
        )]
        #[case::all(
            r#"{"vim":{"mode":"NORMAL"},"agent":{"name":"coder"},"worktree":{"name":"feat"}}"#,
            "NORMAL | agent: coder | worktree: feat"
        )]
        fn second_line(#[case] json: &str, #[case] expected: &str) -> Result<(), TestError> {
            assert_eq!(line(json, 1)?, expected);
            Ok(())
        }

        #[rstest]
        fn single_line_without_extras() -> Result<(), TestError> {
            assert_eq!(render("{}")?.lines().count(), 1);
            Ok(())
        }

        #[rstest]
        fn merged_usage_is_colored_per_window() -> Result<(), TestError> {
            let json = r#"{"rate_limits":{"five_hour":{"used_percentage":95},"seven_day":{"used_percentage":40}}}"#;

            assert!(
                render(json)?
                    .contains("\u{1b}[38;2;231;130;132m95\u{1b}[0m/\u{1b}[38;2;166;209;137m40%")
            );
            Ok(())
        }

        #[rstest]
        #[case::green(69, "\u{1b}[38;2;166;209;137m")]
        #[case::yellow(70, "\u{1b}[38;2;229;200;144m")]
        #[case::red(90, "\u{1b}[38;2;231;130;132m")]
        fn threshold_color(#[case] pct: u8, #[case] color: &str) -> Result<(), TestError> {
            let mut json = String::from(r#"{"context_window":{"used_percentage":"#);
            json.push_str(&pct.to_string());
            json.push_str("}}");

            let mut expected = color.to_owned();
            expected.push_str(&pct.to_string());
            expected.push('%');

            assert!(render(&json)?.contains(&expected));
            Ok(())
        }
    }
}
