use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::{EditorState, InputState, TextareaState};
use gpui_kit::{Entity, Subscription};
use harbor_app_core::SshConfigImportPreview;
use harbor_terminal::{TerminalEmulator, TerminalView};
use opspilot_domain::{AuthType, CoreError, CoreErrorCode, Id, Server, ServerGroup};
use opspilot_remote_adapters::{DockerContainer, MonitorSnapshot};
use opspilot_ssh_core::{ConnectionHandle, RemoteFileEntry, TerminalSession};
use tokio::sync::watch;

pub const MAX_SESSIONS_PER_SERVER: usize = 8;
pub const MAX_MONITOR_HISTORY: usize = 150;
pub const DEFAULT_TERM_COLS: u16 = 120;
pub const DEFAULT_TERM_ROWS: u16 = 36;

/// Primary workspace view tabs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WorkspaceTab {
    #[default]
    Terminal,
    Files,
    Monitor,
    Docker,
}

/// Secondary view shown when horizontal split mode is enabled.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SplitSecondaryView {
    #[default]
    Files,
    Monitor,
    Docker,
}

impl SplitSecondaryView {
    pub fn as_tab(self) -> WorkspaceTab {
        match self {
            Self::Files => WorkspaceTab::Files,
            Self::Monitor => WorkspaceTab::Monitor,
            Self::Docker => WorkspaceTab::Docker,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Files => "文件",
            Self::Monitor => "监控",
            Self::Docker => "Docker",
        }
    }
}

/// Connection lifecycle state tracked per server workspace.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ConnectionStatus {
    #[default]
    Disconnected,
    Connecting,
    Ready,
    Error(String),
}

/// Live SSH terminal session shared between GPUI views and `harbor-ipc`.
#[derive(Clone)]
pub struct LiveSessionRecord {
    pub session_id: Id,
    pub server_id: Id,
    pub connection: ConnectionHandle,
    pub emulator: TerminalEmulator,
    pub title: String,
    pub is_agent: bool,
    pub agent_name: Option<String>,
    pub human_took_over: bool,
    pub focused: bool,
    pub closed: bool,
}

struct SharedSessionRegistryInner {
    sessions: Mutex<HashMap<Id, LiveSessionRecord>>,
    lifecycle_tx: watch::Sender<u64>,
}

/// Thread-safe registry of live terminal sessions shared across GPUI and IPC handlers.
#[derive(Clone)]
pub struct SharedSessionRegistry {
    inner: Arc<SharedSessionRegistryInner>,
}

impl Default for SharedSessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Normalizes an optional Agent identity name for session reuse matching.
pub fn normalize_agent_name(agent_name: Option<&str>) -> &str {
    match agent_name.map(str::trim) {
        Some(name) if !name.is_empty() => name,
        _ => "AI Agent",
    }
}

impl SharedSessionRegistry {
    pub fn new() -> Self {
        let (lifecycle_tx, _rx) = watch::channel(0_u64);
        Self {
            inner: Arc::new(SharedSessionRegistryInner {
                sessions: Mutex::new(HashMap::new()),
                lifecycle_tx,
            }),
        }
    }

    fn notify_lifecycle(&self) {
        self.inner
            .lifecycle_tx
            .send_modify(|seq| *seq = seq.wrapping_add(1));
    }

    pub fn subscribe_lifecycle(&self) -> watch::Receiver<u64> {
        self.inner.lifecycle_tx.subscribe()
    }

    pub fn insert(&self, record: LiveSessionRecord) {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(record.session_id, record);
    }

    pub fn insert_if_absent(&self, record: LiveSessionRecord) -> bool {
        let mut reg = self
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if reg.contains_key(&record.session_id) {
            return false;
        }
        reg.insert(record.session_id, record);
        true
    }

    pub fn get(&self, session_id: Id) -> Option<LiveSessionRecord> {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&session_id)
            .cloned()
    }

    pub fn list_for_server(&self, server_id: Option<Id>) -> Vec<LiveSessionRecord> {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter(|rec| server_id.is_none_or(|id| rec.server_id == id))
            .cloned()
            .collect()
    }

    pub fn open_count(&self) -> usize {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter(|rec| !rec.closed)
            .count()
    }

    pub fn feed_bytes(&self, session_id: Id, bytes: &[u8]) -> bool {
        let emulator = self
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&session_id)
            .map(|rec| rec.emulator.clone());
        if let Some(emu) = emulator {
            emu.feed_bytes(bytes);
            true
        } else {
            false
        }
    }

    pub fn set_focused(&self, server_id: Id, session_id: Id) {
        let mut reg = self
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        for entry in reg.values_mut() {
            if entry.server_id == server_id {
                entry.focused = entry.session_id == session_id;
            }
        }
    }

    pub fn mark_human_took_over(&self, session_id: Id) -> bool {
        let mut reg = self
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(rec) = reg.get_mut(&session_id) {
            rec.human_took_over = true;
            true
        } else {
            false
        }
    }

    pub fn hand_back_to_agent(&self, session_id: Id) -> bool {
        let mut reg = self
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(rec) = reg.get_mut(&session_id) {
            rec.human_took_over = false;
            true
        } else {
            false
        }
    }

    pub fn is_human_took_over(&self, session_id: Id) -> bool {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&session_id)
            .is_some_and(|rec| rec.human_took_over)
    }

    pub fn is_closed_or_missing(&self, session_id: Id) -> bool {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&session_id)
            .is_none_or(|rec| rec.closed)
    }

    pub fn find_reusable_agent_session(
        &self,
        server_id: Id,
        agent_name: Option<&str>,
    ) -> Option<LiveSessionRecord> {
        let requested = normalize_agent_name(agent_name);
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .find(|rec| {
                rec.server_id == server_id
                    && rec.is_agent
                    && !rec.closed
                    && !rec.human_took_over
                    && normalize_agent_name(rec.agent_name.as_deref())
                        .eq_ignore_ascii_case(requested)
            })
            .cloned()
    }

    pub fn mark_closed(&self, session_id: Id, footer: Option<&[u8]>) -> bool {
        let (changed, emulator) = {
            let mut reg = self
                .inner
                .sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            match reg.get_mut(&session_id) {
                Some(rec) => {
                    let was_open = !rec.closed;
                    rec.closed = true;
                    (was_open, Some(rec.emulator.clone()))
                }
                None => (false, None),
            }
        };
        if let (Some(emu), Some(bytes)) = (emulator, footer) {
            emu.feed_bytes(bytes);
        }
        if changed {
            self.notify_lifecycle();
        }
        changed
    }

    pub fn mark_closed_for_server(&self, server_id: Id) -> usize {
        let changed = {
            let mut reg = self
                .inner
                .sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let mut count = 0_usize;
            for rec in reg.values_mut() {
                if rec.server_id == server_id && !rec.closed {
                    rec.closed = true;
                    count += 1;
                }
            }
            count
        };
        if changed > 0 {
            self.notify_lifecycle();
        }
        changed
    }

    pub fn remove(&self, session_id: Id) -> Option<LiveSessionRecord> {
        let removed = self
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&session_id);
        if removed.is_some() {
            self.notify_lifecycle();
        }
        removed
    }

    pub fn remove_for_server(&self, server_id: Id) -> Vec<LiveSessionRecord> {
        let removed = {
            let mut reg = self
                .inner
                .sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let ids: Vec<Id> = reg
                .values()
                .filter(|rec| rec.server_id == server_id)
                .map(|rec| rec.session_id)
                .collect();
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(mut rec) = reg.remove(&id) {
                    rec.closed = true;
                    out.push(rec);
                }
            }
            out
        };
        if !removed.is_empty() {
            self.notify_lifecycle();
        }
        removed
    }
}

/// Creates an empty [`SharedSessionRegistry`].
pub fn new_session_registry() -> SharedSessionRegistry {
    SharedSessionRegistry::new()
}

/// Per-session GPUI view metadata kept inside [`ServerWorkspace`].
pub struct SessionMeta {
    pub session_id: Id,
    pub title: String,
    pub emulator: TerminalEmulator,
    pub view: Entity<TerminalView>,
    pub is_agent: bool,
    pub agent_name: Option<String>,
    pub human_took_over: bool,
    pub closed: bool,
    pub cwd: Option<String>,
}

/// Remote text file currently open in the built-in Tree-sitter editor.
pub struct RemoteEditorState {
    pub instance_id: u64,
    pub connection_id: Id,
    pub path: String,
    pub language: String,
    pub original_sha256: String,
    pub saved_content: String,
    pub dirty: bool,
    pub saving: bool,
    pub state: Entity<EditorState>,
    pub _change_sub: Subscription,
}

impl RemoteEditorState {
    pub fn save_request_key(&self) -> crate::ui::editor_helpers::SaveRequestKey {
        crate::ui::editor_helpers::SaveRequestKey {
            connection_id: self.connection_id,
            path: self.path.clone(),
            instance_id: self.instance_id,
        }
    }
}

/// Per-server workspace state preserved across server switches (session keep-alive).
pub struct ServerWorkspace {
    pub server_id: Id,
    pub connection: Option<ConnectionHandle>,
    pub status: ConnectionStatus,
    pub active_tab: WorkspaceTab,
    pub split_open: bool,
    pub split_view: SplitSecondaryView,
    pub sessions: Vec<SessionMeta>,
    pub active_session_id: Option<Id>,
    pub current_dir: String,
    pub file_entries: Vec<RemoteFileEntry>,
    pub files_loading: bool,
    pub files_error: Option<String>,
    pub editor: Option<RemoteEditorState>,
    pub monitor_history: VecDeque<MonitorSnapshot>,
    pub monitor_error: Option<String>,
    pub docker_containers: Vec<DockerContainer>,
    pub docker_loading: bool,
    pub docker_error: Option<String>,
    pub docker_logs: Option<(String, String)>,
}

impl ServerWorkspace {
    pub fn new(server_id: Id, split_open: bool) -> Self {
        Self {
            server_id,
            connection: None,
            status: ConnectionStatus::Disconnected,
            active_tab: WorkspaceTab::Terminal,
            split_open,
            split_view: SplitSecondaryView::Files,
            sessions: Vec::new(),
            active_session_id: None,
            current_dir: "/".to_owned(),
            file_entries: Vec::new(),
            files_loading: false,
            files_error: None,
            editor: None,
            monitor_history: VecDeque::new(),
            monitor_error: None,
            docker_containers: Vec::new(),
            docker_loading: false,
            docker_error: None,
            docker_logs: None,
        }
    }

    pub fn active_session(&self) -> Option<&SessionMeta> {
        let id = self.active_session_id?;
        self.sessions.iter().find(|s| s.session_id == id)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut SessionMeta> {
        let id = self.active_session_id?;
        self.sessions.iter_mut().find(|s| s.session_id == id)
    }

    pub fn has_active_agent(&self) -> bool {
        self.sessions
            .iter()
            .any(|s| s.is_agent && !s.closed && !s.human_took_over)
    }

    pub fn latest_monitor(&self) -> Option<&MonitorSnapshot> {
        self.monitor_history.back()
    }

    pub fn push_monitor_snapshot(&mut self, snapshot: MonitorSnapshot) {
        self.monitor_error = None;
        self.monitor_history.push_back(snapshot);
        while self.monitor_history.len() > MAX_MONITOR_HISTORY {
            self.monitor_history.pop_front();
        }
    }
}

/// Commands emitted from [`crate::ipc_bridge::HarborIpcHandler`] to the GPUI UI thread.
#[derive(Clone)]
pub enum UiCommand {
    RefreshCatalog,
    ServerConnected {
        server_id: Id,
        connection: ConnectionHandle,
    },
    ServerDisconnected {
        server_id: Id,
    },
    AttachTerminal {
        server_id: Id,
        session: TerminalSession,
        emulator: TerminalEmulator,
        title: String,
        is_agent: bool,
        agent_name: Option<String>,
        focus: bool,
        split: bool,
    },
    FocusTerminal {
        server_id: Id,
        session_id: Id,
    },
    CloseTerminal {
        server_id: Id,
        session_id: Id,
    },
    Toast {
        message: String,
        is_error: bool,
    },
}

/// Host key verification prompt blocking connection until user chooses Reject / Trust.
#[derive(Clone, Debug)]
pub struct PendingHostKey {
    pub server_id: Id,
    pub server_name: String,
    pub host: String,
    pub port: u16,
    pub verification_id: Id,
    pub is_changed: bool,
    pub algorithm: Option<String>,
    pub sha256: String,
    pub expected_sha256: Option<String>,
    pub expires_at: String,
}

/// Toast notification shown above the bottom status bar.
#[derive(Clone, Debug)]
pub struct ToastState {
    pub id: u64,
    pub message: String,
    pub is_error: bool,
}

/// Form inputs held while the Add/Edit Server modal is open.
pub struct ServerFormModal {
    pub editing_id: Option<Id>,
    pub name_input: Entity<InputState>,
    pub host_input: Entity<InputState>,
    pub port_input: Entity<InputState>,
    pub user_input: Entity<InputState>,
    pub group_input: Entity<InputState>,
    pub password_input: Entity<InputState>,
    pub private_key_input: Entity<TextareaState>,
    pub auth_type: AuthType,
    pub favorite: bool,
    pub error: Option<String>,
    pub saving: bool,
}

/// SSH config import modal state.
pub struct SshImportModal {
    pub preview: Option<SshConfigImportPreview>,
    pub selected_ids: Vec<Id>,
    pub loading: bool,
    pub error: Option<String>,
}

/// Destructive confirmation modal target.
#[derive(Clone, Debug)]
pub enum ConfirmTarget {
    DeleteServer {
        server_id: Id,
        name: String,
    },
    DeleteRemoteFile {
        server_id: Id,
        path: String,
        name: String,
    },
}

/// Text prompt modal purpose for remote file operations.
#[derive(Clone, Debug)]
pub enum TextPromptKind {
    Mkdir {
        server_id: Id,
        parent_dir: String,
    },
    RenameFile {
        server_id: Id,
        source_path: String,
        parent_dir: String,
    },
}

/// Action deferred while confirming unsaved remote editor changes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PendingEditorAction {
    CloseEditor,
    OpenFile { path: String, file_name: String },
}

/// Active modal overlay rendered above the workspace.
pub enum ModalState {
    ServerForm(ServerFormModal),
    HostKey(PendingHostKey),
    SshImport(SshImportModal),
    DirtyEditorConfirm {
        server_id: Id,
        file_name: String,
        action: PendingEditorAction,
    },
    PasteConfirm {
        server_id: Id,
        session_id: Id,
        text: String,
        lines: usize,
        bytes: usize,
    },
    ConfirmDelete(ConfirmTarget),
    TextPrompt {
        title: String,
        submit_label: String,
        kind: TextPromptKind,
        input: Entity<InputState>,
        error: Option<String>,
    },
    CommandPalette {
        query_input: Entity<InputState>,
    },
    CommandHistory {
        server_id: Id,
        session_id: Id,
        query_input: Entity<InputState>,
    },
}

/// Result of matching a server or group selector by exact ID or case-insensitive name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolveMatch<'a, T> {
    Empty,
    Found(&'a T),
    NotFound,
    Ambiguous(Vec<&'a T>),
}

/// Matches a server by exact [`Id`] first, then collects all case-insensitive `name` matches.
pub fn match_server<'a>(servers: &'a [Server], selector: &str) -> ResolveMatch<'a, Server> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return ResolveMatch::Empty;
    }
    if let Some(exact_id) = servers.iter().find(|s| s.id.to_string() == trimmed) {
        return ResolveMatch::Found(exact_id);
    }
    let matches: Vec<&'a Server> = servers
        .iter()
        .filter(|s| s.name.eq_ignore_ascii_case(trimmed))
        .collect();
    match matches.len() {
        0 => ResolveMatch::NotFound,
        1 => ResolveMatch::Found(matches[0]),
        _ => ResolveMatch::Ambiguous(matches),
    }
}

/// Formats an ambiguity diagnostic for duplicate server names.
pub fn format_ambiguous_servers(selector: &str, matches: &[&Server]) -> String {
    let details = matches
        .iter()
        .map(|s| format!("{}@{}:{} [{}]", s.user, s.host, s.port, s.id))
        .collect::<Vec<_>>()
        .join("、");
    format!(
        "名称 '{}' 匹配到 {} 台服务器（{}），请改用唯一服务器 ID",
        selector.trim(),
        matches.len(),
        details
    )
}

/// Resolves a server by exact [`Id`] or unique case-insensitive `name`.
pub fn resolve_server<'a>(servers: &'a [Server], selector: &str) -> Result<&'a Server, CoreError> {
    let trimmed = selector.trim();
    match match_server(servers, trimmed) {
        ResolveMatch::Empty => Err(CoreError::new(
            CoreErrorCode::Validation,
            "服务器名称或 ID 不能为空",
            false,
        )),
        ResolveMatch::Found(server) => Ok(server),
        ResolveMatch::NotFound => Err(CoreError::new(
            CoreErrorCode::NotFound,
            format!("未找到服务器：{trimmed}"),
            false,
        )),
        ResolveMatch::Ambiguous(matches) => Err(CoreError::new(
            CoreErrorCode::Validation,
            format_ambiguous_servers(trimmed, &matches),
            false,
        )),
    }
}

/// Matches a server group by exact [`Id`] first, then collects all case-insensitive `name` matches.
pub fn match_group<'a>(groups: &'a [ServerGroup], selector: &str) -> ResolveMatch<'a, ServerGroup> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return ResolveMatch::Empty;
    }
    if let Some(exact_id) = groups.iter().find(|g| g.id.to_string() == trimmed) {
        return ResolveMatch::Found(exact_id);
    }
    let matches: Vec<&'a ServerGroup> = groups
        .iter()
        .filter(|g| g.name.eq_ignore_ascii_case(trimmed))
        .collect();
    match matches.len() {
        0 => ResolveMatch::NotFound,
        1 => ResolveMatch::Found(matches[0]),
        _ => ResolveMatch::Ambiguous(matches),
    }
}

/// Formats an ambiguity diagnostic for duplicate group names.
pub fn format_ambiguous_groups(selector: &str, matches: &[&ServerGroup]) -> String {
    let details = matches
        .iter()
        .map(|g| format!("{} [{}]", g.name, g.id))
        .collect::<Vec<_>>()
        .join("、");
    format!(
        "名称 '{}' 匹配到 {} 个分组（{}），请改用唯一分组 ID",
        selector.trim(),
        matches.len(),
        details
    )
}

/// Resolves a server group by exact [`Id`] or unique case-insensitive `name`.
pub fn resolve_group<'a>(
    groups: &'a [ServerGroup],
    selector: &str,
) -> Result<&'a ServerGroup, CoreError> {
    let trimmed = selector.trim();
    match match_group(groups, trimmed) {
        ResolveMatch::Empty => Err(CoreError::new(
            CoreErrorCode::Validation,
            "分组名称或 ID 不能为空",
            false,
        )),
        ResolveMatch::Found(group) => Ok(group),
        ResolveMatch::NotFound => Err(CoreError::new(
            CoreErrorCode::NotFound,
            format!("未找到分组：{trimmed}"),
            false,
        )),
        ResolveMatch::Ambiguous(matches) => Err(CoreError::new(
            CoreErrorCode::Validation,
            format_ambiguous_groups(trimmed, &matches),
            false,
        )),
    }
}

/// Maps a remote file path extension to a tree-sitter language identifier.
pub fn language_for_remote_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    let filename = lower.rsplit('/').next().unwrap_or(&lower);
    if filename.ends_with(".sh")
        || filename.ends_with(".bash")
        || filename.ends_with(".zsh")
        || filename == ".bashrc"
        || filename == ".zshrc"
        || filename == ".profile"
    {
        "bash"
    } else if filename.ends_with(".yaml") || filename.ends_with(".yml") {
        "yaml"
    } else if filename.ends_with(".toml")
        || filename.ends_with(".conf")
        || filename.ends_with(".ini")
    {
        "toml"
    } else if filename.ends_with(".json") {
        "json"
    } else if filename.ends_with(".sql") {
        "sql"
    } else if filename.ends_with(".md") || filename.ends_with(".markdown") {
        "markdown"
    } else if filename.ends_with(".js") || filename.ends_with(".mjs") || filename.ends_with(".cjs")
    {
        "javascript"
    } else if filename.ends_with(".ts") || filename.ends_with(".tsx") || filename.ends_with(".mts")
    {
        "typescript"
    } else {
        "bash"
    }
}

/// Formats byte sizes concisely for SFTP tables.
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1}G", value / GB)
    } else if value >= MB {
        format!("{:.1}M", value / MB)
    } else if value >= KB {
        format!("{:.1}K", value / KB)
    } else {
        format!("{bytes}B")
    }
}

/// Formats Unix permission bits (e.g. `0o100644` -> `0644`).
pub fn format_perms(mode: Option<u32>) -> String {
    match mode {
        Some(m) => format!("{:04o}", m & 0o7777),
        None => "----".to_owned(),
    }
}

/// Formats server uptime seconds as compact human-readable text.
pub fn format_uptime(seconds: Option<u64>) -> String {
    let Some(secs) = seconds else {
        return "--".to_owned();
    };
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

/// Joins a remote directory path and a child entry name cleanly.
pub fn join_remote_path(dir: &str, name: &str) -> String {
    let trimmed_dir = dir.trim_end_matches('/');
    let trimmed_name = name.trim_start_matches('/');
    if trimmed_dir.is_empty() {
        format!("/{trimmed_name}")
    } else {
        format!("{trimmed_dir}/{trimmed_name}")
    }
}

/// Returns the parent directory of an absolute POSIX remote path.
pub fn parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_owned();
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) | None => "/".to_owned(),
        Some((parent, _)) => parent.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server(name: &str, host: &str) -> Server {
        Server {
            id: Id::new(),
            name: name.to_owned(),
            host: host.to_owned(),
            port: 22,
            user: "ops".to_owned(),
            auth_type: AuthType::Key,
            secret_ref: None,
            group_id: None,
            favorite: false,
            last_connected_at: None,
            created_at: 0,
        }
    }

    fn test_group(name: &str) -> ServerGroup {
        ServerGroup {
            id: Id::new(),
            name: name.to_owned(),
            sort_order: 0,
        }
    }

    fn test_session(server_id: Id, is_agent: bool, agent_name: Option<&str>) -> LiveSessionRecord {
        LiveSessionRecord {
            session_id: Id::new(),
            server_id,
            connection: ConnectionHandle::new(server_id, Id::new()),
            emulator: TerminalEmulator::new(80, 24, 100),
            title: "test".to_owned(),
            is_agent,
            agent_name: agent_name.map(str::to_owned),
            human_took_over: false,
            focused: false,
            closed: false,
        }
    }

    #[test]
    fn resolve_server_rejects_duplicate_names_regardless_of_order() {
        let a = test_server("prod-web", "a.invalid");
        let b = test_server("PROD-WEB", "b.invalid");

        for ordered in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
            let err = resolve_server(&ordered, "prod-web").unwrap_err();
            assert_eq!(err.code(), CoreErrorCode::Validation);
            assert!(err.message().contains("prod-web"));
            assert!(err.message().contains(&a.id.to_string()));
            assert!(err.message().contains(&b.id.to_string()));

            assert_eq!(
                resolve_server(&ordered, &a.id.to_string()).unwrap().id,
                a.id
            );
            assert_eq!(
                resolve_server(&ordered, &b.id.to_string()).unwrap().id,
                b.id
            );
        }
    }

    #[test]
    fn resolve_group_rejects_duplicate_names_regardless_of_order() {
        let g1 = test_group("Production");
        let g2 = test_group("production");

        for ordered in [vec![g1.clone(), g2.clone()], vec![g2.clone(), g1.clone()]] {
            let err = resolve_group(&ordered, "production").unwrap_err();
            assert_eq!(err.code(), CoreErrorCode::Validation);
            assert!(err.message().contains(&g1.id.to_string()));
            assert!(err.message().contains(&g2.id.to_string()));

            assert_eq!(
                resolve_group(&ordered, &g1.id.to_string()).unwrap().id,
                g1.id
            );
            assert_eq!(
                resolve_group(&ordered, &g2.id.to_string()).unwrap().id,
                g2.id
            );
        }
    }

    #[test]
    fn session_registry_enforces_takeover_identity_and_lifecycle() {
        let registry = new_session_registry();
        let mut life_rx = registry.subscribe_lifecycle();
        let server_id = Id::new();

        let s_codex = test_session(server_id, true, Some("codex"));
        let s_claude = test_session(server_id, true, Some("claude"));
        let s_default = test_session(server_id, true, None);
        registry.insert(s_codex.clone());
        registry.insert(s_claude.clone());
        registry.insert(s_default.clone());

        assert_eq!(
            registry
                .find_reusable_agent_session(server_id, Some("Codex"))
                .unwrap()
                .session_id,
            s_codex.session_id
        );
        assert_eq!(
            registry
                .find_reusable_agent_session(server_id, Some("AI Agent"))
                .unwrap()
                .session_id,
            s_default.session_id
        );
        assert!(
            registry
                .find_reusable_agent_session(server_id, Some("gemini"))
                .is_none()
        );

        assert!(registry.mark_human_took_over(s_codex.session_id));
        assert!(registry.is_human_took_over(s_codex.session_id));
        assert!(
            registry
                .find_reusable_agent_session(server_id, Some("codex"))
                .is_none()
        );
        // Claude's session is unaffected.
        assert_eq!(
            registry
                .find_reusable_agent_session(server_id, Some("claude"))
                .unwrap()
                .session_id,
            s_claude.session_id
        );

        assert!(registry.hand_back_to_agent(s_codex.session_id));
        assert!(!registry.is_human_took_over(s_codex.session_id));
        assert_eq!(
            registry
                .find_reusable_agent_session(server_id, Some("codex"))
                .unwrap()
                .session_id,
            s_codex.session_id
        );

        let before = *life_rx.borrow_and_update();
        let removed = registry.remove_for_server(server_id);
        assert_eq!(removed.len(), 3);
        assert!(registry.is_closed_or_missing(s_codex.session_id));
        assert!(*life_rx.borrow_and_update() > before);
    }
}
