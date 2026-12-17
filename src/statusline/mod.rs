//! # Status Line Architecture
//!
//! Renders the Claude Code status line for `inceptool statusline`. It is not a
//! hook: Claude Code pipes a session snapshot to the command and shows
//! whatever it prints, so no stage pipeline is involved. From the
//! configuration it reads only the `[statusline]` table.
//!
//! ## Core Design
//!
//! `StatusLine` renders through `Display` and receives the current
//! time from the caller, which keeps the output a pure function of its input.
//! Each line is a list of optional segments:
//!
//! - `render` lays out the lines and does the I/O,
//! - `appearance` holds the configurable limits and colors,
//! - `segment` decides whether a piece shows and how it looks,
//! - `style` paints text and owns the separators,
//! - `bar` draws the context bar,
//! - `repo` gathers what git reports for one refresh,
//! - `git` runs git with a deadline and backs off from slow calls,
//! - `cache` remembers git calls across refreshes,
//! - `branch` tells what is checked out and how far it is from upstream,
//! - `operation` tells whether a rebase or merge is under way,
//! - `diff` counts the changed lines and the untracked files,
//! - `workday` counts the days left until a rate limit resets,
//! - `width` finds the width of the tmux pane, which Claude Code does not pass on.
//!
//! ## Flow
//!
//! 1. **First line**: model, context bar, five-hour and weekly usage with the
//!    time until each resets, cost, git summary (branch, distance from
//!    upstream, operation under way, lines changed, untracked files) and session id.
//! 2. **Second line**: vim mode, agent and worktree, when any is present.
//!
//! ## Edge Cases
//!
//! Claude Code does not wrap the status line. Inside tmux the pane width comes
//! from tmux, else from `COLUMNS`; a segment that would run past it starts a
//! new line, and with no width known nothing wraps.
//!
//! A payload that cannot be decoded prints an error line and exits
//! successfully, since Claude Code hides the output of a failed command.

mod appearance;
mod bar;
mod branch;
mod cache;
mod diff;
mod git;
mod operation;
mod render;
mod repo;
mod segment;
mod style;
mod width;
mod workday;

pub use appearance::{
    Appearance, AppearanceTables, ColorsTable, ContextTable, LimitsTable, PaletteTable,
};
pub use render::{Options, run};
pub use workday::{Workday, WorkdayError};
