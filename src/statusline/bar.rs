//! # Context Bar
//!
//! Draws how many tokens are in context as a solid bar with two limits.
//!
//! ## Core Design
//!
//! The limits are absolute token counts, so the bar has a fixed scale of
//! [`BAR_TOKENS`] whatever the model's window size is. Every cell has a
//! background in one color, bright when filled and muted when not. The part
//! past the 150k limit is marked by a single [`COMPACT_NOW_MARK`] and turns red
//! only once the tokens in context reach it. Once the tokens reach a limit, its
//! label is written at the left end of the bar; only the label of the highest
//! limit reached shows. Past the 150k limit the tokens in context are also
//! written out, right after the mark.
//!
//! ## Edge Cases
//!
//! The 100k limit has no mark and shows only through its label. A count beyond
//! the scale fills the whole bar.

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
/// Drawn on the first cell of the red part.
const COMPACT_NOW_MARK: char = '\u{2503}';
/// The cell the label starts on.
const LABEL_CELL: u16 = 1;
/// The cell the token count starts on, a space after the mark.
const SIZE_CELL: u16 = COMPACT_NOW_CELL.saturating_add(2);
const TOKENS_PER_K: f64 = 1_000.0;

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

    /// Returns the token count to write out, once it reaches the red part.
    #[expect(clippy::float_arithmetic, reason = "scales a display-only count")]
    fn size(self) -> Result<String, fmt::Error> {
        let mut size = String::new();
        if self.fills(COMPACT_NOW_CELL) {
            write!(size, "{:.1}k", self.tokens / TOKENS_PER_K)?;
        }

        Ok(size)
    }

    /// Returns what is written on cell `index`: a character of the label or
    /// of `size`, the mark of the red part, or a space.
    #[must_use = "returns the character to draw"]
    fn cell_char(self, index: u16, size: &str) -> char {
        let char_at =
            |text: &str, start: u16| text.chars().nth(usize::from(index.checked_sub(start)?));

        self.label()
            .and_then(|label| char_at(label, LABEL_CELL))
            .or_else(|| char_at(size, SIZE_CELL))
            .unwrap_or(if index == COMPACT_NOW_CELL {
                COMPACT_NOW_MARK
            } else {
                ' '
            })
    }

    /// Returns the zone cell `index` is drawn in: the red part counts as its
    /// own zone only once the tokens reach it.
    #[must_use = "returns the zone to draw the cell in"]
    fn zone(self, index: u16) -> Zone {
        if index >= COMPACT_NOW_CELL && self.fills(COMPACT_NOW_CELL) {
            Zone::CompactNow
        } else {
            Zone::Safe
        }
    }
}

impl fmt::Display for ContextBar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let size = self.size()?;
        let mut current = "";

        for index in 0..BAR_CELLS {
            let style = self.zone(index).style(self.fills(index.saturating_add(1)));

            if style != current {
                write!(f, "{RESET}{style}")?;
                current = style;
            }

            f.write_char(self.cell_char(index, &size))?;
        }

        f.write_str(RESET)
    }
}
