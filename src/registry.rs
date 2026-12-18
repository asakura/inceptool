//! Builds the stage [`Registry`] from user configuration.

use crate::config::Config;

use inceptool_engine::Registry;
use inceptool_stages::{
    FlakeLockSummarizationStage, PreCommitRunnerStage, ReadWriteGuardStage, RtkStage,
};

#[cfg(debug_assertions)]
use std::env;
use std::path::Path;

const RTK_STAGE: &str = "rtk";
const FLAKE_LOCK_STAGE: &str = "flake-lock-summarization";
const READ_WRITE_GUARD_STAGE: &str = "read-write-guard";
const PRE_COMMIT_RUNNER_STAGE: &str = "pre-commit-runner";
#[cfg(debug_assertions)]
const MOCK_WORKTREE_ENV: &str = "INCEPTOOL_TEST_MOCK_WORKTREE";
#[cfg(debug_assertions)]
const MOCK_WORKTREE_PATH: &str = "/mock/worktree/path";

/// Registers the standard stages enabled by `config`.
pub fn build_registry(config: &Config) -> Registry {
    tracing::debug!(?config, "building registry from configuration");
    let mut registry = Registry::new();

    macro_rules! register_stages {
        ($($name:expr => $stage:expr),* $(,)?) => {
            $(
                if config.is_hook_enabled($name) {
                    registry.register($stage);
                }
            )*
        };
    }

    register_stages!(
        RTK_STAGE => RtkStage,
        FLAKE_LOCK_STAGE => FlakeLockSummarizationStage,
        READ_WRITE_GUARD_STAGE => ReadWriteGuardStage::new(
            config.read_write_guard_rules().clone(),
            config.repo_root().map(Path::to_path_buf),
        ),
        PRE_COMMIT_RUNNER_STAGE => PreCommitRunnerStage,
    );

    #[cfg(debug_assertions)]
    register_mock_stages(&mut registry);

    registry
}

/// In debug builds, registers test-only stages gated behind environment
/// variables, used by the integration test suite to exercise behavior that's
/// otherwise impractical to trigger (e.g. `WorktreeCreate`).
#[cfg(debug_assertions)]
fn register_mock_stages(registry: &mut Registry) {
    use inceptool_engine::{EngineError, Stage};
    use inceptool_protocol::{Conn, HookKind, HookOutputEvent, WorktreeCreateOutput};

    if env::var(MOCK_WORKTREE_ENV).is_ok() {
        struct MockWorktreeStage;

        impl Stage for MockWorktreeStage {
            fn name(&self) -> &'static str {
                "mock-worktree"
            }

            fn hook(&self) -> HookKind {
                HookKind::WorktreeCreate
            }

            fn tool_names(&self) -> &'static [&'static str] {
                &["*"]
            }

            fn run(&self, _conn: &mut Conn<'_>) -> Result<Option<HookOutputEvent>, EngineError> {
                Ok(Some(HookOutputEvent::WorktreeCreate(
                    WorktreeCreateOutput {
                        worktree_path: Some(MOCK_WORKTREE_PATH.to_owned()),
                    },
                )))
            }
        }

        registry.register(MockWorktreeStage);
    }
}
