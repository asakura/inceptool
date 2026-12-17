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
use super::git::Git;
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
        let file = cache_root.and_then(|root| CacheFile::new(root, dir));
        let text = file.as_ref().and_then(CacheFile::read);
        let cache = text.as_deref().map_or_else(Cache::default, Cache::parse);
        let mut git = Git::new(dir, now, cache);

        let untracked = diff::untracked(&mut git, dir);
        let repo = Self {
            head: Head::from_git(&mut git),
            upstream: Upstream::from_git(&mut git),
            operation: Operation::from_git(&mut git),
            conflicts: operation::conflicts(&mut git),
            changes: Changes::from_git(&mut git).map(|changes| changes.with_untracked(untracked)),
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
