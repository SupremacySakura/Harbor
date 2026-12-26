#![forbid(unsafe_code)]

//! Lightweight local CLI binary for controlling the Harbor desktop app over
//! local OS-user IPC (`harbor-ipc`).

pub mod cli;
pub mod format;
pub mod launch;

use std::ffi::OsString;
use std::io::Write;

use clap::Parser;
use clap::error::ErrorKind;
use harbor_ipc::{ClientError, IpcClient, IpcEndpoint, IpcError};

pub use cli::{
    AGENT_NAME_ENV, Cli, Commands, DEFAULT_LAUNCH_TIMEOUT_MS, DockerActionArg, DockerCommands,
    FileCommands, FileWriteSource, ServerCommands, TermCommands, build_command,
    build_command_with_env,
};
pub use format::{format_pretty_json, format_response};
pub use launch::DESKTOP_BIN_ENV;

/// Exit code for successful command execution.
pub const EXIT_SUCCESS: u8 = 0;
/// Exit code for general/unexpected failures (invalid args, remote errors, I/O errors).
pub const EXIT_ERROR: u8 = 1;
/// Exit code when Harbor desktop is not running at the target IPC endpoint.
pub const EXIT_NOT_RUNNING: u8 = 2;
/// Exit code when CLI control is disabled or rejected with `permission_denied`.
pub const EXIT_PERMISSION_DENIED: u8 = 3;

/// Outcome of executing a CLI invocation, suitable for tests and `main()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionOutcome {
    pub exit_code: u8,
    pub stdout: String,
    pub stderr: String,
}

/// Entry point invoked by the thin `harbor` binary in `src/main.rs`.
pub fn run() -> u8 {
    let outcome = execute(std::env::args_os());
    if !outcome.stdout.is_empty() {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(outcome.stdout.as_bytes());
        let _ = out.flush();
    }
    if !outcome.stderr.is_empty() {
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(outcome.stderr.as_bytes());
        let _ = err.flush();
    }
    outcome.exit_code
}

/// Parse arguments and execute the command synchronously using a Tokio runtime.
pub fn execute<I, T>(args: I) -> ExecutionOutcome
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    let raw_args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let json_hint = cli::has_json_flag(&raw_args);

    let parsed = match Cli::try_parse_from(&raw_args) {
        Ok(cli) => cli,
        Err(err) => {
            return match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => ExecutionOutcome {
                    exit_code: EXIT_SUCCESS,
                    stdout: err.to_string(),
                    stderr: String::new(),
                },
                _ => {
                    let msg = err.to_string();
                    let stderr = if json_hint {
                        format_error_json(&IpcError::invalid_request(msg.trim()))
                    } else {
                        msg
                    };
                    ExecutionOutcome {
                        exit_code: EXIT_ERROR,
                        stdout: String::new(),
                        stderr,
                    }
                }
            };
        }
    };

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            return error_outcome(
                EXIT_ERROR,
                IpcError::internal(format!("failed to initialize async runtime: {err}")),
                parsed.json,
            );
        }
    };

    runtime.block_on(execute_parsed(parsed))
}

/// Execute an already-parsed [`Cli`] invocation asynchronously.
pub async fn execute_parsed(cli: Cli) -> ExecutionOutcome {
    let json = cli.json;
    let custom_endpoint = cli.endpoint.is_some();

    let endpoint = match &cli.endpoint {
        Some(raw) => IpcEndpoint::from_raw(raw),
        None => IpcEndpoint::default_for_current_user(),
    };
    let endpoint = match endpoint {
        Ok(ep) => ep,
        Err(err) => {
            return error_outcome(EXIT_ERROR, IpcError::invalid_request(err.to_string()), json);
        }
    };

    let command = match build_command(cli.command) {
        Ok(cmd) => cmd,
        Err(err) => {
            return error_outcome(EXIT_ERROR, IpcError::invalid_request(err), json);
        }
    };

    let mut client = match IpcClient::connect(&endpoint).await {
        Ok(client) => client,
        Err(ClientError::NotRunning {
            endpoint: ep_label, ..
        }) if cli.launch => {
            match launch::launch_and_connect(&endpoint, custom_endpoint, cli.launch_timeout_ms)
                .await
            {
                Ok(client) => client,
                Err(ClientError::NotRunning { .. }) => {
                    return error_outcome(
                        EXIT_NOT_RUNNING,
                        IpcError::new(
                            "not_running",
                            format!(
                                "Timed out after {} ms waiting for Harbor desktop to start at {ep_label}.",
                                cli.launch_timeout_ms
                            ),
                            true,
                        ),
                        json,
                    );
                }
                Err(err) => return map_client_error(err, json),
            }
        }
        Err(err) => return map_client_error(err, json),
    };

    match client.request(command.clone()).await {
        Ok(data) => ExecutionOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: format_response(&command, &data, json),
            stderr: String::new(),
        },
        Err(err) => map_client_error(err, json),
    }
}

/// Map a [`ClientError`] to its documented exit code and actionable message.
pub fn map_client_error(err: ClientError, json: bool) -> ExecutionOutcome {
    match err {
        ClientError::NotRunning { endpoint, .. } => {
            let message = format!(
                "Harbor desktop is not running at {endpoint}. Start Harbor desktop so operations remain visually observable, or re-run with --launch."
            );
            error_outcome(
                EXIT_NOT_RUNNING,
                IpcError::new("not_running", message, false),
                json,
            )
        }
        ClientError::Remote(ipc_err) => {
            let code = if ipc_err.code == "permission_denied" {
                EXIT_PERMISSION_DENIED
            } else {
                EXIT_ERROR
            };
            error_outcome(code, ipc_err, json)
        }
        ClientError::Endpoint(err) => {
            error_outcome(EXIT_ERROR, IpcError::invalid_request(err.to_string()), json)
        }
        ClientError::FrameTooLarge { max_bytes } => {
            error_outcome(EXIT_ERROR, IpcError::frame_too_large(max_bytes), json)
        }
        ClientError::Protocol(msg) => error_outcome(
            EXIT_ERROR,
            IpcError::new("protocol_error", msg, false),
            json,
        ),
        ClientError::Serialization(err) => error_outcome(
            EXIT_ERROR,
            IpcError::new("serialization_error", err.to_string(), false),
            json,
        ),
        ClientError::Io(err) => error_outcome(
            EXIT_ERROR,
            IpcError::new("io_error", err.to_string(), true),
            json,
        ),
    }
}

fn error_outcome(exit_code: u8, error: IpcError, json: bool) -> ExecutionOutcome {
    let stderr = if json {
        format_error_json(&error)
    } else {
        format!("error [{}]: {}\n", error.code, error.message)
    };
    ExecutionOutcome {
        exit_code,
        stdout: String::new(),
        stderr,
    }
}

fn format_error_json(error: &IpcError) -> String {
    let payload = serde_json::json!({
        "ok": false,
        "error": error,
    });
    let mut out = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    out.push('\n');
    out
}
