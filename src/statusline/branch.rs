//! # Branch Architecture
//!
//! Tells which branch or commit the session's repository has checked out, and
//! how far it is from its upstream.
//!
//! ## Core Design
//!
//! Only cheap calls are used: they read refs and walk commits, and never look
//! at the working tree. A branch is marked as the default one when it matches
//! what `origin/HEAD` points to, so the status line can leave the default
//! branch out.
//!
//! ## Edge Cases
//!
//! Without `origin/HEAD`, `main` and `master` count as default. A detached
//! HEAD is shown by its short commit hash. Before the first commit there is no
//! commit to show and no upstream to compare with, so neither shows.

use super::git::Git;

const BRANCH_CALL: &str = "branch";
const BRANCH_ARGS: [&str; 4] = ["symbolic-ref", "--quiet", "--short", "HEAD"];
const COMMIT_CALL: &str = "commit";
const COMMIT_ARGS: [&str; 3] = ["rev-parse", "--short", "HEAD"];
const DEFAULT_CALL: &str = "default-branch";
const DEFAULT_ARGS: [&str; 4] = [
    "symbolic-ref",
    "--quiet",
    "--short",
    "refs/remotes/origin/HEAD",
];
const UPSTREAM_CALL: &str = "upstream";
const UPSTREAM_ARGS: [&str; 4] = ["rev-list", "--left-right", "--count", "HEAD...@{upstream}"];
/// What `origin/HEAD` is written with in front of the branch name.
const REMOTE_PREFIX: &str = "origin/";
/// Branches that count as default when `origin/HEAD` is not set.
const FALLBACK_DEFAULTS: [&str; 2] = ["main", "master"];

/// What the repository has checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// A branch, and whether it is the repository's default one.
    Branch {
        /// The branch name.
        name: String,
        /// Whether it is the repository's default branch.
        default: bool,
    },
    /// A commit outside any branch, by its short hash.
    Detached(String),
}

/// How many commits the branch has that its upstream lacks, and the other way
/// around.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Upstream {
    /// Commits only on the branch.
    pub ahead: u64,
    /// Commits only on the upstream.
    pub behind: u64,
}

impl Head {
    /// Asks git what is checked out.
    #[must_use = "returns what is checked out, if git could tell"]
    pub(super) fn from_git(git: &mut Git<'_, '_>) -> Option<Self> {
        let Some(name) = git.call(BRANCH_CALL, &BRANCH_ARGS) else {
            let commit = git.call(COMMIT_CALL, &COMMIT_ARGS)?;
            return Some(Self::Detached(commit.trim_end().to_owned()));
        };
        let name = name.trim_end();
        let default = is_default(name, git.call(DEFAULT_CALL, &DEFAULT_ARGS).as_deref());

        Some(Self::Branch {
            name: name.to_owned(),
            default,
        })
    }

    /// The text to show, or `None` for the default branch.
    #[must_use = "returns the text to show"]
    pub(super) fn shown(&self) -> Option<&str> {
        match self {
            Self::Branch { name, default } => (!default).then_some(name.as_str()),
            Self::Detached(commit) => Some(commit),
        }
    }
}

impl Upstream {
    /// Asks git how far the branch is from its upstream.
    #[must_use = "returns the distance, if the branch has an upstream"]
    pub(super) fn from_git(git: &mut Git<'_, '_>) -> Option<Self> {
        Self::parse(&git.call(UPSTREAM_CALL, &UPSTREAM_ARGS)?)
    }

    /// Reads `rev-list --left-right --count` output: ahead, a tab, behind.
    #[must_use = "returns the parsed distance"]
    fn parse(counts: &str) -> Option<Self> {
        let (ahead, behind) = counts.trim_end().split_once('\t')?;

        Some(Self {
            ahead: ahead.parse().ok()?,
            behind: behind.parse().ok()?,
        })
    }
}

/// Whether `name` is the default branch, given what `origin/HEAD` points to.
#[must_use = "returns whether the branch is the default one"]
fn is_default(name: &str, origin_head: Option<&str>) -> bool {
    origin_head.map_or_else(
        || FALLBACK_DEFAULTS.contains(&name),
        |target| target.trim_end().strip_prefix(REMOTE_PREFIX) == Some(name),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::statusline::cache::Cache;
    use crate::statusline::git;

    use rstest::rstest;

    use std::io;
    use std::path::Path;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Runs each `;`-separated git command in `dir`, failing the test if one
    /// fails. Arguments are split on whitespace.
    fn setup(dir: &Path, commands: &str) -> Result<(), TestError> {
        for command in commands
            .split(';')
            .filter(|command| !command.trim().is_empty())
        {
            let args: Vec<&str> = command.split_whitespace().collect();
            if !git::setup(dir, &args)? {
                return Err(TestError::Failure(command.to_owned()));
            }
        }
        Ok(())
    }

    /// A repository with one commit on `main`.
    fn repository() -> Result<tempfile::TempDir, TestError> {
        let dir = tempfile::TempDir::new()?;
        setup(
            dir.path(),
            "init --quiet; commit --quiet --allow-empty -m initial",
        )?;
        Ok(dir)
    }

    /// Asks git about `dir` with an empty cache.
    fn read(dir: &Path) -> (Option<Head>, Option<Upstream>) {
        let mut git = Git::new(dir, 0, Cache::default());

        (Head::from_git(&mut git), Upstream::from_git(&mut git))
    }

    mod head {
        use super::*;

        #[rstest]
        #[case::default_branch("", None)]
        #[case::feature_branch("switch --quiet -c feat/x", Some("feat/x"))]
        #[case::origin_head(
            "symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/trunk",
            Some("main")
        )]
        fn shown(#[case] commands: &str, #[case] expected: Option<&str>) -> Result<(), TestError> {
            let dir = repository()?;
            setup(dir.path(), commands)?;

            let (head, _) = read(dir.path());

            assert_eq!(head.as_ref().and_then(Head::shown), expected);
            Ok(())
        }

        #[rstest]
        fn detached() -> Result<(), TestError> {
            let dir = repository()?;
            setup(dir.path(), "switch --quiet --detach")?;

            let (head, _) = read(dir.path());

            assert!(
                matches!(head, Some(Head::Detached(commit)) if !commit.is_empty()),
                "expected a short hash"
            );
            Ok(())
        }

        #[rstest]
        fn none_outside_a_repository() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;

            assert_eq!(read(dir.path()), (None, None));
            Ok(())
        }

        #[rstest]
        #[case::fallback_main("main", None, true)]
        #[case::fallback_master("master", None, true)]
        #[case::fallback_other("trunk", None, false)]
        #[case::origin_head("trunk", Some("origin/trunk\n"), true)]
        #[case::origin_head_elsewhere("main", Some("origin/trunk\n"), false)]
        fn is_default(
            #[case] name: &str,
            #[case] origin_head: Option<&str>,
            #[case] expected: bool,
        ) {
            assert_eq!(super::super::is_default(name, origin_head), expected);
        }
    }

    mod upstream {
        use super::*;

        #[rstest]
        #[case::counts("2\t1\n", Some(Upstream { ahead: 2, behind: 1 }))]
        #[case::malformed("2\n", None)]
        fn parse(#[case] counts: &str, #[case] expected: Option<Upstream>) {
            assert_eq!(Upstream::parse(counts), expected);
        }

        #[rstest]
        #[case::none("", None)]
        #[case::ahead(
            "switch --quiet -c feat --track main; commit --quiet --allow-empty -m ahead",
            Some(Upstream { ahead: 1, behind: 0 })
        )]
        fn from_git(
            #[case] commands: &str,
            #[case] expected: Option<Upstream>,
        ) -> Result<(), TestError> {
            let dir = repository()?;
            setup(dir.path(), commands)?;

            let (_, upstream) = read(dir.path());

            assert_eq!(upstream, expected);
            Ok(())
        }
    }
}
