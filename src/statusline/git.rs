//! # Git Calls Architecture
//!
//! Runs the `git` program for the status line and measures how long each call
//! takes.
//!
//! ## Core Design
//!
//! The status line is redrawn often and Claude Code waits for it, so no call
//! may hang it: each one is killed once it passes [`DEADLINE`]. A call runs in
//! whatever directory the session is in, so it is kept from writing to the
//! repository, from running the fsmonitor, diff and textconv programs the
//! repository can configure, and from fetching objects a partial clone lacks.
//!
//! ## Flow
//!
//! 1. **Spawn**: `git -C <dir>` with the caller's arguments, stdin and stderr
//!    closed.
//! 2. **Read**: a thread reads stdout to its end, so a large output cannot fill
//!    the pipe while the caller waits.
//! 3. **Wait**: the output counts once stdout closes and git exits with
//!    success, all before [`DEADLINE`].
//!
//! ## Edge Cases
//!
//! A call that fails, is killed or cannot start has no output. When a call is
//! killed, a program git started may keep stdout open; its reader thread is
//! left behind and ends with the process.

use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const GIT_BINARY: &str = "git";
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
    pub output: Option<String>,
    /// Time from spawning git until it exited or was killed.
    pub elapsed: Duration,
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
fn wait(mut child: Child, deadline: Duration) -> Option<String> {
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

    status
        .success()
        .then(|| String::from_utf8_lossy(&bytes).into_owned())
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
