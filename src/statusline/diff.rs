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
//! Untracked files are counted across the whole repository, each file inside
//! an untracked directory included and ignored files left out, and their lines
//! count as added. Git does not count those lines itself, so the files are
//! read, up to [`READ_BUDGET`] bytes and for up to [`READ_TIME`] per refresh;
//! files past either limit, symlinks' targets and binary files add no lines. While a git call is slow,
//! untracked lines are left out, since a cached listing may name files the diff
//! already counts. Outside a repository, before the first commit, or without
//! `git`, there is no answer. The command runs in whatever directory the session
//! is in, so the diff and textconv programs a repository can configure are
//! turned off.

use super::git::Git;

use inceptool_driver_claude::statusline::Cost;

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read as _;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

const UNTRACKED_CALL: &str = "untracked-paths";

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
const PATH_END: u8 = 0;
/// How many bytes of untracked files one refresh reads at most.
const READ_BUDGET: u64 = 0x0100_0000;
/// How long one refresh may spend reading untracked files before it stops
/// starting on new ones.
const READ_TIME: Duration = Duration::from_millis(250);
/// How far into a file git looks for the NUL byte that makes it binary.
const BINARY_PROBE_LEN: u64 = 8_000;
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

/// The files git does not track yet, and the lines in them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Untracked {
    /// Number of files.
    pub files: u64,
    /// Lines in the text files among them.
    pub lines: u64,
}

impl Changes {
    /// Counts the lines of `untracked` files as added.
    #[must_use = "returns the updated counts; the original is unchanged"]
    pub(super) fn with_untracked(self, untracked: Option<Untracked>) -> Self {
        Self {
            added: self
                .added
                .saturating_add(untracked.unwrap_or_default().lines),
            ..self
        }
    }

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

/// Counts the files git does not track yet, and their lines, in the repository
/// `git` runs in. `dir` is the directory of `git`, which the listed paths are
/// relative to.
#[must_use = "returns the counts, if git could tell"]
pub(super) fn untracked(git: &mut Git<'_, '_>, dir: &Path) -> Option<Untracked> {
    let listing = git.call_bytes(UNTRACKED_CALL, &UNTRACKED_ARGS)?;

    Some(count_listed(&listing, dir, READ_TIME))
}

/// Counts the files in a `-z` `listing` of paths relative to `dir`, reading
/// them for their lines until `time` has passed. Every file is counted, read
/// or not.
#[must_use = "returns the counted files and lines"]
fn count_listed(listing: &[u8], dir: &Path, time: Duration) -> Untracked {
    let start = Instant::now();
    let mut budget = READ_BUDGET;
    let mut counted = Untracked::default();

    let paths = listing
        .split(|&byte| byte == PATH_END)
        .filter(|path| !path.is_empty());
    for path in paths.map(OsStr::from_bytes) {
        counted.files = counted.files.saturating_add(1);
        if start.elapsed() < time {
            counted.lines = counted
                .lines
                .saturating_add(lines_in(&dir.join(path), &mut budget).unwrap_or_default());
        }
    }

    counted
}

/// Counts the lines of the file at `path` as git would, taking its size off
/// `budget` once its start shows it is not binary. Only regular files are opened, so a FIFO cannot block the caller.
#[must_use = "returns the line count, if the file could be counted"]
fn lines_in(path: &Path, budget: &mut u64) -> Option<u64> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if metadata.is_symlink() {
        return Some(1);
    }
    if !metadata.is_file() {
        return None;
    }

    let mut file = File::open(path).ok()?.take(metadata.len());
    let mut bytes = Vec::new();
    file.by_ref()
        .take(BINARY_PROBE_LEN)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.contains(&0) {
        return None;
    }

    *budget = budget.checked_sub(metadata.len())?;
    file.read_to_end(&mut bytes).ok()?;

    u64::try_from(bytes.split_inclusive(|&byte| byte == b'\n').count()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::statusline::cache::Cache;
    use crate::statusline::git;

    use rstest::rstest;

    use std::io;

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

            let count = untracked(&mut Git::new(dir.path(), 0, Cache::default()), dir.path());

            assert_eq!(count.map(|count| count.files), Some(expected));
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

            let count = untracked(&mut Git::new(&inner, 0, Cache::default()), &inner);

            assert_eq!(count.map(|count| count.files), Some(2));
            Ok(())
        }
    }

    mod count_listed {
        use super::*;

        #[rstest]
        #[case::in_time(Duration::MAX, 4)]
        #[case::out_of_time(Duration::ZERO, 0)]
        fn stops_reading_after(
            #[case] time: Duration,
            #[case] lines: u64,
        ) -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            fs::write(dir.path().join("a"), "one\ntwo\n")?;
            fs::write(dir.path().join("b"), "one\ntwo\n")?;

            assert_eq!(
                count_listed(b"a\0b\0", dir.path(), time),
                Untracked { files: 2, lines }
            );
            Ok(())
        }
    }

    mod lines_in {
        use super::*;

        const BUDGET: u64 = 100;

        #[rstest]
        #[case::text(b"one\ntwo\n", Some(2), 92)]
        #[case::binary(b"one\n\0two\n", None, BUDGET)]
        #[case::binary_over_budget(&[0; 200], None, BUDGET)]
        #[case::text_over_budget(&[b'a'; 200], None, BUDGET)]
        fn charges_text_only(
            #[case] content: &[u8],
            #[case] lines: Option<u64>,
            #[case] left: u64,
        ) -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            let path = dir.path().join("file");
            fs::write(&path, content)?;
            let mut budget = BUDGET;

            assert_eq!((lines_in(&path, &mut budget), budget), (lines, left));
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
