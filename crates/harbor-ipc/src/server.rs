use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::control::CliControlGate;
use crate::endpoint::{EndpointError, IpcEndpoint};
use crate::framing::{ReadFrameError, WriteFrameError, read_bounded_line, write_json_line};
use crate::protocol::{
    ControlCommand, IpcError, IpcRequest, IpcResponse, MAX_FRAME_BYTES, PROTOCOL_VERSION,
};

const ABORT_NOTICE_TIMEOUT: Duration = Duration::from_millis(100);
const RESPONSE_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

enum WriteOutcome {
    Ok,
    Revoked,
    TimedOut,
    Error(WriteFrameError),
}

async fn write_json_line_cancelable<W: AsyncWrite + Unpin>(
    writer: &mut W,
    response: &IpcResponse,
    max_bytes: usize,
    kill_rx: &mut watch::Receiver<u64>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> WriteOutcome {
    if *shutdown_rx.borrow() || kill_rx.has_changed().unwrap_or(true) {
        return WriteOutcome::Revoked;
    }

    tokio::select! {
        biased;
        _ = kill_rx.changed() => WriteOutcome::Revoked,
        _ = shutdown_rx.changed() => WriteOutcome::Revoked,
        res = tokio::time::timeout(
            RESPONSE_WRITE_TIMEOUT,
            write_json_line(writer, response, max_bytes),
        ) => match res {
            Ok(Ok(())) => WriteOutcome::Ok,
            Ok(Err(err)) => WriteOutcome::Error(err),
            Err(_) => WriteOutcome::TimedOut,
        },
    }
}

/// Handler implemented by the Harbor desktop host to execute validated CLI commands.
#[async_trait]
pub trait IpcHandler: Send + Sync {
    async fn handle(&self, command: ControlCommand) -> Result<serde_json::Value, IpcError>;
}

/// Errors produced when binding or configuring [`IpcServer`].
#[derive(Debug, Error)]
pub enum ServerError {
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    #[error("IPC endpoint is already in use: {endpoint}")]
    AlreadyRunning { endpoint: String },
    #[error("failed to create IPC parent directory {path}: {source}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to bind IPC endpoint {endpoint}: {source}")]
    Bind {
        endpoint: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to restrict permissions on IPC endpoint {endpoint}: {source}")]
    Permission {
        endpoint: String,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Local OS-user NDJSON RPC server running on a Tokio task.
pub struct IpcServer {
    endpoint: IpcEndpoint,
    gate: CliControlGate,
    shutdown_tx: watch::Sender<bool>,
    accept_task: Option<JoinHandle<()>>,
    owns_socket: bool,
    cleaned_up: bool,
}

impl IpcServer {
    /// Bind the local IPC listener and spawn the background accept loop.
    pub async fn bind(
        endpoint: IpcEndpoint,
        gate: CliControlGate,
        handler: Arc<dyn IpcHandler>,
    ) -> Result<Self, ServerError> {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        #[cfg(unix)]
        let (accept_task, owns_socket) = {
            let listener = bind_unix_listener(endpoint.as_path()).await?;
            let task = tokio::spawn(run_unix_accept_loop(
                listener,
                gate.clone(),
                handler,
                shutdown_rx,
            ));
            (task, true)
        };

        #[cfg(windows)]
        let (accept_task, owns_socket) = {
            let pipe_name = endpoint.as_pipe_name().to_owned();
            let first_instance = create_named_pipe_instance(&pipe_name, true)?;
            let task = tokio::spawn(run_named_pipe_accept_loop(
                pipe_name,
                first_instance,
                gate.clone(),
                handler,
                shutdown_rx,
            ));
            (task, false)
        };

        Ok(Self {
            endpoint,
            gate,
            shutdown_tx,
            accept_task: Some(accept_task),
            owns_socket,
            cleaned_up: false,
        })
    }

    /// Return the bound endpoint.
    pub fn endpoint(&self) -> &IpcEndpoint {
        &self.endpoint
    }

    /// Return a cloneable handle to the server's [`CliControlGate`].
    pub fn gate(&self) -> &CliControlGate {
        &self.gate
    }

    /// Gracefully stop accepting new clients, notify active clients, and clean up the socket file.
    pub async fn shutdown(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.accept_task.take() {
            let _ = task.await;
        }
        self.cleanup_socket();
    }

    fn cleanup_socket(&mut self) {
        if self.cleaned_up {
            return;
        }
        self.cleaned_up = true;

        #[cfg(unix)]
        if self.owns_socket {
            let path = self.endpoint.as_path();
            if let Ok(metadata) = std::fs::symlink_metadata(path) {
                use std::os::unix::fs::FileTypeExt;
                if metadata.file_type().is_socket() {
                    let _ = std::fs::remove_file(path);
                }
            }
        }

        #[cfg(windows)]
        let _ = self.owns_socket;
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.accept_task.take() {
            task.abort();
        }
        self.cleanup_socket();
    }
}

#[cfg(unix)]
async fn bind_unix_listener(
    path: &std::path::Path,
) -> Result<tokio::net::UnixListener, ServerError> {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};

    let endpoint_label = path.display().to_string();

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent).map_err(|source| ServerError::CreateDir {
            path: parent.to_path_buf(),
            source,
        })?;
        // Best-effort restrict newly created app IPC directory to owner only.
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700)).map_err(
            |source| ServerError::Permission {
                endpoint: parent.display().to_string(),
                source,
            },
        )?;
    }

    // Safely handle an existing path: only unlink a stale Unix domain socket.
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_socket() {
                return Err(ServerError::Bind {
                    endpoint: endpoint_label,
                    source: std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "existing path is not a Unix domain socket",
                    ),
                });
            }

            match tokio::net::UnixStream::connect(path).await {
                Ok(_active_stream) => {
                    return Err(ServerError::AlreadyRunning {
                        endpoint: endpoint_label,
                    });
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                    ) =>
                {
                    match std::fs::remove_file(path) {
                        Ok(()) => {}
                        Err(rm_err) if rm_err.kind() == std::io::ErrorKind::NotFound => {}
                        Err(rm_err) => {
                            return Err(ServerError::Bind {
                                endpoint: endpoint_label,
                                source: rm_err,
                            });
                        }
                    }
                }
                Err(source) => {
                    return Err(ServerError::Bind {
                        endpoint: endpoint_label,
                        source,
                    });
                }
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(ServerError::Bind {
                endpoint: endpoint_label,
                source,
            });
        }
    }

    let listener = tokio::net::UnixListener::bind(path).map_err(|source| ServerError::Bind {
        endpoint: endpoint_label.clone(),
        source,
    })?;

    if let Err(source) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        let _ = std::fs::remove_file(path);
        return Err(ServerError::Permission {
            endpoint: endpoint_label,
            source,
        });
    }

    Ok(listener)
}

#[cfg(unix)]
async fn run_unix_accept_loop(
    listener: tokio::net::UnixListener,
    gate: CliControlGate,
    handler: Arc<dyn IpcHandler>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        tokio::select! {
            biased;
            _ = shutdown_rx.changed() => break,
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _addr)) => {
                        let kill_rx = gate.subscribe_kill();
                        let client_gate = gate.clone();
                        let client_handler = Arc::clone(&handler);
                        let client_shutdown = shutdown_rx.clone();
                        tokio::spawn(handle_connection(
                            stream,
                            client_gate,
                            client_handler,
                            kill_rx,
                            client_shutdown,
                        ));
                    }
                    Err(err) if matches!(err.kind(), std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock) => {
                        continue;
                    }
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn create_named_pipe_instance(
    pipe_name: &str,
    first_instance: bool,
) -> Result<tokio::net::windows::named_pipe::NamedPipeServer, ServerError> {
    use tokio::net::windows::named_pipe::ServerOptions;

    ServerOptions::new()
        .first_pipe_instance(first_instance)
        .reject_remote_clients(true)
        .create(pipe_name)
        .map_err(|source| {
            if first_instance && source.kind() == std::io::ErrorKind::PermissionDenied {
                ServerError::AlreadyRunning {
                    endpoint: pipe_name.to_owned(),
                }
            } else {
                ServerError::Bind {
                    endpoint: pipe_name.to_owned(),
                    source,
                }
            }
        })
}

#[cfg(windows)]
async fn run_named_pipe_accept_loop(
    pipe_name: String,
    mut current: tokio::net::windows::named_pipe::NamedPipeServer,
    gate: CliControlGate,
    handler: Arc<dyn IpcHandler>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        tokio::select! {
            biased;
            _ = shutdown_rx.changed() => break,
            connected = current.connect() => {
                match connected {
                    Ok(()) => {
                        let next = match create_named_pipe_instance(&pipe_name, false) {
                            Ok(instance) => instance,
                            Err(_) => break,
                        };
                        let connected_stream = std::mem::replace(&mut current, next);
                        let kill_rx = gate.subscribe_kill();
                        let client_gate = gate.clone();
                        let client_handler = Arc::clone(&handler);
                        let client_shutdown = shutdown_rx.clone();
                        tokio::spawn(handle_connection(
                            connected_stream,
                            client_gate,
                            client_handler,
                            kill_rx,
                            client_shutdown,
                        ));
                    }
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                }
            }
        }
    }
}

async fn handle_connection<S>(
    stream: S,
    gate: CliControlGate,
    handler: Arc<dyn IpcHandler>,
    mut kill_rx: watch::Receiver<u64>,
    mut shutdown_rx: watch::Receiver<bool>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let _active_guard = gate.register_client();
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    let mut line_buf = Vec::new();

    loop {
        if *shutdown_rx.borrow() || kill_rx.has_changed().unwrap_or(true) {
            break;
        }

        let bytes_read = tokio::select! {
            biased;
            _ = kill_rx.changed() => break,
            _ = shutdown_rx.changed() => break,
            res = read_bounded_line(&mut reader, &mut line_buf, MAX_FRAME_BYTES) => res,
        };

        let len = match bytes_read {
            Ok(0) => break,
            Ok(n) => n,
            Err(ReadFrameError::TooLarge { max_bytes }) => {
                let resp = IpcResponse::err("", IpcError::frame_too_large(max_bytes));
                let _ = tokio::time::timeout(
                    ABORT_NOTICE_TIMEOUT,
                    write_json_line(&mut write_half, &resp, MAX_FRAME_BYTES),
                )
                .await;
                break;
            }
            Err(ReadFrameError::Io(_)) => break,
        };

        let line = &line_buf[..len];
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }

        let request: IpcRequest = match serde_json::from_slice(line) {
            Ok(req) => req,
            Err(err) => {
                let resp = IpcResponse::err("", IpcError::invalid_request(err.to_string()));
                if !matches!(
                    write_json_line_cancelable(
                        &mut write_half,
                        &resp,
                        MAX_FRAME_BYTES,
                        &mut kill_rx,
                        &mut shutdown_rx,
                    )
                    .await,
                    WriteOutcome::Ok
                ) {
                    break;
                }
                continue;
            }
        };

        let request_id = request.id;

        if request.version != PROTOCOL_VERSION {
            let resp = IpcResponse::err(request_id, IpcError::unsupported_version(request.version));
            if !matches!(
                write_json_line_cancelable(
                    &mut write_half,
                    &resp,
                    MAX_FRAME_BYTES,
                    &mut kill_rx,
                    &mut shutdown_rx,
                )
                .await,
                WriteOutcome::Ok
            ) {
                break;
            }
            continue;
        }

        if !gate.is_enabled() {
            let resp = IpcResponse::err(
                request_id,
                IpcError::permission_denied("CLI access is disabled in Harbor"),
            );
            let _ = tokio::time::timeout(
                ABORT_NOTICE_TIMEOUT,
                write_json_line(&mut write_half, &resp, MAX_FRAME_BYTES),
            )
            .await;
            break;
        }

        let handler_result = tokio::select! {
            biased;
            _ = kill_rx.changed() => {
                let resp = IpcResponse::err(
                    request_id,
                    IpcError::permission_denied("CLI access was terminated by kill switch"),
                );
                let _ = tokio::time::timeout(
                    ABORT_NOTICE_TIMEOUT,
                    write_json_line(&mut write_half, &resp, MAX_FRAME_BYTES),
                )
                .await;
                break;
            }
            _ = shutdown_rx.changed() => {
                let resp = IpcResponse::err(
                    request_id,
                    IpcError::new(
                        "server_shutting_down",
                        "Harbor desktop IPC server is shutting down",
                        true,
                    ),
                );
                let _ = tokio::time::timeout(
                    ABORT_NOTICE_TIMEOUT,
                    write_json_line(&mut write_half, &resp, MAX_FRAME_BYTES),
                )
                .await;
                break;
            }
            res = handler.handle(request.command) => res,
        };

        // Ensure a kill switch triggered concurrently with handler completion never returns stale success.
        if kill_rx.has_changed().unwrap_or(true) {
            let resp = IpcResponse::err(
                request_id,
                IpcError::permission_denied("CLI access was terminated by kill switch"),
            );
            let _ = tokio::time::timeout(
                ABORT_NOTICE_TIMEOUT,
                write_json_line(&mut write_half, &resp, MAX_FRAME_BYTES),
            )
            .await;
            break;
        }

        let response = match handler_result {
            Ok(data) => IpcResponse::ok(request_id.clone(), data),
            Err(error) => IpcResponse::err(request_id.clone(), error),
        };

        match write_json_line_cancelable(
            &mut write_half,
            &response,
            MAX_FRAME_BYTES,
            &mut kill_rx,
            &mut shutdown_rx,
        )
        .await
        {
            WriteOutcome::Ok => {}
            WriteOutcome::Revoked | WriteOutcome::TimedOut => break,
            WriteOutcome::Error(WriteFrameError::TooLarge { max_bytes }) => {
                let err_resp = IpcResponse::err(request_id, IpcError::frame_too_large(max_bytes));
                if !matches!(
                    write_json_line_cancelable(
                        &mut write_half,
                        &err_resp,
                        MAX_FRAME_BYTES,
                        &mut kill_rx,
                        &mut shutdown_rx,
                    )
                    .await,
                    WriteOutcome::Ok
                ) {
                    break;
                }
            }
            WriteOutcome::Error(WriteFrameError::Serialize(err)) => {
                let err_resp = IpcResponse::err(request_id, IpcError::internal(err.to_string()));
                if !matches!(
                    write_json_line_cancelable(
                        &mut write_half,
                        &err_resp,
                        MAX_FRAME_BYTES,
                        &mut kill_rx,
                        &mut shutdown_rx,
                    )
                    .await,
                    WriteOutcome::Ok
                ) {
                    break;
                }
            }
            WriteOutcome::Error(WriteFrameError::Io(_)) => break,
        }
    }
}
