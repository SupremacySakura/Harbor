#![forbid(unsafe_code)]

//! Cross-platform local OS-user IPC protocol, server, and client between
//! `harbor-cli` and the Harbor desktop application.
//!
//! Security invariants:
//! - Local OS-user transports only (Unix domain sockets with `0o600` mode on
//!   Unix; local-only named pipes with `reject_remote_clients(true)` on
//!   Windows). Never binds TCP or network sockets.
//! - Protocol commands and DTOs never expose passwords, private keys,
//!   passphrases, or keychain secrets.
//! - Bounded NDJSON frames (`MAX_FRAME_BYTES`) prevent unbounded allocation.
//! - [`CliControlGate`] provides an atomic master switch and kill-switch
//!   generation counter to immediately abort live connections and reject
//!   subsequent requests with `permission_denied`.

mod client;
mod control;
mod endpoint;
mod framing;
mod protocol;
mod server;

pub use client::{ClientError, IpcClient};
pub use control::CliControlGate;
pub use endpoint::{
    DEFAULT_APP_DIR, DEFAULT_SOCKET_NAME, EndpointError, IPC_ENDPOINT_ENV, IpcEndpoint,
};
pub use protocol::{
    ControlCommand, DockerActionResponse, FileEntryInfo, FileListResponse, FileReadResponse,
    FileWriteResponse, GroupSummary, IpcError, IpcRequest, IpcResponse, IpcResult, MAX_FRAME_BYTES,
    PROTOCOL_VERSION, ServerSummary, StatusResponse, TerminalInfo, TerminalReadResponse,
    TerminalWaitResponse,
};
pub use server::{IpcHandler, IpcServer, ServerError};
