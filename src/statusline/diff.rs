//! # Working Tree Changes
//!
//! Counts the lines changed in the session's directory since the last commit,
//! and the files git does not track yet.
//!
//! ## Core Design
//!
//! Claude Code's own line counters stayed at zero in sessions that changed files
//! through shell commands, so git is asked instead. The counters are used only
//! where git cannot answer.
//!
//! ## Edge Cases
//!
//! Untracked and binary files add no lines; untracked files are counted on
//! their own across the whole repository, each file inside an untracked
//! directory included and ignored files left out. Outside a repository, before
//! the first commit, or without `git`, there is no answer. The command runs in
//! whatever directory the session is in, so the diff and textconv programs a
//! repository can configure are turned off.

use super::git::Git;

use inceptool_driver_claude::statusline::Cost;

const UNTRACKED_CALL: &str = "untracked";

/// Lists every untracked file of the repository: `:/` keeps the listing from
/// being limited to the current directory.
const UNTRACKED_ARGS: [&str; 6] = [
    "ls-files",
    "-z",
    "--others",
    "--exclude-standard",
    "--",
    ":/",
];

/// What ends each path in a `-z` listing.
const PATH_END: char = '\0';
const DIFF_CALL: &str = "diff";
const DIFF_ARGS: [&str; 5] = [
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

    /// Counts uncommitted changes to tracked files in the repository `git`
    /// runs in.
    #[must_use = "returns the counted lines, if git could tell"]
    pub(super) fn from_git(git: &mut Git<'_, '_>) -> Option<Self> {
        git.call(DIFF_CALL, &DIFF_ARGS)
            .map(|numstat| Self::from_numstat(&numstat))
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

/// Counts the files git does not track yet in the repository `git` runs in.
#[must_use = "returns the count, if git could tell"]
pub(super) fn untracked(git: &mut Git<'_, '_>) -> Option<u64> {
    let listing = git.call(UNTRACKED_CALL, &UNTRACKED_ARGS)?;

    u64::try_from(listing.split_terminator(PATH_END).count()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::statusline::cache::Cache;
    use crate::statusline::git;

    use rstest::rstest;

    use std::path::Path;
    use std::{fs, io};

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Runs git in `dir` for test setup, failing the test if git does.
    fn git(dir: &Path, args: &[&str]) -> Result<(), TestError> {
        if git::setup(dir, args)? {
            Ok(())
        } else {
            Err(TestError::Failure(args.join(" ")))
        }
    }

    /// Counts the changes in `dir` with an empty cache.
    fn count(dir: &Path) -> Option<Changes> {
        Changes::from_git(&mut Git::new(dir, 0, Cache::default()))
    }

    mod untracked {
        use super::*;

        #[rstest]
        #[case::none(&[], 0)]
        #[case::files(&["a.txt", "b.txt"], 2)]
        #[case::directory_files(&["new/a.txt", "new/deep/b.txt"], 2)]
        #[case::ignored(&[".gitignore", "build/out.o"], 1)]
        fn counts_files(#[case] files: &[&str], #[case] expected: u64) -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            git(dir.path(), &["init", "--quiet"])?;
            for file in files {
                let path = dir.path().join(file);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(path, "build/\n")?;
            }

            let count = untracked(&mut Git::new(dir.path(), 0, Cache::default()));

            assert_eq!(count, Some(expected));
            Ok(())
        }

        #[rstest]
        fn counts_outside_the_current_directory() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            let inner = dir.path().join("inner");
            git(dir.path(), &["init", "--quiet"])?;
            fs::create_dir_all(&inner)?;
            fs::write(dir.path().join("outer.txt"), "")?;
            fs::write(inner.join("inner.txt"), "")?;

            let count = untracked(&mut Git::new(&inner, 0, Cache::default()));

            assert_eq!(count, Some(2));
            Ok(())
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
                count(dir.path()),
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

            assert_eq!(count(dir.path()), None);
            Ok(())
        }
    }
}
