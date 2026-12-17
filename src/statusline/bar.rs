//! # Context Bar
//!
//! Draws how many tokens are in context as a solid bar with two limits.
//!
//! ## Core Design
//!
//! The limits are absolute token counts, 100k and 150k by default. The bar
//! spans the configured size, else the model's context window, else
//! [`FALLBACK_TOKENS`]. Every cell has a background in one color, bright when
//! filled and muted when not. The part past the second limit is marked by a
//! single [`COMPACT_NOW_MARK`] and turns red only once the tokens in context
//! reach it. Once the tokens reach a limit, its label is written at the left
//! end of the bar; only the label of the highest limit reached shows. Past the
//! second limit the tokens in context are also written out, after the mark or
//! after the label, whichever ends later.
//!
//! ## Edge Cases
//!
//! The first limit has no mark and shows only through its label. A count beyond
//! the scale fills the whole bar, and a limit beyond it is marked on the last
//! cell.

use super::appearance::{Appearance, ContextLimits};
use super::style::{Paint, RESET, Zone};

use inceptool_driver_claude::statusline::ContextWindow;

use std::fmt::{self, Write as _};

const BAR_CELLS: u16 = 48;
/// The scale when neither the configuration nor the payload gives one.
const FALLBACK_TOKENS: u64 = 200_000;
const COMPACT_LABEL: &str = "compact";
const COMPACT_NOW_LABEL: &str = "COMPACT NOW";
/// Drawn on the first cell of the red part.
const COMPACT_NOW_MARK: char = '\u{2503}';
/// The cell the label starts on.
const LABEL_CELL: u16 = 1;
/// Cells from the mark to the token count, which leaves a space between them.
const MARK_TO_SIZE: u16 = 2;
const TOKENS_PER_K: f64 = 1_000.0;

/// The tokens in context, to be drawn as a bar.
#[derive(Debug, Clone, Copy)]
pub(super) struct ContextBar {
    tokens: f64,
    window: Option<u64>,
}

/// A [`ContextBar`] with its scale and limits settled.
#[derive(Debug, Clone, Copy)]
struct Scaled {
    tokens: f64,
    size: u64,
    limits: ContextLimits,
    /// The first cell of the red part.
    mark: u16,
}

impl ContextBar {
    /// Treats a missing token count as an empty context.
    #[must_use = "returns the segment to display"]
    pub(super) fn new(window: ContextWindow) -> Self {
        Self {
            tokens: window.total_input_tokens.unwrap_or_default(),
            window: window.context_window_size.filter(|&size| size > 0),
        }
    }
}

impl Scaled {
    #[must_use = "returns the bar at its scale"]
    fn new(bar: ContextBar, limits: ContextLimits) -> Self {
        let size = limits.size.or(bar.window).unwrap_or(FALLBACK_TOKENS);
        let mark = limits
            .compact_now
            .saturating_mul(u64::from(BAR_CELLS))
            .checked_div(size)
            .and_then(|cell| u16::try_from(cell).ok())
            .unwrap_or(BAR_CELLS)
            .min(BAR_CELLS.saturating_sub(1));

        Self {
            tokens: bar.tokens,
            size,
            limits,
            mark,
        }
    }

    /// Whether the tokens in context fill the first `cells` cells.
    #[expect(clippy::float_arithmetic, reason = "scales a display-only count")]
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "token counts are far below the precision limit of f64"
    )]
    #[must_use = "returns whether the cells are filled"]
    fn fills(self, cells: u16) -> bool {
        f64::from(cells) * self.size as f64 <= self.tokens * f64::from(BAR_CELLS)
    }

    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "token counts are far below the precision limit of f64"
    )]
    #[must_use = "returns whether the limit is reached"]
    fn reached(self, limit: u64) -> bool {
        limit as f64 <= self.tokens
    }

    /// Returns the label of the highest limit reached.
    #[must_use = "returns the label to write, if any limit is reached"]
    fn label(self) -> Option<&'static str> {
        if self.reached(self.limits.compact_now) {
            Some(COMPACT_NOW_LABEL)
        } else if self.reached(self.limits.compact) {
            Some(COMPACT_LABEL)
        } else {
            None
        }
    }

    /// Returns the token count to write out, once it reaches the red part.
    #[expect(clippy::float_arithmetic, reason = "scales a display-only count")]
    fn count(self) -> Result<String, fmt::Error> {
        let mut count = String::new();
        if self.reached(self.limits.compact_now) {
            write!(count, "{:.1}k", self.tokens / TOKENS_PER_K)?;
        }

        Ok(count)
    }

    /// Returns the cell `count` starts on: after the mark and after the label,
    /// moved left as far as needed to fit on the bar.
    #[must_use = "returns the cell to start writing on"]
    fn count_cell(self, count: &str) -> u16 {
        let width = |text: &str| u16::try_from(text.chars().count()).unwrap_or(BAR_CELLS);
        let after_label = self.label().map_or(0, |label| {
            LABEL_CELL.saturating_add(width(label)).saturating_add(1)
        });

        self.mark
            .saturating_add(MARK_TO_SIZE)
            .max(after_label)
            .min(BAR_CELLS.saturating_sub(width(count)))
    }

    /// Returns what is written on cell `index`: a character of the label or
    /// of `count`, the mark of the red part, or a space.
    #[must_use = "returns the character to draw"]
    fn cell_char(self, index: u16, count: &str, count_cell: u16) -> char {
        let char_at =
            |text: &str, start: u16| text.chars().nth(usize::from(index.checked_sub(start)?));

        self.label()
            .and_then(|label| char_at(label, LABEL_CELL))
            .or_else(|| char_at(count, count_cell))
            .unwrap_or(if index == self.mark {
                COMPACT_NOW_MARK
            } else {
                ' '
            })
    }

    /// Returns the zone cell `index` is drawn in: the red part counts as its
    /// own zone only once the tokens reach it.
    #[must_use = "returns the zone to draw the cell in"]
    fn zone(self, index: u16) -> Zone {
        if index >= self.mark && self.reached(self.limits.compact_now) {
            Zone::CompactNow
        } else {
            Zone::Safe
        }
    }
}

impl Paint for ContextBar {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        let bar = Scaled::new(*self, appearance.context);
        let count = bar.count()?;
        let count_cell = bar.count_cell(&count);
        let mut current = None;

        for index in 0..BAR_CELLS {
            let kind = (bar.zone(index), bar.fills(index.saturating_add(1)));

            if current != Some(kind) {
                let (zone, filled) = kind;
                write!(f, "{RESET}{}", zone.style(filled, &appearance.palette))?;
                current = Some(kind);
            }

            f.write_char(bar.cell_char(index, &count, count_cell))?;
        }

        f.write_str(RESET)
    }
}
