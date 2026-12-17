//! # Status Line Appearance
//!
//! The configurable limits and colors of the status line.
//!
//! ## Core Design
//!
//! Every table of `[statusline]` here has two forms. The `*Table` type is what
//! a layer says: every key optional and unchecked, merged key by key.
//! [`Appearance`] is what the status line draws with, resolved from the merged
//! tables. Resolving after the merge matters, since two valid layers can add
//! up to an invalid pair such as a warning level above the critical one.
//!
//! ## Edge Cases
//!
//! A value out of range is logged and replaced by its default, and values that
//! only make sense together are replaced together.

#![expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "plain values the status line modules read"
)]

use serde::{Deserialize, Serialize};

use std::borrow::Cow;

const COMPACT_TOKENS: u64 = 100_000;
const COMPACT_NOW_TOKENS: u64 = 150_000;
const FIVE_HOUR_SHOWN_FROM_PCT: u8 = 20;
const WEEK_SHOWN_FROM_PCT: u8 = 40;
const WARN_PCT: u8 = 70;
const CRITICAL_PCT: u8 = 90;
const MAX_PCT: u8 = 100;
const HEX_PREFIX: char = '#';
const HEX_DIGITS: usize = 6;
const HEX_RADIX: u32 = 16;
/// Hex digits per color channel.
const CHANNEL_DIGITS: usize = 2;

/// `[statusline.context]` as written, in tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ContextTable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compact: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compact_now: Option<i64>,
}

/// One table under `[statusline.limits]` as written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LimitTable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    show_from: Option<i64>,
}

/// `[statusline.limits]` as written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LimitsTable {
    #[serde(default, skip_serializing_if = "LimitTable::is_empty")]
    five_hour: LimitTable,
    #[serde(default, skip_serializing_if = "LimitTable::is_empty")]
    week: LimitTable,
}

/// `[statusline.colors]` as written, in percent used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ColorsTable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    warn: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    critical: Option<i64>,
}

/// `[statusline.palette]` as written, as `#rrggbb` strings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PaletteTable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blue: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mauve: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    green: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    yellow: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    red: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    teal: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    overlay: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    green_muted: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    red_muted: Option<Cow<'static, str>>,
}

/// A 24-bit color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rgb {
    pub(super) red: u8,
    pub(super) green: u8,
    pub(super) blue: u8,
}

/// The colors the status line draws with. Defaults to Catppuccin Frapp\u{e9}.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Palette {
    pub(super) blue: Rgb,
    pub(super) mauve: Rgb,
    pub(super) green: Rgb,
    pub(super) yellow: Rgb,
    pub(super) red: Rgb,
    pub(super) teal: Rgb,
    pub(super) overlay: Rgb,
    /// Text on the filled part of the context bar.
    pub(super) base: Rgb,
    /// Background of the empty part of the context bar.
    pub(super) green_muted: Rgb,
    /// Background of the empty part of the bar once it has turned red.
    pub(super) red_muted: Rgb,
}

/// Where the context bar ends and where its two limits are, in tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ContextLimits {
    /// Unset means the model's context window.
    pub(super) size: Option<u64>,
    pub(super) compact: u64,
    pub(super) compact_now: u64,
}

/// The usage percentages from which the color turns yellow, then red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UsageLevels {
    pub(super) warn: u8,
    pub(super) critical: u8,
}

/// Everything configurable about how the status line looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    pub(super) context: ContextLimits,
    pub(super) five_hour_from: u8,
    pub(super) week_from: u8,
    pub(super) levels: UsageLevels,
    pub(super) palette: Palette,
}

/// The `[statusline]` tables that make up an [`Appearance`], as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppearanceTables {
    /// The `[statusline.context]` table.
    pub context: ContextTable,
    /// The `[statusline.limits]` table.
    pub limits: LimitsTable,
    /// The `[statusline.colors]` table.
    pub colors: ColorsTable,
    /// The `[statusline.palette]` table.
    pub palette: PaletteTable,
}

impl Rgb {
    const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    #[must_use = "returns the color only if the text is a valid one"]
    fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix(HEX_PREFIX)?;
        if digits.len() != HEX_DIGITS || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let channel = |index: usize| {
            let start = index.saturating_mul(CHANNEL_DIGITS);
            let pair = digits.get(start..start.saturating_add(CHANNEL_DIGITS))?;

            u8::from_str_radix(pair, HEX_RADIX).ok()
        };

        Some(Self::new(channel(0)?, channel(1)?, channel(2)?))
    }
}

impl Palette {
    const DEFAULT: Self = Self {
        blue: Rgb::new(140, 170, 238),
        mauve: Rgb::new(202, 158, 230),
        green: Rgb::new(166, 209, 137),
        yellow: Rgb::new(229, 200, 144),
        red: Rgb::new(231, 130, 132),
        teal: Rgb::new(129, 200, 190),
        overlay: Rgb::new(131, 139, 167),
        base: Rgb::new(48, 52, 70),
        green_muted: Rgb::new(81, 89, 109),
        red_muted: Rgb::new(103, 75, 89),
    };
}

impl ContextLimits {
    const DEFAULT: Self = Self {
        size: None,
        compact: COMPACT_TOKENS,
        compact_now: COMPACT_NOW_TOKENS,
    };
}

impl UsageLevels {
    const DEFAULT: Self = Self {
        warn: WARN_PCT,
        critical: CRITICAL_PCT,
    };

    /// Picks the color that signals how close `pct` is to a limit.
    #[must_use = "returns the color for the usage level"]
    pub(super) fn color(self, pct: f64, palette: &Palette) -> Rgb {
        if pct < f64::from(self.warn) {
            palette.green
        } else if pct < f64::from(self.critical) {
            palette.yellow
        } else {
            palette.red
        }
    }
}

impl Appearance {
    /// How the status line looks with nothing configured.
    pub const DEFAULT: Self = Self {
        context: ContextLimits::DEFAULT,
        five_hour_from: FIVE_HOUR_SHOWN_FROM_PCT,
        week_from: WEEK_SHOWN_FROM_PCT,
        levels: UsageLevels::DEFAULT,
        palette: Palette::DEFAULT,
    };
}

impl Default for Appearance {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl ContextTable {
    /// Whether no key is set.
    #[must_use = "returns whether the table is empty"]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    #[must_use = "returns the merged table"]
    fn merged(self, later: Self) -> Self {
        Self {
            size: later.size.or(self.size),
            compact: later.compact.or(self.compact),
            compact_now: later.compact_now.or(self.compact_now),
        }
    }

    #[must_use = "returns the validated limits"]
    fn resolve(self) -> ContextLimits {
        let tokens = |value: Option<i64>, default: u64| {
            value.map_or(Some(default), |value| {
                u64::try_from(value).ok().filter(|&tokens| tokens > 0)
            })
        };
        let size = self.size.map(|size| tokens(Some(size), 0));
        let resolved = (|| {
            let limits = ContextLimits {
                size: match size {
                    Some(size) => Some(size?),
                    None => None,
                },
                compact: tokens(self.compact, COMPACT_TOKENS)?,
                compact_now: tokens(self.compact_now, COMPACT_NOW_TOKENS)?,
            };
            let fits = limits.size.is_none_or(|end| limits.compact_now <= end);

            (limits.compact < limits.compact_now && fits).then_some(limits)
        })();

        resolved.unwrap_or_else(|| {
            tracing::error!(
                "statusline.context needs 0 < compact < compact_now <= size, using the defaults"
            );
            ContextLimits::DEFAULT
        })
    }
}

impl LimitTable {
    /// Whether no key is set.
    #[must_use = "returns whether the table is empty"]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    #[must_use = "returns the merged table"]
    fn merged(self, later: Self) -> Self {
        Self {
            show_from: later.show_from.or(self.show_from),
        }
    }

    #[must_use = "returns the validated percentage"]
    fn resolve(self, default: u8) -> u8 {
        let Some(value) = self.show_from else {
            return default;
        };

        percent(value).unwrap_or_else(|| {
            tracing::error!(
                value,
                "show_from must be between 0 and 100, using the default"
            );
            default
        })
    }
}

impl LimitsTable {
    /// Whether no key is set.
    #[must_use = "returns whether the table is empty"]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl ColorsTable {
    /// Whether no key is set.
    #[must_use = "returns whether the table is empty"]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    #[must_use = "returns the merged table"]
    fn merged(self, later: Self) -> Self {
        Self {
            warn: later.warn.or(self.warn),
            critical: later.critical.or(self.critical),
        }
    }

    #[must_use = "returns the validated levels"]
    fn resolve(self) -> UsageLevels {
        let level = |value: Option<i64>, default: u8| value.map_or(Some(default), percent);
        let resolved = (|| {
            let levels = UsageLevels {
                warn: level(self.warn, WARN_PCT)?,
                critical: level(self.critical, CRITICAL_PCT)?,
            };

            (levels.warn < levels.critical).then_some(levels)
        })();

        resolved.unwrap_or_else(|| {
            tracing::error!(
                "statusline.colors needs 0 <= warn < critical <= 100, using the defaults"
            );
            UsageLevels::DEFAULT
        })
    }
}

impl PaletteTable {
    /// Whether no key is set.
    #[must_use = "returns whether the table is empty"]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    #[must_use = "returns the merged table"]
    fn merged(self, later: Self) -> Self {
        Self {
            blue: later.blue.or(self.blue),
            mauve: later.mauve.or(self.mauve),
            green: later.green.or(self.green),
            yellow: later.yellow.or(self.yellow),
            red: later.red.or(self.red),
            teal: later.teal.or(self.teal),
            overlay: later.overlay.or(self.overlay),
            base: later.base.or(self.base),
            green_muted: later.green_muted.or(self.green_muted),
            red_muted: later.red_muted.or(self.red_muted),
        }
    }

    #[must_use = "returns the validated palette"]
    fn resolve(&self) -> Palette {
        let color = |key: &'static str, value: Option<&str>, default: Rgb| {
            let Some(text) = value else {
                return default;
            };

            Rgb::parse(text).unwrap_or_else(|| {
                tracing::error!(
                    key,
                    "statusline.palette colors are written #rrggbb, using the default"
                );
                default
            })
        };
        let default = Palette::DEFAULT;

        Palette {
            blue: color("blue", self.blue.as_deref(), default.blue),
            mauve: color("mauve", self.mauve.as_deref(), default.mauve),
            green: color("green", self.green.as_deref(), default.green),
            yellow: color("yellow", self.yellow.as_deref(), default.yellow),
            red: color("red", self.red.as_deref(), default.red),
            teal: color("teal", self.teal.as_deref(), default.teal),
            overlay: color("overlay", self.overlay.as_deref(), default.overlay),
            base: color("base", self.base.as_deref(), default.base),
            green_muted: color(
                "green_muted",
                self.green_muted.as_deref(),
                default.green_muted,
            ),
            red_muted: color("red_muted", self.red_muted.as_deref(), default.red_muted),
        }
    }
}

impl AppearanceTables {
    /// Returns these tables with every key `later` sets taken from `later`.
    #[must_use = "returns the merged tables"]
    pub fn merged(self, later: Self) -> Self {
        Self {
            context: self.context.merged(later.context),
            limits: LimitsTable {
                five_hour: self.limits.five_hour.merged(later.limits.five_hour),
                week: self.limits.week.merged(later.limits.week),
            },
            colors: self.colors.merged(later.colors),
            palette: self.palette.merged(later.palette),
        }
    }

    /// Validates the merged tables and fills in the defaults.
    #[must_use = "returns the appearance to draw with"]
    pub fn resolve(&self) -> Appearance {
        Appearance {
            context: self.context.resolve(),
            five_hour_from: self.limits.five_hour.resolve(FIVE_HOUR_SHOWN_FROM_PCT),
            week_from: self.limits.week.resolve(WEEK_SHOWN_FROM_PCT),
            levels: self.colors.resolve(),
            palette: self.palette.resolve(),
        }
    }
}

#[must_use = "returns the value only if it is a percentage"]
fn percent(value: i64) -> Option<u8> {
    u8::try_from(value).ok().filter(|&pct| pct <= MAX_PCT)
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;
    use toml::de::Error as TomlDeError;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Toml(#[from] TomlDeError),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    mod rgb {
        use super::*;

        #[rstest]
        #[case::lower("#8caaee", Some(Rgb::new(140, 170, 238)))]
        #[case::upper("#8CAAEE", Some(Rgb::new(140, 170, 238)))]
        #[case::no_prefix("8caaee", None)]
        #[case::short("#8ca", None)]
        #[case::signed("#+caaee", None)]
        #[case::not_hex("#8caaeg", None)]
        fn parse(#[case] text: &str, #[case] expected: Option<Rgb>) {
            assert_eq!(Rgb::parse(text), expected);
        }
    }

    mod resolve {
        use super::*;

        fn context(text: &str) -> Result<ContextLimits, TestError> {
            Ok(toml::from_str::<ContextTable>(text)?.resolve())
        }

        #[rstest]
        #[case::unset("", None, 100_000, 150_000)]
        #[case::size_only("size = 500000", Some(500_000), 100_000, 150_000)]
        #[case::all("size = 90\ncompact = 50\ncompact_now = 90", Some(90), 50, 90)]
        #[case::out_of_order("compact = 160000", None, 100_000, 150_000)]
        #[case::past_the_size("size = 120000", None, 100_000, 150_000)]
        #[case::zero_size("size = 0", None, 100_000, 150_000)]
        #[case::negative("compact = -1", None, 100_000, 150_000)]
        fn context_limits(
            #[case] text: &str,
            #[case] size: Option<u64>,
            #[case] compact: u64,
            #[case] compact_now: u64,
        ) -> Result<(), TestError> {
            let expected = ContextLimits {
                size,
                compact,
                compact_now,
            };

            assert_eq!(context(text)?, expected);
            Ok(())
        }

        #[rstest]
        #[case::unset("", 70, 90)]
        #[case::both("warn = 50\ncritical = 60", 50, 60)]
        #[case::warn_above_default_critical("warn = 95", 70, 90)]
        #[case::equal("warn = 80\ncritical = 80", 70, 90)]
        #[case::over_100("critical = 101", 70, 90)]
        fn usage_levels(
            #[case] text: &str,
            #[case] warn: u8,
            #[case] critical: u8,
        ) -> Result<(), TestError> {
            let table: ColorsTable = toml::from_str(text)?;

            assert_eq!(table.resolve(), UsageLevels { warn, critical });
            Ok(())
        }

        #[rstest]
        #[case::unset("", 20)]
        #[case::zero("show_from = 0", 0)]
        #[case::set("show_from = 55", 55)]
        #[case::over_100("show_from = 300", 20)]
        fn show_from(#[case] text: &str, #[case] expected: u8) -> Result<(), TestError> {
            let table: LimitTable = toml::from_str(text)?;

            assert_eq!(table.resolve(20), expected);
            Ok(())
        }

        #[rstest]
        fn a_bad_color_leaves_the_others() -> Result<(), TestError> {
            let table: PaletteTable = toml::from_str("blue = \"nope\"\nred = \"#010203\"")?;
            let expected = Palette {
                red: Rgb::new(1, 2, 3),
                ..Palette::DEFAULT
            };

            assert_eq!(table.resolve(), expected);
            Ok(())
        }
    }

    mod merged {
        use super::*;

        fn colors(warn: Option<i64>, critical: Option<i64>) -> AppearanceTables {
            AppearanceTables {
                colors: ColorsTable { warn, critical },
                ..AppearanceTables::default()
            }
        }

        #[rstest]
        fn keys_from_different_layers_combine() {
            let merged = colors(Some(50), None).merged(colors(None, Some(60)));

            assert_eq!(merged, colors(Some(50), Some(60)));
        }

        #[rstest]
        fn later_key_wins() {
            let merged = colors(Some(50), None).merged(colors(Some(55), None));

            assert_eq!(merged, colors(Some(55), None));
        }

        #[rstest]
        fn valid_layers_that_conflict_resolve_to_the_defaults() -> Result<(), TestError> {
            let merged = colors(None, Some(60)).merged(colors(Some(65), None));

            if merged.resolve().levels != UsageLevels::DEFAULT {
                return Err(TestError::Failure(
                    "conflicting levels were kept".to_owned(),
                ));
            }

            Ok(())
        }
    }
}
