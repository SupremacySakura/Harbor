use std::str::FromStr;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use harbor_app_core::{CoreServices, GroupInput, ServerInput};
use harbor_ipc::{
    CliControlGate, ControlCommand, DockerActionResponse, FileEntryInfo, FileListResponse,
    FileReadResponse, FileWriteResponse, GroupSummary, IpcError, IpcHandler, PROTOCOL_VERSION,
    ServerSummary, StatusResponse, TerminalInfo, TerminalReadResponse, TerminalWaitResponse,
};
use harbor_terminal::{DEFAULT_SCROLLBACK_LINES, TerminalEmulator};
use opspilot_domain::{AuthType, Id, Server, ServerGroup};
use opspilot_remote_adapters::DockerAction;
use opspilot_secrets::SecretStore;
use opspilot_ssh_core::{
    ConnectOutcome, MAX_TERMINAL_WRITE_BYTES, RemoteDirectoryPath, RemoteFileKind, RemotePath,
};
use tokio::sync::mpsc;

use crate::state::{
    DEFAULT_TERM_COLS, DEFAULT_TERM_ROWS, LiveSessionRecord, ResolveMatch, SharedSessionRegistry,
    UiCommand, format_ambiguous_groups, format_ambiguous_servers, match_group, match_server,
};

const DEFAULT_READ_LINES: usize = 200;
const DEFAULT_WAIT_IDLE_MS: u64 = 500;
const DEFAULT_WAIT_TIMEOUT_MS: u64 = 10_000;
const MAX_WAIT_TIMEOUT_MS: u64 = 120_000;

/// Desktop IPC handler bridging `harbor-ipc` commands to [`CoreServices`] and live terminals.
pub struct HarborIpcHandler<S> {
    services: CoreServices<S>,
    registry: SharedSessionRegistry,
    gate: CliControlGate,
    endpoint_label: String,
    ui_tx: mpsc::UnboundedSender<UiCommand>,
}

impl<S> HarborIpcHandler<S>
where
    S: SecretStore + Send + Sync + 'static,
{
    pub fn new(
        services: CoreServices<S>,
        registry: SharedSessionRegistry,
        gate: CliControlGate,
        endpoint_label: String,
        ui_tx: mpsc::UnboundedSender<UiCommand>,
    ) -> Self {
        Self {
            services,
            registry,
            gate,
            endpoint_label,
            ui_tx,
        }
    }

    fn resolve_server_ipc<'a>(
        servers: &'a [Server],
        selector: &str,
    ) -> Result<&'a Server, IpcError> {
        match match_server(servers, selector) {
            ResolveMatch::Empty => Err(IpcError::invalid_request("服务器名称或 ID 不能为空")),
            ResolveMatch::Found(server) => Ok(server),
            ResolveMatch::NotFound => Err(IpcError::new(
                "not_found",
                format!("未找到服务器：{selector}"),
                false,
            )),
            ResolveMatch::Ambiguous(matches) => Err(IpcError::new(
                "ambiguous",
                format_ambiguous_servers(selector, &matches),
                false,
            )),
        }
    }

    async fn find_server(&self, selector: &str) -> Result<Server, IpcError> {
        let servers = self.services.list_servers().await.map_err(IpcError::from)?;
        Self::resolve_server_ipc(&servers, selector).cloned()
    }

    async fn resolve_group(&self, selector: &str) -> Result<ServerGroup, IpcError> {
        let groups = self.services.list_groups().await.map_err(IpcError::from)?;
        match match_group(&groups, selector) {
            ResolveMatch::Empty => Err(IpcError::invalid_request("分组名称或 ID 不能为空")),
            ResolveMatch::Found(group) => Ok(group.clone()),
            ResolveMatch::NotFound => Err(IpcError::new(
                "not_found",
                format!("未找到分组：{selector}"),
                false,
            )),
            ResolveMatch::Ambiguous(matches) => Err(IpcError::new(
                "ambiguous",
                format_ambiguous_groups(selector, &matches),
                false,
            )),
        }
    }

    fn parse_auth_type(raw: &str) -> Result<AuthType, IpcError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "key" => Ok(AuthType::Key),
            "password" => Ok(AuthType::Password),
            other => Err(IpcError::invalid_request(format!(
                "不支持的认证方式：{other}（可选：key / password）"
            ))),
        }
    }

    async fn server_summary(&self, server: Server) -> ServerSummary {
        let connected = self
            .services
            .active_connection_alive_for_server(server.id)
            .await
            .is_some();
        let has_credential = server.secret_ref.is_some();
        ServerSummary {
            id: server.id.to_string(),
            name: server.name,
            host: server.host,
            port: server.port,
            user: server.user,
            auth_type: match server.auth_type {
                AuthType::Password => "password".to_owned(),
                AuthType::Key => "key".to_owned(),
            },
            connected,
            group_id: server.group_id.map(|g| g.to_string()),
            favorite: server.favorite,
            has_credential,
        }
    }

    fn group_summary(group: ServerGroup) -> GroupSummary {
        GroupSummary {
            id: group.id.to_string(),
            name: group.name,
            sort_order: group.sort_order,
        }
    }

    async fn require_connected_server(
        &self,
        selector: &str,
    ) -> Result<(Server, opspilot_ssh_core::ConnectionHandle), IpcError> {
        let server = self.find_server(selector).await?;
        let conn = self
            .services
            .active_connection_alive_for_server(server.id)
            .await
            .ok_or_else(|| {
                IpcError::new(
                    "not_connected",
                    format!(
                        "服务器 {} 尚未连接，请先在桌面端连接或执行 server connect",
                        server.name
                    ),
                    true,
                )
            })?;
        Ok((server, conn))
    }

    fn parse_session_id(raw: &str) -> Result<Id, IpcError> {
        Id::from_str(raw.trim())
            .map_err(|_| IpcError::invalid_request(format!("无效的 session_id：{raw}")))
    }

    fn get_session_record(&self, session_id: Id) -> Result<LiveSessionRecord, IpcError> {
        self.registry.get(session_id).ok_or_else(|| {
            IpcError::new("not_found", format!("未找到终端会话：{session_id}"), false)
        })
    }

    async fn handle_status(&self) -> Result<serde_json::Value, IpcError> {
        let connected_servers = self.services.active_server_ids().len();
        let open_terminals = self.registry.open_count();

        let status = StatusResponse {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            protocol_version: PROTOCOL_VERSION,
            cli_enabled: self.gate.is_enabled(),
            endpoint: self.endpoint_label.clone(),
            active_clients: self.gate.active_client_count(),
            connected_servers,
            open_terminals,
        };
        to_json(status)
    }

    async fn handle_server_list(&self) -> Result<serde_json::Value, IpcError> {
        let servers = self.services.list_servers().await.map_err(IpcError::from)?;
        let mut summaries = Vec::with_capacity(servers.len());
        for server in servers {
            summaries.push(self.server_summary(server).await);
        }
        to_json(summaries)
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_server_add(
        &self,
        name: String,
        host: String,
        port: u32,
        user: String,
        auth_type: String,
        group: Option<String>,
        favorite: bool,
    ) -> Result<serde_json::Value, IpcError> {
        let auth_type = Self::parse_auth_type(&auth_type)?;
        let group_id = match group.as_deref() {
            Some(sel) => Some(self.resolve_group(sel).await?.id),
            None => None,
        };
        let created = self
            .services
            .create_server_without_credential(ServerInput {
                name,
                host,
                port,
                user,
                auth_type,
                group_id,
                favorite,
            })
            .await
            .map_err(IpcError::from)?;
        let _ = self.ui_tx.send(UiCommand::RefreshCatalog);
        to_json(self.server_summary(created).await)
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_server_update(
        &self,
        selector: &str,
        name: Option<String>,
        host: Option<String>,
        port: Option<u32>,
        user: Option<String>,
        auth_type: Option<String>,
        group: Option<String>,
        clear_group: bool,
        favorite: Option<bool>,
    ) -> Result<serde_json::Value, IpcError> {
        if group.is_some() && clear_group {
            return Err(IpcError::invalid_request(
                "不能同时指定 group 和 clearGroup",
            ));
        }
        let existing = self.find_server(selector).await?;
        let next_auth_type = match auth_type.as_deref() {
            Some(raw) => Self::parse_auth_type(raw)?,
            None => existing.auth_type,
        };
        let next_group_id = if clear_group {
            None
        } else if let Some(sel) = group.as_deref() {
            Some(self.resolve_group(sel).await?.id)
        } else {
            existing.group_id
        };
        let outcome = self
            .services
            .update_server(
                existing.id,
                ServerInput {
                    name: name.unwrap_or(existing.name),
                    host: host.unwrap_or(existing.host),
                    port: port.unwrap_or(u32::from(existing.port)),
                    user: user.unwrap_or(existing.user),
                    auth_type: next_auth_type,
                    group_id: next_group_id,
                    favorite: favorite.unwrap_or(existing.favorite),
                },
                None,
            )
            .await
            .map_err(IpcError::from)?;
        let _ = self.ui_tx.send(UiCommand::RefreshCatalog);
        to_json(self.server_summary(outcome.server).await)
    }

    async fn handle_server_delete(&self, selector: &str) -> Result<serde_json::Value, IpcError> {
        let server = self.find_server(selector).await?;
        let had_conn = self
            .services
            .active_connection_alive_for_server(server.id)
            .await;
        if let Some(conn) = had_conn {
            let _ = self.services.disconnect_server(conn).await;
            let _ = self.ui_tx.send(UiCommand::ServerDisconnected {
                server_id: server.id,
            });
        }
        self.registry.remove_for_server(server.id);
        let outcome = self
            .services
            .delete_server(server.id)
            .await
            .map_err(IpcError::from)?;
        let _ = self.ui_tx.send(UiCommand::RefreshCatalog);
        Ok(serde_json::json!({
            "deleted": true,
            "serverId": server.id.to_string(),
            "name": server.name,
            "warning": outcome.warning,
        }))
    }

    async fn handle_group_list(&self) -> Result<serde_json::Value, IpcError> {
        let groups = self.services.list_groups().await.map_err(IpcError::from)?;
        let summaries: Vec<GroupSummary> = groups.into_iter().map(Self::group_summary).collect();
        to_json(summaries)
    }

    async fn handle_group_add(
        &self,
        name: String,
        sort_order: i64,
    ) -> Result<serde_json::Value, IpcError> {
        let created = self
            .services
            .create_group(GroupInput { name, sort_order })
            .await
            .map_err(IpcError::from)?;
        let _ = self.ui_tx.send(UiCommand::RefreshCatalog);
        to_json(Self::group_summary(created))
    }

    async fn handle_group_delete(&self, selector: &str) -> Result<serde_json::Value, IpcError> {
        let group = self.resolve_group(selector).await?;
        self.services
            .delete_group(group.id)
            .await
            .map_err(IpcError::from)?;
        let _ = self.ui_tx.send(UiCommand::RefreshCatalog);
        Ok(serde_json::json!({
            "deleted": true,
            "groupId": group.id.to_string(),
            "name": group.name,
        }))
    }

    async fn handle_server_connect(&self, selector: &str) -> Result<serde_json::Value, IpcError> {
        let server = self.find_server(selector).await?;
        if self
            .services
            .active_connection_alive_for_server(server.id)
            .await
            .is_some()
        {
            return Ok(serde_json::json!({
                "serverId": server.id.to_string(),
                "serverName": server.name,
                "status": "already_connected",
            }));
        }

        match self
            .services
            .connect_server(server.id)
            .await
            .map_err(IpcError::from)?
        {
            ConnectOutcome::Ready { connection } => {
                let _ = self.ui_tx.send(UiCommand::ServerConnected {
                    server_id: server.id,
                    connection,
                });
                Ok(serde_json::json!({
                    "serverId": server.id.to_string(),
                    "serverName": server.name,
                    "status": "connected",
                }))
            }
            ConnectOutcome::HostKeyRequired { prompt } => Err(IpcError::new(
                "ssh_host_key_unknown",
                format!(
                    "服务器 {} 主机指纹未知 ({})，请在 Harbor 桌面端确认信任后再试",
                    server.name, prompt.sha256
                ),
                false,
            )),
            ConnectOutcome::HostKeyChanged { prompt } => Err(IpcError::new(
                "ssh_host_key_changed",
                format!(
                    "服务器 {} 主机指纹已变化 (期望 {}，实际 {})，连接已阻断",
                    server.name, prompt.expected_sha256, prompt.actual_sha256
                ),
                false,
            )),
        }
    }

    async fn handle_server_disconnect(
        &self,
        selector: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let (server, conn) = self.require_connected_server(selector).await?;
        self.services
            .disconnect_server(conn)
            .await
            .map_err(IpcError::from)?;
        self.registry.remove_for_server(server.id);
        let _ = self.ui_tx.send(UiCommand::ServerDisconnected {
            server_id: server.id,
        });
        Ok(serde_json::json!({
            "serverId": server.id.to_string(),
            "serverName": server.name,
            "status": "disconnected",
        }))
    }

    async fn handle_terminal_list(
        &self,
        server_selector: Option<&str>,
    ) -> Result<serde_json::Value, IpcError> {
        let servers = self.services.list_servers().await.map_err(IpcError::from)?;
        let filter_server_id = match server_selector {
            Some(sel) => Some(Self::resolve_server_ipc(&servers, sel)?.id),
            None => None,
        };

        let records = self.registry.list_for_server(filter_server_id);

        let mut list: Vec<TerminalInfo> = records
            .into_iter()
            .map(|rec| {
                let server_name = servers
                    .iter()
                    .find(|s| s.id == rec.server_id)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| rec.server_id.to_string());
                let (cols, rows) = rec.emulator.dimensions();
                TerminalInfo {
                    session_id: rec.session_id.to_string(),
                    server_id: rec.server_id.to_string(),
                    server_name,
                    title: rec.title,
                    is_agent: rec.is_agent,
                    agent_name: rec.agent_name,
                    cols: u32::from(cols),
                    rows: u32::from(rows),
                    focused: rec.focused,
                    closed: rec.closed,
                }
            })
            .collect();
        list.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        to_json(list)
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_terminal_open(
        &self,
        server_selector: &str,
        title: Option<String>,
        is_agent: bool,
        agent_name: Option<String>,
        focus: bool,
        split: bool,
        cols: Option<u32>,
        rows: Option<u32>,
    ) -> Result<serde_json::Value, IpcError> {
        let server = self.find_server(server_selector).await?;
        let conn = match self
            .services
            .active_connection_alive_for_server(server.id)
            .await
        {
            Some(existing) => existing,
            None => match self
                .services
                .connect_server(server.id)
                .await
                .map_err(IpcError::from)?
            {
                ConnectOutcome::Ready { connection } => {
                    let _ = self.ui_tx.send(UiCommand::ServerConnected {
                        server_id: server.id,
                        connection: connection.clone(),
                    });
                    connection
                }
                ConnectOutcome::HostKeyRequired { prompt } => {
                    return Err(IpcError::new(
                        "ssh_host_key_unknown",
                        format!(
                            "服务器 {} 主机指纹未知 ({})，请在 Harbor 桌面端确认信任",
                            server.name, prompt.sha256
                        ),
                        false,
                    ));
                }
                ConnectOutcome::HostKeyChanged { prompt } => {
                    return Err(IpcError::new(
                        "ssh_host_key_changed",
                        format!(
                            "服务器 {} 主机指纹已变化 (期望 {}，实际 {})，连接已阻断",
                            server.name, prompt.expected_sha256, prompt.actual_sha256
                        ),
                        false,
                    ));
                }
            },
        };

        // Reuse an active, non-taken-over Agent session with the same normalized identity.
        if is_agent
            && title.is_none()
            && let Some(rec) = self
                .registry
                .find_reusable_agent_session(server.id, agent_name.as_deref())
        {
            if focus {
                if self
                    .ui_tx
                    .send(UiCommand::FocusTerminal {
                        server_id: server.id,
                        session_id: rec.session_id,
                    })
                    .is_err()
                {
                    return Err(IpcError::internal(
                        "Harbor 桌面窗口未就绪或已关闭，无法聚焦终端会话",
                    ));
                }
                self.registry.set_focused(server.id, rec.session_id);
            }
            let (c, r) = rec.emulator.dimensions();
            return to_json(TerminalInfo {
                session_id: rec.session_id.to_string(),
                server_id: server.id.to_string(),
                server_name: server.name,
                title: rec.title,
                is_agent: rec.is_agent,
                agent_name: rec.agent_name,
                cols: u32::from(c),
                rows: u32::from(r),
                focused: focus || rec.focused,
                closed: rec.closed,
            });
        }

        let target_cols = cols.unwrap_or(u32::from(DEFAULT_TERM_COLS)).clamp(2, 1000);
        let target_rows = rows.unwrap_or(u32::from(DEFAULT_TERM_ROWS)).clamp(2, 1000);
        let session = self
            .services
            .terminal_open(conn.clone(), target_cols, target_rows)
            .await
            .map_err(IpcError::from)?;
        let emulator = TerminalEmulator::new(
            target_cols as u16,
            target_rows as u16,
            DEFAULT_SCROLLBACK_LINES,
        );
        let label = title.unwrap_or_else(|| {
            if is_agent {
                format!("AI · {}", agent_name.as_deref().unwrap_or("Agent"))
            } else {
                "shell".to_owned()
            }
        });

        let session_id = session.id();
        let record = LiveSessionRecord {
            session_id,
            server_id: server.id,
            connection: conn.clone(),
            emulator: emulator.clone(),
            title: label.clone(),
            is_agent,
            agent_name: agent_name.clone(),
            human_took_over: false,
            focused: focus,
            closed: false,
        };
        self.registry.insert(record);

        if self
            .ui_tx
            .send(UiCommand::AttachTerminal {
                server_id: server.id,
                session: session.clone(),
                emulator,
                title: label.clone(),
                is_agent,
                agent_name: agent_name.clone(),
                focus,
                split,
            })
            .is_err()
        {
            let _ = self.services.terminal_close(&conn, session_id).await;
            self.registry.remove(session_id);
            return Err(IpcError::internal(
                "Harbor 桌面窗口未就绪或已关闭，已拒绝创建不可见的终端会话",
            ));
        }

        to_json(TerminalInfo {
            session_id: session_id.to_string(),
            server_id: server.id.to_string(),
            server_name: server.name,
            title: label,
            is_agent,
            agent_name,
            cols: target_cols,
            rows: target_rows,
            focused: focus,
            closed: false,
        })
    }

    async fn handle_terminal_send(
        &self,
        session_id_raw: &str,
        input: &str,
        append_newline: bool,
        focus: bool,
    ) -> Result<serde_json::Value, IpcError> {
        let session_id = Self::parse_session_id(session_id_raw)?;
        let rec = self.get_session_record(session_id)?;
        if rec.closed {
            return Err(IpcError::new("conflict", "终端会话已关闭", false));
        }
        if rec.human_took_over {
            return Err(IpcError::permission_denied(
                "该终端会话已由人工接管，已禁止 Agent 继续写入，直到用户在桌面端交还控制权",
            ));
        }
        if focus && self.ui_tx.is_closed() {
            return Err(IpcError::internal(
                "Harbor 桌面窗口未就绪或已关闭，已拒绝执行需要聚焦的终端写入",
            ));
        }
        let mut bytes = input.as_bytes().to_vec();
        if append_newline {
            bytes.push(b'\r');
        }
        if bytes.len() > MAX_TERMINAL_WRITE_BYTES {
            return Err(IpcError::invalid_request("输入内容超过终端写入上限"));
        }
        self.services
            .terminal_write(&rec.connection, session_id, &bytes)
            .await
            .map_err(IpcError::from)?;
        if focus {
            if self
                .ui_tx
                .send(UiCommand::FocusTerminal {
                    server_id: rec.server_id,
                    session_id,
                })
                .is_err()
            {
                return Err(IpcError::internal(
                    "Harbor 桌面窗口未就绪或已关闭，终端聚焦失败",
                ));
            }
            self.registry.set_focused(rec.server_id, session_id);
        }
        Ok(serde_json::json!({
            "sessionId": session_id.to_string(),
            "bytesWritten": bytes.len(),
        }))
    }

    async fn handle_terminal_read(
        &self,
        session_id_raw: &str,
        lines: Option<usize>,
    ) -> Result<serde_json::Value, IpcError> {
        let session_id = Self::parse_session_id(session_id_raw)?;
        let rec = self.get_session_record(session_id)?;
        let limit = lines.unwrap_or(DEFAULT_READ_LINES).clamp(1, 10_000);
        let full = rec.emulator.snapshot_text(limit.saturating_add(1));
        let all_lines: Vec<&str> = full.lines().collect();
        let truncated = all_lines.len() > limit;
        let selected = if truncated {
            all_lines[all_lines.len() - limit..].join("\n")
        } else {
            full
        };
        let line_count = selected.lines().count();
        to_json(TerminalReadResponse {
            session_id: session_id.to_string(),
            content: selected,
            lines: line_count,
            truncated,
        })
    }

    async fn handle_terminal_wait(
        &self,
        session_id_raw: &str,
        pattern: Option<&str>,
        idle_ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> Result<serde_json::Value, IpcError> {
        let session_id = Self::parse_session_id(session_id_raw)?;
        let rec = self.get_session_record(session_id)?;
        let start = Instant::now();
        let timeout = Duration::from_millis(
            timeout_ms
                .unwrap_or(DEFAULT_WAIT_TIMEOUT_MS)
                .clamp(50, MAX_WAIT_TIMEOUT_MS),
        );
        let idle = Duration::from_millis(idle_ms.unwrap_or(DEFAULT_WAIT_IDLE_MS).clamp(20, 30_000));
        let mut rx = rec.emulator.subscribe_updates();
        let mut lifecycle_rx = self.registry.subscribe_lifecycle();

        // Check immediately in case pattern is already visible.
        let initial = rec.emulator.snapshot_text(DEFAULT_READ_LINES);
        let initially_closed = self.registry.is_closed_or_missing(session_id);
        if let Some(pat) = pattern
            && !pat.is_empty()
            && initial.contains(pat)
        {
            return to_json(TerminalWaitResponse {
                session_id: session_id.to_string(),
                matched: true,
                timed_out: false,
                idle_reached: false,
                closed: initially_closed,
                output: initial,
                elapsed_ms: start.elapsed().as_millis() as u64,
            });
        }

        if initially_closed {
            return to_json(TerminalWaitResponse {
                session_id: session_id.to_string(),
                matched: false,
                timed_out: false,
                idle_reached: false,
                closed: true,
                output: initial,
                elapsed_ms: start.elapsed().as_millis() as u64,
            });
        }

        let deadline = tokio::time::Instant::now() + timeout;
        let mut idle_deadline = tokio::time::Instant::now() + idle;
        let mut idle_reached = false;
        let mut matched = false;
        let mut timed_out = false;
        let mut closed = false;

        loop {
            if self.registry.is_closed_or_missing(session_id) {
                closed = true;
                break;
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                timed_out = true;
                break;
            }
            let next_wake = deadline.min(idle_deadline);
            let wait_for = next_wake.saturating_duration_since(now);

            tokio::select! {
                changed = rx.changed() => {
                    if changed.is_err() {
                        closed = true;
                        break;
                    }
                    let current = rec.emulator.snapshot_text(DEFAULT_READ_LINES);
                    if let Some(pat) = pattern && !pat.is_empty() && current.contains(pat) {
                        matched = true;
                        break;
                    }
                    if self.registry.is_closed_or_missing(session_id) {
                        closed = true;
                        break;
                    }
                    idle_deadline = tokio::time::Instant::now() + idle;
                }
                life = lifecycle_rx.changed() => {
                    if life.is_err() || self.registry.is_closed_or_missing(session_id) {
                        closed = true;
                        break;
                    }
                }
                () = tokio::time::sleep(wait_for) => {
                    if self.registry.is_closed_or_missing(session_id) {
                        closed = true;
                        break;
                    }
                    if tokio::time::Instant::now() >= deadline {
                        timed_out = true;
                        break;
                    }
                    if pattern.is_none_or(str::is_empty) {
                        idle_reached = true;
                        break;
                    }
                    idle_deadline = tokio::time::Instant::now() + idle;
                }
            }
        }

        let output = rec.emulator.snapshot_text(DEFAULT_READ_LINES);
        to_json(TerminalWaitResponse {
            session_id: session_id.to_string(),
            matched,
            timed_out,
            idle_reached,
            closed,
            output,
            elapsed_ms: start.elapsed().as_millis() as u64,
        })
    }

    async fn handle_terminal_close(
        &self,
        session_id_raw: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let session_id = Self::parse_session_id(session_id_raw)?;
        let rec = self.get_session_record(session_id)?;
        let _ = self
            .services
            .terminal_close(&rec.connection, session_id)
            .await;
        self.registry.remove(session_id);
        let _ = self.ui_tx.send(UiCommand::CloseTerminal {
            server_id: rec.server_id,
            session_id,
        });
        Ok(serde_json::json!({
            "sessionId": session_id.to_string(),
            "closed": true,
        }))
    }

    async fn handle_terminal_focus(
        &self,
        server_selector: Option<&str>,
        session_id_raw: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let session_id = Self::parse_session_id(session_id_raw)?;
        let rec = self.get_session_record(session_id)?;
        if let Some(sel) = server_selector {
            let server = self.find_server(sel).await?;
            if server.id != rec.server_id {
                return Err(IpcError::new(
                    "not_found",
                    "指定终端会话不属于目标服务器",
                    false,
                ));
            }
        }
        if self
            .ui_tx
            .send(UiCommand::FocusTerminal {
                server_id: rec.server_id,
                session_id,
            })
            .is_err()
        {
            return Err(IpcError::internal(
                "Harbor 桌面窗口未就绪或已关闭，无法聚焦终端会话",
            ));
        }
        self.registry.set_focused(rec.server_id, session_id);
        Ok(serde_json::json!({
            "serverId": rec.server_id.to_string(),
            "sessionId": session_id.to_string(),
            "focused": true,
        }))
    }

    async fn handle_file_list(
        &self,
        server_selector: &str,
        path: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let (server, conn) = self.require_connected_server(server_selector).await?;
        let dir = RemoteDirectoryPath::try_new(path).map_err(IpcError::from)?;
        let entries = self
            .services
            .file_list(&conn, &dir)
            .await
            .map_err(IpcError::from)?;
        let mapped = entries
            .into_iter()
            .map(|entry| FileEntryInfo {
                name: entry.name,
                path: entry.path,
                kind: match entry.kind {
                    RemoteFileKind::File => "file".to_owned(),
                    RemoteFileKind::Directory => "directory".to_owned(),
                    RemoteFileKind::Symlink => "symlink".to_owned(),
                    RemoteFileKind::Other => "other".to_owned(),
                },
                size: entry.size,
                mode: entry.permissions.map(|m| format!("{:04o}", m & 0o7777)),
                modified_at: entry.modified_at.map(|t| t as i64),
            })
            .collect();
        to_json(FileListResponse {
            server_id: server.id.to_string(),
            path: dir.as_str().to_owned(),
            entries: mapped,
        })
    }

    async fn handle_file_read(
        &self,
        server_selector: &str,
        path: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let (server, conn) = self.require_connected_server(server_selector).await?;
        let remote_path = RemotePath::try_new(path).map_err(IpcError::from)?;
        let file = self
            .services
            .file_read(&conn, &remote_path)
            .await
            .map_err(IpcError::from)?;
        to_json(FileReadResponse {
            server_id: server.id.to_string(),
            path: file.path,
            content: file.text,
            sha256: file.sha256,
            size: file.size,
        })
    }

    async fn handle_file_write(
        &self,
        server_selector: &str,
        path: &str,
        content: String,
        expected_sha256: Option<String>,
    ) -> Result<serde_json::Value, IpcError> {
        let (server, conn) = self.require_connected_server(server_selector).await?;
        let remote_path = RemotePath::try_new(path).map_err(IpcError::from)?;
        let sha256 = match expected_sha256 {
            Some(sha) if !sha.trim().is_empty() => sha,
            _ => {
                self.services
                    .file_read(&conn, &remote_path)
                    .await
                    .map_err(IpcError::from)?
                    .sha256
            }
        };
        let result = self
            .services
            .file_write(&conn, &remote_path, content, &sha256)
            .await
            .map_err(IpcError::from)?;
        to_json(FileWriteResponse {
            server_id: server.id.to_string(),
            path: result.path,
            sha256: result.sha256,
            bytes_written: result.size,
        })
    }

    async fn handle_monitor_snapshot(
        &self,
        server_selector: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let (_server, conn) = self.require_connected_server(server_selector).await?;
        let snapshot = self
            .services
            .monitor_snapshot(&conn)
            .await
            .map_err(IpcError::from)?;
        to_json(snapshot)
    }

    async fn handle_docker_list(
        &self,
        server_selector: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let (_server, conn) = self.require_connected_server(server_selector).await?;
        let list = self
            .services
            .docker_list(&conn)
            .await
            .map_err(IpcError::from)?;
        to_json(list)
    }

    async fn handle_docker_logs(
        &self,
        server_selector: &str,
        container: &str,
        tail: Option<u32>,
    ) -> Result<serde_json::Value, IpcError> {
        let (_server, conn) = self.require_connected_server(server_selector).await?;
        let logs = self
            .services
            .docker_logs(&conn, container, tail.unwrap_or(200))
            .await
            .map_err(IpcError::from)?;
        to_json(logs)
    }

    async fn handle_docker_action(
        &self,
        server_selector: &str,
        container: &str,
        action_raw: &str,
    ) -> Result<serde_json::Value, IpcError> {
        let (server, conn) = self.require_connected_server(server_selector).await?;
        let action = match action_raw.trim().to_ascii_lowercase().as_str() {
            "start" => DockerAction::Start,
            "stop" => DockerAction::Stop,
            "restart" => DockerAction::Restart,
            other => {
                return Err(IpcError::invalid_request(format!(
                    "不支持的 Docker 操作：{other}（可选：start / stop / restart）"
                )));
            }
        };
        self.services
            .docker_action(&conn, container, action)
            .await
            .map_err(IpcError::from)?;
        to_json(DockerActionResponse {
            server_id: server.id.to_string(),
            container: container.to_owned(),
            action: action_raw.trim().to_ascii_lowercase(),
            status: "ok".to_owned(),
        })
    }
}

#[async_trait]
impl<S> IpcHandler for HarborIpcHandler<S>
where
    S: SecretStore + Send + Sync + 'static,
{
    async fn handle(&self, command: ControlCommand) -> Result<serde_json::Value, IpcError> {
        match command {
            ControlCommand::Status => self.handle_status().await,
            ControlCommand::ServerList => self.handle_server_list().await,
            ControlCommand::ServerAdd {
                name,
                host,
                port,
                user,
                auth_type,
                group,
                favorite,
            } => {
                self.handle_server_add(name, host, port, user, auth_type, group, favorite)
                    .await
            }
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
            } => {
                self.handle_server_update(
                    &server,
                    name,
                    host,
                    port,
                    user,
                    auth_type,
                    group,
                    clear_group,
                    favorite,
                )
                .await
            }
            ControlCommand::ServerDelete { server } => self.handle_server_delete(&server).await,
            ControlCommand::ServerConnect { server } => self.handle_server_connect(&server).await,
            ControlCommand::ServerDisconnect { server } => {
                self.handle_server_disconnect(&server).await
            }
            ControlCommand::GroupList => self.handle_group_list().await,
            ControlCommand::GroupAdd { name, sort_order } => {
                self.handle_group_add(name, sort_order).await
            }
            ControlCommand::GroupDelete { group } => self.handle_group_delete(&group).await,
            ControlCommand::TerminalList { server } => {
                self.handle_terminal_list(server.as_deref()).await
            }
            ControlCommand::TerminalOpen {
                server,
                title,
                is_agent,
                agent_name,
                focus,
                split,
                cols,
                rows,
            } => {
                self.handle_terminal_open(
                    &server, title, is_agent, agent_name, focus, split, cols, rows,
                )
                .await
            }
            ControlCommand::TerminalSend {
                session_id,
                input,
                append_newline,
                focus,
            } => {
                self.handle_terminal_send(&session_id, &input, append_newline, focus)
                    .await
            }
            ControlCommand::TerminalRead { session_id, lines } => {
                self.handle_terminal_read(&session_id, lines).await
            }
            ControlCommand::TerminalWait {
                session_id,
                pattern,
                idle_ms,
                timeout_ms,
            } => {
                self.handle_terminal_wait(&session_id, pattern.as_deref(), idle_ms, timeout_ms)
                    .await
            }
            ControlCommand::TerminalClose { session_id } => {
                self.handle_terminal_close(&session_id).await
            }
            ControlCommand::TerminalFocus { server, session_id } => {
                self.handle_terminal_focus(server.as_deref(), &session_id)
                    .await
            }
            ControlCommand::FileList { server, path } => {
                self.handle_file_list(&server, &path).await
            }
            ControlCommand::FileRead { server, path } => {
                self.handle_file_read(&server, &path).await
            }
            ControlCommand::FileWrite {
                server,
                path,
                content,
                expected_sha256,
            } => {
                self.handle_file_write(&server, &path, content, expected_sha256)
                    .await
            }
            ControlCommand::MonitorSnapshot { server } => {
                self.handle_monitor_snapshot(&server).await
            }
            ControlCommand::DockerList { server } => self.handle_docker_list(&server).await,
            ControlCommand::DockerLogs {
                server,
                container,
                tail,
            } => self.handle_docker_logs(&server, &container, tail).await,
            ControlCommand::DockerAction {
                server,
                container,
                action,
            } => {
                self.handle_docker_action(&server, &container, &action)
                    .await
            }
        }
    }
}

fn to_json<T: serde::Serialize>(value: T) -> Result<serde_json::Value, IpcError> {
    serde_json::to_value(value).map_err(|err| IpcError::internal(err.to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use harbor_app_core::{ServerCredentialInput, ServerInput};
    #[cfg(unix)]
    use harbor_ipc::{IpcClient, IpcEndpoint, IpcServer};
    use opspilot_persistence::Database;
    use opspilot_secrets::MemorySecretStore;
    use opspilot_secrets::{SecretKind, SecretRef, SecretValue};
    use opspilot_ssh_core::ConnectionHandle;

    use super::*;
    use crate::state::new_session_registry;

    #[derive(Clone, Debug, Default)]
    struct TestSecretStore(Arc<MemorySecretStore>);

    #[async_trait]
    impl SecretStore for TestSecretStore {
        async fn put(
            &self,
            kind: SecretKind,
            owner_id: Id,
            value: SecretValue,
        ) -> Result<SecretRef, opspilot_domain::CoreError> {
            self.0.put(kind, owner_id, value).await
        }

        async fn get(
            &self,
            secret_ref: &SecretRef,
        ) -> Result<SecretValue, opspilot_domain::CoreError> {
            self.0.get(secret_ref).await
        }

        async fn delete(&self, secret_ref: &SecretRef) -> Result<(), opspilot_domain::CoreError> {
            self.0.delete(secret_ref).await
        }
    }

    async fn setup_handler() -> (
        tempfile::TempDir,
        Arc<HarborIpcHandler<TestSecretStore>>,
        CoreServices<TestSecretStore>,
        SharedSessionRegistry,
        CliControlGate,
        mpsc::UnboundedReceiver<UiCommand>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("harbor.sqlite"))
            .await
            .unwrap();
        let services = CoreServices::new(db, TestSecretStore::default());
        let registry = new_session_registry();
        let gate = CliControlGate::new(true);
        let (ui_tx, ui_rx) = mpsc::unbounded_channel();
        let handler = Arc::new(HarborIpcHandler::new(
            services.clone(),
            registry.clone(),
            gate.clone(),
            "test-ipc".to_owned(),
            ui_tx,
        ));
        (dir, handler, services, registry, gate, ui_rx)
    }

    #[tokio::test]
    async fn status_and_server_list_omit_secrets() {
        let (_dir, handler, services, registry, _gate, _ui_rx) = setup_handler().await;
        let server = services
            .create_server(
                ServerInput {
                    name: "prod-api-01".to_owned(),
                    host: "10.0.0.10".to_owned(),
                    port: 22,
                    user: "ops".to_owned(),
                    auth_type: AuthType::Password,
                    group_id: None,
                    favorite: true,
                },
                ServerCredentialInput {
                    credential: "super-secret-password".to_owned(),
                },
            )
            .await
            .unwrap();

        let emulator = TerminalEmulator::new(80, 24, 100);
        emulator.feed_bytes(b"hello harbor\r\n");
        let session_id = Id::new();
        registry.insert(LiveSessionRecord {
            session_id,
            server_id: server.id,
            connection: ConnectionHandle::new(server.id, Id::new()),
            emulator,
            title: "AI · codex".to_owned(),
            is_agent: true,
            agent_name: Some("codex".to_owned()),
            human_took_over: false,
            focused: true,
            closed: false,
        });

        let status: StatusResponse =
            serde_json::from_value(handler.handle(ControlCommand::Status).await.unwrap()).unwrap();
        assert!(status.cli_enabled);
        assert_eq!(status.open_terminals, 1);
        assert_eq!(status.endpoint, "test-ipc");

        let list_value = handler.handle(ControlCommand::ServerList).await.unwrap();
        let raw_json = list_value.to_string();
        assert!(!raw_json.contains("super-secret-password"));
        assert!(!raw_json.contains("secretRef"));
        let servers: Vec<ServerSummary> = serde_json::from_value(list_value).unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].name, "prod-api-01");
        assert!(servers[0].favorite);
        assert!(servers[0].has_credential);
    }

    #[tokio::test]
    async fn catalog_commands_manage_groups_and_pending_servers_without_secrets() {
        let (_dir, handler, services, _registry, _gate, mut ui_rx) = setup_handler().await;

        // 1. Add and list group
        let grp_val = handler
            .handle(ControlCommand::GroupAdd {
                name: "Production".to_owned(),
                sort_order: 10,
            })
            .await
            .unwrap();
        let grp: GroupSummary = serde_json::from_value(grp_val).unwrap();
        assert_eq!(grp.name, "Production");
        assert_eq!(grp.sort_order, 10);
        assert!(matches!(ui_rx.try_recv(), Ok(UiCommand::RefreshCatalog)));

        let groups: Vec<GroupSummary> =
            serde_json::from_value(handler.handle(ControlCommand::GroupList).await.unwrap())
                .unwrap();
        assert_eq!(groups, vec![grp.clone()]);

        // 2. Add server (case-insensitive group name, pending credential)
        let srv_val = handler
            .handle(ControlCommand::ServerAdd {
                name: "edge-01".to_owned(),
                host: "10.0.1.5".to_owned(),
                port: 2222,
                user: "deploy".to_owned(),
                auth_type: "key".to_owned(),
                group: Some("production".to_owned()),
                favorite: true,
            })
            .await
            .unwrap();
        let raw_add = srv_val.to_string();
        assert!(!raw_add.contains("secretRef"));
        assert!(!raw_add.contains("secret_ref"));
        let srv: ServerSummary = serde_json::from_value(srv_val).unwrap();
        assert_eq!(srv.name, "edge-01");
        assert_eq!(srv.port, 2222);
        assert_eq!(srv.group_id.as_deref(), Some(grp.id.as_str()));
        assert!(srv.favorite);
        assert!(!srv.has_credential);
        assert!(matches!(ui_rx.try_recv(), Ok(UiCommand::RefreshCatalog)));

        // 3. Reject invalid auth_type and conflicting group flags
        let bad_auth = handler
            .handle(ControlCommand::ServerAdd {
                name: "bad".to_owned(),
                host: "10.0.1.6".to_owned(),
                port: 22,
                user: "ops".to_owned(),
                auth_type: "kerberos".to_owned(),
                group: None,
                favorite: false,
            })
            .await
            .unwrap_err();
        assert_eq!(bad_auth.code, "invalid_request");

        let conflict_group = handler
            .handle(ControlCommand::ServerUpdate {
                server: "edge-01".to_owned(),
                name: None,
                host: None,
                port: None,
                user: None,
                auth_type: None,
                group: Some("Production".to_owned()),
                clear_group: true,
                favorite: None,
            })
            .await
            .unwrap_err();
        assert_eq!(conflict_group.code, "invalid_request");

        // 4. Update pending server metadata (including clearing group and switching auth_type)
        let upd_val = handler
            .handle(ControlCommand::ServerUpdate {
                server: "EDGE-01".to_owned(),
                name: Some("edge-02".to_owned()),
                host: None,
                port: Some(22),
                user: None,
                auth_type: Some("password".to_owned()),
                group: None,
                clear_group: true,
                favorite: Some(false),
            })
            .await
            .unwrap();
        let raw_upd = upd_val.to_string();
        assert!(!raw_upd.contains("secretRef"));
        assert!(!raw_upd.contains("secret_ref"));
        let upd: ServerSummary = serde_json::from_value(upd_val).unwrap();
        assert_eq!(upd.id, srv.id);
        assert_eq!(upd.name, "edge-02");
        assert_eq!(upd.port, 22);
        assert_eq!(upd.auth_type, "password");
        assert_eq!(upd.group_id, None);
        assert!(!upd.favorite);
        assert!(!upd.has_credential);
        assert!(matches!(ui_rx.try_recv(), Ok(UiCommand::RefreshCatalog)));

        // 5. Server with credential cannot change auth_type via CLI without credential
        let cred_srv = services
            .create_server(
                ServerInput {
                    name: "sec-01".to_owned(),
                    host: "10.0.2.1".to_owned(),
                    port: 22,
                    user: "ops".to_owned(),
                    auth_type: AuthType::Password,
                    group_id: None,
                    favorite: false,
                },
                ServerCredentialInput {
                    credential: "do-not-leak-me".to_owned(),
                },
            )
            .await
            .unwrap();
        let err = handler
            .handle(ControlCommand::ServerUpdate {
                server: cred_srv.id.to_string(),
                name: None,
                host: None,
                port: None,
                user: None,
                auth_type: Some("key".to_owned()),
                group: None,
                clear_group: false,
                favorite: None,
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, "validation");
        assert!(!err.message.contains("do-not-leak-me"));

        // 6. Delete server and group
        let del_srv = handler
            .handle(ControlCommand::ServerDelete {
                server: "edge-02".to_owned(),
            })
            .await
            .unwrap();
        assert_eq!(del_srv["deleted"], true);
        assert_eq!(del_srv["serverId"], srv.id);
        assert_eq!(del_srv["name"], "edge-02");
        assert!(del_srv["warning"].is_null());
        assert!(matches!(ui_rx.try_recv(), Ok(UiCommand::RefreshCatalog)));

        let del_grp = handler
            .handle(ControlCommand::GroupDelete {
                group: "production".to_owned(),
            })
            .await
            .unwrap();
        assert_eq!(del_grp["deleted"], true);
        assert_eq!(del_grp["groupId"], grp.id);
        assert_eq!(del_grp["name"], "Production");
        assert!(matches!(ui_rx.try_recv(), Ok(UiCommand::RefreshCatalog)));

        let groups_after: Vec<GroupSummary> =
            serde_json::from_value(handler.handle(ControlCommand::GroupList).await.unwrap())
                .unwrap();
        assert!(groups_after.is_empty());
    }

    #[tokio::test]
    async fn terminal_read_and_wait_support_pattern_and_idle() {
        let (_dir, handler, _services, registry, _gate, _ui_rx) = setup_handler().await;
        let server_id = Id::new();
        let session_id = Id::new();
        let emulator = TerminalEmulator::new(80, 24, 200);
        emulator.feed_bytes(b"line1\r\nline2\r\nline3\r\n");

        registry.insert(LiveSessionRecord {
            session_id,
            server_id,
            connection: ConnectionHandle::new(server_id, Id::new()),
            emulator: emulator.clone(),
            title: "agent".to_owned(),
            is_agent: true,
            agent_name: Some("claude".to_owned()),
            human_took_over: false,
            focused: false,
            closed: false,
        });

        let read: TerminalReadResponse = serde_json::from_value(
            handler
                .handle(ControlCommand::TerminalRead {
                    session_id: session_id.to_string(),
                    lines: Some(2),
                })
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(read.truncated);
        assert!(read.content.contains("line3"));

        // Spawn delayed output containing READY marker.
        let emu_bg = emulator.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            emu_bg.feed_bytes(b"deploy complete READY\r\n");
        });

        let wait_pat: TerminalWaitResponse = serde_json::from_value(
            handler
                .handle(ControlCommand::TerminalWait {
                    session_id: session_id.to_string(),
                    pattern: Some("READY".to_owned()),
                    idle_ms: Some(400),
                    timeout_ms: Some(2_000),
                })
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(wait_pat.matched);
        assert!(!wait_pat.timed_out);
        assert!(wait_pat.output.contains("READY"));

        let wait_idle: TerminalWaitResponse = serde_json::from_value(
            handler
                .handle(ControlCommand::TerminalWait {
                    session_id: session_id.to_string(),
                    pattern: None,
                    idle_ms: Some(80),
                    timeout_ms: Some(1_000),
                })
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(wait_idle.idle_reached);
        assert!(!wait_idle.timed_out);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn kill_switch_blocks_ipc_server_requests() {
        let (dir, handler, _services, _registry, gate, _ui_rx) = setup_handler().await;
        let endpoint = IpcEndpoint::unix_socket(dir.path().join("harbor.sock"));
        let server = IpcServer::bind(endpoint.clone(), gate.clone(), handler)
            .await
            .unwrap();
        let mut client = IpcClient::connect(&endpoint).await.unwrap();

        let ok = client.request(ControlCommand::Status).await.unwrap();
        assert_eq!(ok["cliEnabled"], true);

        gate.trigger_kill_switch();
        assert!(!gate.is_enabled());

        // Existing client connection is aborted immediately by the kill switch.
        let existing_err = client.request(ControlCommand::Status).await.unwrap_err();
        assert!(matches!(
            existing_err,
            harbor_ipc::ClientError::Protocol(_) | harbor_ipc::ClientError::Remote(_)
        ));

        // Subsequent connections are explicitly rejected with permission_denied.
        let mut new_client = IpcClient::connect(&endpoint).await.unwrap();
        let err = new_client
            .request(ControlCommand::Status)
            .await
            .unwrap_err();
        match err {
            harbor_ipc::ClientError::Remote(ipc_err) => {
                assert_eq!(ipc_err.code, "permission_denied");
            }
            other => panic!("expected permission_denied, got {other:?}"),
        }

        server.shutdown().await;
    }

    #[tokio::test]
    async fn duplicate_server_and_group_names_return_ambiguous_error() {
        let (_dir, handler, services, _registry, _gate, _ui_rx) = setup_handler().await;
        let a = services
            .create_server_without_credential(ServerInput {
                name: "prod-web".to_owned(),
                host: "a.invalid".to_owned(),
                port: 22,
                user: "ops".to_owned(),
                auth_type: AuthType::Key,
                group_id: None,
                favorite: false,
            })
            .await
            .unwrap();
        let b = services
            .create_server_without_credential(ServerInput {
                name: "PROD-WEB".to_owned(),
                host: "b.invalid".to_owned(),
                port: 22,
                user: "ops".to_owned(),
                auth_type: AuthType::Key,
                group_id: None,
                favorite: false,
            })
            .await
            .unwrap();

        let err = handler
            .handle(ControlCommand::ServerConnect {
                server: "prod-web".to_owned(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, "ambiguous");
        assert!(err.message.contains(&a.id.to_string()));
        assert!(err.message.contains(&b.id.to_string()));

        // Exact ID resolves deterministically without ambiguity.
        let by_id = handler
            .handle(ControlCommand::TerminalList {
                server: Some(a.id.to_string()),
            })
            .await
            .unwrap();
        assert_eq!(by_id, serde_json::json!([]));

        let err_list = handler
            .handle(ControlCommand::TerminalList {
                server: Some("prod-web".to_owned()),
            })
            .await
            .unwrap_err();
        assert_eq!(err_list.code, "ambiguous");

        // Duplicate group names also fail explicitly with ambiguous.
        let g1 = services
            .create_group(GroupInput {
                name: "Edge".to_owned(),
                sort_order: 1,
            })
            .await
            .unwrap();
        let g2 = services
            .create_group(GroupInput {
                name: "edge".to_owned(),
                sort_order: 2,
            })
            .await
            .unwrap();
        let g_err = handler
            .handle(ControlCommand::GroupDelete {
                group: "edge".to_owned(),
            })
            .await
            .unwrap_err();
        assert_eq!(g_err.code, "ambiguous");
        assert!(g_err.message.contains(&g1.id.to_string()));
        assert!(g_err.message.contains(&g2.id.to_string()));

        let deleted = handler
            .handle(ControlCommand::GroupDelete {
                group: g1.id.to_string(),
            })
            .await
            .unwrap();
        assert_eq!(deleted["groupId"], g1.id.to_string());
    }

    #[tokio::test]
    async fn human_takeover_blocks_terminal_send_until_handed_back() {
        let (_dir, handler, _services, registry, _gate, _ui_rx) = setup_handler().await;
        let server_id = Id::new();
        let session_id = Id::new();
        registry.insert(LiveSessionRecord {
            session_id,
            server_id,
            connection: ConnectionHandle::new(server_id, Id::new()),
            emulator: TerminalEmulator::new(80, 24, 100),
            title: "AI · codex".to_owned(),
            is_agent: true,
            agent_name: Some("codex".to_owned()),
            human_took_over: false,
            focused: false,
            closed: false,
        });

        assert!(registry.mark_human_took_over(session_id));
        let blocked = handler
            .handle(ControlCommand::TerminalSend {
                session_id: session_id.to_string(),
                input: "ls".to_owned(),
                append_newline: true,
                focus: false,
            })
            .await
            .unwrap_err();
        assert_eq!(blocked.code, "permission_denied");

        assert!(registry.hand_back_to_agent(session_id));
        let after_handback = handler
            .handle(ControlCommand::TerminalSend {
                session_id: session_id.to_string(),
                input: "ls".to_owned(),
                append_newline: true,
                focus: false,
            })
            .await
            .unwrap_err();
        // Now passes the takeover gate and reaches the transport layer (no real SSH session in unit test).
        assert_ne!(after_handback.code, "permission_denied");
    }

    #[tokio::test]
    async fn reusable_agent_session_respects_takeover_and_agent_identity() {
        let (_dir, _handler, _services, registry, _gate, _ui_rx) = setup_handler().await;
        let server_id = Id::new();
        let codex_id = Id::new();
        let claude_id = Id::new();

        registry.insert(LiveSessionRecord {
            session_id: codex_id,
            server_id,
            connection: ConnectionHandle::new(server_id, Id::new()),
            emulator: TerminalEmulator::new(80, 24, 100),
            title: "AI · codex".to_owned(),
            is_agent: true,
            agent_name: Some("codex".to_owned()),
            human_took_over: false,
            focused: false,
            closed: false,
        });
        registry.insert(LiveSessionRecord {
            session_id: claude_id,
            server_id,
            connection: ConnectionHandle::new(server_id, Id::new()),
            emulator: TerminalEmulator::new(80, 24, 100),
            title: "AI · claude".to_owned(),
            is_agent: true,
            agent_name: Some("claude".to_owned()),
            human_took_over: false,
            focused: false,
            closed: false,
        });

        assert_eq!(
            registry
                .find_reusable_agent_session(server_id, Some("codex"))
                .map(|r| r.session_id),
            Some(codex_id)
        );
        assert_eq!(
            registry
                .find_reusable_agent_session(server_id, Some("claude"))
                .map(|r| r.session_id),
            Some(claude_id)
        );
        assert!(
            registry
                .find_reusable_agent_session(server_id, None)
                .is_none()
        );

        assert!(registry.mark_human_took_over(codex_id));
        assert!(
            registry
                .find_reusable_agent_session(server_id, Some("codex"))
                .is_none()
        );
        assert_eq!(
            registry
                .find_reusable_agent_session(server_id, Some("claude"))
                .map(|r| r.session_id),
            Some(claude_id)
        );
    }

    #[tokio::test]
    async fn terminal_focus_and_focused_send_fail_closed_when_ui_dropped() {
        let (_dir, handler, _services, registry, _gate, ui_rx) = setup_handler().await;
        drop(ui_rx);

        let server_id = Id::new();
        let session_id = Id::new();
        registry.insert(LiveSessionRecord {
            session_id,
            server_id,
            connection: ConnectionHandle::new(server_id, Id::new()),
            emulator: TerminalEmulator::new(80, 24, 100),
            title: "shell".to_owned(),
            is_agent: false,
            agent_name: None,
            human_took_over: false,
            focused: false,
            closed: false,
        });

        let focus_err = handler
            .handle(ControlCommand::TerminalFocus {
                server: None,
                session_id: session_id.to_string(),
            })
            .await
            .unwrap_err();
        assert_eq!(focus_err.code, "internal");
        assert!(!registry.get(session_id).unwrap().focused);

        let send_err = handler
            .handle(ControlCommand::TerminalSend {
                session_id: session_id.to_string(),
                input: "echo hi".to_owned(),
                append_newline: true,
                focus: true,
            })
            .await
            .unwrap_err();
        assert_eq!(send_err.code, "internal");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn terminal_wait_returns_closed_when_closed_over_ipc() {
        let (dir, handler, _services, registry, gate, _ui_rx) = setup_handler().await;
        let server_id = Id::new();
        let session_id = Id::new();
        registry.insert(LiveSessionRecord {
            session_id,
            server_id,
            connection: ConnectionHandle::new(server_id, Id::new()),
            emulator: TerminalEmulator::new(80, 24, 100),
            title: "agent".to_owned(),
            is_agent: true,
            agent_name: Some("codex".to_owned()),
            human_took_over: false,
            focused: false,
            closed: false,
        });

        let endpoint = IpcEndpoint::unix_socket(dir.path().join("harbor-wait.sock"));
        let server = IpcServer::bind(endpoint.clone(), gate, handler)
            .await
            .unwrap();

        let mut wait_client = IpcClient::connect(&endpoint).await.unwrap();
        let mut close_client = IpcClient::connect(&endpoint).await.unwrap();
        let sid_for_close = session_id.to_string();
        let close_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            close_client
                .request(ControlCommand::TerminalClose {
                    session_id: sid_for_close,
                })
                .await
                .unwrap();
        });

        let wait_resp: TerminalWaitResponse = serde_json::from_value(
            wait_client
                .request(ControlCommand::TerminalWait {
                    session_id: session_id.to_string(),
                    pattern: None,
                    idle_ms: Some(500),
                    timeout_ms: Some(5_000),
                })
                .await
                .unwrap(),
        )
        .unwrap();
        close_task.await.unwrap();
        server.shutdown().await;

        assert!(wait_resp.closed);
        assert!(!wait_resp.idle_reached);
        assert!(!wait_resp.matched);
        assert!(!wait_resp.timed_out);
    }
}
