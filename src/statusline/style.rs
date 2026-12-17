//! Colors and separators, so that segments only describe their own text.

use super::appearance::{Appearance, Palette, Rgb};

use std::fmt;

const SEPARATOR: &str = " \u{2503} ";
const WORD_SEPARATOR: &str = " ";
const WRAP: &str = "\n";
pub(super) const RESET: &str = "\u{1b}[0m";
/// The colors of the context bar: one for the whole bar, red for the part past
/// the last limit once it is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Zone {
    Safe,
    CompactNow,
}

/// A value shown in one color, with the color reset afterwards.
#[derive(Debug, Clone, Copy)]
pub(super) struct Painted<T> {
    color: Rgb,
    value: T,
}

/// A segment that needs the configured appearance to draw itself.
pub(super) trait Paint {
    /// Writes the segment in the colors of `appearance`.
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result;
}

/// A segment paired with the appearance it is drawn in.
#[derive(Debug, Clone, Copy)]
pub(super) struct Themed<'a, S> {
    segment: S,
    appearance: &'a Appearance,
}

/// The escape sequence for one kind of bar cell.
#[derive(Debug, Clone, Copy)]
pub(super) struct CellStyle {
    text: Rgb,
    background: Rgb,
}

/// Writes the segments of one line, or the words of one segment, separating
/// the ones that are present. Given a width, it starts a new line before a
/// segment that would run past it.
pub(super) struct Joiner<'f, 'buf> {
    f: &'f mut fmt::Formatter<'buf>,
    lead: &'static str,
    separator: &'static str,
    width: Option<usize>,
    column: usize,
}

/// Counts the columns `text` takes up on screen: its characters, less the
/// ANSI SGR sequences.
#[must_use = "returns the visible width"]
pub(super) fn visible_width(text: &str) -> usize {
    let mut in_escape = false;

    text.chars().fold(0, |width, c| {
        if c == '\u{1b}' {
            in_escape = true;
        }
        let shown = !in_escape;
        if in_escape && c == 'm' {
            in_escape = false;
        }
        if shown {
            width.saturating_add(1)
        } else {
            width
        }
    })
}

impl Zone {
    /// Returns the style of a bar cell: dark text on a bright background when
    /// filled, colored text on a muted one when not.
    #[must_use = "returns the cell style"]
    pub(super) const fn style(self, filled: bool, palette: &Palette) -> CellStyle {
        let (color, muted) = match self {
            Self::Safe => (palette.green, palette.green_muted),
            Self::CompactNow => (palette.red, palette.red_muted),
        };

        if filled {
            CellStyle {
                text: palette.base,
                background: color,
            }
        } else {
            CellStyle {
                text: color,
                background: muted,
            }
        }
    }
}

impl<'a, S> Themed<'a, S> {
    /// Pairs a segment with the appearance to draw it in.
    #[must_use = "returns a renderable value; nothing is written until displayed"]
    pub(super) const fn new(segment: S, appearance: &'a Appearance) -> Self {
        Self {
            segment,
            appearance,
        }
    }
}

impl<T> Painted<T> {
    /// Pairs a value with its color.
    #[must_use = "returns a renderable value; nothing is written until displayed"]
    pub(super) const fn new(color: Rgb, value: T) -> Self {
        Self { color, value }
    }
}

impl<'f, 'buf> Joiner<'f, 'buf> {
    /// Starts a line; `lead` is written before its first segment only.
    #[must_use = "returns a joiner; nothing is written until a segment is pushed"]
    pub(super) const fn new(f: &'f mut fmt::Formatter<'buf>, lead: &'static str) -> Self {
        Self {
            f,
            lead,
            separator: SEPARATOR,
            width: None,
            column: 0,
        }
    }

    /// Wraps the line at `width` columns.
    #[must_use = "returns the updated joiner; the original is consumed"]
    pub(super) const fn wrapped_at(mut self, width: Option<usize>) -> Self {
        self.width = width;
        self
    }

    /// Starts a segment whose words are separated by spaces.
    #[must_use = "returns a joiner; nothing is written until a word is pushed"]
    pub(super) const fn words(f: &'f mut fmt::Formatter<'buf>) -> Self {
        Self {
            f,
            lead: "",
            separator: WORD_SEPARATOR,
            width: None,
            column: 0,
        }
    }

    /// Writes `segment` if present.
    ///
    /// # Errors
    ///
    /// Returns [`fmt::Error`] if the formatter rejects the output.
    pub(super) fn push<S>(&mut self, segment: Option<S>) -> fmt::Result
    where
        S: fmt::Display,
    {
        let Some(segment) = segment else {
            return Ok(());
        };
        let Some(max) = self.width else {
            write!(self.f, "{}{segment}", self.lead)?;
            self.lead = self.separator;

            return Ok(());
        };

        let text = segment.to_string();
        let text_width = visible_width(&text);
        let extended = self
            .column
            .saturating_add(visible_width(self.separator))
            .saturating_add(text_width);

        if self.column == 0 {
            // The lead of a line's first segment is a line break or nothing.
            write!(self.f, "{}{text}", self.lead)?;
            self.column = text_width;
        } else if extended <= max {
            write!(self.f, "{}{text}", self.lead)?;
            self.column = extended;
        } else {
            write!(self.f, "{WRAP}{text}")?;
            self.column = text_width;
        }
        self.lead = self.separator;

        Ok(())
    }
}

impl<T> fmt::Display for Painted<T>
where
    T: fmt::Display,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Rgb { red, green, blue } = self.color;

        write!(f, "\u{1b}[38;2;{red};{green};{blue}m{}{RESET}", self.value)
    }
}

impl<S> fmt::Display for Themed<'_, S>
where
    S: Paint,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.segment.paint(f, self.appearance)
    }
}

impl fmt::Display for CellStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { text, background } = *self;

        write!(
            f,
            "\u{1b}[1;38;2;{};{};{};48;2;{};{};{}m",
            text.red, text.green, text.blue, background.red, background.green, background.blue
        )
    }
}
