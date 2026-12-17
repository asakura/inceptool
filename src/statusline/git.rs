//! # Git Calls Architecture
//!
//! Runs the `git` program for the status line, measures how long each call
//! takes and stops running calls that were slow for a while.
//!
//! ## Core Design
//!
//! The status line is redrawn often and Claude Code waits for it, so no call
//! may hang it: each one is killed once it passes [`DEADLINE`]. A call runs in
//! whatever directory the session is in, so it is kept from writing to the
//! repository, from running the fsmonitor, diff and textconv programs the
//! repository can configure, and from fetching objects a partial clone lacks.
//!
//!
//! [`Git`] remembers each call in the repository's cache: a call that took
//! [`SLOW`] or longer is not run again until its backoff ends, and its last
//! output is used in the meantime. The status line marks itself slow whenever
//! that happens, since what it shows may be out of date.
//!
//! ## Flow
//!
//! 1. **Skip**: a call that is still backing off, or that comes after the
//!    calls of this refresh have taken [`SLOW`] together, returns its cached
//!    output. Only the first starts a backoff; the second is tried again on
//!    the next refresh, so a refresh takes about [`SLOW`] plus one call at
//!    most when git is slow throughout.
//! 2. **Spawn**: `git -C <dir>` with the caller's arguments, stdin and stderr
//!    closed.
//! 3. **Read**: a thread reads stdout to its end, so a large output cannot fill
//!    the pipe while the caller waits.
//! 4. **Wait**: the output counts once stdout closes and git exits with
//!    success, all before [`DEADLINE`].
//! 5. **Remember**: a fast call clears its backoff; a slow one starts or
//!    doubles it and keeps the previous output if it has none of its own.
//!
//! ## Edge Cases
//!
//! A call that fails, is killed or cannot start has no output. When a call is
//! killed, a program git started may keep stdout open; its reader thread is
//! left behind and ends with the process.

use super::cache::{Cache, Entry};

use std::borrow::Cow;
use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const GIT_BINARY: &str = "git";
/// How long a call may take before it counts as slow.
const SLOW: Duration = Duration::from_secs(1);
/// How long a call may run before it is killed.
const DEADLINE: Duration = Duration::from_secs(5);
/// Variables that would point git somewhere other than the given directory.
const GIT_LOCATION_VARS: [&str; 3] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"];
/// Keeps git from writing to the repository or running its fsmonitor.
const QUIET_ARGS: [&str; 3] = ["--no-optional-locks", "-c", "core.fsmonitor=false"];
/// Keeps git from fetching objects a partial clone lacks.
const NO_LAZY_FETCH_VAR: &str = "GIT_NO_LAZY_FETCH";
const NO_LAZY_FETCH: &str = "1";

/// What one git call printed and how long it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Run {
    /// Standard output of a call that succeeded in time.
    pub output: Option<Vec<u8>>,
    /// Time from spawning git until it exited or was killed.
    pub elapsed: Duration,
}

/// Runs git calls in one directory through the cache, noting slow ones.
#[derive(Debug)]
pub(super) struct Git<'d, 'c> {
    dir: &'d Path,
    now: u64,
    cache: Cache<'c>,
    changed: bool,
    slow: bool,
    /// Time the calls of this refresh have taken so far.
    spent: Duration,
    runner: Runner,
}

/// Turns what a call printed into the text the cache holds.
type Decoder = fn(Vec<u8>) -> String;

/// Runs one git call: the directory and the arguments in, the outcome out.
pub(super) type Runner = fn(&Path, &[&str]) -> Run;

impl<'d, 'c> Git<'d, 'c> {
    /// Prepares calls in `dir` at Unix time `now`, starting from `cache`.
    #[must_use = "returns the caller; nothing runs until a call is made"]
    pub(super) const fn new(dir: &'d Path, now: u64, cache: Cache<'c>) -> Self {
        Self {
            dir,
            now,
            cache,
            changed: false,
            slow: false,
            spent: Duration::ZERO,
            runner: run,
        }
    }

    /// Replaces git with `runner`, so a test can decide what a call prints and
    /// how long it takes.
    #[must_use = "returns the caller using the given runner"]
    pub(super) fn with_runner(self, runner: Runner) -> Self {
        Self { runner, ..self }
    }

    /// Runs the call `name` with `args`, or returns its cached output while it
    /// is backing off.
    #[must_use = "returns the output of the call"]
    pub(super) fn call(&mut self, name: &'static str, args: &[&str]) -> Option<String> {
        self.call_with(name, args, self.runner)
    }

    /// [`Self::call`] for output that need not be UTF-8, such as paths.
    #[must_use = "returns the output of the call"]
    pub(super) fn call_bytes(&mut self, name: &'static str, args: &[&str]) -> Option<Vec<u8>> {
        let text = self.call_decoded(name, args, self.runner, to_byte_chars)?;

        from_byte_chars(&text)
    }

    /// [`Self::call`] with `runner` in place of git.
    #[must_use = "returns the output of the call"]
    fn call_with<R>(&mut self, name: &'static str, args: &[&str], runner: R) -> Option<String>
    where
        R: FnOnce(&Path, &[&str]) -> Run,
    {
        self.call_decoded(name, args, runner, to_text)
    }

    /// Runs the call `name` through the cache, storing its output as `decode`
    /// renders it.
    #[must_use = "returns the output of the call"]
    fn call_decoded<R>(
        &mut self,
        name: &'static str,
        args: &[&str],
        runner: R,
        decode: Decoder,
    ) -> Option<String>
    where
        R: FnOnce(&Path, &[&str]) -> Run,
    {
        let previous = self.cache.get(name);

        if self.spent >= SLOW || previous.is_some_and(|entry| entry.waits_at(self.now)) {
            tracing::trace!(git_call = name, "slow git call skipped");
            self.slow = true;
            return previous?.output.as_deref().map(str::to_owned);
        }

        let run = runner(self.dir, args);
        self.spent = self.spent.saturating_add(run.elapsed);
        let elapsed = run.elapsed;
        let fresh = run.output.map(decode).map(Cow::Owned);

        let entry = if elapsed >= SLOW {
            tracing::debug!(
                git_call = name,
                elapsed_ms = elapsed.as_millis(),
                "slow git call"
            );
            self.slow = true;
            let backoff_secs = Entry::next_backoff(previous);

            Entry {
                output: fresh.or_else(|| previous?.output.clone()),
                backoff_secs,
                retry_at: self.now.saturating_add(backoff_secs),
            }
        } else {
            Entry::fast(fresh)
        };

        let output = entry.output.as_deref().map(str::to_owned);
        if self.cache.set(name, entry) {
            self.changed = true;
        }

        output
    }

    /// Whether any call was slow or skipped, so its output may be out of date.
    #[must_use = "returns whether the output may be out of date"]
    pub(super) const fn is_slow(&self) -> bool {
        self.slow
    }

    /// Returns the cache, if any call changed it.
    #[must_use = "returns the cache to write back"]
    pub(super) fn into_changed(self) -> Option<Cache<'c>> {
        self.changed.then_some(self.cache)
    }
}

/// Runs git with `args` in `dir`, killing it after [`DEADLINE`].
#[must_use = "returns the output and timing of the call"]
pub(super) fn run(dir: &Path, args: &[&str]) -> Run {
    run_within(dir, args, DEADLINE)
}

/// Runs git with `args` in `dir`, killing it after `deadline`.
#[must_use = "returns the output and timing of the call"]
fn run_within(dir: &Path, args: &[&str], deadline: Duration) -> Run {
    let start = Instant::now();
    let output = spawn(dir, args)
        .ok()
        .and_then(|child| wait(child, deadline));

    Run {
        output,
        elapsed: start.elapsed(),
    }
}

/// Starts git in `dir`, isolated from the caller's repository.
fn spawn(dir: &Path, args: &[&str]) -> io::Result<Child> {
    let mut git = Command::new(GIT_BINARY);
    git.arg("-C")
        .arg(dir)
        .args(QUIET_ARGS)
        .args(args)
        .env(NO_LAZY_FETCH_VAR, NO_LAZY_FETCH)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    for var in GIT_LOCATION_VARS {
        git.env_remove(var);
    }

    git.spawn()
}

/// Collects the output of `child`, or kills it once `deadline` passes.
#[must_use = "returns the output of a call that succeeded in time"]
fn wait(mut child: Child, deadline: Duration) -> Option<Vec<u8>> {
    let stdout = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    let reader = thread::spawn(move || {
        if sender.send(read_all(stdout)).is_err() {
            tracing::trace!("git output arrived after the deadline");
        }
    });

    let Ok(Some(bytes)) = receiver.recv_timeout(deadline) else {
        tracing::debug!(deadline_ms = deadline.as_millis(), "git call killed");
        if let Err(err) = child.kill().and_then(|()| child.wait()) {
            tracing::error!(error = %err, "git call could not be killed");
        }
        // A program git started may still hold stdout; the thread ends with
        // the process.
        drop(reader);
        return None;
    };

    reader.join().ok()?;
    let status = child.wait().ok()?;

    status.success().then_some(bytes)
}

/// Reads `bytes` as UTF-8, replacing what is not.
#[must_use = "returns the decoded text"]
fn to_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
}

/// Writes each byte as the character of the same value, which the cache can
/// hold as a string without losing any.
#[must_use = "returns the bytes as characters"]
fn to_byte_chars(bytes: Vec<u8>) -> String {
    bytes.into_iter().map(char::from).collect()
}

/// Reverses [`to_byte_chars`].
#[must_use = "returns the bytes, if every character stands for one"]
fn from_byte_chars(text: &str) -> Option<Vec<u8>> {
    text.chars().map(|char| u8::try_from(char).ok()).collect()
}

/// Reads `stdout` to its end.
#[must_use = "returns the bytes read, if reading succeeded"]
fn read_all(mut stdout: ChildStdout) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    stdout.read_to_end(&mut bytes).ok()?;

    Some(bytes)
}

/// Runs git in `dir` for test setup, with a fixed identity and no hooks or
/// signing, and reports whether it succeeded.
#[cfg(test)]
pub(super) fn setup(dir: &Path, args: &[&str]) -> io::Result<bool> {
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
        "-c",
        "init.defaultBranch=main",
    ]);

    for var in GIT_LOCATION_VARS {
        command.env_remove(var);
    }

    Ok(command.args(args).output()?.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    /// Well under the time a sleeping alias takes.
    const SHORT_DEADLINE: Duration = Duration::from_millis(200);
    /// Well over [`SHORT_DEADLINE`], so a kill is easy to tell apart.
    const KILLED_WITHIN: Duration = Duration::from_millis(1_500);

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// Starts a cache with `entry` for the call `name`.
    fn cache_with(name: &'static str, entry: Entry<'static>) -> Cache<'static> {
        let mut cache = Cache::default();
        cache.set(name, entry);
        cache
    }

    /// A runner that reports `output` after `elapsed`.
    const fn stub_run(
        output: Option<&'static str>,
        elapsed: Duration,
    ) -> impl FnOnce(&Path, &[&str]) -> Run {
        move |_, _| Run {
            output: output.map(|text| text.as_bytes().to_vec()),
            elapsed,
        }
    }

    mod git {
        use super::*;

        const NOW: u64 = 1_000;
        const CALL: &str = "call";
        const FAST: Duration = Duration::from_millis(10);

        #[rstest]
        #[case::fast_first(None, FAST, Some("new"), false)]
        #[case::fast_after_slow(Some(Entry { output: Some(Cow::Borrowed("old")), backoff_secs: 30, retry_at: NOW }), FAST, Some("new"), false)]
        #[case::slow_first(None, SLOW, Some("new"), true)]
        #[case::killed_keeps_old(
            Some(Entry::fast(Some(Cow::Borrowed("old")))),
            DEADLINE,
            Some("old"),
            true
        )]
        #[case::backing_off(Some(Entry { output: Some(Cow::Borrowed("old")), backoff_secs: 30, retry_at: NOW + 1 }), FAST, Some("old"), true)]
        fn call(
            #[case] before: Option<Entry<'static>>,
            #[case] elapsed: Duration,
            #[case] output: Option<&str>,
            #[case] slow: bool,
        ) {
            let killed = elapsed >= DEADLINE;
            let cache = before.map_or_else(Cache::default, |entry| cache_with(CALL, entry));
            let mut git = Git::new(Path::new("/repo"), NOW, cache);

            let run = stub_run((!killed).then_some("new"), elapsed);

            assert_eq!(
                (git.call_with(CALL, &[], run).as_deref(), git.is_slow()),
                (output, slow)
            );
        }

        #[rstest]
        #[case::fast(FAST, 0, 0)]
        #[case::slow(SLOW, 30, NOW + 30)]
        fn remembers(
            #[case] elapsed: Duration,
            #[case] backoff_secs: u64,
            #[case] retry_at: u64,
        ) -> Result<(), TestError> {
            let mut git = Git::new(Path::new("/repo"), NOW, Cache::default());
            let _output = git.call_with(CALL, &[], stub_run(Some("out"), elapsed));

            let cache = git
                .into_changed()
                .ok_or_else(|| TestError::Failure("cache unchanged".to_owned()))?;

            assert_eq!(
                cache.get(CALL),
                Some(&Entry {
                    output: Some(Cow::Borrowed("out")),
                    backoff_secs,
                    retry_at,
                })
            );
            Ok(())
        }

        #[rstest]
        fn refresh_budget() {
            let cache = cache_with(CALL, Entry::fast(Some(Cow::Borrowed("old"))));
            let mut git = Git::new(Path::new("/repo"), NOW, cache);
            let _first = git.call_with("first", &[], stub_run(Some("first"), SLOW));

            let second = git.call_with(CALL, &[], stub_run(Some("new"), FAST));

            assert_eq!(second.as_deref(), Some("old"));
        }

        #[rstest]
        fn budget_starts_no_backoff() {
            let mut git = Git::new(Path::new("/repo"), NOW, Cache::default());
            let _first = git.call_with("first", &[], stub_run(Some("first"), SLOW));
            let _second = git.call_with(CALL, &[], stub_run(Some("new"), FAST));

            let cache = git.into_changed().unwrap_or_default();

            assert_eq!(cache.get(CALL), None);
        }

        #[rstest]
        fn unchanged_cache_is_not_returned() {
            let cache = cache_with(CALL, Entry::fast(Some(Cow::Borrowed("out"))));
            let mut git = Git::new(Path::new("/repo"), NOW, cache);
            let _output = git.call_with(CALL, &[], stub_run(Some("out"), FAST));

            assert_eq!(git.into_changed(), None);
        }
    }

    mod run {
        use super::*;

        #[rstest]
        #[case::output(&["--version"], true)]
        #[case::failure(&["rev-parse", "HEAD"], false)]
        fn output(#[case] args: &[&str], #[case] expected: bool) -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;

            assert_eq!(run(dir.path(), args).output.is_some(), expected);
            Ok(())
        }

        #[rstest]
        fn kills_after_deadline() -> Result<(), TestError> {
            let dir = tempfile::TempDir::new()?;
            let args = ["-c", "alias.nap=!sleep 3", "nap"];

            let run = run_within(dir.path(), &args, SHORT_DEADLINE);

            if run.elapsed >= KILLED_WITHIN {
                return Err(TestError::Failure("git was not killed in time".to_owned()));
            }
            assert_eq!(run.output, None);
            Ok(())
        }
    }
}
