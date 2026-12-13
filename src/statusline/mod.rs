//! # Status Line Architecture
//!
//! Renders the Claude Code status line for `inceptool statusline`. It is not a
//! hook: Claude Code pipes a session snapshot to the command and shows
//! whatever it prints, so no stage pipeline or configuration is involved.
//!
//! ## Core Design
//!
//! `StatusLine` renders through `Display` and receives the current
//! time from the caller, which keeps the output a pure function of its input.
//! Each line is a list of optional segments:
//!
//! - `render` lays out the lines and does the I/O,
//! - `segment` decides whether a piece shows and how it looks,
//! - `style` owns the colors (Catppuccin Frapp\u{e9}) and the separators,
//! - `context` estimates context window usage.
//!
//! ## Flow
//!
//! 1. **First line**: model, context used, tokens left, five-hour and weekly
//!    usage, time until the five-hour limit resets, cost, lines changed and
//!    session id.
//! 2. **Second line**: vim mode, agent and worktree, when any is present.
//!
//! ## Edge Cases
//!
//! A payload that cannot be decoded prints an error line and exits
//! successfully, since Claude Code hides the output of a failed command.

mod context;
mod render;
mod segment;
mod style;

pub use render::run;
