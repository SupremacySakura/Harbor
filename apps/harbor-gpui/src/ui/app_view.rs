use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{EditorState, InputEvent, InputState, TextareaState};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, PathPromptOptions, Render, Styled as _,
    Subscription, Task, Window, div, px,
};
use harbor_app_core::{
    ConnectionState, CoreServices, GroupInput, ServerCredentialInput, ServerInput,
    SshConfigImportApplyInput, SshConfigImportStatus,
};
use harbor_ipc::CliControlGate;
use harbor_terminal::{
    CommandHistoryStore, DEFAULT_SCROLLBACK_LINES, Osc7Scanner, SafeCommandTracker,
    TerminalEmulator, TerminalView, TerminalViewEvent,
};
use opspilot_domain::{AuthType, CoreError, CoreErrorCode, Id, Server, ServerGroup};
use opspilot_remote_adapters::DockerAction;
use opspilot_secrets::KeyringSecretStore;
use opspilot_ssh_core::{
    ConnectOutcome, ConnectionHandle, RemoteDirectoryPath, RemotePath, TerminalEvent,
    TerminalSession,
};
use tokio::sync::mpsc;

use crate::cli_install::install_cli_to_path;
use crate::state::{
    ConfirmTarget, ConnectionStatus, DEFAULT_TERM_COLS, DEFAULT_TERM_ROWS, LiveSessionRecord,
    MAX_SESSIONS_PER_SERVER, ModalState, PendingEditorAction, PendingHostKey, RemoteEditorState,
    ServerFormModal, ServerWorkspace, SessionMeta, SharedSessionRegistry, SplitSecondaryView,
    SshImportModal, TextPromptKind, ToastState, UiCommand, WorkspaceTab, join_remote_path,
    language_for_remote_path, parent_dir,
};
use crate::theme::HarborTheme;
use crate::tokio_bridge::{spawn_tokio, tokio_handle};
use crate::ui::dialogs::render_modal_overlay;
use crate::ui::docker_pane::render_docker_pane;
use crate::ui::editor_helpers::{
    SaveReconcileOutcome, SaveRequestKey, is_editor_dirty, reconcile_editor_save,
};
use crate::ui::files_pane::render_files_pane;
use crate::ui::monitor_pane::render_monitor_pane;
use crate::ui::sidebar::render_sidebar;
use crate::ui::status_bar::render_status_bar;
use crate::ui::tabs_bar::render_tabs_bar;
use crate::ui::terminal_pane::render_terminal_pane;
use crate::ui::topbar::render_topbar;
use crate::ui::transfer_helpers::{
    format_rename_error, format_rename_outcome, format_upload_outcome,
    read_private_key_file_bounded, read_upload_batch_bounded,
};

pub(crate) const MAX_PENDING_TERMINAL_EVENTS_PER_SESSION: usize = 256;

enum TerminalWriteOp {
    Bytes(Vec<u8>),
    InterruptCtrlC,
}

pub(crate) fn terminal_event_session_id(event: &TerminalEvent) -> Id {
    match event {
        TerminalEvent::Data(data) => data.terminal_session_id,
        TerminalEvent::Gap(gap) => gap.terminal_session_id,
        TerminalEvent::Closed(closed) => closed.terminal_session_id,
    }
}

pub(crate) fn buffer_pending_terminal_event(
    pending: &mut HashMap<Id, Vec<TerminalEvent>>,
    event: TerminalEvent,
    max_per_session: usize,
) {
    if max_per_session == 0 {
        return;
    }
    let sid = terminal_event_session_id(&event);
    let queue = pending.entry(sid).or_default();
    if queue.len() >= max_per_session {
        // Prefer dropping the oldest Data frame so Gap/Closed notifications are retained.
        if let Some(pos) = queue
            .iter()
            .position(|queued| matches!(queued, TerminalEvent::Data(_)))
        {
            queue.remove(pos);
        } else {
            queue.remove(0);
        }
    }
    queue.push(event);
}

pub(crate) fn drain_pending_terminal_events(
    pending: &mut HashMap<Id, Vec<TerminalEvent>>,
    session_id: Id,
) -> Vec<TerminalEvent> {
    pending.remove(&session_id).unwrap_or_default()
}

pub struct HarborApp {
    pub services: CoreServices<KeyringSecretStore>,
    pub cli_gate: CliControlGate,
    pub session_registry: SharedSessionRegistry,
    pub command_history: CommandHistoryStore,
    pub ipc_bound: bool,
    pub servers: Vec<Server>,
    pub groups: Vec<ServerGroup>,
    pub servers_loading: bool,
    pub selected_server_id: Option<Id>,
    pub workspaces: HashMap<Id, ServerWorkspace>,
    pub search_input: gpui_kit::Entity<InputState>,
    pub modal: Option<ModalState>,
    pub toast: Option<ToastState>,
    toast_seq: u64,
    next_editor_instance_id: u64,
    osc7_scanners: HashMap<Id, Osc7Scanner>,
    command_trackers: HashMap<Id, SafeCommandTracker>,
    pending_terminal_events: HashMap<Id, Vec<TerminalEvent>>,
    terminal_write_queues: HashMap<Id, mpsc::UnboundedSender<TerminalWriteOp>>,
    write_err_tx: mpsc::UnboundedSender<String>,
    window_handle: Option<gpui_kit::AnyWindowHandle>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
    _terminal_event_task: Task<()>,
    _conn_event_task: Task<()>,
    _ui_cmd_task: Task<()>,
    _write_err_task: Task<()>,
    _monitor_loop_task: Task<()>,
    _toast_clear_task: Option<Task<()>>,
    modal_input_sub: Option<Subscription>,
}

impl HarborApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        services: CoreServices<KeyringSecretStore>,
        cli_gate: CliControlGate,
        session_registry: SharedSessionRegistry,
        ipc_bound: bool,
        ui_rx: mpsc::UnboundedReceiver<UiCommand>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索服务器…"));
        let search_sub = cx.subscribe(&search_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });

        let mut term_rx = services.subscribe_terminal_events();
        let terminal_event_task = cx.spawn(async move |this, cx| {
            while let Some(event) = term_rx.recv().await {
                if this
                    .update(cx, |app, cx| app.handle_terminal_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut conn_rx = services.subscribe_connection_events();
        let conn_event_task = cx.spawn(async move |this, cx| {
            while let Ok(event) = conn_rx.recv().await {
                if this
                    .update(cx, |app, cx| app.handle_connection_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut ui_rx = ui_rx;
        let ui_cmd_task = cx.spawn(async move |this, cx| {
            while let Some(cmd) = ui_rx.recv().await {
                if this
                    .update(cx, |app, cx| app.handle_ui_command(cmd, cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        let (write_err_tx, mut write_err_rx) = mpsc::unbounded_channel::<String>();
        let write_err_task = cx.spawn(async move |this, cx| {
            while let Some(message) = write_err_rx.recv().await {
                if this
                    .update(cx, |app, cx| app.show_toast(message, true, cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        let monitor_loop_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if this
                    .update(cx, |app, cx| app.tick_monitor_sampling(cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut app = Self {
            services,
            cli_gate,
            session_registry,
            command_history: CommandHistoryStore::new(),
            ipc_bound,
            servers: Vec::new(),
            groups: Vec::new(),
            servers_loading: false,
            selected_server_id: None,
            workspaces: HashMap::new(),
            search_input,
            modal: None,
            toast: None,
            toast_seq: 0,
            next_editor_instance_id: 0,
            osc7_scanners: HashMap::new(),
            command_trackers: HashMap::new(),
            pending_terminal_events: HashMap::new(),
            terminal_write_queues: HashMap::new(),
            write_err_tx,
            window_handle: Some(window.window_handle()),
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![search_sub],
            _terminal_event_task: terminal_event_task,
            _conn_event_task: conn_event_task,
            _ui_cmd_task: ui_cmd_task,
            _write_err_task: write_err_task,
            _monitor_loop_task: monitor_loop_task,
            _toast_clear_task: None,
            modal_input_sub: None,
        };
        app.reload_catalog(cx);
        app
    }

    pub fn selected_server(&self) -> Option<&Server> {
        let id = self.selected_server_id?;
        self.servers.iter().find(|s| s.id == id)
    }

    pub fn selected_workspace(&self) -> Option<&ServerWorkspace> {
        let id = self.selected_server_id?;
        self.workspaces.get(&id)
    }

    fn ensure_workspace(&mut self, server_id: Id) -> &mut ServerWorkspace {
        self.workspaces
            .entry(server_id)
            .or_insert_with(|| ServerWorkspace::new(server_id, true))
    }

    pub fn show_toast(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let id = self.toast_seq;
        self.toast = Some(ToastState {
            id,
            message: message.into(),
            is_error,
        });
        cx.notify();

        self._toast_clear_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |app, cx| {
                if app.toast.as_ref().is_some_and(|t| t.id == id) {
                    app.toast = None;
                    cx.notify();
                }
            });
        }));
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        self.modal_input_sub = None;
        cx.notify();
    }

    pub fn reload_catalog(&mut self, cx: &mut Context<Self>) {
        self.servers_loading = true;
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            let servers = services.list_servers().await;
            let groups = services.list_groups().await;
            (servers, groups)
        });
        cx.spawn(async move |this, cx| {
            let (servers_res, groups_res) = task.await;
            let _ = this.update(cx, |app, cx| {
                app.servers_loading = false;
                match servers_res {
                    Ok(servers) => {
                        if let Some(sel) = app.selected_server_id
                            && !servers.iter().any(|s| s.id == sel)
                        {
                            app.selected_server_id = servers.first().map(|s| s.id);
                        } else if app.selected_server_id.is_none() {
                            app.selected_server_id = servers.first().map(|s| s.id);
                        }
                        for srv in &servers {
                            app.ensure_workspace(srv.id);
                        }
                        app.servers = servers;
                    }
                    Err(err) => {
                        app.show_toast(format!("读取服务器列表失败：{}", err.message()), true, cx);
                    }
                }
                if let Ok(groups) = groups_res {
                    app.groups = groups;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn select_server(&mut self, server_id: Id, cx: &mut Context<Self>) {
        self.selected_server_id = Some(server_id);
        self.ensure_workspace(server_id);
        cx.notify();
    }

    pub fn toggle_split(&mut self, server_id: Id, cx: &mut Context<Self>) {
        let ws = self.ensure_workspace(server_id);
        ws.split_open = !ws.split_open;
        if ws.split_open {
            let view = ws.split_view;
            self.load_secondary_if_needed(server_id, view, cx);
        }
        cx.notify();
    }

    pub fn set_active_tab(&mut self, server_id: Id, tab: WorkspaceTab, cx: &mut Context<Self>) {
        let ws = self.ensure_workspace(server_id);
        ws.active_tab = tab;
        if matches!(ws.status, ConnectionStatus::Ready) {
            match tab {
                WorkspaceTab::Files if ws.file_entries.is_empty() => {
                    let dir = ws.current_dir.clone();
                    self.load_remote_dir(server_id, dir, cx);
                }
                WorkspaceTab::Docker if ws.docker_containers.is_empty() => {
                    self.load_docker_containers(server_id, cx);
                }
                WorkspaceTab::Monitor => {
                    self.sample_monitor_for_server(server_id, cx);
                }
                _ => {}
            }
        }
        cx.notify();
    }

    pub fn set_split_view(
        &mut self,
        server_id: Id,
        view: SplitSecondaryView,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ensure_workspace(server_id);
        ws.split_view = view;
        ws.split_open = true;
        self.load_secondary_if_needed(server_id, view, cx);
        cx.notify();
    }

    fn load_secondary_if_needed(
        &mut self,
        server_id: Id,
        view: SplitSecondaryView,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.workspaces.get(&server_id) else {
            return;
        };
        if !matches!(ws.status, ConnectionStatus::Ready) {
            return;
        }
        match view {
            SplitSecondaryView::Files if ws.file_entries.is_empty() => {
                let dir = ws.current_dir.clone();
                self.load_remote_dir(server_id, dir, cx);
            }
            SplitSecondaryView::Docker if ws.docker_containers.is_empty() => {
                self.load_docker_containers(server_id, cx);
            }
            SplitSecondaryView::Monitor => {
                self.sample_monitor_for_server(server_id, cx);
            }
            _ => {}
        }
    }

    pub fn connect_server(&mut self, server_id: Id, cx: &mut Context<Self>) {
        let Some(server) = self.servers.iter().find(|s| s.id == server_id).cloned() else {
            return;
        };
        let ws = self.ensure_workspace(server_id);
        if matches!(
            ws.status,
            ConnectionStatus::Connecting | ConnectionStatus::Ready
        ) {
            return;
        }
        ws.status = ConnectionStatus::Connecting;
        cx.notify();

        let services = self.services.clone();
        let task = spawn_tokio(cx, async move { services.connect_server(server_id).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(ConnectOutcome::Ready { connection }) => {
                    app.on_server_connected(server_id, connection, cx);
                }
                Ok(ConnectOutcome::HostKeyRequired { prompt }) => {
                    let ws = app.ensure_workspace(server_id);
                    ws.status = ConnectionStatus::Disconnected;
                    app.modal = Some(ModalState::HostKey(PendingHostKey {
                        server_id,
                        server_name: server.name,
                        host: server.host,
                        port: server.port,
                        verification_id: prompt.verification_id,
                        is_changed: false,
                        algorithm: Some(prompt.algorithm),
                        sha256: prompt.sha256,
                        expected_sha256: None,
                        expires_at: prompt.expires_at,
                    }));
                    cx.notify();
                }
                Ok(ConnectOutcome::HostKeyChanged { prompt }) => {
                    let ws = app.ensure_workspace(server_id);
                    ws.status = ConnectionStatus::Error("主机指纹已变化".to_owned());
                    app.modal = Some(ModalState::HostKey(PendingHostKey {
                        server_id,
                        server_name: server.name,
                        host: server.host,
                        port: server.port,
                        verification_id: prompt.verification_id,
                        is_changed: true,
                        algorithm: None,
                        sha256: prompt.actual_sha256,
                        expected_sha256: Some(prompt.expected_sha256),
                        expires_at: prompt.expires_at,
                    }));
                    cx.notify();
                }
                Err(err) => {
                    let msg = err.message().to_owned();
                    let ws = app.ensure_workspace(server_id);
                    ws.status = ConnectionStatus::Error(msg.clone());
                    app.show_toast(format!("连接失败：{msg}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn on_server_connected(
        &mut self,
        server_id: Id,
        connection: ConnectionHandle,
        cx: &mut Context<Self>,
    ) {
        let should_open_shell = {
            let ws = self.ensure_workspace(server_id);
            ws.sessions.retain(|s| !s.closed);
            if ws
                .active_session_id
                .is_some_and(|aid| !ws.sessions.iter().any(|s| s.session_id == aid))
            {
                ws.active_session_id = ws.sessions.last().map(|s| s.session_id);
            }
            ws.connection = Some(connection);
            ws.status = ConnectionStatus::Ready;
            ws.sessions.is_empty()
        };
        self.show_toast("SSH 连接已建立", false, cx);

        let dir = self
            .workspaces
            .get(&server_id)
            .map(|w| w.current_dir.clone())
            .unwrap_or_else(|| "/".to_owned());
        self.load_remote_dir(server_id, dir, cx);
        self.sample_monitor_for_server(server_id, cx);
        self.load_docker_containers(server_id, cx);

        if should_open_shell {
            let services = self.services.clone();
            let conn = self
                .workspaces
                .get(&server_id)
                .and_then(|w| w.connection.clone());
            if let Some(conn) = conn {
                let task = spawn_tokio(cx, async move {
                    services
                        .terminal_open(
                            conn,
                            u32::from(DEFAULT_TERM_COLS),
                            u32::from(DEFAULT_TERM_ROWS),
                        )
                        .await
                });
                cx.spawn(async move |this, cx| {
                    let res = task.await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok(session) => {
                            let emulator = TerminalEmulator::new(
                                DEFAULT_TERM_COLS,
                                DEFAULT_TERM_ROWS,
                                DEFAULT_SCROLLBACK_LINES,
                            );
                            app.attach_terminal_session(
                                server_id,
                                session,
                                emulator,
                                "shell".to_owned(),
                                false,
                                None,
                                true,
                                false,
                                cx,
                            );
                        }
                        Err(err) => {
                            app.show_toast(
                                format!("打开默认终端失败：{}", err.message()),
                                true,
                                cx,
                            );
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub fn disconnect_server(&mut self, server_id: Id, cx: &mut Context<Self>) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.connection.clone())
        else {
            return;
        };
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move { services.disconnect_server(conn).await });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                app.mark_server_disconnected(server_id, cx);
                if let Err(err) = res {
                    app.show_toast(format!("断开时出现警告：{}", err.message()), true, cx);
                } else {
                    app.show_toast("已断开 SSH 连接", false, cx);
                }
            });
        })
        .detach();
    }

    fn mark_server_disconnected(&mut self, server_id: Id, cx: &mut Context<Self>) {
        let mut detached_session_ids = Vec::new();
        if let Some(ws) = self.workspaces.get_mut(&server_id) {
            ws.connection = None;
            ws.status = ConnectionStatus::Disconnected;
            ws.file_entries.clear();
            ws.files_loading = false;
            ws.files_error = None;
            ws.docker_containers.clear();
            ws.docker_loading = false;
            ws.docker_error = None;
            ws.docker_logs = None;
            for sess in ws.sessions.drain(..) {
                detached_session_ids.push(sess.session_id);
            }
            ws.active_session_id = None;
        }
        for rec in self.session_registry.remove_for_server(server_id) {
            detached_session_ids.push(rec.session_id);
        }
        for sid in detached_session_ids {
            self.terminal_write_queues.remove(&sid);
            self.command_trackers.remove(&sid);
            self.osc7_scanners.remove(&sid);
            self.pending_terminal_events.remove(&sid);
        }
        cx.notify();
    }

    pub fn reject_host_key(&mut self, cx: &mut Context<Self>) {
        self.close_modal(cx);
        self.show_toast("已拒绝主机指纹并阻断连接", false, cx);
    }

    pub fn trust_host_key_and_connect(&mut self, hk: PendingHostKey, cx: &mut Context<Self>) {
        self.close_modal(cx);
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            services
                .trust_host_key(hk.server_id, hk.verification_id)
                .await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => {
                    app.show_toast("已信任主机指纹，正在重新连接…", false, cx);
                    app.connect_server(hk.server_id, cx);
                }
                Err(err) => {
                    app.show_toast(format!("信任主机指纹失败：{}", err.message()), true, cx);
                }
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_terminal_session(
        &mut self,
        server_id: Id,
        title: Option<String>,
        is_agent: bool,
        agent_name: Option<String>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.workspaces.get(&server_id) else {
            return;
        };
        let Some(conn) = ws.connection.clone() else {
            self.show_toast("请先连接服务器", true, cx);
            return;
        };
        let active_count = ws.sessions.iter().filter(|s| !s.closed).count();
        if active_count >= MAX_SESSIONS_PER_SERVER {
            self.show_toast(
                format!("每台服务器最多支持 {MAX_SESSIONS_PER_SERVER} 个并发终端"),
                true,
                cx,
            );
            return;
        }
        let services = self.services.clone();
        let label = title.unwrap_or_else(|| format!("shell #{}", ws.sessions.len() + 1));
        let task = spawn_tokio(cx, async move {
            services
                .terminal_open(
                    conn,
                    u32::from(DEFAULT_TERM_COLS),
                    u32::from(DEFAULT_TERM_ROWS),
                )
                .await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(session) => {
                    let emulator = TerminalEmulator::new(
                        DEFAULT_TERM_COLS,
                        DEFAULT_TERM_ROWS,
                        DEFAULT_SCROLLBACK_LINES,
                    );
                    app.attach_terminal_session(
                        server_id, session, emulator, label, is_agent, agent_name, true, false, cx,
                    );
                }
                Err(err) => {
                    app.show_toast(format!("新建终端失败：{}", err.message()), true, cx);
                }
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn attach_terminal_session(
        &mut self,
        server_id: Id,
        session: TerminalSession,
        emulator: TerminalEmulator,
        title: String,
        is_agent: bool,
        agent_name: Option<String>,
        focus: bool,
        split: bool,
        cx: &mut Context<Self>,
    ) {
        let session_id = session.id();
        let conn = session.connection().clone();

        // Register in shared registry for IPC if not already present.
        self.session_registry.insert_if_absent(LiveSessionRecord {
            session_id,
            server_id,
            connection: conn.clone(),
            emulator: emulator.clone(),
            title: title.clone(),
            is_agent,
            agent_name: agent_name.clone(),
            human_took_over: false,
            focused: focus,
            closed: false,
        });

        let view = cx.new(|cx| {
            let mut v = TerminalView::new(emulator.clone(), cx);
            v.set_agent_active(is_agent, cx);
            v
        });
        let sub = cx.subscribe(&view, move |this, _view, event: &TerminalViewEvent, cx| {
            this.handle_terminal_view_event(server_id, session_id, event.clone(), cx);
        });
        self._subscriptions.push(sub);

        let ws = self.ensure_workspace(server_id);
        if split {
            ws.split_open = true;
        }
        if focus || ws.active_session_id.is_none() {
            ws.active_session_id = Some(session_id);
            ws.active_tab = WorkspaceTab::Terminal;
        }
        ws.sessions.push(SessionMeta {
            session_id,
            title,
            emulator,
            view,
            is_agent,
            agent_name,
            human_took_over: false,
            closed: false,
            cwd: None,
        });
        self.osc7_scanners.entry(session_id).or_default();
        self.command_trackers.entry(session_id).or_default();

        // Spawn a dedicated FIFO writer task for this session so keystrokes, pastes,
        // and Ctrl+C interrupts are always delivered strictly in order.
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<TerminalWriteOp>();
        self.terminal_write_queues.insert(session_id, write_tx);
        let services = self.services.clone();
        let write_conn = conn;
        let write_err_tx = self.write_err_tx.clone();
        tokio_handle(cx).spawn(async move {
            while let Some(op) = write_rx.recv().await {
                let (bytes, is_interrupt) = match op {
                    TerminalWriteOp::Bytes(bytes) => (bytes, false),
                    TerminalWriteOp::InterruptCtrlC => (vec![0x03], true),
                };
                if let Err(err) = services
                    .terminal_write(&write_conn, session_id, &bytes)
                    .await
                {
                    let msg = if is_interrupt {
                        format!(
                            "本地已接管会话，但向远端发送 Ctrl+C 失败：{}",
                            err.message()
                        )
                    } else {
                        format!("终端写入失败：{}", err.message())
                    };
                    let _ = write_err_tx.send(msg);
                }
            }
        });

        if focus {
            self.selected_server_id = Some(server_id);
        }

        // Replay any early terminal events that arrived before this session finished attaching.
        let early_events =
            drain_pending_terminal_events(&mut self.pending_terminal_events, session_id);
        for event in early_events {
            self.handle_terminal_event(event, cx);
        }
        cx.notify();
    }

    pub fn focus_terminal_session(
        &mut self,
        server_id: Id,
        session_id: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_server_id = Some(server_id);
        let focus_target = {
            let ws = self.ensure_workspace(server_id);
            ws.active_tab = WorkspaceTab::Terminal;
            ws.active_session_id = Some(session_id);
            ws.sessions
                .iter()
                .find(|s| s.session_id == session_id)
                .map(|s| s.view.read(cx).focus_handle(cx))
        };
        if let Some(fh) = focus_target {
            window.focus(&fh, cx);
        }
        self.session_registry.set_focused(server_id, session_id);
        cx.notify();
    }

    pub fn close_terminal_session(
        &mut self,
        server_id: Id,
        session_id: Id,
        cx: &mut Context<Self>,
    ) {
        let conn = self
            .workspaces
            .get(&server_id)
            .and_then(|w| w.connection.clone());
        if let Some(conn) = conn {
            let services = self.services.clone();
            spawn_tokio(cx, async move {
                let _ = services.terminal_close(&conn, session_id).await;
            })
            .detach();
        }
        self.remove_terminal_session(server_id, session_id, cx);
    }

    fn remove_terminal_session(&mut self, server_id: Id, session_id: Id, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspaces.get_mut(&server_id) {
            ws.sessions.retain(|s| s.session_id != session_id);
            if ws.active_session_id == Some(session_id) {
                ws.active_session_id = ws.sessions.last().map(|s| s.session_id);
            }
        }
        self.terminal_write_queues.remove(&session_id);
        self.command_trackers.remove(&session_id);
        self.osc7_scanners.remove(&session_id);
        self.pending_terminal_events.remove(&session_id);
        self.session_registry.remove(session_id);
        cx.notify();
    }

    pub fn take_over_and_interrupt(
        &mut self,
        server_id: Id,
        session_id: Id,
        cx: &mut Context<Self>,
    ) {
        self.mark_human_takeover(server_id, session_id, cx);
        let enqueued =
            self.enqueue_terminal_write_op(server_id, session_id, TerminalWriteOp::InterruptCtrlC);
        if enqueued {
            self.show_toast("已接管终端并发送 Ctrl+C 中断信号", false, cx);
        } else {
            self.show_toast(
                "本地已接管会话，但远端写入通道不可用，未能发送 Ctrl+C",
                true,
                cx,
            );
        }
    }

    pub fn hand_back_to_agent(&mut self, server_id: Id, session_id: Id, cx: &mut Context<Self>) {
        let view_to_update = if let Some(ws) = self.workspaces.get_mut(&server_id)
            && let Some(sess) = ws.sessions.iter_mut().find(|s| s.session_id == session_id)
            && sess.is_agent
            && !sess.closed
        {
            sess.human_took_over = false;
            Some(sess.view.clone())
        } else {
            None
        };
        if let Some(view) = view_to_update {
            view.update(cx, |v, cx| v.set_agent_active(true, cx));
            self.session_registry.hand_back_to_agent(session_id);
            self.show_toast("已将终端控制权交还 AI Agent", false, cx);
        }
    }

    fn mark_human_takeover(&mut self, server_id: Id, session_id: Id, cx: &mut Context<Self>) {
        let view_to_update = if let Some(ws) = self.workspaces.get_mut(&server_id)
            && let Some(sess) = ws.sessions.iter_mut().find(|s| s.session_id == session_id)
            && sess.is_agent
        {
            let changed = !sess.human_took_over;
            sess.human_took_over = true;
            Some((sess.view.clone(), changed))
        } else {
            None
        };
        if let Some((view, changed)) = view_to_update {
            self.session_registry.mark_human_took_over(session_id);
            if changed {
                view.update(cx, |v, cx| v.set_agent_active(false, cx));
                cx.notify();
            }
        }
    }

    fn enqueue_terminal_write_op(
        &mut self,
        server_id: Id,
        session_id: Id,
        op: TerminalWriteOp,
    ) -> bool {
        let is_live = self.workspaces.get(&server_id).is_some_and(|w| {
            w.connection.is_some()
                && w.sessions
                    .iter()
                    .any(|s| s.session_id == session_id && !s.closed)
        });
        if !is_live {
            return false;
        }
        let Some(tx) = self.terminal_write_queues.get(&session_id) else {
            return false;
        };
        if tx.send(op).is_err() {
            self.terminal_write_queues.remove(&session_id);
            return false;
        }
        true
    }

    fn write_terminal_bytes(
        &mut self,
        server_id: Id,
        session_id: Id,
        bytes: Vec<u8>,
        cx: &mut Context<Self>,
    ) {
        if !self.enqueue_terminal_write_op(server_id, session_id, TerminalWriteOp::Bytes(bytes)) {
            let still_open = self.workspaces.get(&server_id).is_some_and(|w| {
                w.sessions
                    .iter()
                    .any(|s| s.session_id == session_id && !s.closed)
            });
            if still_open {
                self.show_toast("终端写入失败：写入通道已关闭", true, cx);
            }
        }
    }

    fn handle_terminal_view_event(
        &mut self,
        server_id: Id,
        session_id: Id,
        event: TerminalViewEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TerminalViewEvent::Input(bytes) => {
                // Feed user input (including confirmed paste) through SafeCommandTracker so
                // non-echoed secrets/passwords never enter CommandHistoryStore.
                let tracker = self.command_trackers.entry(session_id).or_default();
                if let Some(cmd) = tracker.on_input(&bytes) {
                    let _ = self.command_history.add(&server_id.to_string(), &cmd);
                }
                self.write_terminal_bytes(server_id, session_id, bytes, cx);
            }
            TerminalViewEvent::Resize { cols, rows } => {
                if let Some(conn) = self
                    .workspaces
                    .get(&server_id)
                    .and_then(|w| w.connection.clone())
                {
                    let services = self.services.clone();
                    spawn_tokio(cx, async move {
                        let _ = services
                            .terminal_resize(&conn, session_id, u32::from(cols), u32::from(rows))
                            .await;
                    })
                    .detach();
                }
            }
            TerminalViewEvent::HumanTakeover => {
                self.mark_human_takeover(server_id, session_id, cx);
            }
            TerminalViewEvent::PasteConfirmationRequired { text, lines, bytes } => {
                self.modal = Some(ModalState::PasteConfirm {
                    server_id,
                    session_id,
                    text,
                    lines,
                    bytes,
                });
                cx.notify();
            }
            TerminalViewEvent::CopyText(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.show_toast("已复制选中文本", false, cx);
            }
            TerminalViewEvent::OpenCommandHistory => {
                if let Some(wh) = self.window_handle {
                    let _ = cx
                        .update_window(wh, |_, window, cx| {
                            let query_input = cx.new(|cx| {
                                InputState::new(window, cx).placeholder("模糊搜索该服务器命令历史…")
                            });
                            query_input.update(cx, |s, cx| s.focus(window, cx));
                            query_input
                        })
                        .map(|query_input| {
                            let sub = cx.subscribe(&query_input, |_, _, event: &InputEvent, cx| {
                                if matches!(event, InputEvent::Change) {
                                    cx.notify();
                                }
                            });
                            self.modal_input_sub = Some(sub);
                            self.modal = Some(ModalState::CommandHistory {
                                server_id,
                                session_id,
                                query_input,
                            });
                            cx.notify();
                        });
                }
            }
        }
    }

    pub fn confirm_terminal_paste(
        &mut self,
        server_id: Id,
        session_id: Id,
        text: String,
        cx: &mut Context<Self>,
    ) {
        self.close_modal(cx);
        let view = self
            .workspaces
            .get(&server_id)
            .and_then(|w| w.sessions.iter().find(|s| s.session_id == session_id))
            .map(|s| s.view.clone());
        if let Some(view) = view {
            view.update(cx, |v, cx| v.confirm_paste(text, cx));
        }
    }

    pub fn insert_command_into_terminal(
        &mut self,
        server_id: Id,
        session_id: Id,
        command: String,
        cx: &mut Context<Self>,
    ) {
        self.write_terminal_bytes(server_id, session_id, command.into_bytes(), cx);
    }

    fn handle_terminal_event(&mut self, event: TerminalEvent, cx: &mut Context<Self>) {
        let sid = terminal_event_session_id(&event);
        let registered_server_id = self
            .session_registry
            .get(sid)
            .map(|rec| rec.server_id)
            .or_else(|| {
                self.workspaces
                    .iter()
                    .find(|(_, ws)| ws.sessions.iter().any(|s| s.session_id == sid))
                    .map(|(server_id, _)| *server_id)
            });
        let Some(server_id) = registered_server_id else {
            buffer_pending_terminal_event(
                &mut self.pending_terminal_events,
                event,
                MAX_PENDING_TERMINAL_EVENTS_PER_SESSION,
            );
            return;
        };

        match event {
            TerminalEvent::Data(data) => {
                let cwd_update = self.osc7_scanners.entry(sid).or_default().feed(&data.bytes);

                let tracker = self.command_trackers.entry(sid).or_default();
                tracker.on_output(&data.bytes);
                let confirmed = tracker.take_confirmed();
                if !confirmed.is_empty() {
                    let history_key = server_id.to_string();
                    for cmd in confirmed {
                        let _ = self.command_history.add(&history_key, &cmd);
                    }
                }

                self.session_registry.feed_bytes(sid, &data.bytes);

                if let Some(cwd) = cwd_update {
                    if let Some(ws) = self.workspaces.get_mut(&server_id)
                        && let Some(sess) = ws.sessions.iter_mut().find(|s| s.session_id == sid)
                    {
                        sess.cwd = Some(cwd);
                    }
                    cx.notify();
                }
            }
            TerminalEvent::Gap(gap) => {
                let note = format!(
                    "\r\n\x1b[33m[harbor: 输出速率过快，已丢弃 {} 帧]\x1b[0m\r\n",
                    gap.missed
                );
                self.session_registry
                    .feed_bytes(gap.terminal_session_id, note.as_bytes());
            }
            TerminalEvent::Closed(_closed) => {
                self.terminal_write_queues.remove(&sid);
                self.command_trackers.remove(&sid);
                self.osc7_scanners.remove(&sid);
                self.session_registry
                    .mark_closed(sid, Some(b"\r\n\x1b[90m[session closed]\x1b[0m\r\n"));
                if let Some(ws) = self.workspaces.get_mut(&server_id)
                    && let Some(sess) = ws.sessions.iter_mut().find(|s| s.session_id == sid)
                {
                    sess.closed = true;
                }
                cx.notify();
            }
        }
    }

    fn handle_connection_event(
        &mut self,
        event: harbor_app_core::ConnectionStateEvent,
        cx: &mut Context<Self>,
    ) {
        match event.state {
            ConnectionState::Connecting => {
                self.ensure_workspace(event.server_id).status = ConnectionStatus::Connecting;
            }
            ConnectionState::PendingHostKey { prompt } => {
                self.ensure_workspace(event.server_id).status = ConnectionStatus::Disconnected;
                let (server_name, host, port) = self
                    .servers
                    .iter()
                    .find(|s| s.id == event.server_id)
                    .map(|s| (s.name.clone(), s.host.clone(), s.port))
                    .unwrap_or_else(|| (event.server_id.to_string(), "unknown".to_owned(), 22));
                self.modal = Some(ModalState::HostKey(PendingHostKey {
                    server_id: event.server_id,
                    server_name,
                    host,
                    port,
                    verification_id: prompt.verification_id,
                    is_changed: false,
                    algorithm: Some(prompt.algorithm),
                    sha256: prompt.sha256,
                    expected_sha256: None,
                    expires_at: prompt.expires_at,
                }));
            }
            ConnectionState::Ready => {
                let ws = self.ensure_workspace(event.server_id);
                if ws.connection.is_some() {
                    ws.status = ConnectionStatus::Ready;
                }
            }
            ConnectionState::Closed => {
                if let Some(event_conn_id) = event.connection_id
                    && let Some(active_conn) = self
                        .workspaces
                        .get(&event.server_id)
                        .and_then(|w| w.connection.as_ref())
                    && active_conn.connection_id() != event_conn_id
                {
                    return;
                }
                self.mark_server_disconnected(event.server_id, cx);
                return;
            }
            ConnectionState::Error { message, .. } => {
                self.ensure_workspace(event.server_id).status = ConnectionStatus::Error(message);
            }
        }
        cx.notify();
    }

    fn handle_ui_command(&mut self, cmd: UiCommand, cx: &mut Context<Self>) {
        match cmd {
            UiCommand::RefreshCatalog => {
                self.reload_catalog(cx);
            }
            UiCommand::ServerConnected {
                server_id,
                connection,
            } => {
                self.on_server_connected(server_id, connection, cx);
            }
            UiCommand::ServerDisconnected { server_id } => {
                self.mark_server_disconnected(server_id, cx);
            }
            UiCommand::AttachTerminal {
                server_id,
                session,
                emulator,
                title,
                is_agent,
                agent_name,
                focus,
                split,
            } => {
                self.attach_terminal_session(
                    server_id, session, emulator, title, is_agent, agent_name, focus, split, cx,
                );
            }
            UiCommand::FocusTerminal {
                server_id,
                session_id,
            } => {
                self.selected_server_id = Some(server_id);
                let ws = self.ensure_workspace(server_id);
                ws.active_tab = WorkspaceTab::Terminal;
                ws.active_session_id = Some(session_id);
                cx.notify();
            }
            UiCommand::CloseTerminal {
                server_id,
                session_id,
            } => {
                self.remove_terminal_session(server_id, session_id, cx);
            }
            UiCommand::Toast { message, is_error } => {
                self.show_toast(message, is_error, cx);
            }
        }
    }

    fn tick_monitor_sampling(&mut self, cx: &mut Context<Self>) {
        let ready_ids: Vec<Id> = self
            .workspaces
            .iter()
            .filter_map(|(id, ws)| matches!(ws.status, ConnectionStatus::Ready).then_some(*id))
            .collect();
        for server_id in ready_ids {
            self.sample_monitor_for_server(server_id, cx);
        }
    }

    pub fn sample_monitor_for_server(&mut self, server_id: Id, cx: &mut Context<Self>) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.connection.clone())
        else {
            return;
        };
        let expected_conn = conn.clone();
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move { services.monitor_snapshot(&conn).await });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                let Some(ws) = app.workspaces.get_mut(&server_id) else {
                    return;
                };
                // Isolate samples strictly by connection handle to avoid stale writes.
                if ws.connection.as_ref() != Some(&expected_conn) {
                    return;
                }
                match res {
                    Ok(snap) => ws.push_monitor_snapshot(snap),
                    Err(err) => ws.monitor_error = Some(err.message().to_owned()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_remote_dir(&mut self, server_id: Id, path: String, cx: &mut Context<Self>) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.connection.clone())
        else {
            return;
        };
        let dir = match RemoteDirectoryPath::try_new(&path) {
            Ok(d) => d,
            Err(err) => {
                self.show_toast(err.message().to_owned(), true, cx);
                return;
            }
        };
        let ws = self.ensure_workspace(server_id);
        ws.files_loading = true;
        ws.files_error = None;
        cx.notify();

        let services = self.services.clone();
        let dir_clone = dir.clone();
        let task = spawn_tokio(
            cx,
            async move { services.file_list(&conn, &dir_clone).await },
        );
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                let ws = app.ensure_workspace(server_id);
                ws.files_loading = false;
                match res {
                    Ok(entries) => {
                        ws.current_dir = dir.as_str().to_owned();
                        ws.file_entries = entries;
                        ws.files_error = None;
                    }
                    Err(err) => {
                        ws.files_error = Some(err.message().to_owned());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_remote_file(
        &mut self,
        server_id: Id,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ed) = self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.editor.as_ref())
            && ed.dirty
            && ed.path != path
        {
            let current_name = ed.path.rsplit('/').next().unwrap_or(&ed.path).to_owned();
            let next_name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            self.modal = Some(ModalState::DirtyEditorConfirm {
                server_id,
                file_name: current_name,
                action: PendingEditorAction::OpenFile {
                    path,
                    file_name: next_name,
                },
            });
            cx.notify();
            return;
        }
        self.open_remote_file_now(server_id, path, window.window_handle(), cx);
    }

    fn open_remote_file_now(
        &mut self,
        server_id: Id,
        path: String,
        window_handle: gpui_kit::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.connection.clone())
        else {
            return;
        };
        let remote_path = match RemotePath::try_new(&path) {
            Ok(p) => p,
            Err(err) => {
                self.show_toast(err.message().to_owned(), true, cx);
                return;
            }
        };
        let connection_id = conn.connection_id();
        let services = self.services.clone();
        let task = spawn_tokio(
            cx,
            async move { services.file_read(&conn, &remote_path).await },
        );
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(file) => {
                    let language = language_for_remote_path(&file.path).to_owned();
                    let lang_for_editor = language.clone();
                    let text_for_editor = file.text.clone();
                    let editor_state_res = cx.update_window(window_handle, |_, window, cx| {
                        cx.new(|cx| {
                            EditorState::new(window, cx)
                                .language(lang_for_editor)
                                .default_value(text_for_editor)
                        })
                    });
                    if let Ok(editor_state) = editor_state_res {
                        app.next_editor_instance_id = app.next_editor_instance_id.wrapping_add(1);
                        let instance_id = app.next_editor_instance_id;
                        let change_sub = cx.subscribe(
                            &editor_state,
                            move |this, state, event: &InputEvent, cx| {
                                if matches!(event, InputEvent::Change)
                                    && let Some(ws) = this.workspaces.get_mut(&server_id)
                                    && let Some(ed) = &mut ws.editor
                                    && ed.instance_id == instance_id
                                {
                                    ed.dirty = is_editor_dirty(
                                        state.read(cx).value().as_ref(),
                                        &ed.saved_content,
                                    );
                                    cx.notify();
                                }
                            },
                        );
                        let ws = app.ensure_workspace(server_id);
                        ws.editor = Some(RemoteEditorState {
                            instance_id,
                            connection_id,
                            path: file.path,
                            language,
                            original_sha256: file.sha256,
                            saved_content: file.text,
                            dirty: false,
                            saving: false,
                            state: editor_state,
                            _change_sub: change_sub,
                        });
                        cx.notify();
                    }
                }
                Err(err) => {
                    app.show_toast(format!("打开文件失败：{}", err.message()), true, cx);
                }
            });
        })
        .detach();
    }

    pub fn save_remote_editor(&mut self, server_id: Id, cx: &mut Context<Self>) {
        self.save_remote_editor_then(server_id, None, None, cx);
    }

    fn save_remote_editor_then(
        &mut self,
        server_id: Id,
        after_action: Option<PendingEditorAction>,
        window_handle: Option<gpui_kit::AnyWindowHandle>,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.workspaces.get_mut(&server_id) else {
            return;
        };
        let Some(conn) = ws.connection.clone() else {
            self.show_toast("连接已断开，无法保存", true, cx);
            return;
        };
        let Some(ed) = &mut ws.editor else {
            return;
        };
        if conn.connection_id() != ed.connection_id {
            self.show_toast(
                "原连接已失效，不能向新连接保存旧连接打开的文件草稿",
                true,
                cx,
            );
            return;
        }
        if ed.saving {
            return;
        }
        let req_key = ed.save_request_key();
        let path_str = ed.path.clone();
        let expected_sha = ed.original_sha256.clone();
        let content = ed.state.read(cx).value().to_string();
        let remote_path = match RemotePath::try_new(&path_str) {
            Ok(p) => p,
            Err(err) => {
                self.show_toast(err.message().to_owned(), true, cx);
                return;
            }
        };
        ed.saving = true;
        cx.notify();

        let services = self.services.clone();
        let saving_content = content.clone();
        let task = spawn_tokio(cx, async move {
            services
                .file_write(&conn, &remote_path, content, &expected_sha)
                .await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                let Some(ws) = app.workspaces.get_mut(&server_id) else {
                    return;
                };
                let active_key: Option<SaveRequestKey> =
                    ws.editor.as_ref().map(RemoteEditorState::save_request_key);
                let current_text = ws
                    .editor
                    .as_ref()
                    .map(|ed| ed.state.read(cx).value().to_string())
                    .unwrap_or_default();
                let res_sha = res.as_ref().map(|r| r.sha256.as_str()).map_err(|_| ());

                match reconcile_editor_save(
                    active_key.as_ref(),
                    &req_key,
                    &current_text,
                    &saving_content,
                    res_sha,
                ) {
                    SaveReconcileOutcome::IgnoredStale => {}
                    SaveReconcileOutcome::Applied {
                        new_sha256,
                        new_saved_text,
                        still_dirty,
                    } => {
                        if let Some(ed) = &mut ws.editor {
                            ed.saving = false;
                            ed.original_sha256 = new_sha256;
                            ed.saved_content = new_saved_text;
                            ed.dirty = still_dirty;
                        }
                        if still_dirty {
                            app.show_toast("已保存，但保存期间产生的新修改尚未保存", true, cx);
                        } else {
                            app.show_toast("文件已保存", false, cx);
                            if let Some(action) = after_action {
                                match action {
                                    PendingEditorAction::CloseEditor => {
                                        app.close_remote_editor(server_id, cx);
                                    }
                                    PendingEditorAction::OpenFile { path, .. } => {
                                        if let Some(wh) = window_handle.or(app.window_handle) {
                                            app.open_remote_file_now(server_id, path, wh, cx);
                                        }
                                    }
                                }
                            }
                        }
                        cx.notify();
                    }
                    SaveReconcileOutcome::Failed => {
                        if let Some(ed) = &mut ws.editor {
                            ed.saving = false;
                        }
                        if let Err(err) = res {
                            app.show_toast(format!("保存失败：{}", err.message()), true, cx);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn request_close_remote_editor(&mut self, server_id: Id, cx: &mut Context<Self>) {
        if let Some(ed) = self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.editor.as_ref())
            && ed.dirty
        {
            let file_name = ed.path.rsplit('/').next().unwrap_or(&ed.path).to_owned();
            self.modal = Some(ModalState::DirtyEditorConfirm {
                server_id,
                file_name,
                action: PendingEditorAction::CloseEditor,
            });
            cx.notify();
            return;
        }
        self.close_remote_editor(server_id, cx);
    }

    pub fn discard_editor_and_continue(
        &mut self,
        server_id: Id,
        action: PendingEditorAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_modal(cx);
        match action {
            PendingEditorAction::CloseEditor => self.close_remote_editor(server_id, cx),
            PendingEditorAction::OpenFile { path, .. } => {
                self.open_remote_file_now(server_id, path, window.window_handle(), cx);
            }
        }
    }

    pub fn save_editor_and_continue(
        &mut self,
        server_id: Id,
        action: PendingEditorAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_modal(cx);
        self.save_remote_editor_then(server_id, Some(action), Some(window.window_handle()), cx);
    }

    pub fn close_remote_editor(&mut self, server_id: Id, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspaces.get_mut(&server_id) {
            ws.editor = None;
            cx.notify();
        }
    }

    pub fn pick_and_upload_files(&mut self, server_id: Id, cx: &mut Context<Self>) {
        if self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.connection.as_ref())
            .is_none()
        {
            self.show_toast("请先连接服务器", true, cx);
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("选择要上传到远程目录的文件".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                app.upload_local_paths(server_id, paths, cx);
            });
        })
        .detach();
    }

    fn upload_local_paths(
        &mut self,
        server_id: Id,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let Some(ws) = self.workspaces.get(&server_id) else {
            return;
        };
        let Some(conn) = ws.connection.clone() else {
            return;
        };
        let dir_str = ws.current_dir.clone();
        let Ok(dir) = RemoteDirectoryPath::try_new(&dir_str) else {
            return;
        };
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            let upload_files =
                tokio::task::spawn_blocking(move || read_upload_batch_bounded(&paths))
                    .await
                    .map_err(|err| {
                        CoreError::new(
                            CoreErrorCode::Internal,
                            format!("读取上传文件任务异常：{err}"),
                            false,
                        )
                    })??;
            services.file_upload(&conn, &dir, &upload_files).await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(outcome) => {
                        let (is_error, message) = format_upload_outcome(&outcome);
                        app.show_toast(message, is_error, cx);
                    }
                    Err(err) => {
                        app.show_toast(format!("上传失败：{}", err.message()), true, cx);
                    }
                }
                // Always refresh the directory so UI mirrors true remote state after any attempt.
                app.load_remote_dir(server_id, dir_str, cx);
            });
        })
        .detach();
    }

    pub fn download_remote_file(
        &mut self,
        server_id: Id,
        remote_path_str: String,
        suggested_name: String,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|ws| ws.connection.clone())
        else {
            return;
        };
        let remote_path = match RemotePath::try_new(&remote_path_str) {
            Ok(p) => p,
            Err(err) => {
                self.show_toast(err.message().to_owned(), true, cx);
                return;
            }
        };
        let default_dir = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .map(|h| h.join("Downloads"))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let picker = cx.prompt_for_new_path(&default_dir, Some(&suggested_name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(save_path))) = picker.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                let services = app.services.clone();
                let conn = conn.clone();
                let remote_path = remote_path.clone();
                let task = spawn_tokio(cx, async move {
                    let dl = services
                        .file_download(&conn, &remote_path)
                        .await
                        .map_err(|e| e.message().to_owned())?;
                    std::fs::write(&save_path, &dl.bytes).map_err(|e| e.to_string())?;
                    Ok::<_, String>(save_path)
                });
                cx.spawn(async move |this, cx| {
                    let res = task.await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok(path) => {
                            app.show_toast(format!("已下载到 {}", path.display()), false, cx);
                        }
                        Err(msg) => app.show_toast(format!("下载失败：{msg}"), true, cx),
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    pub fn open_mkdir_prompt(
        &mut self,
        server_id: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = self
            .workspaces
            .get(&server_id)
            .map(|w| w.current_dir.clone())
            .unwrap_or_else(|| "/".to_owned());
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("新文件夹名称"));
        self.modal = Some(ModalState::TextPrompt {
            title: "新建文件夹".to_owned(),
            submit_label: "创建".to_owned(),
            kind: TextPromptKind::Mkdir {
                server_id,
                parent_dir: parent,
            },
            input,
            error: None,
        });
        cx.notify();
    }

    pub fn open_rename_prompt(
        &mut self,
        server_id: Id,
        source_path: String,
        current_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = parent_dir(&source_path);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(current_name));
        self.modal = Some(ModalState::TextPrompt {
            title: "重命名".to_owned(),
            submit_label: "确定".to_owned(),
            kind: TextPromptKind::RenameFile {
                server_id,
                source_path,
                parent_dir: parent,
            },
            input,
            error: None,
        });
        cx.notify();
    }

    pub fn submit_text_prompt(&mut self, kind: TextPromptKind, cx: &mut Context<Self>) {
        let name = match &self.modal {
            Some(ModalState::TextPrompt { input, .. }) => input.read(cx).value().trim().to_owned(),
            _ => return,
        };
        if name.is_empty() || name.contains('/') {
            if let Some(ModalState::TextPrompt { error, .. }) = &mut self.modal {
                *error = Some("请输入有效名称（不能包含 /）".to_owned());
                cx.notify();
            }
            return;
        }
        self.close_modal(cx);
        match kind {
            TextPromptKind::Mkdir {
                server_id,
                parent_dir,
            } => {
                let Some(conn) = self
                    .workspaces
                    .get(&server_id)
                    .and_then(|w| w.connection.clone())
                else {
                    return;
                };
                let target_str = join_remote_path(&parent_dir, &name);
                let Ok(target) = RemotePath::try_new(&target_str) else {
                    self.show_toast("路径无效", true, cx);
                    return;
                };
                let services = self.services.clone();
                let task =
                    spawn_tokio(cx, async move { services.file_mkdir(&conn, &target).await });
                cx.spawn(async move |this, cx| {
                    let res = task.await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok(_) => {
                            app.show_toast("文件夹已创建", false, cx);
                            app.load_remote_dir(server_id, parent_dir, cx);
                        }
                        Err(err) => {
                            app.show_toast(format!("创建失败：{}", err.message()), true, cx)
                        }
                    });
                })
                .detach();
            }
            TextPromptKind::RenameFile {
                server_id,
                source_path,
                parent_dir,
            } => {
                let Some(conn) = self
                    .workspaces
                    .get(&server_id)
                    .and_then(|w| w.connection.clone())
                else {
                    return;
                };
                let target_str = join_remote_path(&parent_dir, &name);
                let (Ok(src), Ok(dst)) = (
                    RemotePath::try_new(&source_path),
                    RemotePath::try_new(&target_str),
                ) else {
                    self.show_toast("路径无效", true, cx);
                    return;
                };
                let services = self.services.clone();
                let task = spawn_tokio(
                    cx,
                    async move { services.file_rename(&conn, &src, &dst).await },
                );
                cx.spawn(async move |this, cx| {
                    let res = task.await;
                    let _ = this.update(cx, |app, cx| {
                        match res {
                            Ok(outcome) => {
                                let (is_error, message) = format_rename_outcome(&outcome);
                                app.show_toast(message, is_error, cx);
                            }
                            Err(err) => {
                                let (is_error, message) = format_rename_error(&err);
                                app.show_toast(message, is_error, cx);
                            }
                        }
                        app.load_remote_dir(server_id, parent_dir, cx);
                    });
                })
                .detach();
            }
        }
    }

    pub fn prompt_delete_remote_file(
        &mut self,
        server_id: Id,
        path: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.modal = Some(ModalState::ConfirmDelete(ConfirmTarget::DeleteRemoteFile {
            server_id,
            path,
            name,
        }));
        cx.notify();
    }

    pub fn prompt_delete_server(&mut self, server_id: Id, cx: &mut Context<Self>) {
        let Some(srv) = self.servers.iter().find(|s| s.id == server_id) else {
            return;
        };
        self.modal = Some(ModalState::ConfirmDelete(ConfirmTarget::DeleteServer {
            server_id,
            name: srv.name.clone(),
        }));
        cx.notify();
    }

    pub fn execute_confirm_delete(&mut self, target: ConfirmTarget, cx: &mut Context<Self>) {
        self.close_modal(cx);
        match target {
            ConfirmTarget::DeleteServer { server_id, .. } => {
                let conn = self
                    .workspaces
                    .get(&server_id)
                    .and_then(|w| w.connection.clone());
                let services = self.services.clone();
                let task = spawn_tokio(cx, async move {
                    if let Some(c) = conn {
                        let _ = services.disconnect_server(c).await;
                    }
                    services.delete_server(server_id).await
                });
                cx.spawn(async move |this, cx| {
                    let res = task.await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok(outcome) => {
                            app.workspaces.remove(&server_id);
                            if let Some(warning) = outcome.warning {
                                app.show_toast(
                                    format!("服务器已删除，但凭据清理失败：{warning}"),
                                    true,
                                    cx,
                                );
                            } else {
                                app.show_toast("服务器已删除", false, cx);
                            }
                            app.reload_catalog(cx);
                        }
                        Err(err) => {
                            app.show_toast(format!("删除失败：{}", err.message()), true, cx)
                        }
                    });
                })
                .detach();
            }
            ConfirmTarget::DeleteRemoteFile {
                server_id, path, ..
            } => {
                let Some(conn) = self
                    .workspaces
                    .get(&server_id)
                    .and_then(|w| w.connection.clone())
                else {
                    return;
                };
                let Ok(remote_path) = RemotePath::try_new(&path) else {
                    self.show_toast("路径无效", true, cx);
                    return;
                };
                let dir = parent_dir(&path);
                let services = self.services.clone();
                let task = spawn_tokio(cx, async move {
                    services.file_delete(&conn, &remote_path).await
                });
                cx.spawn(async move |this, cx| {
                    let res = task.await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok(_) => {
                            app.show_toast("文件已删除", false, cx);
                            app.load_remote_dir(server_id, dir, cx);
                        }
                        Err(err) => {
                            app.show_toast(format!("删除失败：{}", err.message()), true, cx)
                        }
                    });
                })
                .detach();
            }
        }
    }

    pub fn load_docker_containers(&mut self, server_id: Id, cx: &mut Context<Self>) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|w| w.connection.clone())
        else {
            return;
        };
        let ws = self.ensure_workspace(server_id);
        ws.docker_loading = true;
        ws.docker_error = None;
        cx.notify();

        let services = self.services.clone();
        let task = spawn_tokio(cx, async move { services.docker_list(&conn).await });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                let ws = app.ensure_workspace(server_id);
                ws.docker_loading = false;
                match res {
                    Ok(list) => {
                        ws.docker_containers = list.containers;
                        ws.docker_error = None;
                    }
                    Err(err) => {
                        ws.docker_error = Some(err.message().to_owned());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_docker_logs(
        &mut self,
        server_id: Id,
        container_id: String,
        container_name: String,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|w| w.connection.clone())
        else {
            return;
        };
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            services.docker_logs(&conn, &container_id, 200).await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(logs) => {
                    let combined = if logs.stderr.is_empty() {
                        logs.stdout
                    } else if logs.stdout.is_empty() {
                        logs.stderr
                    } else {
                        format!("{}\n{}", logs.stdout, logs.stderr)
                    };
                    app.ensure_workspace(server_id).docker_logs = Some((container_name, combined));
                    cx.notify();
                }
                Err(err) => app.show_toast(format!("读取日志失败：{}", err.message()), true, cx),
            });
        })
        .detach();
    }

    pub fn close_docker_logs(&mut self, server_id: Id, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspaces.get_mut(&server_id) {
            ws.docker_logs = None;
            cx.notify();
        }
    }

    pub fn run_docker_action(
        &mut self,
        server_id: Id,
        container_id: String,
        action: DockerAction,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|w| w.connection.clone())
        else {
            return;
        };
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            services.docker_action(&conn, &container_id, action).await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => {
                    app.show_toast("Docker 操作已执行", false, cx);
                    app.load_docker_containers(server_id, cx);
                }
                Err(err) => app.show_toast(format!("Docker 操作失败：{}", err.message()), true, cx),
            });
        })
        .detach();
    }

    pub fn open_docker_exec(
        &mut self,
        server_id: Id,
        container_id: String,
        container_name: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self
            .workspaces
            .get(&server_id)
            .and_then(|w| w.connection.clone())
        else {
            return;
        };
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            services
                .docker_exec(
                    conn,
                    &container_id,
                    None,
                    u32::from(DEFAULT_TERM_COLS),
                    u32::from(DEFAULT_TERM_ROWS),
                )
                .await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(session) => {
                    let emulator = TerminalEmulator::new(
                        DEFAULT_TERM_COLS,
                        DEFAULT_TERM_ROWS,
                        DEFAULT_SCROLLBACK_LINES,
                    );
                    app.attach_terminal_session(
                        server_id,
                        session,
                        emulator,
                        format!("exec · {container_name}"),
                        false,
                        None,
                        true,
                        false,
                        cx,
                    );
                }
                Err(err) => {
                    app.show_toast(format!("Docker Exec 失败：{}", err.message()), true, cx)
                }
            });
        })
        .detach();
    }

    pub fn open_server_form(
        &mut self,
        editing_id: Option<Id>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = editing_id.and_then(|id| self.servers.iter().find(|s| s.id == id).cloned());
        let group_name = existing
            .as_ref()
            .and_then(|s| s.group_id)
            .and_then(|gid| self.groups.iter().find(|g| g.id == gid))
            .map(|g| g.name.clone())
            .unwrap_or_default();

        let name_val = existing
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let host_val = existing
            .as_ref()
            .map(|s| s.host.clone())
            .unwrap_or_default();
        let port_val = existing
            .as_ref()
            .map(|s| s.port.to_string())
            .unwrap_or_else(|| "22".to_owned());
        let user_val = existing
            .as_ref()
            .map(|s| s.user.clone())
            .unwrap_or_else(|| "root".to_owned());
        let auth_type = existing
            .as_ref()
            .map(|s| s.auth_type)
            .unwrap_or(AuthType::Password);
        let favorite = existing.as_ref().is_some_and(|s| s.favorite);

        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("例如：prod-api-01")
                .default_value(name_val)
        });
        let host_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("例如：10.0.0.12")
                .default_value(host_val)
        });
        let port_input = cx.new(|cx| InputState::new(window, cx).default_value(port_val));
        let user_input = cx.new(|cx| InputState::new(window, cx).default_value(user_val));
        let group_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("例如：生产集群")
                .default_value(group_name)
        });
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("仅存入系统凭据库，绝不写入 SQLite")
                .masked(true)
        });
        let private_key_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(
                    "粘贴 OpenSSH / PEM 私钥内容（保留换行），或点击上方按钮从本地文件导入",
                )
                .rows(6)
        });

        self.modal = Some(ModalState::ServerForm(ServerFormModal {
            editing_id,
            name_input,
            host_input,
            port_input,
            user_input,
            group_input,
            password_input,
            private_key_input,
            auth_type,
            favorite,
            error: None,
            saving: false,
        }));
        cx.notify();
    }

    pub fn pick_private_key_file(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.modal, Some(ModalState::ServerForm(_))) {
            return;
        }
        let Some(window_handle) = self.window_handle else {
            return;
        };
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 SSH 私钥文件（上限 256 KiB）".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |_app, cx| {
                let task = spawn_tokio(cx, async move {
                    tokio::task::spawn_blocking(move || read_private_key_file_bounded(&path))
                        .await
                        .map_err(|err| {
                            CoreError::new(
                                CoreErrorCode::Internal,
                                format!("读取私钥文件任务异常：{err}"),
                                false,
                            )
                        })?
                });
                cx.spawn(async move |this, cx| {
                    let res = task.await;
                    let _ = this.update(cx, |app, cx| {
                        let Some(ModalState::ServerForm(form)) = &mut app.modal else {
                            return;
                        };
                        match res {
                            Ok(contents) => {
                                let target = form.private_key_input.clone();
                                form.error = None;
                                let _ = cx.update_window(window_handle, |_, window, cx| {
                                    target.update(cx, |state, cx| {
                                        state.set_value(contents, window, cx);
                                    });
                                });
                                app.show_toast(
                                    "已载入本地私钥（保存后仅写入系统凭据库）",
                                    false,
                                    cx,
                                );
                            }
                            Err(err) => {
                                form.error = Some(err.message().to_owned());
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    pub fn set_form_auth_type(&mut self, auth_type: AuthType, cx: &mut Context<Self>) {
        if let Some(ModalState::ServerForm(form)) = &mut self.modal {
            form.auth_type = auth_type;
            cx.notify();
        }
    }

    pub fn toggle_form_favorite(&mut self, cx: &mut Context<Self>) {
        if let Some(ModalState::ServerForm(form)) = &mut self.modal {
            form.favorite = !form.favorite;
            cx.notify();
        }
    }

    pub fn submit_server_form(&mut self, cx: &mut Context<Self>) {
        let (editing_id, name, host, port_raw, user, group_raw, cred_raw, auth_type, favorite) =
            match &self.modal {
                Some(ModalState::ServerForm(f)) => {
                    let cred = match f.auth_type {
                        AuthType::Password => f.password_input.read(cx).value().to_string(),
                        AuthType::Key => f.private_key_input.read(cx).value().to_string(),
                    };
                    (
                        f.editing_id,
                        f.name_input.read(cx).value().trim().to_owned(),
                        f.host_input.read(cx).value().trim().to_owned(),
                        f.port_input.read(cx).value().trim().to_owned(),
                        f.user_input.read(cx).value().trim().to_owned(),
                        f.group_input.read(cx).value().trim().to_owned(),
                        cred,
                        f.auth_type,
                        f.favorite,
                    )
                }
                _ => return,
            };

        let port: u32 = match port_raw.parse() {
            Ok(p) if (1..=65535).contains(&p) => p,
            _ => {
                if let Some(ModalState::ServerForm(f)) = &mut self.modal {
                    f.error = Some("端口必须是 1-65535 之间的数字".to_owned());
                    cx.notify();
                }
                return;
            }
        };
        if name.is_empty() || host.is_empty() || user.is_empty() {
            if let Some(ModalState::ServerForm(f)) = &mut self.modal {
                f.error = Some("名称、主机和用户名不能为空".to_owned());
                cx.notify();
            }
            return;
        }
        if editing_id.is_none() && cred_raw.trim().is_empty() {
            if let Some(ModalState::ServerForm(f)) = &mut self.modal {
                f.error = Some("新增服务器必须填写密码或私钥内容".to_owned());
                cx.notify();
            }
            return;
        }

        if let Some(ModalState::ServerForm(f)) = &mut self.modal {
            f.saving = true;
            f.error = None;
            cx.notify();
        }

        let services = self.services.clone();
        let existing_groups = self.groups.clone();
        let task = spawn_tokio(cx, async move {
            let group_id = if group_raw.is_empty() {
                None
            } else if let Some(g) = existing_groups
                .iter()
                .find(|g| g.name.eq_ignore_ascii_case(&group_raw))
            {
                Some(g.id)
            } else {
                let created = services
                    .create_group(GroupInput {
                        name: group_raw,
                        sort_order: existing_groups.len() as i64,
                    })
                    .await?;
                Some(created.id)
            };

            let input = ServerInput {
                name,
                host,
                port,
                user,
                auth_type,
                group_id,
                favorite,
            };
            if let Some(id) = editing_id {
                let cred = (!cred_raw.trim().is_empty()).then_some(ServerCredentialInput {
                    credential: cred_raw,
                });
                let outcome = services.update_server(id, input, cred).await?;
                Ok::<_, CoreError>((outcome.server, outcome.warning))
            } else {
                let server = services
                    .create_server(
                        input,
                        ServerCredentialInput {
                            credential: cred_raw,
                        },
                    )
                    .await?;
                Ok::<_, CoreError>((server, None))
            }
        });

        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok((server, warning)) => {
                    app.selected_server_id = Some(server.id);
                    app.close_modal(cx);
                    if let Some(warning) = warning {
                        app.show_toast(
                            format!("服务器已更新，但旧凭据清理失败：{warning}"),
                            true,
                            cx,
                        );
                    } else {
                        app.show_toast("服务器已保存（凭据仅存 Keychain）", false, cx);
                    }
                    app.reload_catalog(cx);
                }
                Err(err) => {
                    if let Some(ModalState::ServerForm(f)) = &mut app.modal {
                        f.saving = false;
                        f.error = Some(err.message().to_owned());
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_ssh_import_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = Some(ModalState::SshImport(SshImportModal {
            preview: None,
            selected_ids: Vec::new(),
            loading: true,
            error: None,
        }));
        cx.notify();

        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            services.ssh_config_import_preview("harbor-desktop").await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(ModalState::SshImport(imp)) = &mut app.modal {
                    imp.loading = false;
                    match res {
                        Ok(preview) => {
                            imp.selected_ids = preview
                                .items
                                .iter()
                                .filter(|i| matches!(i.status, SshConfigImportStatus::Ready))
                                .map(|i| i.id)
                                .collect();
                            imp.preview = Some(preview);
                        }
                        Err(err) => {
                            imp.error = Some(err.message().to_owned());
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_ssh_import_row(&mut self, row_id: Id, cx: &mut Context<Self>) {
        if let Some(ModalState::SshImport(imp)) = &mut self.modal {
            if let Some(pos) = imp.selected_ids.iter().position(|id| *id == row_id) {
                imp.selected_ids.remove(pos);
            } else {
                imp.selected_ids.push(row_id);
            }
            cx.notify();
        }
    }

    pub fn apply_ssh_import(&mut self, cx: &mut Context<Self>) {
        let (preview_id, selected_row_ids) = match &self.modal {
            Some(ModalState::SshImport(imp)) => match &imp.preview {
                Some(p) => (p.preview_id, imp.selected_ids.clone()),
                None => return,
            },
            _ => return,
        };
        if let Some(ModalState::SshImport(imp)) = &mut self.modal {
            imp.loading = true;
            cx.notify();
        }
        let services = self.services.clone();
        let task = spawn_tokio(cx, async move {
            services
                .ssh_config_import_apply(
                    "harbor-desktop",
                    SshConfigImportApplyInput {
                        preview_id,
                        selected_row_ids,
                    },
                )
                .await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(outcome) => {
                    app.close_modal(cx);
                    app.show_toast(
                        format!(
                            "已导入 {} 台服务器（跳过 {}）",
                            outcome.imported_count, outcome.skipped_count
                        ),
                        false,
                        cx,
                    );
                    app.reload_catalog(cx);
                }
                Err(err) => {
                    if let Some(ModalState::SshImport(imp)) = &mut app.modal {
                        imp.loading = false;
                        imp.error = Some(err.message().to_owned());
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("输入服务器名或命令…"));
        let sub = cx.subscribe(&query_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        query_input.update(cx, |s, cx| s.focus(window, cx));
        self.modal_input_sub = Some(sub);
        self.modal = Some(ModalState::CommandPalette { query_input });
        cx.notify();
    }

    pub fn open_command_history(
        &mut self,
        server_id: Id,
        session_id: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("模糊搜索该服务器命令历史…"));
        let sub = cx.subscribe(&query_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        query_input.update(cx, |s, cx| s.focus(window, cx));
        self.modal_input_sub = Some(sub);
        self.modal = Some(ModalState::CommandHistory {
            server_id,
            session_id,
            query_input,
        });
        cx.notify();
    }

    pub fn set_cli_control_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.cli_gate.set_enabled(enabled);
        self.show_toast(
            if enabled {
                "已允许本地 CLI / Agent 控制"
            } else {
                "已暂停本地 CLI 控制"
            },
            false,
            cx,
        );
    }

    pub fn trigger_cli_kill_switch(&mut self, cx: &mut Context<Self>) {
        let generation = self.cli_gate.trigger_kill_switch();
        self.show_toast(
            format!("已触发一键熔断（gen #{generation}），所有 CLI 连接已终止"),
            false,
            cx,
        );
    }

    pub fn install_cli(&mut self, cx: &mut Context<Self>) {
        let outcome = install_cli_to_path();
        self.show_toast(outcome.message, !outcome.installed, cx);
    }

    fn handle_root_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let mods = ks.modifiers;
        let key = ks.key.to_ascii_lowercase();

        if key == "escape" && self.modal.is_some() {
            self.close_modal(cx);
            cx.stop_propagation();
            return;
        }
        if (mods.platform || mods.control) && key == "k" {
            self.open_command_palette(window, cx);
            cx.stop_propagation();
            return;
        }
        if (mods.platform || mods.control)
            && key == "s"
            && let Some(sid) = self.selected_server_id
            && self
                .workspaces
                .get(&sid)
                .is_some_and(|w| w.editor.is_some())
        {
            self.save_remote_editor(sid, cx);
            cx.stop_propagation();
        }
    }

    fn render_pane_content(
        &self,
        server_id: Id,
        workspace: &ServerWorkspace,
        tab: WorkspaceTab,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match tab {
            WorkspaceTab::Terminal => {
                render_terminal_pane(server_id, workspace, cx).into_any_element()
            }
            WorkspaceTab::Files => render_files_pane(server_id, workspace, cx).into_any_element(),
            WorkspaceTab::Monitor => {
                render_monitor_pane(server_id, workspace, cx).into_any_element()
            }
            WorkspaceTab::Docker => render_docker_pane(server_id, workspace, cx).into_any_element(),
        }
    }
}

impl Focusable for HarborApp {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for HarborApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = HarborTheme::obsidian();

        let workspace_col = if let Some(server) = self.selected_server()
            && let Some(workspace) = self.workspaces.get(&server.id)
        {
            let server_id = server.id;
            let body = if workspace.split_open && workspace.active_tab == WorkspaceTab::Terminal {
                let primary =
                    self.render_pane_content(server_id, workspace, WorkspaceTab::Terminal, cx);
                let secondary = self.render_pane_content(
                    server_id,
                    workspace,
                    workspace.split_view.as_tab(),
                    cx,
                );
                h_resizable("harbor-workspace-split")
                    .child(resizable_panel().child(primary))
                    .child(resizable_panel().size(px(440.0)).child(secondary))
                    .into_any_element()
            } else {
                self.render_pane_content(server_id, workspace, workspace.active_tab, cx)
            };

            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(t.bg_app())
                .flex()
                .flex_col()
                .child(render_topbar(server, workspace, cx))
                .child(render_tabs_bar(server_id, workspace, cx))
                .child(div().flex_1().min_h_0().w_full().flex().child(body))
                .child(render_status_bar(self, cx))
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(t.bg_app())
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary())
                                .child("Harbor Obsidian"),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(t.text_muted())
                                .child("选择左侧服务器，或添加 / 导入 SSH Config 开始运维"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child(
                                    Button::new("empty-add-srv")
                                        .primary()
                                        .small()
                                        .label("+ 添加服务器")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_server_form(None, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("empty-imp-ssh")
                                        .secondary()
                                        .small()
                                        .label("导入 SSH Config")
                                        .on_click(cx.listener(|this, _, _window, cx| {
                                            this.open_ssh_import_modal(cx);
                                        })),
                                ),
                        ),
                )
                .child(render_status_bar(self, cx))
                .into_any_element()
        };

        let toast_el = self.toast.as_ref().map(|toast| {
            div()
                .absolute()
                .bottom(px(38.0))
                .right(px(16.0))
                .px(px(13.0))
                .py(px(8.0))
                .rounded(px(6.0))
                .bg(if toast.is_error {
                    t.danger_soft()
                } else {
                    t.bg_toast()
                })
                .border_1()
                .border_color(if toast.is_error {
                    t.danger()
                } else {
                    t.border_strong()
                })
                .text_size(px(12.0))
                .text_color(if toast.is_error {
                    t.danger()
                } else {
                    t.text_primary()
                })
                .child(toast.message.clone())
        });

        let modal_el = render_modal_overlay(self, cx);

        div()
            .id("harbor-root")
            .size_full()
            .bg(t.bg_app())
            .text_color(t.text_primary())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_root_key_down))
            .flex()
            .relative()
            .child(render_sidebar(self, cx))
            .child(workspace_col)
            .when_some(modal_el, |el, modal| el.child(modal))
            .when_some(toast_el, |el, toast| el.child(toast))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opspilot_ssh_core::{TerminalCloseReason, TerminalClosed, TerminalData};

    #[test]
    fn early_terminal_events_are_buffered_and_replayed_in_order() {
        let mut pending = HashMap::new();
        let session_id = Id::new();

        buffer_pending_terminal_event(
            &mut pending,
            TerminalEvent::Data(TerminalData {
                terminal_session_id: session_id,
                sequence: 1,
                bytes: b"hello ".to_vec(),
            }),
            256,
        );
        buffer_pending_terminal_event(
            &mut pending,
            TerminalEvent::Data(TerminalData {
                terminal_session_id: session_id,
                sequence: 2,
                bytes: b"world".to_vec(),
            }),
            256,
        );
        buffer_pending_terminal_event(
            &mut pending,
            TerminalEvent::Closed(TerminalClosed {
                terminal_session_id: session_id,
                reason: TerminalCloseReason::RemoteExit,
                exit_status: Some(0),
            }),
            256,
        );

        let drained = drain_pending_terminal_events(&mut pending, session_id);
        assert_eq!(drained.len(), 3);
        assert!(matches!(&drained[0], TerminalEvent::Data(d) if d.bytes == b"hello "));
        assert!(matches!(&drained[1], TerminalEvent::Data(d) if d.bytes == b"world"));
        assert!(matches!(&drained[2], TerminalEvent::Closed(_)));
        assert!(drain_pending_terminal_events(&mut pending, session_id).is_empty());
    }

    #[test]
    fn early_terminal_event_buffer_caps_and_preserves_closed_event() {
        let mut pending = HashMap::new();
        let session_id = Id::new();

        for seq in 0..4 {
            buffer_pending_terminal_event(
                &mut pending,
                TerminalEvent::Data(TerminalData {
                    terminal_session_id: session_id,
                    sequence: seq,
                    bytes: vec![b'0' + seq as u8],
                }),
                3,
            );
        }
        buffer_pending_terminal_event(
            &mut pending,
            TerminalEvent::Closed(TerminalClosed {
                terminal_session_id: session_id,
                reason: TerminalCloseReason::RemoteExit,
                exit_status: Some(0),
            }),
            3,
        );

        let drained = drain_pending_terminal_events(&mut pending, session_id);
        assert_eq!(drained.len(), 3);
        assert!(matches!(&drained[0], TerminalEvent::Data(d) if d.sequence == 2));
        assert!(matches!(&drained[1], TerminalEvent::Data(d) if d.sequence == 3));
        assert!(matches!(&drained[2], TerminalEvent::Closed(_)));
    }
}
