//! Formats the engine's [`HookOutputEvent`] into the driver's wire format
//! and writes it to stdout, applying any terminal side effects (stderr
//! messages, exit codes, special-cased plain-text responses).
//!
//! [`render`] is pure: it decides the stdout bytes and any exit request.
//! [`handle_output`] performs the writes and reports the process exit code
//! to `main`, so nothing here terminates the process itself.

use inceptool_protocol::{Driver, HookOutputEvent};

use miette::{IntoDiagnostic as _, Result};

use std::io::{self, Write as _};
use std::process::ExitCode;

/// Event name passed to `to_wire`; the drivers derive the real name from the
/// output variant, so the sentinel is empty.
const EVENT_NAME_FROM_OUTPUT: &str = "";

/// What the host expects on stdout when no stage produced an output.
const EMPTY_RESPONSE: &str = "{}";

/// Number of distinct process exit statuses; exit codes wrap modulo this, as
/// the operating system does.
const EXIT_STATUS_MODULUS: i32 = 256;

/// A terminal hook action: exit with `code` after optionally reporting a message.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExitRequest {
    /// Exit code requested by the stage.
    code: i32,
    /// Message to write to stderr before exiting.
    stderr_msg: Option<String>,
}

/// The bytes and side effects decided for one hook output.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rendered {
    /// Exactly what is written to stdout.
    stdout: String,
    /// Set when the hook halts the process with a specific status.
    exit: Option<ExitRequest>,
}

/// Decides what to write for `output` without performing any I/O.
///
/// `WorktreeCreate` is special-cased: when invoked as a command hook, Claude
/// Code expects the (possibly modified) worktree path on stdout as plain text
/// rather than as a JSON envelope (the JSON `hookSpecificOutput.worktreePath`
/// form is only used for the HTTP hook contract).
///
/// # Errors
///
/// Returns an error if the driver cannot map `output` to its wire format.
fn render<D>(output: Option<HookOutputEvent>, driver: &D) -> Result<Rendered>
where
    D: Driver,
{
    let Some(output) = output else {
        // No stage modified the output: provide the default allow for Claude/Gemini.
        return Ok(Rendered {
            stdout: EMPTY_RESPONSE.to_owned(),
            exit: None,
        });
    };

    if let HookOutputEvent::WorktreeCreate(o) = &output
        && let Some(path) = &o.worktree_path
    {
        return Ok(Rendered {
            stdout: path.clone(),
            exit: None,
        });
    }

    let (exit_code, stderr_msg) = output.exit_metadata();
    let exit = exit_code.map(|code| ExitRequest {
        code,
        stderr_msg: stderr_msg.map(ToOwned::to_owned),
    });
    let stdout =
        inceptool_protocol::to_wire(driver, EVENT_NAME_FROM_OUTPUT, &output).into_diagnostic()?;

    Ok(Rendered { stdout, exit })
}

/// Maps a requested exit code onto a process status, wrapping like the OS does.
fn to_exit_code(code: i32) -> ExitCode {
    let status = u8::try_from(code.rem_euclid(EXIT_STATUS_MODULUS)).unwrap_or(u8::MAX);

    ExitCode::from(status)
}

/// Renders `output` for `driver`, writes it to stdout, and returns the exit
/// code the process must finish with.
///
/// A stderr message is written only when the hook requested an exit code.
///
/// # Errors
///
/// Returns an error if rendering fails or stdout/stderr cannot be written.
pub fn handle_output<D>(output: Option<HookOutputEvent>, driver: &D) -> Result<ExitCode>
where
    D: Driver,
{
    let rendered = render(output, driver)?;

    let mut stdout = io::stdout();
    stdout
        .write_all(rendered.stdout.as_bytes())
        .into_diagnostic()?;
    stdout.flush().into_diagnostic()?;

    let Some(exit) = rendered.exit else {
        return Ok(ExitCode::SUCCESS);
    };

    if let Some(message) = exit.stderr_msg {
        writeln!(io::stderr(), "{message}").into_diagnostic()?;
    }

    Ok(to_exit_code(exit.code))
}

#[cfg(test)]
mod tests {
    use super::*;

    use inceptool_driver_claude::ClaudeDriver;
    use inceptool_protocol::{Decision, PreToolUseOutput, WorktreeCreateOutput};

    use rstest::rstest;

    use core::assert_matches;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error("render failed: {0}")]
        Render(miette::Report),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    mod render {
        use super::*;

        #[rstest]
        fn no_output_renders_an_empty_object_and_no_exit() -> Result<(), TestError> {
            let rendered = render(None, &ClaudeDriver).map_err(TestError::Render)?;

            assert_eq!(rendered.stdout, "{}");
            assert_matches!(rendered.exit, None);
            Ok(())
        }

        #[rstest]
        fn worktree_path_renders_as_raw_text() -> Result<(), TestError> {
            let output = HookOutputEvent::WorktreeCreate(WorktreeCreateOutput {
                worktree_path: Some("/tmp/wt".to_owned()),
            });

            let rendered = render(Some(output), &ClaudeDriver).map_err(TestError::Render)?;

            assert_eq!(rendered.stdout, "/tmp/wt");
            assert_matches!(rendered.exit, None);
            Ok(())
        }

        #[rstest]
        fn exit_code_and_reason_become_the_exit_request() -> Result<(), TestError> {
            let output = HookOutputEvent::PreToolUse(PreToolUseOutput {
                decision: Some(Decision::Block),
                reason: Some("nope".into()),
                exit_code: Some(2),
                ..Default::default()
            });

            let rendered = render(Some(output), &ClaudeDriver).map_err(TestError::Render)?;

            if rendered.stdout.is_empty() {
                return Err(TestError::Failure(
                    "the JSON response must still be rendered".to_owned(),
                ));
            }
            assert_eq!(
                rendered.exit,
                Some(ExitRequest {
                    code: 2,
                    stderr_msg: Some("nope".to_owned()),
                })
            );
            Ok(())
        }

        #[rstest]
        fn no_exit_code_means_no_exit_request() -> Result<(), TestError> {
            let output = HookOutputEvent::PreToolUse(PreToolUseOutput {
                decision: Some(Decision::Allow),
                reason: Some("fine".into()),
                ..Default::default()
            });

            let rendered = render(Some(output), &ClaudeDriver).map_err(TestError::Render)?;

            assert_matches!(rendered.exit, None);
            Ok(())
        }
    }

    mod to_exit_code {
        use super::*;

        #[rstest]
        #[case::zero(0_i32, 0_u8)]
        #[case::in_range(2_i32, 2_u8)]
        #[case::wraps_like_the_os(256_i32, 0_u8)]
        #[case::negative_wraps_like_the_os(-1_i32, 255_u8)]
        fn truncates_to_the_low_byte(#[case] code: i32, #[case] expected: u8) {
            assert_eq!(to_exit_code(code), ExitCode::from(expected));
        }
    }
}
