use super::raw_hook_config::RawHookConfig;
use super::read_write_guard_raw_config::ReadWriteGuardRawConfig;
use super::rule::RawRule;
use super::statusline_raw_config::StatuslineRawConfig;
use crate::config::{ConfigError, settings::Settings};

use inceptool_stages::read_write_guard::Rule;

use serde::{Deserialize, Serialize};

use std::{borrow::Cow, collections::BTreeMap, fs, io, path::Path};

/// The embedded base config: built-in defaults for every stage, in the same
/// shape as a user `inceptool.toml`. Parsed by [`RawConfig::parse_base_config`],
/// with user layers merged on top like any other — the binary has no separate
/// "built-in" code path.
const BASE_CONFIG_TOML: &str = include_str!("../base.toml");

/// Intermediate deserialization view of `inceptool.toml` (or the embedded
/// base config); never exposed publicly. Mirrors the TOML shape exactly —
/// [`Settings`] is built from this via [`From`]. See the module doc for
/// why this layer exists rather than deserializing straight into
/// [`Settings`]'s own field types.
#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "shared within the config module hierarchy"
)]
pub struct RawConfig {
    #[serde(default)]
    pub(super) hooks: BTreeMap<Cow<'static, str>, RawHookConfig>,
    #[serde(default, rename = "read-write-guard")]
    pub(super) read_write_guard: ReadWriteGuardRawConfig,
    #[serde(default, skip_serializing_if = "StatuslineRawConfig::is_empty")]
    pub(super) statusline: StatuslineRawConfig,
}

/// Renders `path` for [`ConfigError::Read`]/[`ConfigError::Parse`]; shared
/// so [`RawConfig::load_layer`]'s two error arms don't each spell out the
/// same lossy-conversion chain.
fn path_display(path: &Path) -> Cow<'static, str> {
    path.to_string_lossy().into_owned().into()
}

impl RawConfig {
    /// Parses the embedded base config (built-in stage defaults).
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::EmbeddedConfig`] if the embedded TOML fails to
    /// parse — guarded by `tests::parse_base_config::embedded_config_is_valid`.
    pub(in crate::config) fn parse_base_config() -> Result<Self, ConfigError> {
        toml::from_str(BASE_CONFIG_TOML).map_err(ConfigError::EmbeddedConfig)
    }

    /// Loads and parses `path` if it exists, or returns `Ok(None)` if it's
    /// missing. Reads `path` directly rather than checking existence first,
    /// so a file deleted between the two (e.g. an editor's atomic save)
    /// can't turn a benign "missing" case into a spurious read error.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Read`] if `path` exists but cannot be read, or
    /// [`ConfigError::Parse`] if its contents are not valid TOML.
    pub(in crate::config) fn load_layer(path: &Path) -> Result<Option<Self>, ConfigError> {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(inner) if inner.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(inner) => {
                return Err(ConfigError::Read {
                    inner,
                    path: path_display(path),
                });
            }
        };

        toml::from_str(&content)
            .map(Some)
            .map_err(|inner| ConfigError::Parse {
                inner,
                path: path_display(path),
            })
    }

    /// Renders `self` as TOML text, for `inceptool config` (see
    /// [`Config::to_toml`](crate::config::Config::to_toml)).
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Serialize`] if `self` fails to serialize —
    /// this would indicate a bug in this type's `Serialize` derive output,
    /// not a user error.
    #[must_use = "returns the rendered TOML text; has no side effects"]
    pub(in crate::config) fn to_toml(&self) -> Result<String, ConfigError> {
        toml::to_string_pretty(self).map_err(ConfigError::Serialize)
    }
}

impl From<RawConfig> for Settings {
    fn from(mut raw: RawConfig) -> Self {
        Self {
            workday: raw.statusline.workday(),
            appearance: raw.statusline.take_appearance(),
            hooks: raw
                .hooks
                .into_iter()
                .map(|(name, hook)| (name, hook.enabled))
                .collect(),
            read_write_guard_rules: raw
                .read_write_guard
                .rules
                .into_iter()
                .map(Rule::from)
                .collect(),
        }
    }
}

/// Renders merged [`Settings`] back into the TOML-facing shape, for `inceptool
/// config`. Built-in vs. user-layer provenance isn't tracked, so a built-in
/// rule a user override replaced is indistinguishable from one that was always
/// user-supplied.
impl From<Settings> for RawConfig {
    fn from(settings: Settings) -> Self {
        Self {
            statusline: (settings.workday, settings.appearance).into(),
            hooks: settings
                .hooks
                .into_iter()
                .map(|(name, enabled)| (name, RawHookConfig { enabled }))
                .collect(),
            read_write_guard: ReadWriteGuardRawConfig {
                rules: settings
                    .read_write_guard_rules
                    .into_iter()
                    .map(RawRule::from)
                    .collect(),
            },
        }
    }
}
