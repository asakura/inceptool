//! # Git Call Cache Architecture
//!
//! Remembers, per repository, what each git call last printed and whether it
//! was slow, across status line refreshes.
//!
//! ## Core Design
//!
//! Every refresh is a new process, so the cache lives in one small JSON file
//! per repository directory, named by a hash of its path. A call that was slow
//! is not run again until its retry time; until then the status line shows its
//! last output.
//!
//! ## Flow
//!
//! 1. **Read**: the file is read and decoded once per refresh.
//! 2. **Update**: `git::Git` changes entries as calls run.
//! 3. **Write**: a changed cache is written to a temporary file that is then
//!    renamed over the old one, so a reader never sees half a file.
//!
//! ## Edge Cases
//!
//! A missing, unreadable or malformed file counts as an empty cache. Two
//! sessions in one repository may write at the same time; the last write
//! wins, which at worst repeats a slow call. Path hashes are only stable
//! within one build, so an upgrade starts from an empty cache.

use serde::{Deserialize, Serialize};

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::path::{Path, PathBuf};
use std::process;

/// The longest a slow call is left alone, in seconds.
const MAX_BACKOFF_SECS: u64 = 300;
/// How long a call is left alone after it is first slow, in seconds.
const MIN_BACKOFF_SECS: u64 = 30;

/// What is remembered about each git call, by call name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Cache<'a> {
    #[serde(borrow, default)]
    calls: BTreeMap<Cow<'a, str>, Entry<'a>>,
}

/// What one git call last printed, and when it may run again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry<'a> {
    /// The output of the last call that finished in time.
    #[serde(borrow, default)]
    pub output: Option<Cow<'a, str>>,
    /// How long the call is left alone after being slow; zero when it was
    /// fast.
    #[serde(default)]
    pub backoff_secs: u64,
    /// Unix time before which the call is not run.
    #[serde(default)]
    pub retry_at: u64,
}

/// The cache file of one repository directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CacheFile {
    path: PathBuf,
    temp: PathBuf,
}

impl<'a> Cache<'a> {
    /// Decodes a cache file, treating malformed content as an empty cache.
    #[must_use = "returns the decoded cache"]
    pub(super) fn parse(text: &'a str) -> Self {
        serde_json::from_str(text).unwrap_or_else(|err| {
            tracing::error!(error = %err, "ignoring malformed status line cache");
            Self::default()
        })
    }

    /// Returns what is remembered about the call `name`.
    #[must_use = "returns the entry, if the call ran before"]
    pub(super) fn get(&self, name: &str) -> Option<&Entry<'a>> {
        self.calls.get(name)
    }

    /// Remembers `entry` for the call `name`, reporting whether it changed.
    pub(super) fn set(&mut self, name: &'static str, entry: Entry<'a>) -> bool {
        let changed = self.get(name) != Some(&entry);
        self.calls.insert(Cow::Borrowed(name), entry);

        changed
    }
}

impl<'a> Entry<'a> {
    /// Remembers a fast call.
    #[must_use = "returns the entry to store"]
    pub(super) const fn fast(output: Option<Cow<'a, str>>) -> Self {
        Self {
            output,
            backoff_secs: 0,
            retry_at: 0,
        }
    }

    /// Whether the call is still being left alone at `now`.
    #[must_use = "returns whether the call should be skipped"]
    pub(super) const fn waits_at(&self, now: u64) -> bool {
        now < self.retry_at
    }

    /// The backoff after one more slow call: the minimum at first, then
    /// doubled up to the maximum.
    #[must_use = "returns the next backoff in seconds"]
    pub(super) fn next_backoff(previous: Option<&Self>) -> u64 {
        previous
            .map_or(0, |entry| entry.backoff_secs.saturating_mul(2))
            .clamp(MIN_BACKOFF_SECS, MAX_BACKOFF_SECS)
    }
}

impl CacheFile {
    /// Picks the file under `root` for the repository at `dir`.
    #[must_use = "returns the cache file, if its name could be written"]
    pub(super) fn new(root: &Path, dir: &Path) -> Option<Self> {
        let mut hasher = DefaultHasher::new();
        dir.hash(&mut hasher);
        let hash = hasher.finish();

        let mut name = String::new();
        write!(name, "{hash:016x}.json").ok()?;
        let mut temp = String::new();
        write!(temp, "{hash:016x}.{}.tmp", process::id()).ok()?;

        Some(Self {
            path: root.join(name),
            temp: root.join(temp),
        })
    }

    /// Reads the file, if there is one.
    #[must_use = "returns the file content"]
    pub(super) fn read(&self) -> Option<String> {
        fs::read_to_string(&self.path).ok()
    }

    /// Replaces the file with `cache`, logging any failure.
    pub(super) fn write(&self, cache: &Cache<'_>) {
        let written = serde_json::to_vec(cache)
            .map_err(io::Error::from)
            .and_then(|json| {
                if let Some(parent) = self.path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&self.temp, json)?;
                fs::rename(&self.temp, &self.path)
            });

        if let Err(err) = written {
            tracing::error!(error = %err, "status line cache not written");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    mod cache {
        use super::*;

        #[rstest]
        #[case::empty("")]
        #[case::not_json("{")]
        #[case::wrong_shape(r#"{"calls":[]}"#)]
        fn malformed_is_empty(#[case] text: &str) {
            assert_eq!(Cache::parse(text), Cache::default());
        }

        #[rstest]
        #[case::new(None, true)]
        #[case::same(Some(Entry::fast(Some(Cow::Borrowed("x")))), false)]
        #[case::different(Some(Entry::fast(None)), true)]
        fn set_reports_change(#[case] before: Option<Entry<'static>>, #[case] expected: bool) {
            let mut cache = Cache::default();
            if let Some(entry) = before {
                cache.set("call", entry);
            }

            assert_eq!(
                cache.set("call", Entry::fast(Some(Cow::Borrowed("x")))),
                expected
            );
        }
    }

    mod entry {
        use super::*;

        #[rstest]
        #[case::first(None, 30)]
        #[case::was_fast(Some(0), 30)]
        #[case::doubles(Some(30), 60)]
        #[case::capped(Some(200), 300)]
        fn next_backoff(#[case] previous: Option<u64>, #[case] expected: u64) {
            let previous = previous.map(|backoff_secs| Entry {
                backoff_secs,
                ..Entry::default()
            });

            assert_eq!(Entry::next_backoff(previous.as_ref()), expected);
        }

        #[rstest]
        #[case::before(99, true)]
        #[case::at(100, false)]
        fn waits_at(#[case] now: u64, #[case] expected: bool) {
            let entry = Entry {
                retry_at: 100,
                ..Entry::default()
            };

            assert_eq!(entry.waits_at(now), expected);
        }
    }

    mod cache_file {
        use super::*;

        #[rstest]
        fn round_trips() -> Result<(), TestError> {
            let root = tempfile::TempDir::new()?;
            let file = CacheFile::new(&root.path().join("nested"), Path::new("/repo"))
                .ok_or_else(|| TestError::Failure("no file name".to_owned()))?;
            let mut cache = Cache::default();
            cache.set(
                "call",
                Entry {
                    output: Some(Cow::Borrowed("out\n")),
                    backoff_secs: 30,
                    retry_at: 130,
                },
            );

            file.write(&cache);
            let text = file
                .read()
                .ok_or_else(|| TestError::Failure("nothing written".to_owned()))?;

            assert_eq!(Cache::parse(&text), cache);
            Ok(())
        }

        #[rstest]
        fn one_file_per_directory() -> Result<(), TestError> {
            let root = Path::new("/cache");
            let names = [Path::new("/a"), Path::new("/b")].map(|dir| CacheFile::new(root, dir));

            if names.iter().any(Option::is_none) {
                return Err(TestError::Failure("no file name".to_owned()));
            }
            assert_ne!(names.first(), names.get(1));
            Ok(())
        }
    }
}
