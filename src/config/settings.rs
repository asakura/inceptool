//! What `inceptool.toml` layers say, merged in order.

use super::{ConfigError, raw_config::RawConfig};

use crate::statusline::{AppearanceTables, Workday};

use inceptool_stages::{
    FlakeLockSummarizationStage, PreCommitRunnerStage, ReadWriteGuardStage, RtkStage,
    read_write_guard::RuleSet,
};

use std::{borrow::Cow, collections::BTreeMap, mem, path::Path};

/// Every stage name a `[hooks.<name>]` table can configure.
const KNOWN_HOOKS: [&str; 4] = [
    RtkStage::NAME,
    FlakeLockSummarizationStage::NAME,
    ReadWriteGuardStage::NAME,
    PreCommitRunnerStage::NAME,
];

/// The merged content of any number of layers. A value no layer mentions stays
/// absent, and its accessor supplies the default.
#[derive(Debug, Default)]
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "shared within the config module hierarchy"
)]
pub(super) struct Settings {
    /// Per-stage enable/disable flags, keyed by stage name (e.g. `"rtk"`).
    pub(super) hooks: BTreeMap<Cow<'static, str>, bool>,
    /// Guarded-file rules from every layer, the embedded built-ins included.
    pub(super) read_write_guard_rules: RuleSet,
    /// The status line's working hours, from the last layer that sets them.
    pub(super) workday: Option<Workday>,
    /// The status line's limits and colors, merged key by key.
    pub(super) appearance: AppearanceTables,
}

impl Settings {
    /// Loads and merges the `inceptool.toml` layer at `path` into `self`, if
    /// present. A missing file is silently skipped. A file that exists but
    /// fails to load (read/parse) is
    /// logged and skipped too, rather than propagated — this binary runs as
    /// a hook on every tool call, so a malformed *user* config degrades to
    /// "no override from this layer" instead of failing every invocation.
    pub(super) fn merge_file(&mut self, path: &Path) {
        if let Err(error) = self.try_merge_file(path) {
            tracing::error!(
                path = %path.display(),
                %error,
                "failed to load inceptool.toml layer, ignoring it"
            );
        }
    }

    /// Like [`Settings::merge_file`], but hands the failure back instead of
    /// logging it, leaving `self` untouched. For callers that must not carry
    /// on with a half-applied configuration, such as `inceptool config`.
    ///
    /// # Errors
    ///
    /// Returns the [`ConfigError`] from reading or parsing the file at `path`.
    pub(super) fn try_merge_file(&mut self, path: &Path) -> Result<(), ConfigError> {
        let Some(layer) = RawConfig::load_layer(path)? else {
            return Ok(());
        };

        let mut layer = Self::from(layer);
        for name in layer.retain_known_hooks() {
            tracing::error!(
                path = %path.display(),
                hook = %name,
                known = ?KNOWN_HOOKS,
                "unknown [hooks.<name>] table, ignoring it"
            );
        }

        self.merge(layer, path);

        Ok(())
    }

    /// Drops every hook entry that names no registered stage, returning the
    /// dropped names so the caller can report them. Only the offending
    /// entries go; the rest of the layer still applies.
    #[must_use = "returns the dropped names so they can be reported"]
    fn retain_known_hooks(&mut self) -> Vec<Cow<'static, str>> {
        let unknown: Vec<_> = self
            .hooks
            .keys()
            .filter(|name| !KNOWN_HOOKS.contains(&name.as_ref()))
            .cloned()
            .collect();

        for name in &unknown {
            self.hooks.remove(name);
        }

        unknown
    }

    /// Merges `other` (a more specific, later-loaded layer) on top of
    /// `self`: per-hook overrides win outright; read-write-guard rules from
    /// both layers accumulate, with overlapping rules reconciled by
    /// [`Rule::subsumes`](inceptool_stages::read_write_guard::Rule::subsumes) via [`RuleSet`]'s own fold — a later, broader rule
    /// drops an earlier, more specific one it now fully covers, and a
    /// same-pattern override is just the case where a rule subsumes its own
    /// exact pattern. Either way, layering order is preserved end to end,
    /// same as hooks. `path` identifies `other`'s source, for the override
    /// trace logged at debug level — `Settings` itself stores only the merged
    /// result, not which layer contributed it (see
    /// [`From<Settings> for RawConfig`]'s doc for why per-entry provenance
    /// isn't tracked further than this).
    pub(super) fn merge(&mut self, other: Self, path: &Path) {
        self.workday = other.workday.or(self.workday);
        self.appearance = mem::take(&mut self.appearance).merged(other.appearance);

        for (name, enabled) in other.hooks {
            if let Some(&previous) = self.hooks.get(&name)
                && previous != enabled
            {
                tracing::debug!(
                    path = %path.display(),
                    hook = %name,
                    previous,
                    now = enabled,
                    "hook override"
                );
            }

            self.hooks.insert(name, enabled);
        }

        for incoming in other.read_write_guard_rules.iter() {
            for existing in self.read_write_guard_rules.iter() {
                if !incoming.subsumes(existing) {
                    continue;
                }

                if incoming.filename() == existing.filename() {
                    if incoming.access() != existing.access() {
                        tracing::debug!(
                            path = %path.display(),
                            filename = %incoming.filename(),
                            previous_access = ?existing.access(),
                            new_access = ?incoming.access(),
                            "read-write-guard rule override"
                        );
                    }
                } else {
                    tracing::debug!(
                        path = %path.display(),
                        dropped_filename = %existing.filename(),
                        subsuming_pattern = %incoming.filename(),
                        previous_access = ?existing.access(),
                        new_access = ?incoming.access(),
                        "read-write-guard rule subsumed and dropped"
                    );
                }
            }
        }

        self.read_write_guard_rules = mem::take(&mut self.read_write_guard_rules)
            .into_iter()
            .chain(other.read_write_guard_rules)
            .collect();
    }

    /// Whether the named stage should be registered. Defaults to `true`.
    #[must_use = "returns whether the hook is enabled; has no side effects"]
    pub(super) fn is_hook_enabled(&self, name: &str) -> bool {
        self.hooks.get(name).copied().unwrap_or(true)
    }

    /// The merged guarded-file rules.
    #[cfg(test)]
    #[must_use = "returns the rule set; has no side effects"]
    pub(super) const fn read_write_guard_rules(&self) -> &RuleSet {
        &self.read_write_guard_rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use inceptool_stages::read_write_guard::{Access, Rule};

    use rstest::rstest;

    use core::assert_matches;
    use std::{borrow::Cow, fs, io, path::Path};

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error(transparent)]
        Config(#[from] ConfigError),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Builds [`Settings`] with exactly the given hooks and rules, for
    /// exercising [`Settings::merge`] without going through a TOML layer.
    fn config_with(
        hooks: impl IntoIterator<Item = (&'static str, bool)>,
        rules: impl IntoIterator<Item = Rule>,
    ) -> Settings {
        Settings {
            hooks: hooks
                .into_iter()
                .map(|(name, enabled)| (Cow::Borrowed(name), enabled))
                .collect(),
            read_write_guard_rules: rules.into_iter().collect(),
            workday: None,
            appearance: AppearanceTables::default(),
        }
    }

    mod retain_known_hooks {
        use super::*;

        #[rstest]
        fn removes_and_reports_unknown_names() {
            let mut settings = config_with([("rtk", false), ("guardrails", false)], []);

            let removed = settings.retain_known_hooks();

            assert_eq!(removed, ["guardrails"]);
            assert_eq!(settings.hooks.get("rtk"), Some(&false));
            assert!(!settings.hooks.contains_key("guardrails"));
        }

        #[rstest]
        #[case::rtk("rtk")]
        #[case::flake_lock("flake-lock-summarization")]
        #[case::guard("read-write-guard")]
        #[case::pre_commit("pre-commit-runner")]
        fn keeps_every_registered_stage(#[case] name: &'static str) {
            let mut settings = config_with([(name, false)], []);

            assert_eq!(settings.retain_known_hooks(), Vec::<Cow<'_, str>>::new());
            assert_eq!(settings.hooks.get(name), Some(&false));
        }
    }

    mod merge {
        use super::*;

        #[rstest]
        fn later_layer_overrides_earlier_hook() {
            let mut base = config_with([("rtk", true)], []);
            let other = config_with([("rtk", false)], []);

            base.merge(other, Path::new("layer.toml"));

            assert_eq!(base.hooks.get("rtk"), Some(&false));
        }

        #[rstest]
        fn rules_from_both_layers_accumulate() {
            let mut base = config_with([], [Rule::new(Cow::Borrowed("a.lock"), Access::DenyRead)]);
            let other = config_with([], [Rule::new(Cow::Borrowed("b.lock"), Access::DenyRead)]);

            base.merge(other, Path::new("layer.toml"));

            assert!(base.read_write_guard_rules.get("a.lock").is_some());
            assert!(base.read_write_guard_rules.get("b.lock").is_some());
        }

        #[rstest]
        fn later_layer_rule_overrides_earlier_for_same_filename() -> Result<(), TestError> {
            let mut base = config_with(
                [],
                [Rule::new(Cow::Borrowed("Cargo.lock"), Access::DenyRead)],
            );

            let other = config_with(
                [],
                [Rule::new(
                    Cow::Borrowed("Cargo.lock"),
                    Access::DenyWrite {
                        hint: Cow::Borrowed("<hint>"),
                        note: Cow::Borrowed("<note>"),
                    },
                )],
            );

            base.merge(other, Path::new("layer.toml"));

            let (rule, _) = base
                .read_write_guard_rules
                .get("Cargo.lock")
                .ok_or_else(|| TestError::Failure("expected Cargo.lock rule".into()))?;

            assert_matches!(rule.access(), Access::DenyWrite { .. });

            Ok(())
        }

        #[rstest]
        fn later_broader_glob_rule_drops_earlier_more_specific_rule() -> Result<(), TestError> {
            let mut base = config_with(
                [],
                [Rule::new(Cow::Borrowed("Cargo.lock"), Access::DenyRead)],
            );

            let other = config_with(
                [],
                [Rule::new(
                    Cow::Borrowed("*.lock"),
                    Access::DenyWrite {
                        hint: Cow::Borrowed("<hint>"),
                        note: Cow::Borrowed("<note>"),
                    },
                )],
            );

            base.merge(other, Path::new("layer.toml"));

            let (rule, _) = base
                .read_write_guard_rules
                .get("Cargo.lock")
                .ok_or_else(|| {
                    TestError::Failure("expected a match via the broader glob".into())
                })?;

            assert_matches!(rule.access(), Access::DenyWrite { .. });

            Ok(())
        }

        #[rstest]
        fn reasserted_specific_rule_overrides_a_broader_glob_again() -> Result<(), TestError> {
            let mut base = config_with(
                [],
                [Rule::new(
                    Cow::Borrowed("*.lock"),
                    Access::DenyWrite {
                        hint: Cow::Borrowed("<hint>"),
                        note: Cow::Borrowed("<note>"),
                    },
                )],
            );

            let other = config_with(
                [],
                [Rule::new(Cow::Borrowed("Cargo.lock"), Access::DenyRead)],
            );

            base.merge(other, Path::new("layer.toml"));

            let (rule, _) = base
                .read_write_guard_rules
                .get("Cargo.lock")
                .ok_or_else(|| TestError::Failure("expected the reasserted exact rule".into()))?;

            assert_matches!(rule.access(), Access::DenyRead);

            Ok(())
        }
    }

    mod merge_workday {
        use super::*;

        /// Merges layers that set the given working hours, in order.
        fn merged(layers: [Option<Workday>; 2]) -> Option<Workday> {
            let mut settings = Settings::default();

            for workday in layers {
                let layer = Settings {
                    workday,
                    ..Settings::default()
                };

                settings.merge(layer, Path::new("layer.toml"));
            }

            settings.workday
        }

        const EARLIER: Option<Workday> = Some(Workday::DEFAULT);

        #[rstest]
        fn layer_without_hours_keeps_the_earlier_ones() {
            assert_eq!(merged([EARLIER, None]), EARLIER);
        }

        #[rstest]
        fn later_hours_win() -> Result<(), TestError> {
            let later = Workday::parse("07:00", "15:00")
                .map_err(|error| TestError::Failure(error.to_string()))?;

            assert_eq!(merged([EARLIER, Some(later)]), Some(later));
            Ok(())
        }
    }

    mod try_merge_file {
        use super::*;

        use core::assert_matches;

        #[rstest]
        #[case::bad_toml("not valid toml {{")]
        #[case::unknown_key("[hooks.rtk]\nenabld = false\n")]
        fn broken_layer_is_an_error_and_changes_nothing(
            #[case] content: &str,
        ) -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("inceptool.toml");
            fs::write(&path, content)?;
            let mut settings = Settings::default();

            assert_matches!(
                settings.try_merge_file(&path),
                Err(ConfigError::Parse { .. })
            );
            assert!(settings.hooks.is_empty());

            Ok(())
        }

        #[rstest]
        fn missing_layer_is_not_an_error() -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;

            Settings::default().try_merge_file(&dir.path().join("missing.toml"))?;

            Ok(())
        }
    }

    mod merge_file {
        use super::*;

        #[rstest]
        fn missing_layer_is_skipped() -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            let mut settings = Settings::default();

            settings.merge_file(&dir.path().join("missing.toml"));

            assert!(settings.hooks.is_empty());

            Ok(())
        }

        #[rstest]
        fn malformed_layer_is_skipped_not_propagated() -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("inceptool.toml");

            fs::write(&path, "not valid toml {{")?;

            let mut settings = Settings::default();
            settings.merge_file(&path);

            assert!(settings.hooks.is_empty());

            Ok(())
        }

        #[rstest]
        fn valid_layer_is_merged() -> Result<(), TestError> {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("inceptool.toml");

            fs::write(&path, "[hooks.rtk]\nenabled = false\n")?;

            let mut settings = Settings::default();
            settings.merge_file(&path);

            assert_eq!(settings.hooks.get("rtk"), Some(&false));

            Ok(())
        }
    }
}
