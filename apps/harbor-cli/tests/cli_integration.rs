#![forbid(unsafe_code)]

#[cfg(unix)]
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use async_trait::async_trait;
use clap::Parser;
use harbor_cli::{Cli, EXIT_ERROR, build_command_with_env, execute, format_response};
#[cfg(unix)]
use harbor_cli::{EXIT_NOT_RUNNING, EXIT_PERMISSION_DENIED, EXIT_SUCCESS};
use harbor_ipc::ControlCommand;
#[cfg(unix)]
use harbor_ipc::{
    CliControlGate, DockerActionResponse, FileEntryInfo, FileListResponse, FileReadResponse,
    FileWriteResponse, GroupSummary, IpcEndpoint, IpcError, IpcHandler, IpcServer,
    PROTOCOL_VERSION, ServerSummary, StatusResponse, TerminalInfo, TerminalReadResponse,
    TerminalWaitResponse,
};
use serde_json::{Value, json};
#[cfg(unix)]
use tempfile::TempDir;

#[cfg(unix)]
#[derive(Default)]
struct RecordingHandler {
    recorded: Mutex<Vec<ControlCommand>>,
    delay: Option<Duration>,
}

#[cfg(unix)]
impl RecordingHandler {
    fn new() -> Self {
        Self::default()
    }

    fn with_delay(delay: Duration) -> Self {
        Self {
            recorded: Mutex::new(Vec::new()),
            delay: Some(delay),
        }
    }

    fn commands(&self) -> Vec<ControlCommand> {
        self.recorded.lock().unwrap().clone()
    }
}

#[cfg(unix)]
#[async_trait]
impl IpcHandler for RecordingHandler {
    async fn handle(&self, command: ControlCommand) -> Result<Value, IpcError> {
        self.recorded.lock().unwrap().push(command.clone());

        if let Some(delay) = self.delay {
            tokio::time::sleep(delay).await;
        }

        let value = match command {
            ControlCommand::Status => serde_json::to_value(StatusResponse {
                app_version: "0.2.0".into(),
                protocol_version: PROTOCOL_VERSION,
                cli_enabled: true,
                endpoint: "/tmp/harbor.sock".into(),
                active_clients: 1,
                connected_servers: 2,
                open_terminals: 3,
            })
            .unwrap(),
            ControlCommand::ServerList => serde_json::to_value(vec![ServerSummary {
                id: "srv-1".into(),
                name: "prod-web".into(),
                host: "10.0.0.10".into(),
                port: 22,
                user: "ubuntu".into(),
                auth_type: "ssh_key".into(),
                connected: true,
                group_id: Some("grp-prod".into()),
                favorite: true,
                has_credential: true,
            }])
            .unwrap(),
            ControlCommand::ServerAdd {
                name,
                host,
                port,
                user,
                auth_type,
                group,
                favorite,
            } => serde_json::to_value(ServerSummary {
                id: "srv-new".into(),
                name,
                host,
                port: port as u16,
                user,
                auth_type,
                connected: false,
                group_id: group,
                favorite,
                has_credential: false,
            })
            .unwrap(),
            ControlCommand::ServerUpdate {
                server,
                name,
                host,
                port,
                user,
                auth_type,
                group,
                clear_group,
                favorite,
            } => serde_json::to_value(ServerSummary {
                id: server,
                name: name.unwrap_or_else(|| "prod-web".into()),
                host: host.unwrap_or_else(|| "10.0.0.10".into()),
                port: port.unwrap_or(22) as u16,
                user: user.unwrap_or_else(|| "ubuntu".into()),
                auth_type: auth_type.unwrap_or_else(|| "key".into()),
                connected: false,
                group_id: if clear_group { None } else { group },
                favorite: favorite.unwrap_or(false),
                has_credential: false,
            })
            .unwrap(),
            ControlCommand::ServerDelete { server } => json!({
                "deleted": true,
                "serverId": server,
                "name": "prod-web",
                "warning": null,
            }),
            ControlCommand::ServerConnect { server } => serde_json::to_value(ServerSummary {
                id: server.clone(),
                name: "prod-web".into(),
                host: "10.0.0.10".into(),
                port: 22,
                user: "ubuntu".into(),
                auth_type: "ssh_key".into(),
                connected: true,
                group_id: None,
                favorite: false,
                has_credential: true,
            })
            .unwrap(),
            ControlCommand::ServerDisconnect { server } => serde_json::to_value(ServerSummary {
                id: server,
                name: "prod-web".into(),
                host: "10.0.0.10".into(),
                port: 22,
                user: "ubuntu".into(),
                auth_type: "ssh_key".into(),
                connected: false,
                group_id: None,
                favorite: false,
                has_credential: true,
            })
            .unwrap(),
            ControlCommand::GroupList => serde_json::to_value(vec![GroupSummary {
                id: "grp-prod".into(),
                name: "Production".into(),
                sort_order: 10,
            }])
            .unwrap(),
            ControlCommand::GroupAdd { name, sort_order } => serde_json::to_value(GroupSummary {
                id: "grp-new".into(),
                name,
                sort_order,
            })
            .unwrap(),
            ControlCommand::GroupDelete { group } => json!({
                "deleted": true,
                "groupId": group,
                "name": "Production",
            }),
            ControlCommand::TerminalList { .. } => serde_json::to_value(vec![TerminalInfo {
                session_id: "term-1".into(),
                server_id: "srv-1".into(),
                server_name: "prod-web".into(),
                title: "deploy".into(),
                is_agent: true,
                agent_name: Some("codex".into()),
                cols: 120,
                rows: 40,
                focused: true,
                closed: false,
            }])
            .unwrap(),
            ControlCommand::TerminalOpen {
                server,
                title,
                is_agent,
                agent_name,
                focus,
                cols,
                rows,
                ..
            } => serde_json::to_value(TerminalInfo {
                session_id: "term-99".into(),
                server_id: server.clone(),
                server_name: server,
                title: title.unwrap_or_else(|| "shell".into()),
                is_agent,
                agent_name,
                cols: cols.unwrap_or(120),
                rows: rows.unwrap_or(36),
                focused: focus,
                closed: false,
            })
            .unwrap(),
            ControlCommand::TerminalSend { .. } => json!({ "ok": true }),
            ControlCommand::TerminalRead { session_id, .. } => {
                serde_json::to_value(TerminalReadResponse {
                    session_id,
                    content: "line 1\nline 2".into(),
                    lines: 2,
                    truncated: false,
                })
                .unwrap()
            }
            ControlCommand::TerminalWait { session_id, .. } => {
                serde_json::to_value(TerminalWaitResponse {
                    session_id,
                    matched: true,
                    timed_out: false,
                    idle_reached: false,
                    closed: false,
                    output: "READY".into(),
                    elapsed_ms: 42,
                })
                .unwrap()
            }
            ControlCommand::TerminalClose { .. } => json!({ "ok": true }),
            ControlCommand::TerminalFocus { .. } => json!({ "ok": true }),
            ControlCommand::FileList { server, path } => serde_json::to_value(FileListResponse {
                server_id: server,
                path: path.clone(),
                entries: vec![FileEntryInfo {
                    name: "nginx.conf".into(),
                    path: format!("{path}/nginx.conf"),
                    kind: "file".into(),
                    size: 2048,
                    mode: Some("0644".into()),
                    modified_at: Some(1_700_000_000),
                }],
            })
            .unwrap(),
            ControlCommand::FileRead { server, path } => serde_json::to_value(FileReadResponse {
                server_id: server,
                path,
                content: "worker_processes auto;".into(),
                sha256: "deadbeef".into(),
                size: 22,
            })
            .unwrap(),
            ControlCommand::FileWrite {
                server,
                path,
                content,
                ..
            } => serde_json::to_value(FileWriteResponse {
                server_id: server,
                path,
                sha256: "cafebabe".into(),
                bytes_written: content.len() as u64,
            })
            .unwrap(),
            ControlCommand::MonitorSnapshot { .. } => json!({
                "timestamp": "2026-12-26T15:00:00Z",
                "cpuPercent": 23.4,
                "memory": {
                    "totalBytes": 17_179_869_184u64,
                    "usedBytes": 8_589_934_592u64,
                    "availableBytes": 8_589_934_592u64
                },
                "disk": {
                    "filesystem": "/dev/sda1",
                    "totalBytes": 107_374_182_400u64,
                    "usedBytes": 21_474_836_480u64,
                    "availableBytes": 85_899_345_920u64,
                    "mountPoint": "/"
                },
                "load": { "one": 0.42, "five": 0.38, "fifteen": 0.31 },
                "uptimeSeconds": 90_061u64,
                "topProcesses": [
                    {
                        "pid": 1024,
                        "user": "www-data",
                        "name": "nginx",
                        "cpuPercent": 4.2,
                        "memoryPercent": 1.1
                    }
                ],
                "unavailable": []
            }),
            ControlCommand::DockerList { .. } => json!({
                "containers": [
                    {
                        "id": "abcdef1234567890",
                        "names": ["/api"],
                        "image": "ghcr.io/harbor/api:latest",
                        "state": "running",
                        "status": "Up 3 hours",
                        "ports": ["0.0.0.0:8080->8080/tcp"],
                        "startedAt": "2026-12-26T12:00:00Z"
                    }
                ],
                "startedAtWarning": null
            }),
            ControlCommand::DockerLogs {
                container, tail, ..
            } => json!({
                "containerId": container,
                "tail": tail.unwrap_or(100),
                "stdout": "server listening on :8080\n",
                "stderr": "deprecated flag ignored\n"
            }),
            ControlCommand::DockerAction {
                server,
                container,
                action,
            } => serde_json::to_value(DockerActionResponse {
                server_id: server,
                container,
                action,
                status: "completed".into(),
            })
            .unwrap(),
        };

        Ok(value)
    }
}

fn parse_and_build(args: &[&str], env_agent: Option<&str>) -> ControlCommand {
    let cli = Cli::try_parse_from(args).expect("args should parse");
    build_command_with_env(cli.command, env_agent.map(str::to_owned)).expect("command should build")
}

#[test]
fn clap_parses_all_subcommands_and_global_flags() {
    assert_eq!(
        parse_and_build(&["harbor", "status"], None),
        ControlCommand::Status
    );
    assert_eq!(
        parse_and_build(&["harbor", "server", "list"], None),
        ControlCommand::ServerList
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor", "server", "add", "--name", "edge-1", "--host", "10.0.0.2", "--user",
                "deploy",
            ],
            None,
        ),
        ControlCommand::ServerAdd {
            name: "edge-1".into(),
            host: "10.0.0.2".into(),
            port: 22,
            user: "deploy".into(),
            auth_type: "key".into(),
            group: None,
            favorite: false,
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor",
                "server",
                "add",
                "--name",
                "db-1",
                "--host",
                "10.0.0.3",
                "--port",
                "2222",
                "--user",
                "admin",
                "--auth-type",
                "password",
                "--group",
                "Production",
                "--favorite",
            ],
            None,
        ),
        ControlCommand::ServerAdd {
            name: "db-1".into(),
            host: "10.0.0.3".into(),
            port: 2222,
            user: "admin".into(),
            auth_type: "password".into(),
            group: Some("Production".into()),
            favorite: true,
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor",
                "server",
                "update",
                "db-1",
                "--name",
                "db-primary",
                "--host",
                "10.0.0.4",
                "--port",
                "22",
                "--user",
                "ops",
                "--auth-type",
                "key",
                "--group",
                "Core",
                "--favorite",
                "true",
            ],
            None,
        ),
        ControlCommand::ServerUpdate {
            server: "db-1".into(),
            name: Some("db-primary".into()),
            host: Some("10.0.0.4".into()),
            port: Some(22),
            user: Some("ops".into()),
            auth_type: Some("key".into()),
            group: Some("Core".into()),
            clear_group: false,
            favorite: Some(true),
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor",
                "server",
                "update",
                "db-1",
                "--clear-group",
                "--favorite",
                "false",
            ],
            None,
        ),
        ControlCommand::ServerUpdate {
            server: "db-1".into(),
            name: None,
            host: None,
            port: None,
            user: None,
            auth_type: None,
            group: None,
            clear_group: true,
            favorite: Some(false),
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "server", "delete", "db-1"], None),
        ControlCommand::ServerDelete {
            server: "db-1".into()
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "group", "list"], None),
        ControlCommand::GroupList
    );
    assert_eq!(
        parse_and_build(&["harbor", "group", "add", "Production"], None),
        ControlCommand::GroupAdd {
            name: "Production".into(),
            sort_order: 0,
        }
    );
    assert_eq!(
        parse_and_build(
            &["harbor", "group", "add", "Staging", "--sort-order", "20"],
            None,
        ),
        ControlCommand::GroupAdd {
            name: "Staging".into(),
            sort_order: 20,
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "group", "delete", "Staging"], None),
        ControlCommand::GroupDelete {
            group: "Staging".into()
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "server", "connect", "prod-1"], None),
        ControlCommand::ServerConnect {
            server: "prod-1".into()
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "server", "disconnect", "prod-1"], None),
        ControlCommand::ServerDisconnect {
            server: "prod-1".into()
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "term", "list"], None),
        ControlCommand::TerminalList { server: None }
    );
    assert_eq!(
        parse_and_build(&["harbor", "term", "list", "--server", "prod-1"], None),
        ControlCommand::TerminalList {
            server: Some("prod-1".into())
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "term", "open", "prod-1"], Some("codex")),
        ControlCommand::TerminalOpen {
            server: "prod-1".into(),
            title: None,
            is_agent: true,
            agent_name: Some("codex".into()),
            focus: true,
            split: false,
            cols: None,
            rows: None,
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor",
                "term",
                "open",
                "prod-1",
                "--title",
                "ops",
                "--human",
                "--agent-name",
                "alice",
                "--no-focus",
                "--split",
                "--cols",
                "132",
                "--rows",
                "44",
            ],
            Some("codex"),
        ),
        ControlCommand::TerminalOpen {
            server: "prod-1".into(),
            title: Some("ops".into()),
            is_agent: false,
            agent_name: Some("alice".into()),
            focus: false,
            split: true,
            cols: Some(132),
            rows: Some(44),
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "term", "send", "s1", "uptime"], None),
        ControlCommand::TerminalSend {
            session_id: "s1".into(),
            input: "uptime".into(),
            append_newline: true,
            focus: true,
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor",
                "term",
                "send",
                "s1",
                "ls",
                "--no-newline",
                "--no-focus",
            ],
            None,
        ),
        ControlCommand::TerminalSend {
            session_id: "s1".into(),
            input: "ls".into(),
            append_newline: false,
            focus: false,
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "term", "read", "s1", "--lines", "50"], None),
        ControlCommand::TerminalRead {
            session_id: "s1".into(),
            lines: Some(50),
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor",
                "term",
                "wait",
                "s1",
                "--pattern",
                "DONE",
                "--idle-ms",
                "300",
                "--timeout-ms",
                "5000",
            ],
            None,
        ),
        ControlCommand::TerminalWait {
            session_id: "s1".into(),
            pattern: Some("DONE".into()),
            idle_ms: Some(300),
            timeout_ms: Some(5000),
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "term", "close", "s1"], None),
        ControlCommand::TerminalClose {
            session_id: "s1".into()
        }
    );
    assert_eq!(
        parse_and_build(
            &["harbor", "term", "focus", "s1", "--server", "prod-1"],
            None
        ),
        ControlCommand::TerminalFocus {
            server: Some("prod-1".into()),
            session_id: "s1".into(),
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "file", "list", "prod-1", "/etc"], None),
        ControlCommand::FileList {
            server: "prod-1".into(),
            path: "/etc".into(),
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "file", "read", "prod-1", "/etc/hosts"], None),
        ControlCommand::FileRead {
            server: "prod-1".into(),
            path: "/etc/hosts".into(),
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor",
                "file",
                "write",
                "prod-1",
                "/tmp/a.txt",
                "--content",
                "hello",
                "--expected-sha256",
                "abc123",
            ],
            None,
        ),
        ControlCommand::FileWrite {
            server: "prod-1".into(),
            path: "/tmp/a.txt".into(),
            content: "hello".into(),
            expected_sha256: Some("abc123".into()),
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "monitor", "prod-1"], None),
        ControlCommand::MonitorSnapshot {
            server: "prod-1".into()
        }
    );
    assert_eq!(
        parse_and_build(&["harbor", "docker", "list", "prod-1"], None),
        ControlCommand::DockerList {
            server: "prod-1".into()
        }
    );
    assert_eq!(
        parse_and_build(
            &[
                "harbor", "docker", "logs", "prod-1", "nginx", "--tail", "200"
            ],
            None,
        ),
        ControlCommand::DockerLogs {
            server: "prod-1".into(),
            container: "nginx".into(),
            tail: Some(200),
        }
    );
    for action in ["start", "stop", "restart"] {
        assert_eq!(
            parse_and_build(&["harbor", "docker", action, "prod-1", "nginx"], None),
            ControlCommand::DockerAction {
                server: "prod-1".into(),
                container: "nginx".into(),
                action: action.into(),
            }
        );
    }

    // Global flags work after subcommands as well as before them.
    let cli = Cli::try_parse_from([
        "harbor",
        "status",
        "--json",
        "--endpoint",
        "/tmp/custom.sock",
        "--launch",
        "--launch-timeout-ms",
        "4500",
    ])
    .unwrap();
    assert!(cli.json);
    assert_eq!(cli.endpoint.as_deref(), Some("/tmp/custom.sock"));
    assert!(cli.launch);
    assert_eq!(cli.launch_timeout_ms, 4500);
}

#[test]
fn file_write_rejects_missing_or_conflicting_sources() {
    assert!(Cli::try_parse_from(["harbor", "file", "write", "srv", "/tmp/x"]).is_err());
    assert!(
        Cli::try_parse_from([
            "harbor",
            "file",
            "write",
            "srv",
            "/tmp/x",
            "--content",
            "hi",
            "--from-file",
            "local.txt",
        ])
        .is_err()
    );
}

#[test]
fn parse_error_with_json_flag_emits_structured_json_error() {
    let outcome = execute(["harbor", "--json", "unknown-subcmd"]);
    assert_eq!(outcome.exit_code, EXIT_ERROR);
    assert!(outcome.stdout.is_empty());
    let payload: Value = serde_json::from_str(&outcome.stderr).expect("stderr must be valid JSON");
    assert_eq!(payload["ok"], false);
    assert_eq!(payload["error"]["code"], "invalid_request");
}

#[test]
fn server_update_and_add_reject_conflicting_or_secret_flags() {
    assert!(
        Cli::try_parse_from([
            "harbor",
            "server",
            "update",
            "srv",
            "--group",
            "g1",
            "--clear-group",
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "harbor",
            "server",
            "add",
            "--name",
            "x",
            "--host",
            "10.0.0.1",
            "--user",
            "ops",
            "--auth-type",
            "invalid",
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "harbor",
            "server",
            "add",
            "--name",
            "x",
            "--host",
            "10.0.0.1",
            "--user",
            "ops",
            "--password",
            "secret",
        ])
        .is_err()
    );
}

#[test]
fn human_formatters_render_empty_states_cleanly() {
    let no_servers = format_response(&ControlCommand::ServerList, &json!([]), false);
    assert!(no_servers.contains("No servers"));

    let no_groups = format_response(&ControlCommand::GroupList, &json!([]), false);
    assert!(no_groups.contains("No groups"));

    let no_terms = format_response(
        &ControlCommand::TerminalList { server: None },
        &json!([]),
        false,
    );
    assert!(no_terms.contains("No open terminal"));

    let no_containers = format_response(
        &ControlCommand::DockerList {
            server: "s1".into(),
        },
        &json!({ "containers": [], "startedAtWarning": null }),
        false,
    );
    assert!(no_containers.contains("No Docker containers"));
}

#[cfg(unix)]
#[test]
fn end_to_end_commands_against_real_ipc_server() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let dir = TempDir::new().unwrap();
    let sock_path = dir.path().join("harbor.sock");
    let endpoint_str = sock_path.display().to_string();
    let local_file = dir.path().join("upload.conf");
    std::fs::write(&local_file, "listen 80;\nserver_name example.com;\n").unwrap();

    let handler = Arc::new(RecordingHandler::new());
    let gate = CliControlGate::new(true);
    let server = rt
        .block_on(IpcServer::bind(
            IpcEndpoint::unix_socket(&sock_path),
            gate.clone(),
            handler.clone(),
        ))
        .unwrap();

    // 1. status --json
    let out = execute(["harbor", "--json", "--endpoint", &endpoint_str, "status"]);
    assert_eq!(out.exit_code, EXIT_SUCCESS, "stderr: {}", out.stderr);
    let status_json: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(status_json["appVersion"], "0.2.0");
    assert_eq!(status_json["cliEnabled"], true);

    // 2. status (human)
    let out = execute(["harbor", "--endpoint", &endpoint_str, "status"]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Harbor Desktop"));
    assert!(out.stdout.contains("enabled"));

    // 3. server list / add / update / delete & group list / add / delete (human)
    let out = execute(["harbor", "--endpoint", &endpoint_str, "server", "list"]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("prod-web"));
    assert!(out.stdout.contains("ubuntu@10.0.0.10:22"));
    assert!(out.stdout.contains("CRED"));
    assert!(out.stdout.contains("configured"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "group",
        "add",
        "Production",
        "--sort-order",
        "10",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Added group Production"));

    let out = execute(["harbor", "--endpoint", &endpoint_str, "group", "list"]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Production"));
    assert!(out.stdout.contains("10"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "server",
        "add",
        "--name",
        "edge-1",
        "--host",
        "10.0.0.20",
        "--user",
        "deploy",
        "--group",
        "Production",
        "--favorite",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Added server edge-1"));
    assert!(out.stdout.contains("pending"));
    assert!(out.stdout.contains("凭据待配置"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "server",
        "update",
        "srv-new",
        "--name",
        "edge-2",
        "--clear-group",
        "--favorite",
        "false",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Updated server edge-2"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "server",
        "delete",
        "srv-new",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Deleted server"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "group",
        "delete",
        "grp-new",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Deleted group"));

    // 4. term open/send/read/wait/list/focus/close
    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "term",
        "open",
        "srv-1",
        "--title",
        "build",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("Opened terminal term-99"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "term",
        "list",
        "--server",
        "srv-1",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("agent(codex)"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "term",
        "send",
        "term-99",
        "echo ok",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "term",
        "read",
        "term-99",
        "--lines",
        "20",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert_eq!(out.stdout, "line 1\nline 2\n");

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "term",
        "wait",
        "term-99",
        "--pattern",
        "READY",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("matched"));
    assert!(out.stdout.contains("READY"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "term",
        "focus",
        "term-99",
        "--server",
        "srv-1",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "term",
        "close",
        "term-99",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);

    // 5. file list/read/write --from-file
    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "file",
        "list",
        "srv-1",
        "/etc/nginx",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("nginx.conf"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "file",
        "read",
        "srv-1",
        "/etc/nginx/nginx.conf",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert_eq!(out.stdout, "worker_processes auto;\n");

    let local_file_str = local_file.display().to_string();
    let out = execute([
        "harbor",
        "--json",
        "--endpoint",
        &endpoint_str,
        "file",
        "write",
        "srv-1",
        "/etc/nginx/site.conf",
        "--from-file",
        &local_file_str,
        "--expected-sha256",
        "0123456789abcdef",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS, "stderr: {}", out.stderr);
    let write_json: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(write_json["sha256"], "cafebabe");
    assert_eq!(
        write_json["bytesWritten"],
        "listen 80;\nserver_name example.com;\n".len()
    );

    // 6. monitor (human)
    let out = execute(["harbor", "--endpoint", &endpoint_str, "monitor", "srv-1"]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("23.4%"));
    assert!(out.stdout.contains("1d 1h 1m"));
    assert!(out.stdout.contains("nginx"));

    // 7. docker list / logs / restart
    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "docker",
        "list",
        "srv-1",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("abcdef123456"));
    assert!(out.stdout.contains("running"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "docker",
        "logs",
        "srv-1",
        "api",
        "--tail",
        "50",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(out.stdout.contains("server listening on :8080"));
    assert!(out.stdout.contains("[stderr]"));
    assert!(out.stdout.contains("deprecated flag ignored"));

    let out = execute([
        "harbor",
        "--endpoint",
        &endpoint_str,
        "docker",
        "restart",
        "srv-1",
        "api",
    ]);
    assert_eq!(out.exit_code, EXIT_SUCCESS);
    assert!(
        out.stdout
            .contains("Docker restart api on srv-1: completed")
    );

    // Confirm exact file write command payload recorded by server.
    let recorded = handler.commands();
    assert!(recorded.contains(&ControlCommand::FileWrite {
        server: "srv-1".into(),
        path: "/etc/nginx/site.conf".into(),
        content: "listen 80;\nserver_name example.com;\n".into(),
        expected_sha256: Some("0123456789abcdef".into()),
    }));

    // 8. Missing local file returns exit code 1 with structured JSON error.
    let missing = dir.path().join("does-not-exist.txt").display().to_string();
    let out = execute([
        "harbor",
        "--json",
        "--endpoint",
        &endpoint_str,
        "file",
        "write",
        "srv-1",
        "/tmp/x",
        "--from-file",
        &missing,
    ]);
    assert_eq!(out.exit_code, EXIT_ERROR);
    let err_json: Value = serde_json::from_str(&out.stderr).unwrap();
    assert_eq!(err_json["ok"], false);

    // 9. Disabled CLI control gate returns exit code 3 (permission_denied).
    gate.set_enabled(false);
    let out = execute(["harbor", "--json", "--endpoint", &endpoint_str, "status"]);
    assert_eq!(out.exit_code, EXIT_PERMISSION_DENIED);
    let err_json: Value = serde_json::from_str(&out.stderr).unwrap();
    assert_eq!(err_json["ok"], false);
    assert_eq!(err_json["error"]["code"], "permission_denied");

    rt.block_on(server.shutdown());
}

#[cfg(unix)]
#[test]
fn not_running_returns_exit_code_2_with_actionable_message() {
    let dir = TempDir::new().unwrap();
    let missing_sock = dir.path().join("absent.sock").display().to_string();

    let human = execute(["harbor", "--endpoint", &missing_sock, "status"]);
    assert_eq!(human.exit_code, EXIT_NOT_RUNNING);
    assert!(human.stdout.is_empty());
    assert!(human.stderr.contains("not running"));
    assert!(human.stderr.contains("--launch"));
    assert!(human.stderr.contains("visually observable"));

    let json_out = execute(["harbor", "--json", "--endpoint", &missing_sock, "status"]);
    assert_eq!(json_out.exit_code, EXIT_NOT_RUNNING);
    assert!(json_out.stdout.is_empty());
    let payload: Value = serde_json::from_str(&json_out.stderr).unwrap();
    assert_eq!(payload["ok"], false);
    assert_eq!(payload["error"]["code"], "not_running");
    assert!(
        payload["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--launch")
    );
}

#[cfg(unix)]
#[test]
fn kill_switch_during_inflight_request_returns_exit_code_3() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let dir = TempDir::new().unwrap();
    let sock_path = dir.path().join("kill.sock");
    let endpoint_str = sock_path.display().to_string();

    let handler = Arc::new(RecordingHandler::with_delay(Duration::from_millis(250)));
    let gate = CliControlGate::new(true);
    let server = rt
        .block_on(IpcServer::bind(
            IpcEndpoint::unix_socket(&sock_path),
            gate.clone(),
            handler,
        ))
        .unwrap();

    let kill_gate = gate.clone();
    let killer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        kill_gate.trigger_kill_switch();
    });

    let out = execute(["harbor", "--json", "--endpoint", &endpoint_str, "status"]);
    killer.join().unwrap();

    assert_eq!(
        out.exit_code, EXIT_PERMISSION_DENIED,
        "stderr: {}",
        out.stderr
    );
    let payload: Value = serde_json::from_str(&out.stderr).unwrap();
    assert_eq!(payload["ok"], false);
    assert_eq!(payload["error"]["code"], "permission_denied");

    rt.block_on(server.shutdown());
}
