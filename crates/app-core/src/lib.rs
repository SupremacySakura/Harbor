#![forbid(unsafe_code)]

//! Tauri-independent application services for Harbor.
//!
//! Both the desktop shell and the IPC daemon call [`CoreServices`] in-process.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};

use opspilot_domain::{AuthType, CoreError, Id, Server};
use opspilot_persistence::Database;
use opspilot_remote_adapters::{CpuSampleStore, RemoteExecutor, SystemMonitor};
use opspilot_secrets::{KeyringSecretStore, SecretStore};
use opspilot_ssh_core::{
    ConnectionHandle, RemoteFileService, RusshConnectionManager, RusshSftpConnector,
    RusshShellBackend, TerminalManager,
};
use tokio::sync::{Mutex, broadcast};

use self::ssh_config_import::SshConfigPreviewRegistry;

pub mod catalog;
pub mod clipboard;
pub mod connection;
pub mod docker;
pub mod file;
pub mod health;
pub mod monitor;
pub mod paths;
pub mod ssh_config_import;
pub mod terminal;

pub use catalog::{
    GroupInput, ServerCredentialInput, ServerDeleteOutcome, ServerInput, ServerSaveOutcome,
};
pub use clipboard::clipboard_read_text;
pub use connection::{ConnectionState, ConnectionStateEvent, connection_state_message};
pub use file::FileOperations;
pub use health::CoreHealth;
pub use paths::{APP_IDENTIFIER, AppPaths, DATABASE_FILENAME, IPC_SOCKET_FILENAME};
pub use ssh_config_import::{
    SshConfigImportApplyInput, SshConfigImportItem, SshConfigImportPreview, SshConfigImportResult,
    SshConfigImportStatus, SshConfigImportWarning,
};

const CONNECTION_EVENT_CHANNEL_CAPACITY: usize = 256;
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Captures the server identity that an active SSH connection was authenticated against.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectionIdentity {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth_type: AuthType,
    pub secret_ref: Option<String>,
}

impl ConnectionIdentity {
    pub fn from_server(server: &Server) -> Self {
        Self {
            host: server.host.clone(),
            port: server.port,
            user: server.user.clone(),
            auth_type: server.auth_type,
            secret_ref: server.secret_ref.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct ActiveConnection {
    handle: ConnectionHandle,
    identity: Option<ConnectionIdentity>,
}

/// Shared application service container for Harbor.
#[derive(Clone)]
pub struct CoreServices<S = KeyringSecretStore> {
    pub database: Database,
    pub secret_store: Arc<S>,
    pub connection_manager: RusshConnectionManager<S>,
    pub terminal_manager: TerminalManager<RusshShellBackend<S>>,
    pub file_operations: Arc<dyn FileOperations>,
    pub monitor: SystemMonitor<RemoteExecutor<S>>,
    connection_sequences: Arc<Mutex<HashMap<Id, u64>>>,
    server_locks: Arc<StdMutex<HashMap<Id, Arc<Mutex<()>>>>>,
    active_connections: Arc<StdMutex<HashMap<Id, ActiveConnection>>>,
    connection_events: broadcast::Sender<ConnectionStateEvent>,
    ssh_config_path: Option<PathBuf>,
    ssh_config_previews: Arc<StdMutex<SshConfigPreviewRegistry>>,
}

impl CoreServices<KeyringSecretStore> {
    /// Opens Harbor's default SQLite database under [`AppPaths::resolve`] and
    /// initializes services backed by the OS keyring.
    pub async fn open_default() -> Result<Self, CoreError> {
        let paths = AppPaths::resolve()?;
        paths.ensure_data_dir()?;
        let database = Database::open(paths.database_path()).await?;
        Ok(Self::new(database, KeyringSecretStore::new()))
    }
}

impl<S> CoreServices<S>
where
    S: SecretStore + Send + Sync + 'static,
{
    pub fn new(database: Database, secret_store: S) -> Self {
        let secret_store = Arc::new(secret_store);
        let connection_manager = RusshConnectionManager::new(
            database.clone(),
            secret_store.clone(),
            DEFAULT_CONNECT_TIMEOUT,
        );
        let terminal_manager =
            TerminalManager::new(RusshShellBackend::new(connection_manager.clone()));
        let file_operations = Arc::new(RemoteFileService::new(Arc::new(RusshSftpConnector::new(
            connection_manager.clone(),
        ))));
        let monitor = SystemMonitor::new(
            RemoteExecutor::new(connection_manager.clone()),
            CpuSampleStore::default(),
        );
        let (connection_events, _) = broadcast::channel(CONNECTION_EVENT_CHANNEL_CAPACITY);
        Self {
            database,
            secret_store,
            connection_manager,
            terminal_manager,
            file_operations,
            monitor,
            connection_sequences: Arc::new(Mutex::new(HashMap::new())),
            server_locks: Arc::new(StdMutex::new(HashMap::new())),
            active_connections: Arc::new(StdMutex::new(HashMap::new())),
            connection_events,
            ssh_config_path: None,
            ssh_config_previews: Arc::new(StdMutex::new(SshConfigPreviewRegistry::default())),
        }
    }

    pub fn with_ssh_config_path(mut self, path: PathBuf) -> Self {
        self.ssh_config_path = Some(path);
        self
    }

    pub fn subscribe_connection_events(&self) -> broadcast::Receiver<ConnectionStateEvent> {
        self.connection_events.subscribe()
    }

    pub fn active_connection_for_server(&self, server_id: Id) -> Option<ConnectionHandle> {
        self.active_connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&server_id)
            .map(|entry| entry.handle.clone())
    }

    /// Returns the active connection handle only if its underlying SSH transport
    /// is still alive. If the transport has closed, it evicts the stale entry,
    /// discards server terminals bound to that connection, and broadcasts
    /// [`ConnectionState::Closed`].
    pub async fn active_connection_alive_for_server(
        &self,
        server_id: Id,
    ) -> Option<ConnectionHandle> {
        let (handle, _) = self.active_connection_entry(server_id)?;
        if self.connection_manager.is_connection_alive(&handle).await {
            return Some(handle);
        }
        self.evict_dead_connection(&handle).await;
        None
    }

    pub fn active_server_ids(&self) -> Vec<Id> {
        let mut ids: Vec<Id> = self
            .active_connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .keys()
            .copied()
            .collect();
        ids.sort_by_key(ToString::to_string);
        ids
    }

    pub async fn register_connection(
        &self,
        connection: &ConnectionHandle,
    ) -> Result<(), CoreError> {
        self.terminal_manager
            .register_connection(connection)
            .await?;
        self.record_active_connection(connection);
        Ok(())
    }

    pub async fn register_connection_with_identity(
        &self,
        connection: &ConnectionHandle,
        identity: ConnectionIdentity,
    ) -> Result<(), CoreError> {
        self.terminal_manager
            .register_connection(connection)
            .await?;
        self.record_active_connection_with_identity(connection, Some(identity));
        Ok(())
    }

    pub async fn shutdown(&self) {
        if self.terminal_manager.close_all().await.is_err() {
            self.terminal_manager.discard_all().await;
        }
        self.connection_manager.disconnect_all().await;
        self.active_connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    pub(crate) fn server_lock(&self, server_id: Id) -> Arc<Mutex<()>> {
        self.server_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(server_id)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    pub(crate) async fn next_connection_sequence(&self, server_id: Id) -> u64 {
        let mut sequences = self.connection_sequences.lock().await;
        let sequence = sequences.entry(server_id).or_insert(0);
        *sequence = sequence.saturating_add(1);
        *sequence
    }

    pub(crate) fn publish_connection_event(&self, event: ConnectionStateEvent) {
        let _ = self.connection_events.send(event);
    }

    pub(crate) fn active_connection_entry(
        &self,
        server_id: Id,
    ) -> Option<(ConnectionHandle, Option<ConnectionIdentity>)> {
        self.active_connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&server_id)
            .map(|entry| (entry.handle.clone(), entry.identity.clone()))
    }

    pub(crate) fn record_active_connection(&self, connection: &ConnectionHandle) {
        self.record_active_connection_with_identity(connection, None);
    }

    pub(crate) fn record_active_connection_with_identity(
        &self,
        connection: &ConnectionHandle,
        identity: Option<ConnectionIdentity>,
    ) {
        self.active_connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
                connection.server_id(),
                ActiveConnection {
                    handle: connection.clone(),
                    identity,
                },
            );
    }

    pub(crate) fn remove_active_connection(&self, connection: &ConnectionHandle) -> bool {
        let mut active = self
            .active_connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let matches = active
            .get(&connection.server_id())
            .is_some_and(|existing| existing.handle == *connection);
        if matches {
            active.remove(&connection.server_id());
        }
        matches
    }

    pub(crate) async fn evict_dead_connection(&self, connection: &ConnectionHandle) {
        if self.remove_active_connection(connection) {
            self.terminal_manager.discard_connection(connection).await;
            let sequence = self.next_connection_sequence(connection.server_id()).await;
            self.publish_connection_event(ConnectionStateEvent {
                server_id: connection.server_id(),
                connection_id: Some(connection.connection_id()),
                sequence,
                state: ConnectionState::Closed,
            });
        }
    }
}
