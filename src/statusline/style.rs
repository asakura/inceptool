//! Colors and separators, so that segments only describe their own text.

use std::fmt;

const SEPARATOR: &str = " \u{2503} ";
const WORD_SEPARATOR: &str = " ";
const WRAP: &str = "\n";
pub(super) const RESET: &str = "\u{1b}[0m";
/// Usage percentages from which the color turns yellow, then red.
const WARN_PCT: f64 = 70.0;
const CRITICAL_PCT: f64 = 90.0;

/// The Catppuccin Frapp\u{e9} colors in use.
#[derive(Debug, Clone, Copy)]
pub(super) enum Color {
    Blue,
    Mauve,
    Green,
    Yellow,
    Red,
    Teal,
    Overlay,
}

/// The colors of the context bar: one for the whole bar, red for the part past
/// the last limit once it is reached.
#[derive(Debug, Clone, Copy)]
pub(super) enum Zone {
    Safe,
    CompactNow,
}

/// A value shown in one color, with the color reset afterwards.
#[derive(Debug, Clone, Copy)]
pub(super) struct Painted<T> {
    color: Color,
    value: T,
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

impl Color {
    /// Picks the color that signals how close `pct` is to a limit.
    #[must_use = "returns the color for the usage level"]
    pub(super) fn for_usage(pct: f64) -> Self {
        if pct < WARN_PCT {
            Self::Green
        } else if pct < CRITICAL_PCT {
            Self::Yellow
        } else {
            Self::Red
        }
    }

    /// Returns the truecolor escape sequence that switches to this color.
    #[must_use = "returns the escape sequence"]
    const fn escape(self) -> &'static str {
        match self {
            Self::Blue => "\u{1b}[38;2;140;170;238m",
            Self::Mauve => "\u{1b}[38;2;202;158;230m",
            Self::Green => "\u{1b}[38;2;166;209;137m",
            Self::Yellow => "\u{1b}[38;2;229;200;144m",
            Self::Red => "\u{1b}[38;2;231;130;132m",
            Self::Teal => "\u{1b}[38;2;129;200;190m",
            Self::Overlay => "\u{1b}[38;2;131;139;167m",
        }
    }
}

impl Zone {
    /// Returns the escape sequence for a bar cell: bold text on a bright
    /// background when filled, colored text on a muted one when not.
    #[must_use = "returns the escape sequence"]
    pub(super) const fn style(self, filled: bool) -> &'static str {
        match (self, filled) {
            (Self::Safe, true) => "\u{1b}[1;38;2;48;52;70;48;2;166;209;137m",
            (Self::Safe, false) => "\u{1b}[1;38;2;166;209;137;48;2;81;89;109m",
            (Self::CompactNow, true) => "\u{1b}[1;38;2;48;52;70;48;2;231;130;132m",
            (Self::CompactNow, false) => "\u{1b}[1;38;2;231;130;132;48;2;103;75;89m",
        }
    }
}

impl<T> Painted<T> {
    /// Pairs a value with its color.
    #[must_use = "returns a renderable value; nothing is written until displayed"]
    pub(super) const fn new(color: Color, value: T) -> Self {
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
        write!(f, "{}{}{RESET}", self.color.escape(), self.value)
    }
}
