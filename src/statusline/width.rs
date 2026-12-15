//! Finds the width of the terminal the status line is shown in.

use std::env;
use std::process::Command;

const TMUX_BINARY: &str = "tmux";
const TMUX_PANE_VAR: &str = "TMUX_PANE";
const COLUMNS_VAR: &str = "COLUMNS";
const PANE_WIDTH_FORMAT: &str = "#{pane_width}";

/// Reads a column count, rejecting what is not a positive number.
#[must_use = "returns the parsed width"]
fn parse_columns(text: &str) -> Option<usize> {
    text.trim().parse().ok().filter(|&columns| columns > 0)
}

/// Asks tmux for the width of the pane the status line belongs to.
fn tmux_width(pane: &str) -> Option<usize> {
    let output = Command::new(TMUX_BINARY)
        .args(["display-message", "-p", "-t", pane, PANE_WIDTH_FORMAT])
        .output()
        .ok()?;

    output
        .status
        .success()
        .then(|| parse_columns(&String::from_utf8_lossy(&output.stdout)))
        .flatten()
}

/// Returns the width in columns, or `None` when it cannot be told.
///
/// Claude Code runs the status line with its output piped, so the terminal
/// cannot be asked directly; tmux knows its pane's width, and `COLUMNS` is the
/// fallback.
#[must_use = "returns the width"]
pub(super) fn pane_width() -> Option<usize> {
    tmux_pane_width().or_else(columns_width)
}

/// Asks tmux about the pane named by `TMUX_PANE`, when there is one.
fn tmux_pane_width() -> Option<usize> {
    let pane = env::var(TMUX_PANE_VAR).ok()?;

    tmux_width(&pane)
}

/// Reads the width `COLUMNS` holds, when it holds one.
fn columns_width() -> Option<usize> {
    let columns = env::var(COLUMNS_VAR).ok()?;

    parse_columns(&columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    mod parse_columns {
        use super::*;

        #[rstest]
        #[case::plain("120", Some(120))]
        #[case::newline("80\n", Some(80))]
        #[case::zero("0", None)]
        #[case::negative("-3", None)]
        #[case::text("wide", None)]
        #[case::empty("", None)]
        fn reads(#[case] text: &str, #[case] expected: Option<usize>) {
            assert_eq!(parse_columns(text), expected);
        }
    }
}
