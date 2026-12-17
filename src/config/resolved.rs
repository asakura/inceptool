use super::{ConfigError, raw_config::RawConfig, settings::Settings, sources::Sources};

use crate::statusline::{Appearance, Workday};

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

/// Returns the working hours and the appearance configured for the status
/// line of a session in `cwd`, from the same files as [`Config::load`]. A file
/// that fails to load is logged and skipped.
#[must_use = "returns the configuration; has no side effects besides logging"]
pub fn statusline_config(cwd: Option<&Path>) -> (Workday, Appearance) {
    let dirs = project_dirs();
    let user_dir = dirs.as_ref().map(directories::ProjectDirs::config_dir);

    statusline_from(&Sources::discover(user_dir, cwd))
}

fn statusline_from(sources: &Sources) -> (Workday, Appearance) {
    let mut settings = Settings::default();

    for path in sources.files() {
        settings.merge_file(path);
    }

    (
        settings.workday.unwrap_or_default(),
        settings.appearance.resolve(),
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    use std::{fs, io};

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    mod statusline_from {
        use super::*;

        const HOURS: &str = "[statusline.workday]\nstart = \"07:00\"\nend = \"15:00\"\n";

        #[rstest]
        #[case::no_file(None, ["09:00", "19:00"])]
        #[case::no_table(Some("[hooks.rtk]\nenabled = false\n"), ["09:00", "19:00"])]
        #[case::configured(Some(HOURS), ["07:00", "15:00"])]
        fn reads_the_layer_or_defaults(
            #[case] content: Option<&str>,
            #[case] expected: [&str; 2],
        ) -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            if let Some(content) = content {
                fs::write(dir.path().join("inceptool.toml"), content)?;
            }

            let (workday, _) = statusline_from(&Sources::discover(Some(dir.path()), None));

            if workday.written() != expected {
                return Err(TestError::Failure(workday.written().join("-")));
            }

            Ok(())
        }
    }
}
