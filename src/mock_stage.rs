//! Test-only stages compiled in by the `test-util` cargo feature.
//!
//! The integration test suite uses them to exercise hook paths that are
//! otherwise impractical to trigger (e.g. `WorktreeCreate`). They are
//! registered only when [`MOCK_WORKTREE_ENV`] is set, and the feature is
//! never enabled for release builds, so the shipped binary carries none of
//! this.

use inceptool_engine::{EngineError, Registry, Stage};
use inceptool_protocol::{Conn, HookKind, HookOutputEvent, WorktreeCreateOutput};

use std::env;

/// Environment variable that turns the mock worktree stage on.
const MOCK_WORKTREE_ENV: &str = "INCEPTOOL_TEST_MOCK_WORKTREE";
/// Worktree path the mock stage always answers with.
const MOCK_WORKTREE_PATH: &str = "/mock/worktree/path";
/// Name the mock stage reports.
const MOCK_WORKTREE_STAGE: &str = "mock-worktree";
/// Tool-name pattern matching every tool.
const ANY_TOOL: &str = "*";

/// Answers every `WorktreeCreate` hook with [`MOCK_WORKTREE_PATH`].
#[derive(Debug, Clone, Copy, Default)]
struct MockWorktreeStage;

impl Stage for MockWorktreeStage {
    fn name(&self) -> &'static str {
        MOCK_WORKTREE_STAGE
    }

    fn hook(&self) -> HookKind {
        HookKind::WorktreeCreate
    }

    fn tool_names(&self) -> &'static [&'static str] {
        &[ANY_TOOL]
    }

    fn run(&self, _conn: &mut Conn<'_>) -> Result<Option<HookOutputEvent>, EngineError> {
        Ok(Some(HookOutputEvent::WorktreeCreate(
            WorktreeCreateOutput {
                worktree_path: Some(MOCK_WORKTREE_PATH.to_owned()),
            },
        )))
    }
}

/// Registers the mock stages whose enabling environment variable is set.
pub fn register(registry: &mut Registry) {
    if env::var(MOCK_WORKTREE_ENV).is_ok() {
        registry.register(MockWorktreeStage);
    }
}
