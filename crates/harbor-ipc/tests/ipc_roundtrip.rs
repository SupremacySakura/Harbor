#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use harbor_ipc::{
    CliControlGate, ClientError, ControlCommand, IpcClient, IpcEndpoint, IpcError, IpcHandler,
    IpcResponse, IpcResult, IpcServer, MAX_FRAME_BYTES, PROTOCOL_VERSION, ServerError,
    StatusResponse,
};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::Notify;

struct TestHandler {
    started: Arc<Notify>,
    aborted: Arc<AtomicBool>,
    gate: CliControlGate,
    endpoint_label: String,
}

struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[async_trait]
impl IpcHandler for TestHandler {
    async fn handle(&self, command: ControlCommand) -> Result<serde_json::Value, IpcError> {
        match command {
            ControlCommand::Status => {
                let status = StatusResponse {
                    app_version: "0.1.0".to_owned(),
                    protocol_version: PROTOCOL_VERSION,
                    cli_enabled: self.gate.is_enabled(),
                    endpoint: self.endpoint_label.clone(),
                    active_clients: self.gate.active_client_count(),
                    connected_servers: 1,
                    open_terminals: 2,
                };
                Ok(serde_json::to_value(status).unwrap())
            }
            ControlCommand::ServerConnect { server } if server == "missing" => {
                Err(IpcError::new("not_found", "server not found", false))
            }
            ControlCommand::TerminalWait { .. } => {
                let _drop_guard = DropFlag(Arc::clone(&self.aborted));
                self.started.notify_waiters();
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(serde_json::json!({ "done": true }))
            }
            other => Ok(serde_json::json!({ "handled": other.name() })),
        }
    }
}

fn temp_endpoint() -> (TempDir, IpcEndpoint) {
    let dir = TempDir::new().unwrap();
    let endpoint = IpcEndpoint::unix_socket(dir.path().join("nested").join("harbor.sock"));
    (dir, endpoint)
}

async fn start_server(
    endpoint: IpcEndpoint,
    initial_enabled: bool,
) -> (IpcServer, CliControlGate, Arc<Notify>, Arc<AtomicBool>) {
    let gate = CliControlGate::new(initial_enabled);
    let started = Arc::new(Notify::new());
    let aborted = Arc::new(AtomicBool::new(false));
    let handler = Arc::new(TestHandler {
        started: Arc::clone(&started),
        aborted: Arc::clone(&aborted),
        gate: gate.clone(),
        endpoint_label: endpoint.display_label(),
    });
    let server = IpcServer::bind(endpoint, gate.clone(), handler)
        .await
        .unwrap();
    (server, gate, started, aborted)
}

#[tokio::test]
async fn roundtrip_unix_socket_and_permissions() {
    let (_dir, endpoint) = temp_endpoint();
    let (server, _gate, _started, _aborted) = start_server(endpoint.clone(), true).await;

    // Socket file mode must be owner-only 0o600.
    let mode = std::fs::metadata(endpoint.as_path())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);

    // Parent directory created by server must be owner-only 0o700.
    let parent_mode = std::fs::metadata(endpoint.as_path().parent().unwrap())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(parent_mode, 0o700);

    let mut client = IpcClient::connect(&endpoint).await.unwrap();
    let status: StatusResponse = client.request_typed(ControlCommand::Status).await.unwrap();
    assert_eq!(status.protocol_version, PROTOCOL_VERSION);
    assert!(status.cli_enabled);
    assert_eq!(status.connected_servers, 1);
    assert_eq!(status.open_terminals, 2);
    assert_eq!(status.active_clients, 1);

    let err = client
        .request(ControlCommand::ServerConnect {
            server: "missing".to_owned(),
        })
        .await
        .unwrap_err();
    match err {
        ClientError::Remote(ipc_err) => {
            assert_eq!(ipc_err.code, "not_found");
            assert!(!ipc_err.retryable);
        }
        other => panic!("expected ClientError::Remote, got {other:?}"),
    }

    let ok = client
        .request(ControlCommand::DockerList {
            server: "prod".to_owned(),
        })
        .await
        .unwrap();
    assert_eq!(ok["handled"], "docker_list");

    drop(client);
    server.shutdown().await;
    assert!(!endpoint.as_path().exists());
}

#[tokio::test]
async fn master_switch_disable_revokes_active_clients_and_inflight_until_reenabled() {
    let (_dir, endpoint) = temp_endpoint();
    let (server, gate, started, aborted) = start_server(endpoint.clone(), true).await;

    // Open two clients: one stays idle, the other executes a long-running TerminalWait.
    let mut idle_client = IpcClient::connect(&endpoint).await.unwrap();
    assert!(idle_client.request(ControlCommand::Status).await.is_ok());

    let mut inflight_client = IpcClient::connect(&endpoint).await.unwrap();
    let inflight_task = tokio::spawn(async move {
        inflight_client
            .request(ControlCommand::TerminalWait {
                session_id: "sess-master-switch".to_owned(),
                pattern: Some("READY".to_owned()),
                idle_ms: None,
                timeout_ms: Some(30_000),
            })
            .await
    });

    tokio::time::timeout(Duration::from_secs(2), started.notified())
        .await
        .expect("in-flight handler did not start");
    assert_eq!(gate.active_client_count(), 2);

    // Turning off the master switch must immediately revoke both connections and cancel the handler.
    gate.set_enabled(false);
    assert!(!gate.is_enabled());
    assert!(gate.kill_generation() >= 1);

    let inflight_res = tokio::time::timeout(Duration::from_secs(2), inflight_task)
        .await
        .expect("in-flight request was not cancelled by set_enabled(false)")
        .unwrap();
    match inflight_res {
        Err(ClientError::Remote(ipc_err)) => assert_eq!(ipc_err.code, "permission_denied"),
        other => panic!("expected permission_denied from set_enabled(false), got {other:?}"),
    }
    assert!(
        aborted.load(Ordering::Acquire),
        "in-flight handler future was not dropped"
    );

    // Both the idle client and the in-flight client tasks must terminate promptly so active_clients hits 0.
    tokio::time::timeout(Duration::from_secs(2), async {
        while gate.active_client_count() != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("active_clients did not drop to 0 after set_enabled(false)");

    // Old idle connection is dead and cannot be reused even after re-enabling.
    let stale_err = idle_client.request(ControlCommand::Status).await;
    assert!(stale_err.is_err(), "revoked idle client must not succeed");

    // Subsequent new connections are rejected with permission_denied while disabled.
    let mut blocked_client = IpcClient::connect(&endpoint).await.unwrap();
    let err = blocked_client
        .request(ControlCommand::Status)
        .await
        .unwrap_err();
    match err {
        ClientError::Remote(ipc_err) => assert_eq!(ipc_err.code, "permission_denied"),
        other => panic!("expected permission_denied while disabled, got {other:?}"),
    }
    drop(blocked_client);

    // Old idle client still fails even after re-enabling; a brand-new client is required.
    gate.set_enabled(true);
    assert!(
        idle_client.request(ControlCommand::Status).await.is_err(),
        "previously revoked connection must not revive after set_enabled(true)"
    );

    let mut fresh_client = IpcClient::connect(&endpoint).await.unwrap();
    let status: StatusResponse = fresh_client
        .request_typed(ControlCommand::Status)
        .await
        .unwrap();
    assert!(status.cli_enabled);

    drop(fresh_client);
    server.shutdown().await;
}

#[tokio::test]
async fn kill_switch_aborts_inflight_request_and_blocks_subsequent() {
    let (_dir, endpoint) = temp_endpoint();
    let (server, gate, started, aborted) = start_server(endpoint.clone(), true).await;

    let mut client = IpcClient::connect(&endpoint).await.unwrap();
    let request_task = tokio::spawn(async move {
        client
            .request(ControlCommand::TerminalWait {
                session_id: "sess-1".to_owned(),
                pattern: Some("READY".to_owned()),
                idle_ms: None,
                timeout_ms: Some(30_000),
            })
            .await
    });

    // Wait until the handler is actively executing the long-running command.
    tokio::time::timeout(Duration::from_secs(2), started.notified())
        .await
        .expect("handler did not start");

    assert_eq!(gate.active_client_count(), 1);
    let new_gen = gate.trigger_kill_switch();
    assert_eq!(new_gen, 1);
    assert!(!gate.is_enabled());

    let result = tokio::time::timeout(Duration::from_secs(2), request_task)
        .await
        .expect("in-flight request was not aborted")
        .unwrap();

    match result {
        Err(ClientError::Remote(ipc_err)) => assert_eq!(ipc_err.code, "permission_denied"),
        other => panic!("expected permission_denied from kill switch, got {other:?}"),
    }
    assert!(
        aborted.load(Ordering::Acquire),
        "handler future was not dropped"
    );

    // Subsequent connection receives permission_denied.
    let mut next_client = IpcClient::connect(&endpoint).await.unwrap();
    let err = next_client
        .request(ControlCommand::Status)
        .await
        .unwrap_err();
    match err {
        ClientError::Remote(ipc_err) => assert_eq!(ipc_err.code, "permission_denied"),
        other => panic!("expected permission_denied after kill switch, got {other:?}"),
    }

    // Active client count drops back down when clients disconnect.
    drop(next_client);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(gate.active_client_count(), 0);

    server.shutdown().await;
}

#[tokio::test]
async fn oversized_frame_is_rejected() {
    let (_dir, endpoint) = temp_endpoint();
    let (server, _gate, _started, _aborted) = start_server(endpoint.clone(), true).await;

    let mut stream = UnixStream::connect(endpoint.as_path()).await.unwrap();
    let huge = vec![b'a'; MAX_FRAME_BYTES + 128];
    let _ = stream.write_all(&huge).await;
    let _ = stream.write_all(b"\n").await;
    let _ = stream.flush().await;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let n = tokio::time::timeout(Duration::from_secs(2), reader.read_line(&mut line))
        .await
        .expect("server did not respond to oversized frame")
        .unwrap();
    assert!(n > 0);

    let resp: IpcResponse = serde_json::from_str(&line).unwrap();
    match resp.result {
        IpcResult::Err { error } => assert_eq!(error.code, "frame_too_large"),
        other => panic!("expected frame_too_large error, got {other:?}"),
    }

    server.shutdown().await;
}

#[tokio::test]
async fn version_mismatch_and_malformed_json_return_errors() {
    let (_dir, endpoint) = temp_endpoint();
    let (server, _gate, _started, _aborted) = start_server(endpoint.clone(), true).await;

    let stream = UnixStream::connect(endpoint.as_path()).await.unwrap();
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);

    // Malformed JSON
    write_half.write_all(b"{not-json}\n").await.unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let resp: IpcResponse = serde_json::from_str(&line).unwrap();
    match resp.result {
        IpcResult::Err { error } => assert_eq!(error.code, "invalid_request"),
        other => panic!("expected invalid_request, got {other:?}"),
    }

    // Wrong protocol version
    write_half
        .write_all(br#"{"version":99,"id":"v-bad","command":{"type":"status"}}"#)
        .await
        .unwrap();
    write_half.write_all(b"\n").await.unwrap();
    line.clear();
    reader.read_line(&mut line).await.unwrap();
    let resp: IpcResponse = serde_json::from_str(&line).unwrap();
    assert_eq!(resp.id, "v-bad");
    match resp.result {
        IpcResult::Err { error } => assert_eq!(error.code, "unsupported_version"),
        other => panic!("expected unsupported_version, got {other:?}"),
    }

    // Connection remains usable for valid requests afterwards.
    write_half
        .write_all(br#"{"version":1,"id":"ok-1","command":{"type":"status"}}"#)
        .await
        .unwrap();
    write_half.write_all(b"\n").await.unwrap();
    line.clear();
    reader.read_line(&mut line).await.unwrap();
    let resp: IpcResponse = serde_json::from_str(&line).unwrap();
    assert_eq!(resp.id, "ok-1");
    assert!(matches!(resp.result, IpcResult::Ok { .. }));

    server.shutdown().await;
}

#[tokio::test]
async fn not_running_and_stale_socket_handling() {
    let (dir, endpoint) = temp_endpoint();
    let err = match IpcClient::connect(&endpoint).await {
        Ok(_) => panic!("expected NotRunning error"),
        Err(err) => err,
    };
    assert!(matches!(err, ClientError::NotRunning { .. }));

    // Create a stale socket by binding a std UnixListener and dropping it (leaving file behind).
    std::fs::create_dir_all(endpoint.as_path().parent().unwrap()).unwrap();
    {
        let _listener = std::os::unix::net::UnixListener::bind(endpoint.as_path()).unwrap();
    }
    assert!(endpoint.as_path().exists());

    // Client reports NotRunning on stale socket.
    let err = match IpcClient::connect(&endpoint).await {
        Ok(_) => panic!("expected NotRunning error on stale socket"),
        Err(err) => err,
    };
    assert!(matches!(err, ClientError::NotRunning { .. }));

    // Server cleans up stale socket and binds cleanly.
    let (server, _gate, _started, _aborted) = start_server(endpoint.clone(), true).await;

    // A second server binding to the live socket fails with AlreadyRunning.
    let gate2 = CliControlGate::new(true);
    let handler2 = Arc::new(TestHandler {
        started: Arc::new(Notify::new()),
        aborted: Arc::new(AtomicBool::new(false)),
        gate: gate2.clone(),
        endpoint_label: endpoint.display_label(),
    });
    let bind_err = match IpcServer::bind(endpoint.clone(), gate2, handler2).await {
        Ok(_) => panic!("expected AlreadyRunning error"),
        Err(err) => err,
    };
    assert!(matches!(bind_err, ServerError::AlreadyRunning { .. }));

    // Dropping server cleans up socket file.
    drop(server);
    assert!(!endpoint.as_path().exists());

    // Server refuses to overwrite a regular non-socket file.
    let regular_file = dir.path().join("not-a-socket");
    std::fs::write(&regular_file, b"keep-me").unwrap();
    let regular_ep = IpcEndpoint::unix_socket(&regular_file);
    let gate3 = CliControlGate::new(true);
    let handler3 = Arc::new(TestHandler {
        started: Arc::new(Notify::new()),
        aborted: Arc::new(AtomicBool::new(false)),
        gate: gate3.clone(),
        endpoint_label: regular_ep.display_label(),
    });
    let err = match IpcServer::bind(regular_ep, gate3, handler3).await {
        Ok(_) => panic!("expected Bind error for regular file"),
        Err(err) => err,
    };
    assert!(matches!(err, ServerError::Bind { .. }));
    assert_eq!(std::fs::read(&regular_file).unwrap(), b"keep-me");
}
