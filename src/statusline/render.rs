//! Assembles the segments into lines and connects them to stdin and stdout.

use super::appearance::Appearance;
use super::bar::ContextBar;
use super::diff::Changes;
use super::repo::Repo;
use super::segment::{
    AgentName, GitSummary, Limit, ModelName, SessionCost, SessionId, VimMode, WorktreeName,
};
use super::style::{Joiner, Painted, Themed};
use super::width::pane_width;
use super::workday::{Calendar, Workday};

use crate::config::{project_dirs, statusline_config};

use inceptool_driver_claude::statusline::StatusLineInput;

use jiff::tz::TimeZone;
use miette::{IntoDiagnostic as _, Result};

use std::fmt;
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// The directory under the cache dir that holds the git call caches.
const CACHE_DIR: &str = "statusline";
/// What days are counted with until the caller says otherwise.
static UTC: Calendar = Calendar::new(TimeZone::UTC, Workday::DEFAULT);

/// What the status line shows beyond its defaults.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Show the estimated session cost.
    pub cost: bool,
    /// Keep the version in the model name.
    pub model_version: bool,
}

/// One status line refresh, rendered through [`fmt::Display`].
#[derive(Debug, Clone, Copy)]
pub struct StatusLine<'a> {
    input: &'a StatusLineInput<'a>,
    now: u64,
    calendar: &'a Calendar,
    appearance: &'a Appearance,
    options: Options,
    repo: Option<&'a Repo>,
    width: Option<usize>,
}

impl<'a> StatusLine<'a> {
    /// Pairs a payload with the current time in Unix epoch seconds.
    #[must_use = "returns a renderable value; nothing is written until displayed"]
    pub const fn new(input: &'a StatusLineInput<'a>, now: u64, options: Options) -> Self {
        Self {
            input,
            now,
            calendar: &UTC,
            appearance: &Appearance::DEFAULT,
            options,
            repo: None,
            width: None,
        }
    }

    /// Counts the days until a reset in `calendar`, in place of the default
    /// hours in UTC.
    #[must_use = "returns the updated value; the original is unchanged"]
    pub const fn with_calendar(mut self, calendar: &'a Calendar) -> Self {
        self.calendar = calendar;
        self
    }

    /// Draws with `appearance` in place of the default limits and colors.
    #[must_use = "returns the updated value; the original is unchanged"]
    pub const fn with_appearance(mut self, appearance: &'a Appearance) -> Self {
        self.appearance = appearance;
        self
    }

    /// Wraps the lines at `width` columns, for a terminal that does not.
    #[must_use = "returns the updated value; the original is unchanged"]
    pub const fn with_width(mut self, width: Option<usize>) -> Self {
        self.width = width;
        self
    }

    /// Shows what git reports about the session's repository. Its line counts
    /// replace the payload's counters where git could tell.
    #[must_use = "returns the updated value; the original is unchanged"]
    pub const fn with_repo(mut self, repo: &'a Repo) -> Self {
        self.repo = Some(repo);
        self
    }
}

impl fmt::Display for StatusLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let input = self.input;
        let appearance = self.appearance;
        let window = input.context_window.unwrap_or_default();
        let limits = input.rate_limits.unwrap_or_default();
        let model = ModelName::new(input.model.as_ref(), self.options.model_version);
        let cost = self
            .options
            .cost
            .then(|| SessionCost::new(input.cost))
            .flatten();
        let counters = input.cost.map(Changes::from_cost);

        let mut summary = Joiner::new(f, "").wrapped_at(self.width);
        summary.push(Some(Themed::new(model, appearance)))?;
        summary.push(Some(Themed::new(ContextBar::new(window), appearance)))?;
        summary.push(
            Limit::five_hour(limits, self.now, self.calendar, appearance.five_hour_from)
                .map(|limit| Themed::new(limit, appearance)),
        )?;
        summary.push(
            Limit::week(limits, self.now, self.calendar, appearance.week_from)
                .map(|limit| Themed::new(limit, appearance)),
        )?;
        summary.push(cost.map(|cost| Themed::new(cost, appearance)))?;
        let git = GitSummary::new(self.repo, counters);
        summary.push(git.map(|git| Themed::new(git, appearance)))?;
        summary.push(
            SessionId::new(input.session_id.as_ref()).map(|id| Themed::new(id, appearance)),
        )?;

        let mut extras = Joiner::new(f, "\n").wrapped_at(self.width);
        extras.push(VimMode::new(input.vim.as_ref()).map(|vim| Themed::new(vim, appearance)))?;
        extras.push(
            AgentName::new(input.agent.as_ref()).map(|agent| Themed::new(agent, appearance)),
        )?;
        extras.push(
            WorktreeName::new(input.worktree.as_ref(), git.and_then(GitSummary::branch))
                .map(|worktree| Themed::new(worktree, appearance)),
        )
    }
}

/// Reads the payload from stdin and prints the status line.
///
/// # Errors
///
/// Returns an error if stdin cannot be read or stdout cannot be written. A
/// malformed payload is reported on stdout instead.
pub fn run(options: Options) -> Result<()> {
    let mut json = String::new();
    io::stdin().read_to_string(&mut json).into_diagnostic()?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let mut stdout = io::stdout();

    match StatusLineInput::from_json(&json) {
        Ok(input) => {
            let cache_root = project_dirs().map(|dirs| dirs.cache_dir().join(CACHE_DIR));
            let cwd = input.cwd.as_ref().map(|cwd| Path::new(cwd.as_str()));
            let repo = cwd.map_or_else(Repo::default, |cwd| {
                Repo::read(cwd, now, cache_root.as_deref())
            });
            let (workday, appearance) = statusline_config(cwd);
            let calendar = Calendar::new(TimeZone::system(), workday);
            let status = StatusLine::new(&input, now, options)
                .with_calendar(&calendar)
                .with_appearance(&appearance)
                .with_repo(&repo)
                .with_width(pane_width());

            writeln!(stdout, "{status}")
        }
        Err(err) => {
            tracing::error!(error = %err, "invalid status line payload");
            let message = format_args!("Claude # Error: {err}");
            writeln!(
                stdout,
                "{}",
                Painted::new(Appearance::DEFAULT.palette.red, message)
            )
        }
    }
    .into_diagnostic()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::statusline::branch::{Head, Upstream};
    use crate::statusline::operation::Operation;

    use inceptool_driver_claude::error::ClaudeDriverError;

    use jiff::tz::offset;
    use rstest::rstest;

    const NOW: u64 = 1_000_000;
    /// The visible text of an empty context bar, marked where the red part
    /// starts.
    const BAR: &str = "                                    \u{2503}           ";

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Driver(#[from] ClaudeDriverError),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Drops ANSI SGR sequences, leaving the visible text.
    fn strip_ansi(text: &str) -> String {
        let mut in_escape = false;

        text.chars()
            .filter(|&c| {
                if c == '\u{1b}' {
                    in_escape = true;
                }
                let keep = !in_escape;
                if in_escape && c == 'm' {
                    in_escape = false;
                }
                keep
            })
            .collect()
    }

    /// Renders `json` as of [`NOW`], colors included.
    fn render(json: &str, options: Options) -> Result<String, TestError> {
        let input = StatusLineInput::from_json(json)?;

        Ok(StatusLine::new(&input, NOW, options).to_string())
    }

    mod appearance {
        use super::*;

        use crate::statusline::AppearanceTables;

        use toml::de::Error as TomlDeError;

        /// Resolves the `[statusline]` tables written in `toml`.
        fn configured(text: &str) -> Result<Appearance, TestError> {
            let fail = |error: TomlDeError| TestError::Failure(error.to_string());
            let mut root: toml::Table = toml::from_str(text).map_err(fail)?;
            let mut tables = AppearanceTables::default();
            if let Some(value) = root.remove("context") {
                tables.context = value.try_into().map_err(fail)?;
            }
            if let Some(value) = root.remove("limits") {
                tables.limits = value.try_into().map_err(fail)?;
            }
            if let Some(value) = root.remove("colors") {
                tables.colors = value.try_into().map_err(fail)?;
            }
            if let Some(value) = root.remove("palette") {
                tables.palette = value.try_into().map_err(fail)?;
            }

            Ok(tables.resolve())
        }

        fn drawn(json: &str, text: &str) -> Result<String, TestError> {
            let input = StatusLineInput::from_json(json)?;
            let appearance = configured(text)?;

            Ok(StatusLine::new(&input, NOW, Options::default())
                .with_appearance(&appearance)
                .to_string())
        }

        #[rstest]
        #[case::default_limit_not_reached(
            r#"{"context_window":{"total_input_tokens":60000}}"#,
            "",
            false
        )]
        #[case::configured_limit_reached(
            r#"{"context_window":{"total_input_tokens":60000}}"#,
            "[context]\ncompact = 50000",
            true
        )]
        fn compact_label(
            #[case] json: &str,
            #[case] text: &str,
            #[case] shown: bool,
        ) -> Result<(), TestError> {
            assert_eq!(strip_ansi(&drawn(json, text)?).contains("compact"), shown);
            Ok(())
        }

        #[rstest]
        #[case::window_from_the_payload(1_000_000, "", 2)]
        #[case::configured_size_wins(1_000_000, "[context]\nsize = 200000", 12)]
        #[case::no_window_in_the_payload(0, "", 12)]
        fn bar_scale(
            #[case] window: u64,
            #[case] text: &str,
            #[case] filled: usize,
        ) -> Result<(), TestError> {
            let json = if window == 0 {
                r#"{"context_window":{"total_input_tokens":50000}}"#
            } else {
                r#"{"context_window":{"total_input_tokens":50000,"context_window_size":1000000}}"#
            };
            let output = drawn(json, text)?;
            let bright = output
                .split("\u{1b}[0m")
                .find_map(|run| run.strip_prefix("\u{1b}[1;38;2;48;52;70;48;2;166;209;137m"))
                .map_or(0, |run| run.chars().count());

            assert_eq!(bright, filled);
            Ok(())
        }

        #[rstest]
        fn token_count_follows_a_label_that_covers_the_mark() -> Result<(), TestError> {
            let json =
                r#"{"context_window":{"total_input_tokens":160000,"context_window_size":1000000}}"#;

            let text = strip_ansi(&drawn(json, "")?);

            assert!(text.contains(" COMPACT NOW 160.0k "), "{text:?}");
            Ok(())
        }

        #[rstest]
        #[case::five_hour_default("five_hour", 15, "", false)]
        #[case::five_hour_configured("five_hour", 15, "[limits.five_hour]\nshow_from = 10", true)]
        #[case::week_default("seven_day", 45, "", true)]
        #[case::week_configured("seven_day", 45, "[limits.week]\nshow_from = 50", false)]
        fn show_from(
            #[case] window: &str,
            #[case] pct: u8,
            #[case] text: &str,
            #[case] shown: bool,
        ) -> Result<(), TestError> {
            let json = [
                r#"{"rate_limits":{""#,
                window,
                r#"":{"used_percentage":"#,
                &pct.to_string(),
                "}}}",
            ]
            .concat();

            assert_eq!(strip_ansi(&drawn(&json, text)?).contains('%'), shown);
            Ok(())
        }

        #[rstest]
        #[case::default_green("", "\u{1b}[38;2;166;209;137m60%")]
        #[case::warn("[colors]\nwarn = 50", "\u{1b}[38;2;229;200;144m60%")]
        #[case::critical("[colors]\nwarn = 40\ncritical = 55", "\u{1b}[38;2;231;130;132m60%")]
        fn usage_color(#[case] text: &str, #[case] expected: &str) -> Result<(), TestError> {
            let json = r#"{"rate_limits":{"five_hour":{"used_percentage":60}}}"#;

            let output = drawn(json, text)?;

            assert!(output.contains(expected), "{output:?}");
            Ok(())
        }

        #[rstest]
        #[case::model(
            r#"{"model":{"display_name":"Opus"}}"#,
            "[palette]\nblue = \"#010203\"",
            "\u{1b}[38;2;1;2;3mOpus"
        )]
        #[case::vim(
            r#"{"vim":{"mode":"NORMAL"}}"#,
            "[palette]\nmauve = \"#040506\"",
            "\u{1b}[38;2;4;5;6mNORMAL"
        )]
        #[case::session_id(
            r#"{"session_id":"abc"}"#,
            "[palette]\noverlay = \"#070809\"",
            "\u{1b}[38;2;7;8;9mabc"
        )]
        #[case::worktree(
            r#"{"worktree":{"name":"wt"}}"#,
            "[palette]\nteal = \"#0a0b0c\"",
            "\u{1b}[38;2;10;11;12mworktree:"
        )]
        #[case::git_added(
            r#"{"cost":{"total_lines_added":3}}"#,
            "[palette]\ngreen = \"#0d0e0f\"",
            "\u{1b}[38;2;13;14;15m+3"
        )]
        #[case::bar_empty(
            "{}",
            "[palette]\ngreen = \"#0d0e0f\"\ngreen_muted = \"#101112\"",
            "\u{1b}[1;38;2;13;14;15;48;2;16;17;18m"
        )]
        #[case::bar_filled(
            r#"{"context_window":{"total_input_tokens":50000}}"#,
            "[palette]\nbase = \"#131415\"",
            "\u{1b}[1;38;2;19;20;21;48;2;166;209;137m"
        )]
        #[case::bar_red(
            r#"{"context_window":{"total_input_tokens":160000}}"#,
            "[palette]\nred = \"#161718\"\nred_muted = \"#191a1b\"",
            "\u{1b}[1;38;2;22;23;24;48;2;25;26;27m"
        )]
        fn palette(
            #[case] json: &str,
            #[case] text: &str,
            #[case] expected: &str,
        ) -> Result<(), TestError> {
            let output = drawn(json, text)?;

            assert!(output.contains(expected), "{output:?}");
            Ok(())
        }
    }

    /// Returns visible line `index` of the rendered output.
    fn line(json: &str, index: usize, options: Options) -> Result<String, TestError> {
        strip_ansi(&render(json, options)?)
            .lines()
            .nth(index)
            .map(str::to_owned)
            .ok_or_else(|| TestError::Failure("line missing".to_owned()))
    }

    /// Maps each bar cell to its color letter (`g`, `r`), upper case when the
    /// cell has the bright background.
    fn cells(json: &str) -> Result<String, TestError> {
        const BACKGROUNDS: [(&str, char); 4] = [
            ("48;2;166;209;137m", 'G'),
            ("48;2;81;89;109m", 'g'),
            ("48;2;231;130;132m", 'R'),
            ("48;2;103;75;89m", 'r'),
        ];
        let rendered = render(json, Options::default())?;

        Ok(rendered
            .split('\u{1b}')
            .filter_map(|run| {
                let (style, text) = run.split_once('m')?;
                let (_, letter) = BACKGROUNDS
                    .iter()
                    .find(|(bg, _)| bg.strip_suffix('m').is_some_and(|bg| style.ends_with(bg)))?;

                Some(text.chars().map(|_| *letter))
            })
            .flatten()
            .collect())
    }

    mod status_line {
        use super::*;

        /// 36 hours before the reset, at 13:46 UTC.
        #[rstest]
        #[case::office_hours_in_utc(0, "09:00", "19:00", "~2d")]
        #[case::shorter_afternoon(0, "08:00", "16:00", "~1d")]
        #[case::same_hours_far_east(10, "09:00", "19:00", "~1d")]
        fn days_follow_the_calendar(
            #[case] hours: i8,
            #[case] start: &str,
            #[case] end: &str,
            #[case] expected: &str,
        ) -> Result<(), TestError> {
            let json =
                r#"{"rate_limits":{"seven_day":{"used_percentage":62,"resets_at":1129600}}}"#;
            let input = StatusLineInput::from_json(json)?;
            let workday = Workday::parse(start, end)
                .map_err(|error| TestError::Failure(error.to_string()))?;
            let calendar = Calendar::new(TimeZone::fixed(offset(hours)), workday);
            let status = StatusLine::new(&input, NOW, Options::default()).with_calendar(&calendar);

            assert!(strip_ansi(&status.to_string()).ends_with(expected));
            Ok(())
        }

        #[rstest]
        #[case::defaults("{}", "Claude", "")]
        #[case::null_model(r#"{"model":null}"#, "Claude", "")]
        #[case::model_version(r#"{"model":{"display_name":"Opus 4.8"}}"#, "Opus", "")]
        #[case::model_suffix(r#"{"model":{"display_name":"Opus 4.8 (1M context)"}}"#, "Opus", "")]
        #[case::model_without_version(r#"{"model":{"display_name":"Opus"}}"#, "Opus", "")]
        #[case::model_leading_version(r#"{"model":{"display_name":"3 Opus"}}"#, "3 Opus", "")]
        #[case::session_id(r#"{"session_id":"xyz123"}"#, "Claude", " \u{2503} xyz123")]
        #[case::empty_session_id(r#"{"session_id":""}"#, "Claude", "")]
        #[case::cost_hidden(r#"{"cost":{"total_cost_usd":1.0}}"#, "Claude", "")]
        #[case::lines_added(r#"{"cost":{"total_lines_added":156}}"#, "Claude", " \u{2503} +156")]
        #[case::lines_removed(r#"{"cost":{"total_lines_removed":23}}"#, "Claude", " \u{2503} -23")]
        #[case::lines_both(
            r#"{"cost":{"total_lines_added":5,"total_lines_removed":3}}"#,
            "Claude",
            " \u{2503} +5 -3"
        )]
        #[case::five_hour_hidden(
            r#"{"rate_limits":{"five_hour":{"used_percentage":19.9,"resets_at":1002850}}}"#,
            "Claude",
            ""
        )]
        #[case::five_hour_without_reset(
            r#"{"rate_limits":{"five_hour":{"used_percentage":20}}}"#,
            "Claude",
            " \u{2503} 20%"
        )]
        #[case::five_hour_hours(
            r#"{"rate_limits":{"five_hour":{"used_percentage":44,"resets_at":1004560}}}"#,
            "Claude",
            " \u{2503} 44% \u{21ba} ~1:16"
        )]
        #[case::five_hour_minutes(
            r#"{"rate_limits":{"five_hour":{"used_percentage":44,"resets_at":1002850}}}"#,
            "Claude",
            " \u{2503} 44% \u{21ba} ~0:47"
        )]
        #[case::reset_passed(
            r#"{"rate_limits":{"five_hour":{"used_percentage":44,"resets_at":999999}}}"#,
            "Claude",
            " \u{2503} 44%"
        )]
        #[case::week_hidden(
            r#"{"rate_limits":{"seven_day":{"used_percentage":39}}}"#,
            "Claude",
            ""
        )]
        #[case::week_days(
            r#"{"rate_limits":{"seven_day":{"used_percentage":62,"resets_at":1345599}}}"#,
            "Claude",
            " \u{2503} 62% \u{21ba} ~4d"
        )]
        #[case::week_one_day(
            r#"{"rate_limits":{"seven_day":{"used_percentage":62,"resets_at":1086400}}}"#,
            "Claude",
            " \u{2503} 62% \u{21ba} ~1d"
        )]
        #[case::week_under_a_day(
            r#"{"rate_limits":{"seven_day":{"used_percentage":62,"resets_at":1086399}}}"#,
            "Claude",
            " \u{2503} 62% \u{21ba} ~23:59"
        )]
        #[case::both(
            r#"{"rate_limits":{"five_hour":{"used_percentage":23.5},"seven_day":{"used_percentage":41.2}}}"#,
            "Claude",
            " \u{2503} 23.5% \u{2503} 41.2%"
        )]
        fn first_line(
            #[case] json: &str,
            #[case] model: &str,
            #[case] rest: &str,
        ) -> Result<(), TestError> {
            let mut expected = [model, BAR].join(" \u{2503} ");
            expected.push_str(rest);

            assert_eq!(line(json, 0, Options::default())?, expected);
            Ok(())
        }

        #[rstest]
        #[case::cost(
            r#"{"cost":{"total_cost_usd":0.01}}"#,
            Options { cost: true, model_version: false },
            "$0.01"
        )]
        #[case::model_version(
            r#"{"model":{"display_name":"Opus 4.8"}}"#,
            Options { cost: false, model_version: true },
            "Opus 4.8 \u{2503} "
        )]
        fn opted_in(
            #[case] json: &str,
            #[case] options: Options,
            #[case] expected: &str,
        ) -> Result<(), TestError> {
            assert!(line(json, 0, options)?.contains(expected));
            Ok(())
        }

        /// Cell counts are `(bright green, dim green, bright red, dim red)`.
        #[rstest]
        #[case::empty(0, [0, 48, 0, 0])]
        #[case::partial(60_000, [14, 34, 0, 0])]
        #[case::compact(120_000, [28, 20, 0, 0])]
        #[case::almost_compact_now(149_999, [35, 13, 0, 0])]
        #[case::compact_now(165_000, [36, 0, 3, 9])]
        #[case::overfull(400_000, [36, 0, 12, 0])]
        fn bar_fill(#[case] tokens: u32, #[case] counts: [usize; 4]) -> Result<(), TestError> {
            let mut json = String::from(r#"{"context_window":{"total_input_tokens":"#);
            json.push_str(&tokens.to_string());
            json.push_str("}}");

            let bar = cells(&json)?;
            let actual = ['G', 'g', 'R', 'r'].map(|zone| bar.matches(zone).count());

            assert_eq!(actual, counts);
            Ok(())
        }

        #[rstest]
        #[case::below(99_999, "")]
        #[case::compact(100_000, " compact")]
        #[case::almost_compact_now(149_999, " compact")]
        #[case::compact_now(150_000, " COMPACT NOW                        \u{2503} 150.0k")]
        #[case::compact_now_size(160_100, " COMPACT NOW                        \u{2503} 160.1k")]
        #[case::compact_now_million(
            1_000_000,
            " COMPACT NOW                        \u{2503} 1000.0k"
        )]
        fn bar_label(#[case] tokens: u32, #[case] label: &str) -> Result<(), TestError> {
            let mut json = String::from(r#"{"context_window":{"total_input_tokens":"#);
            json.push_str(&tokens.to_string());
            json.push_str("}}");

            let mut bar = label.to_owned();
            bar.extend(BAR.chars().skip(label.chars().count()));

            assert_eq!(
                line(&json, 0, Options::default())?,
                ["Claude", bar.as_str()].join(" \u{2503} ")
            );
            Ok(())
        }

        #[rstest]
        #[case::replaces_counters(Some(Changes { added: 2, removed: 1 }), false, " \u{2503} +2 -1")]
        #[case::clean_tree(Some(Changes::default()), false, "")]
        #[case::counters_without_git(None, false, " \u{2503} +9")]
        #[case::slow(Some(Changes { added: 2, removed: 0 }), true, " \u{2503} +2 \u{29d7}")]
        #[case::slow_clean(Some(Changes::default()), true, " \u{2503} \u{29d7}")]
        fn git_summary(
            #[case] changes: Option<Changes>,
            #[case] slow: bool,
            #[case] rest: &str,
        ) -> Result<(), TestError> {
            let input = StatusLineInput::from_json(r#"{"cost":{"total_lines_added":9}}"#)?;
            let status = StatusLine::new(&input, NOW, Options::default());
            let repo = Repo {
                changes,
                slow,
                ..Repo::default()
            };
            let mut expected = ["Claude", BAR].join(" \u{2503} ");
            expected.push_str(rest);

            assert_eq!(strip_ansi(&status.with_repo(&repo).to_string()), expected);
            Ok(())
        }

        #[rstest]
        #[case::default_branch(Head::Branch { name: "main".to_owned(), default: true }, None, "")]
        #[case::feature_branch(
            Head::Branch { name: "feat/x".to_owned(), default: false },
            None,
            " \u{2503} \u{e0a0} feat/x"
        )]
        #[case::detached(Head::Detached("a1b2c3d".to_owned()), None, " \u{2503} \u{e0a0} a1b2c3d")]
        #[case::in_sync(
            Head::Branch { name: "feat/x".to_owned(), default: false },
            Some(Upstream::default()),
            " \u{2503} \u{e0a0} feat/x"
        )]
        #[case::ahead_behind(
            Head::Branch { name: "feat/x".to_owned(), default: false },
            Some(Upstream { ahead: 2, behind: 1 }),
            " \u{2503} \u{e0a0} feat/x \u{2191}2 \u{2193}1"
        )]
        #[case::default_ahead(
            Head::Branch { name: "main".to_owned(), default: true },
            Some(Upstream { ahead: 2, behind: 0 }),
            " \u{2503} \u{2191}2"
        )]
        fn branch(
            #[case] head: Head,
            #[case] upstream: Option<Upstream>,
            #[case] rest: &str,
        ) -> Result<(), TestError> {
            let input = StatusLineInput::from_json("{}")?;
            let repo = Repo {
                head: Some(head),
                upstream,
                ..Repo::default()
            };
            let mut expected = ["Claude", BAR].join(" \u{2503} ");
            expected.push_str(rest);

            let status = StatusLine::new(&input, NOW, Options::default()).with_repo(&repo);

            assert_eq!(strip_ansi(&status.to_string()), expected);
            Ok(())
        }

        #[rstest]
        #[case::none(Some(0), "")]
        #[case::unknown(None, "")]
        #[case::some(Some(3), " \u{2503} ?3")]
        fn untracked_files(
            #[case] untracked: Option<u64>,
            #[case] rest: &str,
        ) -> Result<(), TestError> {
            let input = StatusLineInput::from_json("{}")?;
            let repo = Repo {
                untracked,
                ..Repo::default()
            };
            let mut expected = ["Claude", BAR].join(" \u{2503} ");
            expected.push_str(rest);

            let status = StatusLine::new(&input, NOW, Options::default()).with_repo(&repo);

            assert_eq!(strip_ansi(&status.to_string()), expected);
            Ok(())
        }

        #[rstest]
        #[case::none(None, Some(0), "")]
        #[case::rebase(Some(Operation::Rebase), Some(0), " \u{2503} REBASE")]
        #[case::conflicts(Some(Operation::Merge), Some(2), " \u{2503} MERGE !2")]
        fn operation_under_way(
            #[case] operation: Option<Operation>,
            #[case] conflicts: Option<u64>,
            #[case] rest: &str,
        ) -> Result<(), TestError> {
            let input = StatusLineInput::from_json("{}")?;
            let repo = Repo {
                operation,
                conflicts,
                ..Repo::default()
            };
            let mut expected = ["Claude", BAR].join(" \u{2503} ");
            expected.push_str(rest);

            let status = StatusLine::new(&input, NOW, Options::default()).with_repo(&repo);

            assert_eq!(strip_ansi(&status.to_string()), expected);
            Ok(())
        }

        #[rstest]
        fn summary_order() -> Result<(), TestError> {
            let input = StatusLineInput::from_json("{}")?;
            let repo = Repo {
                head: Some(Head::Detached("a1b2c3d".to_owned())),
                upstream: Some(Upstream {
                    ahead: 1,
                    behind: 2,
                }),
                operation: Some(Operation::Rebase),
                conflicts: Some(3),
                changes: Some(Changes {
                    added: 4,
                    removed: 5,
                }),
                untracked: Some(6),
                slow: true,
            };

            let status = StatusLine::new(&input, NOW, Options::default()).with_repo(&repo);

            assert_eq!(
                strip_ansi(&status.to_string()).rsplit(" \u{2503} ").next(),
                Some("\u{e0a0} a1b2c3d \u{2191}1 \u{2193}2 REBASE !3 +4 -5 ?6 \u{29d7}")
            );
            Ok(())
        }

        #[rstest]
        #[case::same_branch("feat", "worktree: feat")]
        #[case::other_branch("other", "worktree: feat (feat)")]
        fn worktree_branch_once(
            #[case] branch: &str,
            #[case] expected: &str,
        ) -> Result<(), TestError> {
            let input =
                StatusLineInput::from_json(r#"{"worktree":{"name":"feat","branch":"feat"}}"#)?;
            let repo = Repo {
                head: Some(Head::Branch {
                    name: branch.to_owned(),
                    default: false,
                }),
                ..Repo::default()
            };

            let status = StatusLine::new(&input, NOW, Options::default()).with_repo(&repo);
            let rendered = strip_ansi(&status.to_string());

            assert_eq!(rendered.lines().nth(1), Some(expected));
            Ok(())
        }

        #[rstest]
        #[case::vim(r#"{"vim":{"mode":"VISUAL LINE"}}"#, "VISUAL LINE")]
        #[case::agent(r#"{"agent":{"name":"reviewer"}}"#, "agent: reviewer")]
        #[case::worktree(r#"{"worktree":{"name":"feat"}}"#, "worktree: feat")]
        #[case::worktree_branch(
            r#"{"worktree":{"name":"feat","branch":"wt-feat"}}"#,
            "worktree: feat (wt-feat)"
        )]
        #[case::all(
            r#"{"vim":{"mode":"NORMAL"},"agent":{"name":"coder"},"worktree":{"name":"feat"}}"#,
            "NORMAL \u{2503} agent: coder \u{2503} worktree: feat"
        )]
        fn second_line(#[case] json: &str, #[case] expected: &str) -> Result<(), TestError> {
            assert_eq!(line(json, 1, Options::default())?, expected);
            Ok(())
        }

        #[rstest]
        #[case::wraps_before_overflow(60, &["Claude \u{2503} BAR", "xyz123"])]
        #[case::fits_exactly(66, &["Claude \u{2503} BAR \u{2503} xyz123"])]
        #[case::unwrapped_when_wide(200, &["Claude \u{2503} BAR \u{2503} xyz123"])]
        fn wrapping(#[case] width: usize, #[case] expected: &[&str]) -> Result<(), TestError> {
            let input = StatusLineInput::from_json(r#"{"session_id":"xyz123"}"#)?;
            let status = StatusLine::new(&input, NOW, Options::default()).with_width(Some(width));
            let rendered = strip_ansi(&status.to_string()).replace(BAR, "BAR");

            assert_eq!(rendered.lines().collect::<Vec<_>>(), expected);
            Ok(())
        }

        #[rstest]
        fn wraps_extras() -> Result<(), TestError> {
            let input = StatusLineInput::from_json(
                r#"{"vim":{"mode":"NORMAL"},"agent":{"name":"coder"}}"#,
            )?;
            let status = StatusLine::new(&input, NOW, Options::default()).with_width(Some(15));
            let rendered = strip_ansi(&status.to_string());

            assert_eq!(
                rendered.lines().skip(2).collect::<Vec<_>>(),
                ["NORMAL", "agent: coder"]
            );
            Ok(())
        }

        #[rstest]
        fn single_line_without_extras() -> Result<(), TestError> {
            assert_eq!(render("{}", Options::default())?.lines().count(), 1);
            Ok(())
        }

        #[rstest]
        #[case::green(69, "\u{1b}[38;2;166;209;137m")]
        #[case::yellow(70, "\u{1b}[38;2;229;200;144m")]
        #[case::red(90, "\u{1b}[38;2;231;130;132m")]
        fn threshold_color(#[case] pct: u8, #[case] color: &str) -> Result<(), TestError> {
            let mut json = String::from(r#"{"rate_limits":{"five_hour":{"used_percentage":"#);
            json.push_str(&pct.to_string());
            json.push_str("}}}");

            let mut expected = color.to_owned();
            expected.push_str(&pct.to_string());
            expected.push('%');

            assert!(render(&json, Options::default())?.contains(&expected));
            Ok(())
        }
    }
}
