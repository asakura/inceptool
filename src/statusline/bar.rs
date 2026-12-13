//! # Context Bar
//!
//! Draws how many tokens are in context as a solid bar with two limits.
//!
//! ## Core Design
//!
//! The limits are absolute token counts, so the bar has a fixed scale of
//! [`BAR_TOKENS`] whatever the model's window size is. Every cell has a
//! background color, bright when filled and muted when not. Once the tokens in
//! context reach a limit, its label is written at the left end of the bar; only
//! the label of the highest limit reached shows.
//!
//! ## Edge Cases
//!
//! The first cell of each zone past the safe one is always bright, so both
//! limits show on an empty bar. A count beyond the scale fills the whole bar.

use super::style::{RESET, Zone};

use inceptool_driver_claude::statusline::ContextWindow;

use std::fmt::{self, Write as _};

const BAR_CELLS: u16 = 48;
const BAR_TOKENS: f64 = 200_000.0;
/// The cell at 100k tokens.
const COMPACT_CELL: u16 = 24;
/// The cell at 150k tokens.
const COMPACT_NOW_CELL: u16 = 36;
const COMPACT_LABEL: &str = "compact";
const COMPACT_NOW_LABEL: &str = "COMPACT NOW";
/// The cell the label starts on.
const LABEL_CELL: u16 = 1;

/// The tokens in context, drawn as a bar.
#[derive(Debug, Clone, Copy)]
pub(super) struct ContextBar {
    tokens: f64,
}

impl ContextBar {
    /// Treats a missing token count as an empty context.
    #[must_use = "returns the segment to display"]
    pub(super) fn new(window: ContextWindow) -> Self {
        Self {
            tokens: window.total_input_tokens.unwrap_or_default(),
        }
    }

    /// Whether the tokens in context fill the first `cells` cells.
    #[expect(clippy::float_arithmetic, reason = "scales a display-only count")]
    #[must_use = "returns whether the cells are filled"]
    fn fills(self, cells: u16) -> bool {
        f64::from(cells) * BAR_TOKENS <= self.tokens * f64::from(BAR_CELLS)
    }

    /// Returns the label of the highest limit reached.
    #[must_use = "returns the label to write, if any limit is reached"]
    fn label(self) -> Option<&'static str> {
        if self.fills(COMPACT_NOW_CELL) {
            Some(COMPACT_NOW_LABEL)
        } else if self.fills(COMPACT_CELL) {
            Some(COMPACT_LABEL)
        } else {
            None
        }
    }

    /// Returns what is written on cell `index`: a character of the label or a
    /// space.
    #[must_use = "returns the character to draw"]
    fn label_char(self, index: u16) -> char {
        index
            .checked_sub(LABEL_CELL)
            .and_then(|offset| self.label()?.chars().nth(usize::from(offset)))
            .unwrap_or(' ')
    }
}

impl fmt::Display for ContextBar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut current = "";

        for index in 0..BAR_CELLS {
            let limit = index == COMPACT_CELL || index == COMPACT_NOW_CELL;
            let style = zone(index).style(limit || self.fills(index.saturating_add(1)));

            if style != current {
                write!(f, "{RESET}{style}")?;
                current = style;
            }

            f.write_char(self.label_char(index))?;
        }

        f.write_str(RESET)
    }
}

#[must_use = "returns the zone the cell belongs to"]
const fn zone(index: u16) -> Zone {
    if index < COMPACT_CELL {
        Zone::Safe
    } else if index < COMPACT_NOW_CELL {
        Zone::Compact
    } else {
        Zone::CompactNow
    }
}
