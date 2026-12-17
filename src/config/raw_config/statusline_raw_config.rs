//! The `[statusline]` table of `inceptool.toml`.

use crate::statusline::{
    AppearanceTables, ColorsTable, ContextTable, LimitsTable, PaletteTable, Workday, WorkdayError,
};

use serde::{Deserialize, Serialize};

use std::borrow::Cow;
use std::mem;

/// Settings for `inceptool statusline`.
#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "shared within the config module hierarchy"
)]
pub(super) struct StatuslineRawConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) workday: Option<RawWorkday>,
    #[serde(default, skip_serializing_if = "ContextTable::is_empty")]
    context: ContextTable,
    #[serde(default, skip_serializing_if = "LimitsTable::is_empty")]
    limits: LimitsTable,
    #[serde(default, skip_serializing_if = "ColorsTable::is_empty")]
    colors: ColorsTable,
    #[serde(default, skip_serializing_if = "PaletteTable::is_empty")]
    palette: PaletteTable,
}

/// The working hours as written. Both fields are optional and unchecked here,
/// so a mistake in them does not fail the layer and take its guard rules
/// with it.
#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawWorkday {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<Cow<'static, str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<Cow<'static, str>>,
}

impl StatuslineRawConfig {
    /// Whether the table has nothing to write out.
    #[must_use = "returns whether the table is empty; has no side effects"]
    pub(super) fn is_empty(&self) -> bool {
        self.workday.is_none()
            && self.context.is_empty()
            && self.limits.is_empty()
            && self.colors.is_empty()
            && self.palette.is_empty()
    }

    /// Takes the tables that decide how the status line looks, leaving them
    /// empty.
    #[must_use = "returns the tables as written"]
    pub(super) fn take_appearance(&mut self) -> AppearanceTables {
        AppearanceTables {
            context: mem::take(&mut self.context),
            limits: mem::take(&mut self.limits),
            colors: mem::take(&mut self.colors),
            palette: mem::take(&mut self.palette),
        }
    }

    /// The working hours, if the layer sets valid ones.
    #[must_use = "returns the validated hours; has no other effect than logging"]
    pub(super) fn workday(&self) -> Option<Workday> {
        let RawWorkday { start, end } = self.workday.as_ref()?;
        let (Some(start), Some(end)) = (start.as_deref(), end.as_deref()) else {
            tracing::error!("statusline.workday needs both start and end, ignoring it");
            return None;
        };

        Workday::parse(start, end)
            .inspect_err(|error: &WorkdayError| {
                tracing::error!(%error, "invalid statusline.workday, ignoring it");
            })
            .ok()
    }
}

impl From<(Option<Workday>, AppearanceTables)> for StatuslineRawConfig {
    fn from((workday, appearance): (Option<Workday>, AppearanceTables)) -> Self {
        let AppearanceTables {
            context,
            limits,
            colors,
            palette,
        } = appearance;

        Self {
            context,
            limits,
            colors,
            palette,
            workday: workday.map(|workday| {
                let [start, end] = workday.written();

                RawWorkday {
                    start: Some(start.into()),
                    end: Some(end.into()),
                }
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;
    use toml::de::Error as TomlDeError;
    use toml::ser::Error as TomlSerError;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        TomlDe(#[from] TomlDeError),
        #[error(transparent)]
        TomlSer(#[from] TomlSerError),
        #[error(transparent)]
        Workday(#[from] WorkdayError),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    mod workday {
        use super::*;

        #[rstest]
        #[case::unset("")]
        #[case::empty_table("[workday]")]
        #[case::start_only("[workday]\nstart = \"08:00\"")]
        #[case::end_only("[workday]\nend = \"16:00\"")]
        #[case::not_a_time("[workday]\nstart = \"early\"\nend = \"16:00\"")]
        #[case::out_of_order("[workday]\nstart = \"16:00\"\nend = \"08:00\"")]
        fn absent_or_invalid_is_none(#[case] text: &str) -> Result<(), TestError> {
            let raw: StatuslineRawConfig = toml::from_str(text)?;

            assert_eq!(raw.workday(), None);
            Ok(())
        }

        #[rstest]
        fn valid_hours_are_read() -> Result<(), TestError> {
            let raw: StatuslineRawConfig =
                toml::from_str("[workday]\nstart = \"08:30\"\nend = \"16:00\"")?;

            assert_eq!(raw.workday(), Some(Workday::parse("08:30", "16:00")?));
            Ok(())
        }

        #[rstest]
        fn round_trips_through_toml_text() -> Result<(), TestError> {
            let workday = Workday::parse("08:30", "16:00")?;
            let text = toml::to_string(&StatuslineRawConfig::from((
                Some(workday),
                AppearanceTables::default(),
            )))?;
            let reparsed: StatuslineRawConfig = toml::from_str(&text)?;

            if reparsed.is_empty() {
                return Err(TestError::Failure("workday was not written".to_owned()));
            }

            assert_eq!(reparsed.workday(), Some(workday));
            Ok(())
        }
    }
}
