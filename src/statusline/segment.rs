//! # Status Line Segments
//!
//! One type per piece of the status line. Its constructor decides whether the
//! piece shows and its [`fmt::Display`] decides how it looks.
//!
//! ## Edge Cases
//!
//! Each rate limit percentage appears only once its window is used enough:
//! five-hour from 20% (80% left), weekly from 40% (60% left). When both appear
//! they merge into `23/41%`; alone, each is labelled `5h` or `7d`.

use super::context::{self, FULL_PCT};
use super::style::{Color, Painted};

use inceptool_driver_claude::statusline::{
    Agent, ContextWindow, Cost, Model, RateLimitWindow, RateLimits, Text, Vim, Worktree,
};

use std::fmt::{self, Write as _};

const DEFAULT_MODEL: &str = "Claude";
const FIVE_HOUR_SHOWN_FROM_PCT: f64 = 20.0;
const WEEK_SHOWN_FROM_PCT: f64 = 40.0;
const PCT_STEPS: f64 = 10.0;
const THOUSAND: f64 = 1_000.0;
const MILLION: f64 = 1_000_000.0;
const SECS_PER_MINUTE: u64 = 60;
const SECS_PER_HOUR: u64 = 3_600;

/// The model in use.
#[derive(Debug, Clone, Copy)]
pub(super) struct ModelName<'a>(&'a str);

/// How much of the context window is used; hidden once it is full.
#[derive(Debug, Clone, Copy)]
pub(super) struct ContextUsed(f64);

/// Tokens left before the context window fills.
#[derive(Debug, Clone, Copy)]
pub(super) struct TokensLeft {
    tokens: f64,
    used_pct: f64,
}

/// The rate limit percentages that are high enough to matter.
#[derive(Debug, Clone, Copy)]
pub(super) enum Usage {
    Both { five_hour: f64, week: f64 },
    FiveHour(f64),
    Week(f64),
}

/// Time until the five-hour window resets.
#[derive(Debug, Clone, Copy)]
pub(super) struct ResetsIn(Countdown);

/// Estimated cost of the session in US dollars.
#[derive(Debug, Clone, Copy)]
pub(super) struct SessionCost(f64);

/// Lines of code added and removed, at least one of them non-zero.
#[derive(Debug, Clone, Copy)]
pub(super) struct LinesChanged {
    added: u64,
    removed: u64,
}

/// The session identifier.
#[derive(Debug, Clone, Copy)]
pub(super) struct SessionId<'a>(&'a str);

/// The vim mode.
#[derive(Debug, Clone, Copy)]
pub(super) struct VimMode<'a>(&'a str);

/// The agent the session runs as.
#[derive(Debug, Clone, Copy)]
pub(super) struct AgentName<'a>(&'a str);

/// The worktree the session runs in, with its branch when known.
#[derive(Debug, Clone, Copy)]
pub(super) struct WorktreeName<'a> {
    name: &'a str,
    branch: Option<&'a str>,
}

/// A percentage rounded to one decimal place, with its `%` sign.
#[derive(Debug, Clone, Copy)]
struct Percent(f64);

/// A token count, abbreviated with a `k` or `M` suffix.
#[derive(Debug, Clone, Copy)]
struct Tokens(f64);

/// A span of seconds.
#[derive(Debug, Clone, Copy)]
struct Countdown(u64);

impl<'a> ModelName<'a> {
    /// Falls back to a generic name when the payload has none.
    #[must_use = "returns the segment to display"]
    pub(super) fn new(model: Option<&'a Model<'_>>) -> Self {
        let name = model.and_then(|model| non_empty(model.display_name.as_ref()));

        Self(name.unwrap_or(DEFAULT_MODEL))
    }
}

impl ContextUsed {
    #[must_use = "returns the segment only while the window is not full"]
    pub(super) fn new(window: ContextWindow) -> Option<Self> {
        let pct = context::used_pct(window);

        (pct < FULL_PCT).then_some(Self(pct))
    }
}

impl TokensLeft {
    #[must_use = "returns the segment to display"]
    pub(super) fn new(window: ContextWindow) -> Self {
        Self {
            tokens: context::tokens_left(window),
            used_pct: context::used_pct(window),
        }
    }
}

impl Usage {
    #[must_use = "returns the segment only when a window is used enough"]
    pub(super) fn new(limits: Option<RateLimits>) -> Option<Self> {
        let limits = limits.unwrap_or_default();
        let five_hour = due_pct(limits.five_hour, FIVE_HOUR_SHOWN_FROM_PCT);
        let week = due_pct(limits.seven_day, WEEK_SHOWN_FROM_PCT);

        match (five_hour, week) {
            (Some(five_hour), Some(week)) => Some(Self::Both { five_hour, week }),
            (Some(pct), None) => Some(Self::FiveHour(pct)),
            (None, Some(pct)) => Some(Self::Week(pct)),
            (None, None) => None,
        }
    }
}

impl ResetsIn {
    #[must_use = "returns the segment only while a reset is pending"]
    pub(super) fn new(limits: Option<RateLimits>, now: u64) -> Option<Self> {
        let resets_at = limits?.five_hour?.resets_at?;
        let secs = resets_at.saturating_sub(now);

        (secs > 0).then_some(Self(Countdown(secs)))
    }
}

impl SessionCost {
    #[must_use = "returns the segment only when something was spent"]
    pub(super) fn new(cost: Option<Cost>) -> Option<Self> {
        cost?.total_cost_usd.filter(|&usd| usd > 0.0_f64).map(Self)
    }
}

impl LinesChanged {
    #[must_use = "returns the segment only when lines changed"]
    pub(super) fn new(cost: Option<Cost>) -> Option<Self> {
        let cost = cost?;
        let added = cost.total_lines_added.unwrap_or_default();
        let removed = cost.total_lines_removed.unwrap_or_default();

        (added > 0 || removed > 0).then_some(Self { added, removed })
    }
}

impl<'a> SessionId<'a> {
    #[must_use = "returns the segment only when there is an id"]
    pub(super) fn new(id: Option<&'a Text<'_>>) -> Option<Self> {
        non_empty(id).map(Self)
    }
}

impl<'a> VimMode<'a> {
    #[must_use = "returns the segment only when vim mode is on"]
    pub(super) fn new(vim: Option<&'a Vim<'_>>) -> Option<Self> {
        non_empty(vim?.mode.as_ref()).map(Self)
    }
}

impl<'a> AgentName<'a> {
    #[must_use = "returns the segment only when running as an agent"]
    pub(super) fn new(agent: Option<&'a Agent<'_>>) -> Option<Self> {
        non_empty(agent?.name.as_ref()).map(Self)
    }
}

impl<'a> WorktreeName<'a> {
    #[must_use = "returns the segment only when in a worktree"]
    pub(super) fn new(worktree: Option<&'a Worktree<'_>>) -> Option<Self> {
        let worktree = worktree?;

        Some(Self {
            name: non_empty(worktree.name.as_ref())?,
            branch: non_empty(worktree.branch.as_ref()),
        })
    }
}

impl fmt::Display for ModelName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Painted::new(Color::Blue, self.0).fmt(f)
    }
}

impl fmt::Display for ContextUsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pct = Painted::new(Color::for_usage(self.0), Percent(self.0));

        write!(f, "{pct} used")
    }
}

impl fmt::Display for TokensLeft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let color = Color::for_usage(self.used_pct);
        let left = format_args!("~{} left", Tokens(self.tokens));

        write!(f, "{}", Painted::new(color, left))
    }
}

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let percent = |pct| Painted::new(Color::for_usage(pct), Percent(pct));

        match *self {
            Self::Both { five_hour, week } => {
                let five_hour = Painted::new(Color::for_usage(five_hour), one_decimal(five_hour));

                write!(f, "{five_hour}/{}", percent(week))
            }
            Self::FiveHour(pct) => write!(f, "5h {}", percent(pct)),
            Self::Week(pct) => write!(f, "7d {}", percent(pct)),
        }
    }
}

impl fmt::Display for ResetsIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = format_args!("\u{21ba} {}", self.0);

        write!(f, "{}", Painted::new(Color::Overlay, text))
    }
}

impl fmt::Display for SessionCost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let usd = self.0;

        write!(
            f,
            "{}",
            Painted::new(Color::Overlay, format_args!("${usd:.2}"))
        )
    }
}

impl fmt::Display for LinesChanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { added, removed } = *self;

        if added > 0 {
            let text = format_args!("+{added}");

            write!(f, "{}", Painted::new(Color::Green, text))?;
        }

        if removed > 0 {
            let gap = if added > 0 { " " } else { "" };
            let text = format_args!("-{removed}");

            write!(f, "{gap}{}", Painted::new(Color::Red, text))?;
        }

        Ok(())
    }
}

impl fmt::Display for SessionId<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Painted::new(Color::Overlay, self.0).fmt(f)
    }
}

impl fmt::Display for VimMode<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Painted::new(Color::Mauve, self.0).fmt(f)
    }
}

impl fmt::Display for AgentName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", Painted::new(Color::Blue, "agent:"), self.0)
    }
}

impl fmt::Display for WorktreeName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}",
            Painted::new(Color::Teal, "worktree:"),
            self.name
        )?;

        if let Some(branch) = self.branch {
            let branch = format_args!("({branch})");

            write!(f, " {}", Painted::new(Color::Overlay, branch))?;
        }

        Ok(())
    }
}

impl fmt::Display for Percent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}%", one_decimal(self.0))
    }
}

impl fmt::Display for Tokens {
    #[expect(clippy::float_arithmetic, reason = "scales a display-only count")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.0;

        if count < THOUSAND {
            write!(f, "{count:.0}")
        } else if count < MILLION {
            write!(f, "{:.1}k", count / THOUSAND)
        } else {
            let mut millions = String::new();
            write!(millions, "{:.2}", count / MILLION)?;
            // Two decimals, but `2.0M` rather than `2.00M`.
            let trimmed = millions.strip_suffix('0').unwrap_or(&millions);
            write!(f, "{trimmed}M")
        }
    }
}

impl fmt::Display for Countdown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secs = self.0;
        let hours = secs.checked_div(SECS_PER_HOUR).unwrap_or_default();
        let minutes = secs
            .checked_rem(SECS_PER_HOUR)
            .and_then(|rest| rest.checked_div(SECS_PER_MINUTE))
            .unwrap_or_default();

        if hours > 0 {
            write!(f, "{hours}h{minutes:02}m")
        } else {
            let seconds = secs.checked_rem(SECS_PER_MINUTE).unwrap_or_default();
            write!(f, "{minutes}m{seconds:02}s")
        }
    }
}

/// Returns the window's usage once it reaches `shown_from`.
#[must_use = "returns the percentage only when it should be shown"]
fn due_pct(window: Option<RateLimitWindow>, shown_from: f64) -> Option<f64> {
    window
        .and_then(|window| window.used_percentage)
        .filter(|&pct| pct >= shown_from)
}

#[must_use = "returns the text only when there is something to show"]
fn non_empty<'t>(text: Option<&'t Text<'_>>) -> Option<&'t str> {
    text.map(Text::as_str).filter(|text| !text.is_empty())
}

#[expect(clippy::float_arithmetic, reason = "rounds a display-only percentage")]
#[must_use = "returns the value rounded to one decimal place"]
fn one_decimal(value: f64) -> f64 {
    (value * PCT_STEPS).round() / PCT_STEPS
}
