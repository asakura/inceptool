//! # Operation Architecture
//!
//! Tells whether a rebase, merge or similar operation is under way in the
//! session's repository, and how many files are left in conflict.
//!
//! ## Core Design
//!
//! Git marks an operation under way with a file or directory in the git
//! directory, so one cheap call finds that directory and the markers are
//! checked on disk. Conflicts are read from the index alone, without looking
//! at the working tree.
//!
//! ## Edge Cases
//!
//! When markers of several operations exist, the first in [`MARKERS`] wins. A
//! linked worktree has its own git directory and so its own operations. Each
//! file in conflict is counted once, whatever number of its versions the
//! index holds.

use super::git::Git;

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

const GIT_DIR_CALL: &str = "git-dir";
const GIT_DIR_ARGS: [&str; 2] = ["rev-parse", "--absolute-git-dir"];
const CONFLICTS_CALL: &str = "conflicts";
const CONFLICTS_ARGS: [&str; 2] = ["ls-files", "--unmerged"];
/// Files and directories in the git directory that mark an operation under
/// way.
const MARKERS: [(&str, Operation); 6] = [
    ("rebase-merge", Operation::Rebase),
    ("rebase-apply", Operation::Rebase),
    ("MERGE_HEAD", Operation::Merge),
    ("CHERRY_PICK_HEAD", Operation::CherryPick),
    ("REVERT_HEAD", Operation::Revert),
    ("BISECT_LOG", Operation::Bisect),
];

/// An operation under way that git expects to be continued or aborted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// `git rebase` or `git am`.
    Rebase,
    /// `git merge`.
    Merge,
    /// `git cherry-pick`.
    CherryPick,
    /// `git revert`.
    Revert,
    /// `git bisect`.
    Bisect,
}

impl Operation {
    /// Asks git for its directory and looks for an operation under way there.
    #[must_use = "returns the operation under way, if any"]
    pub(super) fn from_git(git: &mut Git<'_, '_>) -> Option<Self> {
        let dir = git.call(GIT_DIR_CALL, &GIT_DIR_ARGS)?;

        Self::in_git_dir(Path::new(dir.trim_end()))
    }

    /// Looks for the marker of an operation under way in `git_dir`.
    #[must_use = "returns the operation under way, if any"]
    fn in_git_dir(git_dir: &Path) -> Option<Self> {
        MARKERS
            .iter()
            .find(|(marker, _)| git_dir.join(marker).exists())
            .map(|&(_, operation)| operation)
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Rebase => "REBASE",
            Self::Merge => "MERGE",
            Self::CherryPick => "CHERRY-PICK",
            Self::Revert => "REVERT",
            Self::Bisect => "BISECT",
        })
    }
}

/// Counts the files in conflict in the repository `git` runs in.
#[must_use = "returns the count, if git could tell"]
pub(super) fn conflicts(git: &mut Git<'_, '_>) -> Option<u64> {
    count_unmerged(&git.call(CONFLICTS_CALL, &CONFLICTS_ARGS)?)
}

/// Counts the distinct paths in `ls-files --unmerged` output, which lists one
/// line per version of each file: mode, hash and stage, a tab, the path.
#[must_use = "returns the number of files in conflict"]
fn count_unmerged(listing: &str) -> Option<u64> {
    let paths: BTreeSet<&str> = listing
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, path)| path))
        .collect();

    u64::try_from(paths.len()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::statusline::cache::Cache;
    use crate::statusline::git;

    use rstest::rstest;

    use std::{fs, io};

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Runs git in `dir` for test setup, failing the test if git does.
    fn run(dir: &Path, args: &[&str]) -> Result<(), TestError> {
        if git::setup(dir, args)? {
            Ok(())
        } else {
            Err(TestError::Failure(args.join(" ")))
        }
    }

    /// A repository stopped in a merge with `file.txt` in conflict.
    fn conflicted() -> Result<tempfile::TempDir, TestError> {
        let dir = tempfile::TempDir::new()?;
        let file = dir.path().join("file.txt");
        run(dir.path(), &["init", "--quiet"])?;
        fs::write(&file, "base\n")?;
        run(dir.path(), &["add", "file.txt"])?;
        run(dir.path(), &["commit", "--quiet", "-m", "base"])?;
        run(dir.path(), &["switch", "--quiet", "-c", "other"])?;
        fs::write(&file, "other\n")?;
        run(dir.path(), &["commit", "--quiet", "-am", "other"])?;
        run(dir.path(), &["switch", "--quiet", "main"])?;
        fs::write(&file, "main\n")?;
        run(dir.path(), &["commit", "--quiet", "-am", "main"])?;

        if git::setup(dir.path(), &["merge", "--quiet", "other"])? {
            return Err(TestError::Failure("merge did not conflict".to_owned()));
        }
        Ok(dir)
    }

    mod operation {
        use super::*;

        #[rstest]
        #[case::none(&[], None)]
        #[case::rebase(&["rebase-merge"], Some(Operation::Rebase))]
        #[case::apply(&["rebase-apply"], Some(Operation::Rebase))]
        #[case::merge(&["MERGE_HEAD"], Some(Operation::Merge))]
        #[case::cherry_pick(&["CHERRY_PICK_HEAD"], Some(Operation::CherryPick))]
        #[case::revert(&["REVERT_HEAD"], Some(Operation::Revert))]
        #[case::bisect(&["BISECT_LOG"], Some(Operation::Bisect))]
        #[case::first_wins(&["BISECT_LOG", "MERGE_HEAD"], Some(Operation::Merge))]
        fn in_git_dir(
            #[case] markers: &[&str],
            #[case] expected: Option<Operation>,
        ) -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            for marker in markers {
                fs::write(dir.path().join(marker), "")?;
            }

            assert_eq!(Operation::in_git_dir(dir.path()), expected);
            Ok(())
        }

        #[rstest]
        fn from_git() -> Result<(), TestError> {
            let dir = conflicted()?;

            let operation = Operation::from_git(&mut Git::new(dir.path(), 0, Cache::default()));

            assert_eq!(operation, Some(Operation::Merge));
            Ok(())
        }
    }

    mod conflicts {
        use super::*;

        #[rstest]
        #[case::none("", 0)]
        #[case::one_file_three_versions(
            "100644 aaa 1\ta.txt\n100644 bbb 2\ta.txt\n100644 ccc 3\ta.txt\n",
            1
        )]
        #[case::two_files("100644 aaa 2\ta.txt\n100644 bbb 3\tb.txt\n", 2)]
        fn count_unmerged(#[case] listing: &str, #[case] expected: u64) {
            assert_eq!(super::super::count_unmerged(listing), Some(expected));
        }

        #[rstest]
        fn from_git() -> Result<(), TestError> {
            let dir = conflicted()?;

            let count = conflicts(&mut Git::new(dir.path(), 0, Cache::default()));

            assert_eq!(count, Some(1));
            Ok(())
        }
    }
}
