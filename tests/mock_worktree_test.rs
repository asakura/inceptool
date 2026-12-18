//! End-to-end test for the `WorktreeCreate` raw-path output, driven by the
//! mock stage that the `test-util` feature compiles into the binary.
//!
//! Cargo builds this target only with `--features test-util`.

use assert_cmd::Command;
use miette::{IntoDiagnostic as _, Result};
use predicates::prelude::*;
use rstest::{fixture, rstest};

use std::fs;

use tempfile::TempDir;

/// Environment variable that turns the mock worktree stage on.
const MOCK_WORKTREE_ENV: &str = "INCEPTOOL_TEST_MOCK_WORKTREE";
/// Path the mock stage answers with.
const MOCK_WORKTREE_PATH: &str = "/mock/worktree/path";

/// A command isolated from the user's configuration, plus the directory that backs it.
struct TestEnv {
    cmd: Command,
    _temp_dir: TempDir,
}

/// Runs `inceptool` against an empty config so only the mock stage can answer.
#[fixture]
fn inceptool_cmd() -> Result<TestEnv> {
    let temp_dir = tempfile::tempdir().into_diagnostic()?;
    let config_dir = temp_dir.path().join("inceptool");
    fs::create_dir_all(&config_dir).into_diagnostic()?;
    fs::write(config_dir.join("inceptool.toml"), "").into_diagnostic()?;

    let mut cmd = Command::cargo_bin("inceptool").into_diagnostic()?;
    cmd.env("XDG_CONFIG_HOME", temp_dir.path())
        .env("HOME", temp_dir.path())
        .current_dir(temp_dir.path());

    Ok(TestEnv {
        cmd,
        _temp_dir: temp_dir,
    })
}

#[cfg(test)]
mod worktree_create {
    use super::*;

    #[rstest]
    fn worktree_create_prints_the_raw_path(inceptool_cmd: Result<TestEnv>) -> Result<()> {
        let mut inceptool_cmd = inceptool_cmd?;

        let input = serde_json::json!({
            "session_id": "test",
            "hook_event_name": "WorktreeCreate",
            "subagent_name": "explorer",
            "worktree_id": "wt-1",
            "git_root": "/repo",
            "parent_path": "/repo/.worktrees/main"
        });

        // Raw path only: no JSON envelope.
        inceptool_cmd
            .cmd
            .args(["claude", "WorktreeCreate"])
            .env(MOCK_WORKTREE_ENV, "1")
            .write_stdin(input.to_string())
            .assert()
            .success()
            .stdout(predicate::eq(MOCK_WORKTREE_PATH))
            .stderr(predicate::str::is_empty());

        Ok(())
    }
}
