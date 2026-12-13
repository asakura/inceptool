//! # Working Tree Changes
//!
//! Counts the lines changed in the session's directory since the last commit.
//!
//! ## Core Design
//!
//! Claude Code's own line counters stayed at zero in sessions that changed files
//! through shell commands, so git is asked instead. The counters are used only
//! where git cannot answer.
//!
//! ## Edge Cases
//!
//! Untracked and binary files are not counted. Outside a repository, before the
//! first commit, or without `git`, there is no answer. The command runs in
//! whatever directory the session is in, so the diff, textconv and fsmonitor
//! programs a repository can configure are turned off.

use inceptool_driver_claude::statusline::Cost;

use std::path::Path;
use std::process::Command;

const GIT_BINARY: &str = "git";
/// Variables that would point git somewhere other than the given directory.
const GIT_LOCATION_VARS: [&str; 3] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"];
const DIFF_ARGS: [&str; 8] = [
    "--no-optional-locks",
    "-c",
    "core.fsmonitor=false",
    "diff",
    "--numstat",
    "--no-ext-diff",
    "--no-textconv",
    "HEAD",
];

/// Lines added and removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changes {
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
}

impl Changes {
    /// Takes Claude Code's session counters.
    #[must_use = "returns the counted lines"]
    pub(super) fn from_cost(cost: Cost) -> Self {
        Self {
            added: cost.total_lines_added.unwrap_or_default(),
            removed: cost.total_lines_removed.unwrap_or_default(),
        }
    }

    /// Counts uncommitted changes to tracked files in the repository at `dir`.
    #[must_use = "returns the counted lines, if git could tell"]
    pub(super) fn from_git(dir: &Path) -> Option<Self> {
        let mut git = Command::new(GIT_BINARY);
        git.arg("-C").arg(dir).args(DIFF_ARGS);

        for var in GIT_LOCATION_VARS {
            git.env_remove(var);
        }

        let output = git.output().ok()?;

        output
            .status
            .success()
            .then(|| Self::from_numstat(&String::from_utf8_lossy(&output.stdout)))
    }

    /// Sums `git diff --numstat` output, skipping binary files.
    #[must_use = "returns the summed lines"]
    fn from_numstat(numstat: &str) -> Self {
        numstat
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let added = fields.next()?.parse::<u64>().ok()?;
                let removed = fields.next()?.parse::<u64>().ok()?;

                Some((added, removed))
            })
            .fold(Self::default(), |total, (added, removed)| Self {
                added: total.added.saturating_add(added),
                removed: total.removed.saturating_add(removed),
            })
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

    /// Runs git in `dir`, isolated from the caller's repository and hooks.
    fn git(dir: &Path, args: &[&str]) -> Result<(), TestError> {
        let mut command = Command::new(GIT_BINARY);
        command.arg("-C").arg(dir).args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ]);

        for var in GIT_LOCATION_VARS {
            command.env_remove(var);
        }

        if command.args(args).output()?.status.success() {
            Ok(())
        } else {
            Err(TestError::Failure(args.join(" ")))
        }
    }

    mod from_numstat {
        use super::*;

        #[rstest]
        #[case::empty("", 0, 0)]
        #[case::one_file("5\t3\ta.rs\n", 5, 3)]
        #[case::two_files("5\t3\ta.rs\n2\t0\tb.rs\n", 7, 3)]
        #[case::binary("-\t-\timage.png\n1\t1\ta.rs\n", 1, 1)]
        fn sums(#[case] numstat: &str, #[case] added: u64, #[case] removed: u64) {
            assert_eq!(Changes::from_numstat(numstat), Changes { added, removed });
        }
    }

    mod from_git {
        use super::*;

        #[rstest]
        fn counts_uncommitted_lines() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            let file = dir.path().join("file.txt");
            git(dir.path(), &["init", "--quiet"])?;
            fs::write(&file, "one\ntwo\n")?;
            git(dir.path(), &["add", "file.txt"])?;
            git(dir.path(), &["commit", "--quiet", "-m", "initial"])?;
            fs::write(&file, "one\nTWO\nthree\n")?;

            assert_eq!(
                Changes::from_git(dir.path()),
                Some(Changes {
                    added: 2,
                    removed: 1
                })
            );
            Ok(())
        }

        #[rstest]
        fn none_outside_a_repository() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;

            assert_eq!(Changes::from_git(dir.path()), None);
            Ok(())
        }
    }
}
