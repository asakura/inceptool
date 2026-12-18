//! Initializes the `tracing` subscriber for the CLI.

use crate::config::project_dirs;

use miette::{IntoDiagnostic as _, Result};
use tracing_subscriber::filter::{EnvFilter, LevelFilter};
use tracing_subscriber::fmt;
use tracing_subscriber::prelude::*;
use tracing_subscriber::registry::Registry;

use std::fs;
use std::io;
use std::path::Path;

/// Name of the log file inside the cache directory.
const LOG_FILE_NAME: &str = "inceptool.log";

/// Initializes the `tracing` subscriber, writing to standard error and a
/// cached log file.
///
/// Errors at or above [`LevelFilter::ERROR`] are always written to stderr,
/// independent of `verbosity` — the host CLI depends on this for error
/// reporting and it cannot be raised or disabled.
///
/// `verbosity` is the number of times the CLI's `-v`/`--verbose` flag was
/// repeated, and sets the default level (see [`verbosity_to_level_filter`])
/// for the second layer, which logs to `<cache_dir>/inceptool.log` if
/// [`project_dirs`] resolves to a valid location (otherwise file logging is
/// skipped entirely). `RUST_LOG` takes precedence over `verbosity` for this
/// layer when set.
///
/// File logging is best-effort: if the cache directory or log file cannot be
/// created, the subscriber degrades to stderr only and the failure is
/// reported once as an error event, so a read-only cache never blocks a hook.
///
/// The file layer uses `tracing-subscriber`'s pretty (multi-line, ANSI-free)
/// formatter, since the log file is read by humans rather than a terminal.
///
/// # Errors
///
/// Returns an error if a global subscriber is already installed.
pub fn setup_logging(verbosity: u8) -> Result<()> {
    let stderr_layer = fmt::layer()
        .with_writer(io::stderr)
        .with_filter(LevelFilter::ERROR);

    let (file_layer, file_error) = match project_dirs()
        .map(|dirs| build_file_layer(dirs.cache_dir(), verbosity))
        .transpose()
    {
        Ok(layer) => (layer, None),
        Err(error) => (None, Some(error)),
    };

    tracing_subscriber::registry()
        .with(file_layer)
        .with(stderr_layer)
        .try_init()
        .into_diagnostic()?;

    if let Some(error) = file_error {
        tracing::error!(%error, "file logging disabled; continuing with stderr only");
    }

    Ok(())
}

/// Opens `<cache_dir>/inceptool.log` for appending, creating the directory if
/// needed, and wraps it in the filtered file layer.
fn build_file_layer(
    cache_dir: &Path,
    verbosity: u8,
) -> io::Result<impl tracing_subscriber::Layer<Registry> + use<>> {
    fs::create_dir_all(cache_dir)?;

    let log_file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(cache_dir.join(LOG_FILE_NAME))?;

    let env_filter = EnvFilter::builder()
        .with_default_directive(verbosity_to_level_filter(verbosity).into())
        .from_env_lossy();

    Ok(fmt::layer()
        .pretty()
        .with_ansi(false)
        .with_writer(log_file)
        .with_filter(env_filter))
}

/// Maps a `-v`/`--verbose` repeat count to a [`LevelFilter`] used as the
/// default directive for the file log layer.
#[must_use = "returns the level filter; has no side effects"]
const fn verbosity_to_level_filter(verbosity: u8) -> LevelFilter {
    match verbosity {
        0 => LevelFilter::ERROR,
        1 => LevelFilter::WARN,
        2 => LevelFilter::INFO,
        3 => LevelFilter::DEBUG,
        _ => LevelFilter::TRACE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::{fixture, rstest};
    use tempfile::TempDir;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Io(#[from] io::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    #[fixture]
    fn temp_dir() -> Result<TempDir, TestError> {
        Ok(tempfile::tempdir()?)
    }

    mod verbosity_to_level_filter {
        use super::*;

        #[rstest]
        #[case::none(0, LevelFilter::ERROR)]
        #[case::one(1, LevelFilter::WARN)]
        #[case::two(2, LevelFilter::INFO)]
        #[case::three(3, LevelFilter::DEBUG)]
        #[case::four(4, LevelFilter::TRACE)]
        #[case::saturates(u8::MAX, LevelFilter::TRACE)]
        fn maps_repeat_count(#[case] verbosity: u8, #[case] expected: LevelFilter) {
            assert_eq!(verbosity_to_level_filter(verbosity), expected);
        }
    }

    mod build_file_layer {
        use super::*;

        #[rstest]
        fn creates_the_log_file_and_missing_parents(
            temp_dir: Result<TempDir, TestError>,
        ) -> Result<(), TestError> {
            let temp_dir = temp_dir?;
            let cache_dir = temp_dir.path().join("nested").join("cache");

            let layer = build_file_layer(&cache_dir, 0);

            if layer.is_err() || !cache_dir.join(LOG_FILE_NAME).is_file() {
                return Err(TestError::Failure(
                    "expected a log file in the created cache dir".to_owned(),
                ));
            }
            Ok(())
        }

        #[rstest]
        fn reports_an_unusable_cache_dir_instead_of_panicking(
            temp_dir: Result<TempDir, TestError>,
        ) -> Result<(), TestError> {
            let temp_dir = temp_dir?;
            let blocker = temp_dir.path().join("blocker");
            fs::write(&blocker, "not a directory")?;

            let layer = build_file_layer(&blocker.join("cache"), 0);

            if layer.is_ok() {
                return Err(TestError::Failure(
                    "a cache dir under a regular file must not yield a layer".to_owned(),
                ));
            }
            Ok(())
        }
    }
}
