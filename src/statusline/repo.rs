//! # Repository State Architecture
//!
//! Gathers what git reports about the session's directory for one refresh:
//! what is checked out, how far it is from its upstream, any operation under
//! way and its conflicts, what changed and which files are untracked.
//!
//! ## Core Design
//!
//! All git calls of a refresh share one [`Git`] caller and the repository's
//! cache file, so the cache is read and written at most once per refresh and a
//! slow call anywhere marks the whole state slow.
//!
//! ## Flow
//!
//! 1. **Load**: read the cache file of the directory, if there is a cache
//!    root.
//! 2. **Ask**: run each git call through the cache.
//! 3. **Store**: write the cache back if any call changed it.
//!
//! ## Edge Cases
//!
//! Without a cache root every call runs and nothing is remembered.

use super::branch::{Head, Upstream};
use super::cache::{Cache, CacheFile};
use super::diff::{self, Changes};
use super::git::{self, Git, Runner};
use super::operation::{self, Operation};

use std::path::Path;

/// What git reports about the session's repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repo {
    /// What is checked out, if git could tell.
    pub head: Option<Head>,
    /// How far the branch is from its upstream, if it has one.
    pub upstream: Option<Upstream>,
    /// An operation under way, such as a rebase.
    pub operation: Option<Operation>,
    /// Files in conflict, if git could tell.
    pub conflicts: Option<u64>,
    /// Uncommitted lines added and removed, if git could tell.
    pub changes: Option<Changes>,
    /// Files git does not track yet, if git could tell.
    pub untracked: Option<u64>,
    /// Whether a git call was slow, so the state may be out of date.
    pub slow: bool,
}

impl Repo {
    /// Asks git about `dir` at Unix time `now`, remembering slow calls in a
    /// file under `cache_root`.
    #[must_use = "returns what git reported"]
    pub(super) fn read(dir: &Path, now: u64, cache_root: Option<&Path>) -> Self {
        Self::read_with(dir, now, cache_root, git::run)
    }

    /// [`Self::read`] with `runner` in place of git.
    #[must_use = "returns what git reported"]
    fn read_with(dir: &Path, now: u64, cache_root: Option<&Path>, runner: Runner) -> Self {
        let file = cache_root.and_then(|root| CacheFile::new(root, dir));
        let text = file.as_ref().and_then(CacheFile::read);
        let cache = text.as_deref().map_or_else(Cache::default, Cache::parse);
        let mut git = Git::new(dir, now, cache).with_runner(runner);

        let head = Head::from_git(&mut git);
        let upstream = Upstream::from_git(&mut git);
        let operation = Operation::from_git(&mut git);
        let conflicts = operation::conflicts(&mut git);
        let changes = Changes::from_git(&mut git);
        // Listing untracked files can be slow, and a slow call skips the ones
        // after it, so it goes last.
        let untracked = diff::untracked(&mut git, dir);
        // A call served from the cache can be older than the others: a file
        // staged since it was listed would be counted by both.
        let changes = if git.is_slow() {
            changes
        } else {
            changes.map(|changes| changes.with_untracked(untracked))
        };

        let repo = Self {
            head,
            upstream,
            operation,
            conflicts,
            changes,
            untracked: untracked.map(|untracked| untracked.files),
            slow: git.is_slow(),
        };

        if let Some((file, changed)) = file.zip(git.into_changed()) {
            file.write(&changed);
        }

        repo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::statusline::cache::Entry;
    use crate::statusline::git::Run;

    use rstest::rstest;

    use std::borrow::Cow;
    use std::time::Duration;
    use std::{fs, io};

    /// Longer than a call may take before the rest of the refresh is skipped.
    const SLOW_CALL: Duration = Duration::from_secs(2);

    /// Runs git, reporting the untracked listing as slow and every other call
    /// as instant.
    fn stub_slow_listing(dir: &Path, args: &[&str]) -> Run {
        let run = git::run(dir, args);
        let elapsed = if args.contains(&"--others") {
            SLOW_CALL
        } else {
            Duration::ZERO
        };

        Run { elapsed, ..run }
    }

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    mod read {
        use super::*;

        #[rstest]
        fn writes_cache() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            let root = tempfile::TempDir::new()?;
            if !git::setup(dir.path(), &["init", "--quiet"])? {
                return Err(TestError::Failure("git init".to_owned()));
            }

            let _repo = Repo::read(dir.path(), 0, Some(root.path()));

            assert_eq!(fs::read_dir(root.path())?.count(), 1);
            Ok(())
        }

        #[rstest]
        fn slow_listing_skips_no_other_call() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            for args in [
                &["init", "--quiet"][..],
                &["commit", "--quiet", "--allow-empty", "-m", "initial"],
            ] {
                if !git::setup(dir.path(), args)? {
                    return Err(TestError::Failure(args.join(" ")));
                }
            }

            let repo = Repo::read_with(dir.path(), 0, None, stub_slow_listing);

            assert_eq!(repo.changes, Some(Changes::default()));
            Ok(())
        }

        #[rstest]
        fn stale_listing_adds_no_lines() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            let root = tempfile::TempDir::new()?;
            for args in [
                &["init", "--quiet"][..],
                &["commit", "--quiet", "--allow-empty", "-m", "initial"],
            ] {
                if !git::setup(dir.path(), args)? {
                    return Err(TestError::Failure(args.join(" ")));
                }
            }
            fs::write(dir.path().join("new"), "one\ntwo\n")?;
            if !git::setup(dir.path(), &["add", "new"])? {
                return Err(TestError::Failure("git add".to_owned()));
            }
            let mut cache = Cache::default();
            cache.set(
                "untracked-paths",
                Entry {
                    output: Some(Cow::Borrowed("new\0")),
                    backoff_secs: 30,
                    retry_at: 30,
                },
            );
            CacheFile::new(root.path(), dir.path())
                .ok_or_else(|| TestError::Failure("no file name".to_owned()))?
                .write(&cache);

            let repo = Repo::read(dir.path(), 0, Some(root.path()));

            assert_eq!(
                repo.changes,
                Some(Changes {
                    added: 2,
                    removed: 0
                })
            );
            Ok(())
        }

        #[cfg(target_os = "linux")]
        #[rstest]
        #[case::utf8(b"cafe")]
        #[case::latin1(b"caf\xe9")]
        fn reads_untracked_files_by_any_name(#[case] name: &[u8]) -> Result<(), TestError> {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt as _;

            let dir = tempfile::TempDir::new()?;
            for args in [
                &["init", "--quiet"][..],
                &["commit", "--quiet", "--allow-empty", "-m", "initial"],
            ] {
                if !git::setup(dir.path(), args)? {
                    return Err(TestError::Failure(args.join(" ")));
                }
            }
            fs::write(dir.path().join(OsStr::from_bytes(name)), "one\ntwo\n")?;

            let repo = Repo::read(dir.path(), 0, None);

            assert_eq!(
                repo.changes,
                Some(Changes {
                    added: 2,
                    removed: 0
                })
            );
            Ok(())
        }

        #[rstest]
        #[case::empty(b"", 2)]
        #[case::terminated(b"one\ntwo\n", 4)]
        #[case::unterminated(b"one\ntwo", 4)]
        #[case::binary(b"one\n\0two\n", 2)]
        fn adds_untracked_lines(
            #[case] content: &[u8],
            #[case] added: u64,
        ) -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            let tracked = dir.path().join("tracked.txt");
            for args in [
                &["init", "--quiet"][..],
                &["commit", "--quiet", "--allow-empty", "-m", "initial"],
            ] {
                if !git::setup(dir.path(), args)? {
                    return Err(TestError::Failure(args.join(" ")));
                }
            }
            fs::write(&tracked, "a\nb\n")?;
            if !git::setup(dir.path(), &["add", "tracked.txt"])? {
                return Err(TestError::Failure("git add".to_owned()));
            }
            fs::create_dir_all(dir.path().join("new"))?;
            fs::write(dir.path().join("new/file"), content)?;

            let repo = Repo::read(dir.path(), 0, None);

            assert_eq!(repo.changes, Some(Changes { added, removed: 0 }));
            Ok(())
        }
    }
}
