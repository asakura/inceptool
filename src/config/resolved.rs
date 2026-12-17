use super::{ConfigError, raw_config::RawConfig, settings::Settings, sources::Sources};

use inceptool_stages::read_write_guard::RuleSet;

use std::{
    env,
    path::{Path, PathBuf},
};

/// Returns the platform-specific project directories for `inceptool` (config
/// dir, cache dir, etc.), or `None` if they cannot be determined (e.g. no
/// valid `$HOME`).
///
/// Shared by [`Config::load`] and
/// [`crate::logging::setup_logging`] so both resolve the same XDG-style
/// locations.
pub fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", "inceptool")
}

/// Fully loaded configuration: the merged settings and the repository they
/// were located for.
#[derive(Debug)]
pub struct Config {
    settings: Settings,
    repo_root: Option<PathBuf>,
}

impl Config {
    /// Loads the embedded defaults, then merges every `inceptool.toml` that
    /// applies to the current working directory on top (see
    /// [`Sources::discover`] for which, and in what order).
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::EmbeddedConfig`] if the embedded base config
    /// fails to parse. A user file that fails to load is logged and skipped.
    pub fn load() -> Result<Self, ConfigError> {
        let mut settings = Settings::from(RawConfig::parse_base_config()?);

        let dirs = project_dirs();
        let cwd = env::current_dir().ok();
        let sources = Sources::discover(
            dirs.as_ref().map(directories::ProjectDirs::config_dir),
            cwd.as_deref(),
        );

        for path in sources.files() {
            settings.merge_file(path);
        }

        Ok(Self {
            settings,
            repo_root: sources.into_repo_root(),
        })
    }

    /// Whether the named stage (e.g. `"guardrails"`) should be registered.
    #[must_use = "returns whether the hook is enabled; has no side effects"]
    pub fn is_hook_enabled(&self, name: &str) -> bool {
        self.settings.is_hook_enabled(name)
    }

    /// The resolved guarded-file rules for
    /// [`ReadWriteGuardStage`](inceptool_stages::ReadWriteGuardStage).
    #[must_use = "returns the rule set; has no side effects"]
    pub const fn read_write_guard_rules(&self) -> &RuleSet {
        self.settings.read_write_guard_rules()
    }

    /// The enclosing git repository's working directory, if there is one — for
    /// [`ReadWriteGuardStage::new`](inceptool_stages::ReadWriteGuardStage::new)
    /// to anchor full-path glob rules to the repo root.
    #[must_use = "returns the discovered repo root; has no side effects"]
    pub fn repo_root(&self) -> Option<&Path> {
        self.repo_root.as_deref()
    }

    /// Renders the merged settings as TOML text, for `inceptool config`.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Serialize`] if the conversion to TOML fails,
    /// which would indicate a bug rather than a user error.
    #[must_use = "returns the rendered TOML text; has no side effects"]
    #[expect(
        clippy::wrong_self_convention,
        reason = "every caller is done with the Config afterward; consuming self lets \
                  each hook name and rule move instead of being cloned"
    )]
    pub fn to_toml(self) -> Result<String, ConfigError> {
        RawConfig::from(self.settings).to_toml()
    }
}
