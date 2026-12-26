use opspilot_domain::CoreError;
use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use thiserror::Error;

/// Current version of the Harbor local NDJSON RPC protocol.
pub const PROTOCOL_VERSION: u32 = 1;

/// Maximum serialized NDJSON frame size (4 MiB, including trailing newline).
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Versioned NDJSON request envelope sent from `harbor-cli` to the desktop app.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IpcRequest {
    pub version: u32,
    pub id: String,
    pub command: ControlCommand,
}

impl IpcRequest {
    pub fn new(id: impl Into<String>, command: ControlCommand) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            id: id.into(),
            command,
        }
    }
}

/// Versioned NDJSON response envelope returned by the desktop app.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IpcResponse {
    pub version: u32,
    pub id: String,
    pub result: IpcResult,
}

impl IpcResponse {
    pub fn ok(id: impl Into<String>, data: serde_json::Value) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            id: id.into(),
            result: IpcResult::Ok { data },
        }
    }

    pub fn err(id: impl Into<String>, error: IpcError) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            id: id.into(),
            result: IpcResult::Err { error },
        }
    }
}

/// Structured RPC outcome serialized with a boolean `"ok"` discriminator for clean `--json` output:
/// - Success: `{"ok": true, "data": ...}`
/// - Failure: `{"ok": false, "error": {"code": "...", "message": "...", "retryable": false}}`
#[derive(Clone, Debug, PartialEq)]
pub enum IpcResult {
    Ok { data: serde_json::Value },
    Err { error: IpcError },
}

impl Serialize for IpcResult {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Ok { data } => {
                let mut state = serializer.serialize_struct("IpcResult", 2)?;
                state.serialize_field("ok", &true)?;
                state.serialize_field("data", data)?;
                state.end()
            }
            Self::Err { error } => {
                let mut state = serializer.serialize_struct("IpcResult", 2)?;
                state.serialize_field("ok", &false)?;
                state.serialize_field("error", error)?;
                state.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for IpcResult {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct IpcResultVisitor;

        impl<'de> Visitor<'de> for IpcResultVisitor {
            type Value = IpcResult;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an IPC result object with boolean field 'ok'")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut ok: Option<bool> = None;
                let mut data: Option<serde_json::Value> = None;
                let mut error: Option<IpcError> = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "ok" => {
                            if ok.is_some() {
                                return Err(de::Error::duplicate_field("ok"));
                            }
                            ok = Some(map.next_value()?);
                        }
                        "data" => {
                            if data.is_some() {
                                return Err(de::Error::duplicate_field("data"));
                            }
                            data = Some(map.next_value()?);
                        }
                        "error" => {
                            if error.is_some() {
                                return Err(de::Error::duplicate_field("error"));
                            }
                            error = Some(map.next_value()?);
                        }
                        other => {
                            return Err(de::Error::unknown_field(other, &["ok", "data", "error"]));
                        }
                    }
                }

                match ok.ok_or_else(|| de::Error::missing_field("ok"))? {
                    true => {
                        if error.is_some() {
                            return Err(de::Error::custom(
                                "successful IPC result must not include 'error'",
                            ));
                        }
                        let data = data.ok_or_else(|| de::Error::missing_field("data"))?;
                        Ok(IpcResult::Ok { data })
                    }
                    false => {
                        if data.is_some() {
                            return Err(de::Error::custom(
                                "failed IPC result must not include 'data'",
                            ));
                        }
                        let error = error.ok_or_else(|| de::Error::missing_field("error"))?;
                        Ok(IpcResult::Err { error })
                    }
                }
            }
        }

        deserializer.deserialize_map(IpcResultVisitor)
    }
}

/// Structured RPC error payload.
#[derive(Clone, Debug, Deserialize, Eq, Error, PartialEq, Serialize)]
#[error("{code}: {message}")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IpcError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl IpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable,
        }
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::new("permission_denied", message, false)
    }

    pub fn unsupported_version(version: u32) -> Self {
        Self::new(
            "unsupported_version",
            format!("unsupported protocol version {version}; expected {PROTOCOL_VERSION}"),
            false,
        )
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new("invalid_request", message, false)
    }

    pub fn frame_too_large(max_bytes: usize) -> Self {
        Self::new(
            "frame_too_large",
            format!("IPC frame exceeds maximum size of {max_bytes} bytes"),
            false,
        )
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message, false)
    }
}

impl From<CoreError> for IpcError {
    fn from(error: CoreError) -> Self {
        Self::new(
            error.code().to_string().to_ascii_lowercase(),
            error.message().to_owned(),
            error.is_retryable(),
        )
    }
}

/// Control commands accepted by the Harbor desktop IPC server.
///
/// Security invariant: no command reads or exposes passwords, private keys,
/// passphrases, or keychain secrets.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ControlCommand {
    Status,
    ServerList,
    ServerAdd {
        name: String,
        host: String,
        port: u32,
        user: String,
        auth_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
        #[serde(default)]
        favorite: bool,
    },
    ServerUpdate {
        server: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
        #[serde(default)]
        clear_group: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        favorite: Option<bool>,
    },
    ServerDelete {
        server: String,
    },
    ServerConnect {
        server: String,
    },
    ServerDisconnect {
        server: String,
    },
    GroupList,
    GroupAdd {
        name: String,
        #[serde(default)]
        sort_order: i64,
    },
    GroupDelete {
        group: String,
    },
    TerminalList {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server: Option<String>,
    },
    TerminalOpen {
        server: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default)]
        is_agent: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_name: Option<String>,
        #[serde(default)]
        focus: bool,
        #[serde(default)]
        split: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cols: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<u32>,
    },
    TerminalSend {
        session_id: String,
        input: String,
        #[serde(default)]
        append_newline: bool,
        #[serde(default)]
        focus: bool,
    },
    TerminalRead {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<usize>,
    },
    TerminalWait {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        idle_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    TerminalClose {
        session_id: String,
    },
    TerminalFocus {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server: Option<String>,
        session_id: String,
    },
    FileList {
        server: String,
        path: String,
    },
    FileRead {
        server: String,
        path: String,
    },
    FileWrite {
        server: String,
        path: String,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_sha256: Option<String>,
    },
    MonitorSnapshot {
        server: String,
    },
    DockerList {
        server: String,
    },
    DockerLogs {
        server: String,
        container: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tail: Option<u32>,
    },
    DockerAction {
        server: String,
        container: String,
        action: String,
    },
}

impl ControlCommand {
    /// Return the stable snake_case command name for diagnostics.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::ServerList => "server_list",
            Self::ServerAdd { .. } => "server_add",
            Self::ServerUpdate { .. } => "server_update",
            Self::ServerDelete { .. } => "server_delete",
            Self::ServerConnect { .. } => "server_connect",
            Self::ServerDisconnect { .. } => "server_disconnect",
            Self::GroupList => "group_list",
            Self::GroupAdd { .. } => "group_add",
            Self::GroupDelete { .. } => "group_delete",
            Self::TerminalList { .. } => "terminal_list",
            Self::TerminalOpen { .. } => "terminal_open",
            Self::TerminalSend { .. } => "terminal_send",
            Self::TerminalRead { .. } => "terminal_read",
            Self::TerminalWait { .. } => "terminal_wait",
            Self::TerminalClose { .. } => "terminal_close",
            Self::TerminalFocus { .. } => "terminal_focus",
            Self::FileList { .. } => "file_list",
            Self::FileRead { .. } => "file_read",
            Self::FileWrite { .. } => "file_write",
            Self::MonitorSnapshot { .. } => "monitor_snapshot",
            Self::DockerList { .. } => "docker_list",
            Self::DockerLogs { .. } => "docker_logs",
            Self::DockerAction { .. } => "docker_action",
        }
    }
}

/// Response DTO for [`ControlCommand::Status`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusResponse {
    pub app_version: String,
    pub protocol_version: u32,
    pub cli_enabled: bool,
    pub endpoint: String,
    pub active_clients: usize,
    pub connected_servers: usize,
    pub open_terminals: usize,
}

/// Sanitized server summary DTO (never includes credentials or `secret_ref`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerSummary {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth_type: String,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    pub favorite: bool,
    #[serde(default)]
    pub has_credential: bool,
}

/// Server group summary DTO.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupSummary {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
}

/// Terminal session metadata DTO.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalInfo {
    pub session_id: String,
    pub server_id: String,
    pub server_name: String,
    pub title: String,
    pub is_agent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    pub cols: u32,
    pub rows: u32,
    pub focused: bool,
    pub closed: bool,
}

/// Response DTO for [`ControlCommand::TerminalRead`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalReadResponse {
    pub session_id: String,
    pub content: String,
    pub lines: usize,
    pub truncated: bool,
}

/// Response DTO for [`ControlCommand::TerminalWait`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalWaitResponse {
    pub session_id: String,
    pub matched: bool,
    pub timed_out: bool,
    pub idle_reached: bool,
    pub closed: bool,
    pub output: String,
    pub elapsed_ms: u64,
}

/// Remote directory entry DTO.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileEntryInfo {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<i64>,
}

/// Response DTO for [`ControlCommand::FileList`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileListResponse {
    pub server_id: String,
    pub path: String,
    pub entries: Vec<FileEntryInfo>,
}

/// Response DTO for [`ControlCommand::FileRead`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileReadResponse {
    pub server_id: String,
    pub path: String,
    pub content: String,
    pub sha256: String,
    pub size: u64,
}

/// Response DTO for [`ControlCommand::FileWrite`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileWriteResponse {
    pub server_id: String,
    pub path: String,
    pub sha256: String,
    pub bytes_written: u64,
}

/// Response DTO for [`ControlCommand::DockerAction`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DockerActionResponse {
    pub server_id: String,
    pub container: String,
    pub action: String,
    pub status: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use opspilot_domain::CoreErrorCode;

    #[test]
    fn ipc_result_uses_boolean_ok_tag() {
        let ok_resp = IpcResponse::ok("req-1", serde_json::json!({ "ready": true }));
        let ok_json = serde_json::to_value(&ok_resp).unwrap();
        assert_eq!(
            ok_json,
            serde_json::json!({
                "version": 1,
                "id": "req-1",
                "result": { "ok": true, "data": { "ready": true } }
            })
        );
        assert_eq!(
            serde_json::from_value::<IpcResponse>(ok_json).unwrap(),
            ok_resp
        );

        let err_resp = IpcResponse::err("req-2", IpcError::permission_denied("disabled"));
        let err_json = serde_json::to_value(&err_resp).unwrap();
        assert_eq!(
            err_json,
            serde_json::json!({
                "version": 1,
                "id": "req-2",
                "result": {
                    "ok": false,
                    "error": {
                        "code": "permission_denied",
                        "message": "disabled",
                        "retryable": false
                    }
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<IpcResponse>(err_json).unwrap(),
            err_resp
        );
    }

    #[test]
    fn ipc_result_rejects_mismatched_fields() {
        assert!(
            serde_json::from_str::<IpcResult>(
                r#"{"ok":true,"error":{"code":"x","message":"y","retryable":false}}"#
            )
            .is_err()
        );
        assert!(serde_json::from_str::<IpcResult>(r#"{"ok":false,"data":1}"#).is_err());
        assert!(serde_json::from_str::<IpcResult>(r#"{"ok":true}"#).is_err());
        assert!(serde_json::from_str::<IpcResult>(r#"{"ok":false}"#).is_err());
        assert!(serde_json::from_str::<IpcResult>(r#"{"ok":"true","data":1}"#).is_err());
        assert!(serde_json::from_str::<IpcResult>(r#"{"ok":true,"data":1,"extra":2}"#).is_err());
    }

    #[test]
    fn all_control_commands_roundtrip_serde() {
        let commands = vec![
            ControlCommand::Status,
            ControlCommand::ServerList,
            ControlCommand::ServerAdd {
                name: "prod-1".into(),
                host: "10.0.0.10".into(),
                port: 2222,
                user: "deploy".into(),
                auth_type: "key".into(),
                group: Some("Production".into()),
                favorite: true,
            },
            ControlCommand::ServerUpdate {
                server: "prod-1".into(),
                name: Some("prod-web-1".into()),
                host: Some("10.0.0.11".into()),
                port: Some(22),
                user: Some("ubuntu".into()),
                auth_type: Some("password".into()),
                group: Some("Core".into()),
                clear_group: false,
                favorite: Some(false),
            },
            ControlCommand::ServerDelete {
                server: "prod-1".into(),
            },
            ControlCommand::ServerConnect {
                server: "prod-1".into(),
            },
            ControlCommand::ServerDisconnect {
                server: "prod-1".into(),
            },
            ControlCommand::GroupList,
            ControlCommand::GroupAdd {
                name: "Production".into(),
                sort_order: 10,
            },
            ControlCommand::GroupDelete {
                group: "Production".into(),
            },
            ControlCommand::TerminalList {
                server: Some("prod-1".into()),
            },
            ControlCommand::TerminalOpen {
                server: "prod-1".into(),
                title: Some("agent".into()),
                is_agent: true,
                agent_name: Some("codex".into()),
                focus: true,
                split: false,
                cols: Some(120),
                rows: Some(40),
            },
            ControlCommand::TerminalSend {
                session_id: "sess-1".into(),
                input: "uname -a".into(),
                append_newline: true,
                focus: false,
            },
            ControlCommand::TerminalRead {
                session_id: "sess-1".into(),
                lines: Some(100),
            },
            ControlCommand::TerminalWait {
                session_id: "sess-1".into(),
                pattern: Some("READY".into()),
                idle_ms: Some(500),
                timeout_ms: Some(5000),
            },
            ControlCommand::TerminalClose {
                session_id: "sess-1".into(),
            },
            ControlCommand::TerminalFocus {
                server: Some("prod-1".into()),
                session_id: "sess-1".into(),
            },
            ControlCommand::FileList {
                server: "prod-1".into(),
                path: "/etc".into(),
            },
            ControlCommand::FileRead {
                server: "prod-1".into(),
                path: "/etc/hosts".into(),
            },
            ControlCommand::FileWrite {
                server: "prod-1".into(),
                path: "/tmp/demo.txt".into(),
                content: "hello".into(),
                expected_sha256: Some("abc123".into()),
            },
            ControlCommand::MonitorSnapshot {
                server: "prod-1".into(),
            },
            ControlCommand::DockerList {
                server: "prod-1".into(),
            },
            ControlCommand::DockerLogs {
                server: "prod-1".into(),
                container: "nginx".into(),
                tail: Some(200),
            },
            ControlCommand::DockerAction {
                server: "prod-1".into(),
                container: "nginx".into(),
                action: "restart".into(),
            },
        ];

        for cmd in commands {
            let req = IpcRequest::new("id-1", cmd.clone());
            let json = serde_json::to_string(&req).unwrap();
            let decoded: IpcRequest = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, req);
            assert!(!cmd.name().is_empty());
        }
    }

    #[test]
    fn terminal_open_defaults_optional_fields() {
        let raw = r#"{"version":1,"id":"r1","command":{"type":"terminal_open","server":"web-1"}}"#;
        let req: IpcRequest = serde_json::from_str(raw).unwrap();
        assert_eq!(
            req.command,
            ControlCommand::TerminalOpen {
                server: "web-1".into(),
                title: None,
                is_agent: false,
                agent_name: None,
                focus: false,
                split: false,
                cols: None,
                rows: None,
            }
        );
    }

    #[test]
    fn command_json_uses_camel_case_fields() {
        let cmd = ControlCommand::TerminalSend {
            session_id: "s1".into(),
            input: "ls".into(),
            append_newline: true,
            focus: true,
        };
        let value = serde_json::to_value(cmd).unwrap();
        assert_eq!(value["type"], "terminal_send");
        assert_eq!(value["sessionId"], "s1");
        assert_eq!(value["appendNewline"], true);
        assert_eq!(value["focus"], true);
    }

    #[test]
    fn command_rejects_unknown_fields() {
        let raw = r#"{"version":1,"id":"r1","command":{"type":"server_connect","server":"a","password":"nope"}}"#;
        assert!(serde_json::from_str::<IpcRequest>(raw).is_err());

        let add_with_secret = r#"{"version":1,"id":"r2","command":{"type":"server_add","name":"a","host":"10.0.0.1","port":22,"user":"root","authType":"key","secretRef":"forbidden"}}"#;
        assert!(serde_json::from_str::<IpcRequest>(add_with_secret).is_err());

        let update_with_password = r#"{"version":1,"id":"r3","command":{"type":"server_update","server":"a","password":"nope"}}"#;
        assert!(serde_json::from_str::<IpcRequest>(update_with_password).is_err());
    }

    #[test]
    fn server_and_group_catalog_defaults_and_dto_roundtrip() {
        let add_raw = r#"{"version":1,"id":"a1","command":{"type":"server_add","name":"edge","host":"edge.local","port":22,"user":"ops","authType":"key"}}"#;
        let add_req: IpcRequest = serde_json::from_str(add_raw).unwrap();
        assert_eq!(
            add_req.command,
            ControlCommand::ServerAdd {
                name: "edge".into(),
                host: "edge.local".into(),
                port: 22,
                user: "ops".into(),
                auth_type: "key".into(),
                group: None,
                favorite: false,
            }
        );

        let group_add_raw =
            r#"{"version":1,"id":"g1","command":{"type":"group_add","name":"Staging"}}"#;
        let group_add_req: IpcRequest = serde_json::from_str(group_add_raw).unwrap();
        assert_eq!(
            group_add_req.command,
            ControlCommand::GroupAdd {
                name: "Staging".into(),
                sort_order: 0,
            }
        );

        // Backwards compatibility: ServerSummary without hasCredential defaults to false.
        let legacy_server = r#"{"id":"s1","name":"edge","host":"edge.local","port":22,"user":"ops","authType":"key","connected":false,"favorite":false}"#;
        let decoded_server: ServerSummary = serde_json::from_str(legacy_server).unwrap();
        assert!(!decoded_server.has_credential);

        let summary = ServerSummary {
            id: "s1".into(),
            name: "edge".into(),
            host: "edge.local".into(),
            port: 22,
            user: "ops".into(),
            auth_type: "key".into(),
            connected: false,
            group_id: Some("grp-1".into()),
            favorite: true,
            has_credential: true,
        };
        assert_eq!(
            serde_json::from_value::<ServerSummary>(serde_json::to_value(&summary).unwrap())
                .unwrap(),
            summary
        );

        let group = GroupSummary {
            id: "grp-1".into(),
            name: "Production".into(),
            sort_order: 10,
        };
        assert_eq!(
            serde_json::from_value::<GroupSummary>(serde_json::to_value(&group).unwrap()).unwrap(),
            group
        );
    }

    #[test]
    fn core_error_converts_to_ipc_error() {
        let core = CoreError::new(CoreErrorCode::DockerContainerNotFound, "missing", false);
        let ipc = IpcError::from(core);
        assert_eq!(ipc.code, "docker_container_not_found");
        assert_eq!(ipc.message, "missing");
        assert!(!ipc.retryable);
    }

    #[test]
    fn dto_roundtrip_smoke() {
        let status = StatusResponse {
            app_version: "0.1.0".into(),
            protocol_version: PROTOCOL_VERSION,
            cli_enabled: true,
            endpoint: "/tmp/harbor.sock".into(),
            active_clients: 1,
            connected_servers: 2,
            open_terminals: 3,
        };
        assert_eq!(
            serde_json::from_value::<StatusResponse>(serde_json::to_value(&status).unwrap())
                .unwrap(),
            status
        );

        let term = TerminalInfo {
            session_id: "s1".into(),
            server_id: "srv-1".into(),
            server_name: "prod".into(),
            title: "shell".into(),
            is_agent: true,
            agent_name: Some("codex".into()),
            cols: 120,
            rows: 36,
            focused: true,
            closed: false,
        };
        assert_eq!(
            serde_json::from_value::<TerminalInfo>(serde_json::to_value(&term).unwrap()).unwrap(),
            term
        );

        let wait = TerminalWaitResponse {
            session_id: "s1".into(),
            matched: true,
            timed_out: false,
            idle_reached: false,
            closed: false,
            output: "ok".into(),
            elapsed_ms: 42,
        };
        assert_eq!(
            serde_json::from_value::<TerminalWaitResponse>(serde_json::to_value(&wait).unwrap())
                .unwrap(),
            wait
        );
    }
}
