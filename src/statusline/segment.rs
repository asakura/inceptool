//! # Status Line Segments
//!
//! One type per piece of the status line. Its constructor decides whether the
//! piece shows and its [`fmt::Display`] decides how it looks.
//!
//! ## Edge Cases
//!
//! A rate limit appears only once its window is used enough: by default
//! five-hour from 20% (80% left), weekly from 40% (60% left). Its countdown shows and hides with
//! it. Under a day the countdown is exact; from a day on it counts the working
//! days left. The git summary also shows when it has nothing but its slow mark.

use super::appearance::Appearance;
use super::branch::{Head, Upstream};
use super::diff::Changes;
use super::operation::Operation;
use super::repo::Repo;
use super::style::{Joiner, Paint, Painted};
use super::workday::Calendar;

use inceptool_driver_claude::statusline::{
    Agent, Cost, Model, RateLimitWindow, RateLimits, Text, Vim, Worktree,
};

use std::fmt::{self, Display as _};

const DEFAULT_MODEL: &str = "Claude";
const PCT_STEPS: f64 = 10.0;
const SECS_PER_MINUTE: u64 = 60;
const SECS_PER_HOUR: u64 = 3_600;
const SECS_PER_DAY: u64 = 86_400;
/// Put before the branch name.
const BRANCH_MARK: &str = "\u{e0a0}";
/// Put before the commits only on the branch.
const AHEAD_MARK: char = '\u{2191}';
/// Put before the commits only on the upstream.
const BEHIND_MARK: char = '\u{2193}';
/// Put before the number of files in conflict.
const CONFLICTS_MARK: char = '!';
/// Put before the number of untracked files.
const UNTRACKED_MARK: char = '?';
/// Marks a git summary that may be out of date because git was slow.
const SLOW_MARK: &str = "\u{29d7}";

/// The model in use.
#[derive(Debug, Clone, Copy)]
pub(super) struct ModelName<'a>(&'a str);

/// One rate limit window: how much is used and how long until it resets.
#[derive(Debug, Clone, Copy)]
pub(super) struct Limit {
    pct: f64,
    resets_in: Option<Countdown>,
}

/// Estimated cost of the session in US dollars.
#[derive(Debug, Clone, Copy)]
pub(super) struct SessionCost(f64);

/// What git reports about the repository: the branch unless it is the
/// default one, how far it is from its upstream, any operation under way
/// and its conflicts, lines added and removed, the
/// number of untracked files, and a mark when git was slow.
#[derive(Debug, Clone, Copy)]
pub(super) struct GitSummary<'a> {
    branch: Option<&'a str>,
    upstream: Upstream,
    operation: Option<Operation>,
    conflicts: u64,
    changes: Changes,
    untracked: u64,
    slow: bool,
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

/// A count with its sign, such as `+3`.
#[derive(Debug, Clone, Copy)]
struct Signed(char, u64);

/// A mark and the text it labels, separated by a space.
#[derive(Debug, Clone, Copy)]
struct Labeled<'a>(&'static str, &'a str);

/// How long until a window resets.
#[derive(Debug, Clone, Copy)]
enum Countdown {
    /// Less than a day, in seconds, shown as `h:mm`.
    Clock(u64),
    /// Working days left, shown as `Nd`.
    Days(u64),
}

impl Countdown {
    #[must_use = "returns the countdown only while the reset is ahead"]
    fn new(now: u64, reset: u64, calendar: &Calendar) -> Option<Self> {
        match reset.saturating_sub(now) {
            0 => None,
            secs @ ..SECS_PER_DAY => Some(Self::Clock(secs)),
            _ => calendar.days_left(now, reset).map(Self::Days),
        }
    }
}

impl<'a> ModelName<'a> {
    /// Falls back to a generic name when the payload has none.
    #[must_use = "returns the segment to display"]
    pub(super) fn new(model: Option<&'a Model<'_>>, keep_version: bool) -> Self {
        let name = model.and_then(|model| non_empty(model.display_name.as_ref()));
        let name = name.unwrap_or(DEFAULT_MODEL);

        Self(if keep_version {
            name
        } else {
            without_version(name)
        })
    }
}

impl Limit {
    #[must_use = "returns the segment only once the window is used enough"]
    pub(super) fn five_hour(
        limits: RateLimits,
        now: u64,
        calendar: &Calendar,
        shown_from: u8,
    ) -> Option<Self> {
        Self::new(limits.five_hour?, f64::from(shown_from), now, calendar)
    }

    #[must_use = "returns the segment only once the window is used enough"]
    pub(super) fn week(
        limits: RateLimits,
        now: u64,
        calendar: &Calendar,
        shown_from: u8,
    ) -> Option<Self> {
        Self::new(limits.seven_day?, f64::from(shown_from), now, calendar)
    }

    #[must_use = "returns the segment only once the window is used enough"]
    fn new(
        window: RateLimitWindow,
        shown_from: f64,
        now: u64,
        calendar: &Calendar,
    ) -> Option<Self> {
        let pct = window.used_percentage.filter(|&pct| pct >= shown_from)?;
        let resets_in = window
            .resets_at
            .and_then(|at| Countdown::new(now, at, calendar));

        Some(Self { pct, resets_in })
    }
}

impl SessionCost {
    #[must_use = "returns the segment only when something was spent"]
    pub(super) fn new(cost: Option<Cost>) -> Option<Self> {
        cost?.total_cost_usd.filter(|&usd| usd > 0.0_f64).map(Self)
    }
}

impl<'a> GitSummary<'a> {
    /// Takes `counters` in place of the repository's line counts, when git
    /// could not count them.
    #[must_use = "returns the segment only when there is something to show"]
    pub(super) fn new(repo: Option<&'a Repo>, counters: Option<Changes>) -> Option<Self> {
        let summary = Self {
            branch: repo
                .and_then(|repo| repo.head.as_ref())
                .and_then(Head::shown),
            upstream: repo.and_then(|repo| repo.upstream).unwrap_or_default(),
            operation: repo.and_then(|repo| repo.operation),
            conflicts: repo.and_then(|repo| repo.conflicts).unwrap_or_default(),
            changes: repo
                .and_then(|repo| repo.changes)
                .or(counters)
                .unwrap_or_default(),
            untracked: repo.and_then(|repo| repo.untracked).unwrap_or_default(),
            slow: repo.is_some_and(|repo| repo.slow),
        };
        let shows = summary.branch.is_some()
            || summary.upstream != Upstream::default()
            || summary.operation.is_some()
            || summary.conflicts > 0
            || summary.changes != Changes::default()
            || summary.untracked > 0
            || summary.slow;

        shows.then_some(summary)
    }

    /// The branch or commit shown, if any.
    #[must_use = "returns the branch shown"]
    pub(super) const fn branch(self) -> Option<&'a str> {
        self.branch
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
    /// Leaves out the worktree's branch when it is `shown_branch`, which the
    /// first line already shows.
    #[must_use = "returns the segment only when in a worktree"]
    pub(super) fn new(
        worktree: Option<&'a Worktree<'_>>,
        shown_branch: Option<&str>,
    ) -> Option<Self> {
        let worktree = worktree?;

        Some(Self {
            name: non_empty(worktree.name.as_ref())?,
            branch: non_empty(worktree.branch.as_ref())
                .filter(|&branch| Some(branch) != shown_branch),
        })
    }
}

impl Paint for ModelName<'_> {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        Painted::new(appearance.palette.blue, self.0).fmt(f)
    }
}

impl Paint for Limit {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        let Self { pct, resets_in } = *self;

        let color = appearance.levels.color(pct, &appearance.palette);
        Painted::new(color, Percent(pct)).fmt(f)?;

        if let Some(countdown) = resets_in {
            let text = format_args!("\u{21ba} ~{countdown}");

            write!(f, " {}", Painted::new(appearance.palette.overlay, text))?;
        }

        Ok(())
    }
}

impl Paint for SessionCost {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        let usd = self.0;

        write!(
            f,
            "{}",
            Painted::new(appearance.palette.overlay, format_args!("${usd:.2}"))
        )
    }
}

impl Paint for GitSummary<'_> {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        let Changes { added, removed } = self.changes;
        let Upstream { ahead, behind } = self.upstream;
        let mut words = Joiner::words(f);

        words
            .push(self.branch.map(|branch| {
                Painted::new(appearance.palette.mauve, Labeled(BRANCH_MARK, branch))
            }))?;
        words.push(
            (ahead > 0).then(|| Painted::new(appearance.palette.teal, Signed(AHEAD_MARK, ahead))),
        )?;
        words.push(
            (behind > 0)
                .then(|| Painted::new(appearance.palette.teal, Signed(BEHIND_MARK, behind))),
        )?;
        words.push(
            self.operation
                .map(|operation| Painted::new(appearance.palette.red, operation)),
        )?;
        words.push((self.conflicts > 0).then(|| {
            Painted::new(
                appearance.palette.red,
                Signed(CONFLICTS_MARK, self.conflicts),
            )
        }))?;
        words.push(
            (added > 0).then(|| Painted::new(appearance.palette.green, Signed('+', added))),
        )?;
        words.push(
            (removed > 0).then(|| Painted::new(appearance.palette.red, Signed('-', removed))),
        )?;
        words.push((self.untracked > 0).then(|| {
            Painted::new(
                appearance.palette.overlay,
                Signed(UNTRACKED_MARK, self.untracked),
            )
        }))?;
        words.push(
            self.slow
                .then(|| Painted::new(appearance.palette.yellow, SLOW_MARK)),
        )
    }
}

impl fmt::Display for Labeled<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.0, self.1)
    }
}

impl fmt::Display for Signed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.0, self.1)
    }
}

impl Paint for SessionId<'_> {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        Painted::new(appearance.palette.overlay, self.0).fmt(f)
    }
}

impl Paint for VimMode<'_> {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        Painted::new(appearance.palette.mauve, self.0).fmt(f)
    }
}

impl Paint for AgentName<'_> {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        write!(
            f,
            "{} {}",
            Painted::new(appearance.palette.blue, "agent:"),
            self.0
        )
    }
}

impl Paint for WorktreeName<'_> {
    fn paint(&self, f: &mut fmt::Formatter<'_>, appearance: &Appearance) -> fmt::Result {
        write!(
            f,
            "{} {}",
            Painted::new(appearance.palette.teal, "worktree:"),
            self.name
        )?;

        if let Some(branch) = self.branch {
            let branch = format_args!("({branch})");

            write!(f, " {}", Painted::new(appearance.palette.overlay, branch))?;
        }

        Ok(())
    }
}

impl fmt::Display for Percent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}%", one_decimal(self.0))
    }
}

impl fmt::Display for Countdown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secs = match *self {
            Self::Days(days) => return write!(f, "{days}d"),
            Self::Clock(secs) => secs,
        };

        let hours = secs.checked_div(SECS_PER_HOUR).unwrap_or_default();
        let minutes = secs
            .checked_rem(SECS_PER_HOUR)
            .and_then(|rest| rest.checked_div(SECS_PER_MINUTE))
            .unwrap_or_default();

        write!(f, "{hours}:{minutes:02}")
    }
}

/// Cuts a model name before its first word that starts with a digit, which is
/// where the version and anything after it begin. A name that starts with one
/// is kept whole.
#[must_use = "returns the name without its version"]
fn without_version(name: &str) -> &str {
    name.match_indices(' ')
        .find(|&(at, _)| {
            name.get(at.saturating_add(1)..)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
        .and_then(|(at, _)| name.get(..at))
        .unwrap_or(name)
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
