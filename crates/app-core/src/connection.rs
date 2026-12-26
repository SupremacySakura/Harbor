use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use opspilot_domain::{AuthType, CoreError, CoreErrorCode, Id, Server};
use opspilot_persistence::ServerRepository;
use opspilot_secrets::{SecretRef, SecretStore};
use opspilot_ssh_core::{
    AuthRequest, ConnectOutcome, ConnectionHandle, ConnectionRequest, HostEndpoint, HostKeyPrompt,
    RusshConnectionManager,
};
use serde::Serialize;

use crate::{ConnectionIdentity, CoreServices};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionStateEvent {
    pub server_id: Id,
    pub connection_id: Option<Id>,
    pub sequence: u64,
    pub state: ConnectionState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionState {
    Connecting,
    PendingHostKey {
        prompt: HostKeyPrompt,
    },
    Ready,
    Closed,
    Error {
        code: CoreErrorCode,
        message: String,
        retryable: bool,
    },
}

#[async_trait]
pub(crate) trait ConnectionAttempt: Sync {
    async fn connect(&self, request: ConnectionRequest) -> Result<ConnectOutcome, CoreError>;
    async fn is_alive(&self, _handle: &ConnectionHandle) -> bool {
        true
    }
}

#[async_trait]
impl<S> ConnectionAttempt for RusshConnectionManager<S>
where
    S: SecretStore + 'static,
{
    async fn connect(&self, request: ConnectionRequest) -> Result<ConnectOutcome, CoreError> {
        RusshConnectionManager::connect(self, request).await
    }

    async fn is_alive(&self, handle: &ConnectionHandle) -> bool {
        RusshConnectionManager::is_connection_alive(self, handle).await
    }
}

impl<S> CoreServices<S>
where
    S: SecretStore + Send + Sync + 'static,
{
    pub async fn connect_server(&self, server_id: Id) -> Result<ConnectOutcome, CoreError> {
        connect_server_with_attempt(self, &self.connection_manager, server_id, unix_timestamp()?)
            .await
    }

    pub async fn trust_host_key(
        &self,
        server_id: Id,
        verification_id: Id,
    ) -> Result<(), CoreError> {
        let server_lock = self.server_lock(server_id);
        let _guard = server_lock.lock().await;
        let server = ServerRepository::new(self.database.clone())
            .get(server_id)
            .await?;
        self.connection_manager
            .trust_host_key(verification_id, &server_endpoint(&server)?)
            .await
    }

    pub async fn disconnect_server(&self, connection: ConnectionHandle) -> Result<(), CoreError> {
        let server_lock = self.server_lock(connection.server_id());
        let _guard = server_lock.lock().await;
        disconnect_server_unlocked(self, &connection).await
    }
}

pub(crate) async fn disconnect_server_unlocked<S>(
    services: &CoreServices<S>,
    connection: &ConnectionHandle,
) -> Result<(), CoreError>
where
    S: SecretStore + Send + Sync + 'static,
{
    match services.terminal_manager.close_connection(connection).await {
        Ok(_) => {}
        Err(error) if error.code() == CoreErrorCode::NotFound => {}
        Err(error) if error.code() == CoreErrorCode::Conflict => return Err(error),
        Err(_) => {
            // The transport teardown below is authoritative for a dead PTY.
        }
    }
    let disconnect_result = services.connection_manager.disconnect(connection).await;
    if matches!(
        &disconnect_result,
        Err(error) if error.code() == CoreErrorCode::Conflict
    ) {
        return disconnect_result;
    }

    // close() may fail once the transport is already gone. Once disconnect has
    // been attempted, no terminal state may remain to occupy a per-server slot.
    services
        .terminal_manager
        .discard_connection(connection)
        .await;
    services.remove_active_connection(connection);
    emit_connection_state_event(
        services,
        connection.server_id(),
        Some(connection.connection_id()),
        ConnectionState::Closed,
    )
    .await;
    disconnect_result
}

pub(crate) async fn invalidate_active_connection_for_server<S>(
    services: &CoreServices<S>,
    server_id: Id,
) where
    S: SecretStore + Send + Sync + 'static,
{
    if let Some(connection) = services.active_connection_for_server(server_id) {
        let _ = disconnect_server_unlocked(services, &connection).await;
    }
}

pub(crate) async fn connect_server_with_attempt<S, A>(
    services: &CoreServices<S>,
    attempt: &A,
    server_id: Id,
    connected_at: i64,
) -> Result<ConnectOutcome, CoreError>
where
    S: SecretStore + Send + Sync + 'static,
    A: ConnectionAttempt,
{
    let server_lock = services.server_lock(server_id);
    let _guard = server_lock.lock().await;

    let repository = ServerRepository::new(services.database.clone());
    let server = match repository.get(server_id).await {
        Ok(server) => server,
        Err(error) => {
            emit_connection_state_event(services, server_id, None, ConnectionState::Connecting)
                .await;
            emit_connection_state_event(
                services,
                server_id,
                None,
                ConnectionState::Error {
                    code: error.code(),
                    message: connection_state_message(error.code()).to_owned(),
                    retryable: error.is_retryable(),
                },
            )
            .await;
            return Err(error);
        }
    };

    let identity = ConnectionIdentity::from_server(&server);
    if let Some((existing, existing_identity)) = services.active_connection_entry(server_id) {
        if attempt.is_alive(&existing).await && existing_identity.as_ref() == Some(&identity) {
            return Ok(ConnectOutcome::Ready {
                connection: existing,
            });
        }
        let _ = disconnect_server_unlocked(services, &existing).await;
    }

    emit_connection_state_event(services, server_id, None, ConnectionState::Connecting).await;
    let result =
        connect_server_for_record(services, attempt, &server, identity, connected_at).await;

    match &result {
        Ok(ConnectOutcome::Ready { connection }) => {
            emit_connection_state_event(
                services,
                server_id,
                Some(connection.connection_id()),
                ConnectionState::Ready,
            )
            .await;
        }
        Ok(ConnectOutcome::HostKeyRequired { prompt }) => {
            emit_connection_state_event(
                services,
                server_id,
                None,
                ConnectionState::PendingHostKey {
                    prompt: prompt.clone(),
                },
            )
            .await;
        }
        Ok(ConnectOutcome::HostKeyChanged { .. }) => {
            emit_connection_state_event(
                services,
                server_id,
                None,
                ConnectionState::Error {
                    code: CoreErrorCode::SshHostKeyChanged,
                    message: connection_state_message(CoreErrorCode::SshHostKeyChanged).to_owned(),
                    retryable: false,
                },
            )
            .await;
        }
        Err(error) => {
            emit_connection_state_event(
                services,
                server_id,
                None,
                ConnectionState::Error {
                    code: error.code(),
                    message: connection_state_message(error.code()).to_owned(),
                    retryable: error.is_retryable(),
                },
            )
            .await;
        }
    }
    result
}

pub fn connection_auth(server: &Server) -> Result<AuthRequest, CoreError> {
    let secret_ref = SecretRef::from_persisted(server.require_secret_ref()?.to_owned())?;
    Ok(match server.auth_type {
        AuthType::Password => AuthRequest::Password { secret_ref },
        AuthType::Key => AuthRequest::PrivateKeyContent { secret_ref },
    })
}

pub fn server_endpoint(server: &Server) -> Result<HostEndpoint, CoreError> {
    HostEndpoint::try_new(server.id, &server.host, u32::from(server.port))
}

#[cfg(test)]
pub(crate) async fn connect_server_at<S, A>(
    services: &CoreServices<S>,
    attempt: &A,
    server_id: Id,
    connected_at: i64,
) -> Result<ConnectOutcome, CoreError>
where
    S: SecretStore + Send + Sync + 'static,
    A: ConnectionAttempt,
{
    let repository = ServerRepository::new(services.database.clone());
    let server = repository.get(server_id).await?;
    let identity = ConnectionIdentity::from_server(&server);
    connect_server_for_record(services, attempt, &server, identity, connected_at).await
}

async fn connect_server_for_record<S, A>(
    services: &CoreServices<S>,
    attempt: &A,
    server: &Server,
    identity: ConnectionIdentity,
    connected_at: i64,
) -> Result<ConnectOutcome, CoreError>
where
    S: SecretStore + Send + Sync + 'static,
    A: ConnectionAttempt,
{
    let repository = ServerRepository::new(services.database.clone());
    let request = ConnectionRequest::try_new(
        server_endpoint(server)?,
        &server.user,
        connection_auth(server)?,
    )?;
    let outcome = attempt.connect(request).await?;
    if let ConnectOutcome::Ready { connection } = &outcome {
        if let Err(error) = services
            .register_connection_with_identity(connection, identity)
            .await
        {
            cleanup_connection(services, connection).await;
            return Err(error);
        }
        if let Err(error) = repository.mark_connected(server.id, connected_at).await {
            cleanup_connection(services, connection).await;
            return Err(error);
        }
    }
    Ok(outcome)
}

async fn cleanup_connection<S>(services: &CoreServices<S>, connection: &ConnectionHandle)
where
    S: SecretStore + Send + Sync + 'static,
{
    let _ = services.terminal_manager.close_connection(connection).await;
    let _ = services.connection_manager.disconnect(connection).await;
    services.remove_active_connection(connection);
}

async fn emit_connection_state_event<S>(
    services: &CoreServices<S>,
    server_id: Id,
    connection_id: Option<Id>,
    state: ConnectionState,
) where
    S: SecretStore + Send + Sync + 'static,
{
    let sequence = services.next_connection_sequence(server_id).await;
    services.publish_connection_event(ConnectionStateEvent {
        server_id,
        connection_id,
        sequence,
        state,
    });
}

fn unix_timestamp() -> Result<i64, CoreError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_error| {
            CoreError::new(CoreErrorCode::Internal, "系统时间无效，无法建立连接", false)
        })?
        .as_secs();
    i64::try_from(seconds).map_err(|_error| {
        CoreError::new(
            CoreErrorCode::Internal,
            "系统时间超出支持范围，无法建立连接",
            false,
        )
    })
}

pub fn connection_state_message(code: CoreErrorCode) -> &'static str {
    match code {
        CoreErrorCode::Validation => "连接参数无效，请检查服务器配置",
        CoreErrorCode::NotFound => "服务器不存在或已被删除",
        CoreErrorCode::Conflict => "服务器状态已变化，请刷新后重试",
        CoreErrorCode::Cancelled => "连接已取消",
        CoreErrorCode::Timeout => "连接超时，请检查网络后重试",
        CoreErrorCode::CapabilityUnavailable => "当前环境不支持该连接能力",
        CoreErrorCode::SecretUnavailable => "该服务器的凭据不可用，请重新配置",
        CoreErrorCode::SshConnection => "无法建立 SSH 连接，请检查网络与服务器状态",
        CoreErrorCode::SshAuthentication => "SSH 认证失败，请检查用户名与凭据",
        CoreErrorCode::SshHostKeyUnknown => "服务器主机指纹未知，需要先确认信任",
        CoreErrorCode::SshHostKeyChanged => "服务器主机指纹已变化，连接已阻断",
        CoreErrorCode::RemotePermission => "远程操作权限不足",
        CoreErrorCode::RemoteCommand => "远程命令执行失败",
        CoreErrorCode::RemoteParse => "远程返回内容无法解析",
        CoreErrorCode::DockerNotInstalled => "远程服务器未安装 Docker",
        CoreErrorCode::DockerPermissionDenied => "当前用户无权访问 Docker",
        CoreErrorCode::DockerDaemonUnavailable => "Docker 服务不可用",
        CoreErrorCode::DockerContainerNotFound => "容器不存在或已被删除",
        CoreErrorCode::DockerShellUnavailable => "容器内没有可用的 shell",
        CoreErrorCode::Internal => "本地服务发生错误，请稍后重试",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use async_trait::async_trait;
    use opspilot_domain::{
        AuthType, CoreError, CoreErrorCode, Id, ServerInput as DomainServerInput,
    };
    use opspilot_persistence::{Database, ServerRepository};
    use opspilot_secrets::{MemorySecretStore, SecretKind, SecretStore, SecretValue};
    use opspilot_ssh_core::{ConnectOutcome, ConnectionHandle, ConnectionRequest, HostKeyPrompt};

    use super::{
        ConnectionAttempt, ConnectionState, connect_server_at, connection_auth,
        emit_connection_state_event,
    };
    use crate::CoreServices;

    #[derive(Clone)]
    struct FakeAttempt {
        outcome: Result<ConnectOutcome, CoreError>,
    }

    #[async_trait]
    impl ConnectionAttempt for FakeAttempt {
        async fn connect(&self, _request: ConnectionRequest) -> Result<ConnectOutcome, CoreError> {
            self.outcome.clone()
        }
    }

    struct CountingAttempt {
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl ConnectionAttempt for CountingAttempt {
        async fn connect(&self, _request: ConnectionRequest) -> Result<ConnectOutcome, CoreError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(ConnectOutcome::HostKeyRequired {
                prompt: HostKeyPrompt {
                    verification_id: Id::new(),
                    algorithm: "ssh-ed25519".to_owned(),
                    sha256: "SHA256:fixture".to_owned(),
                    expires_at: "2026-01-01T00:00:00.000Z".to_owned(),
                },
            })
        }
    }

    #[tokio::test]
    async fn marks_a_server_connected_only_after_ready_and_never_after_blocked_outcomes() {
        let database = Database::open(":memory:").await.unwrap();
        let store = MemorySecretStore::default();
        let services = CoreServices::new(database, store);
        let server = create_server(&services, AuthType::Password).await;

        let handle = ConnectionHandle::new(server.id, Id::new());
        let ready_attempt = FakeAttempt {
            outcome: Ok(ConnectOutcome::Ready {
                connection: handle.clone(),
            }),
        };
        connect_server_at(&services, &ready_attempt, server.id, 1_700_000_100)
            .await
            .unwrap();
        assert_eq!(
            ServerRepository::new(services.database.clone())
                .get(server.id)
                .await
                .unwrap()
                .last_connected_at,
            Some(1_700_000_100)
        );
        assert_eq!(
            services.active_connection_for_server(server.id),
            Some(handle)
        );
        assert_eq!(services.active_server_ids(), vec![server.id]);

        let second = create_server(&services, AuthType::Key).await;
        let host_key_attempt = FakeAttempt {
            outcome: Ok(ConnectOutcome::HostKeyRequired {
                prompt: HostKeyPrompt {
                    verification_id: Id::new(),
                    algorithm: "ssh-ed25519".to_owned(),
                    sha256: "SHA256:fixture".to_owned(),
                    expires_at: "2026-01-01T00:00:00.000Z".to_owned(),
                },
            }),
        };
        connect_server_at(&services, &host_key_attempt, second.id, 1_700_000_200)
            .await
            .unwrap();
        assert_eq!(
            ServerRepository::new(services.database.clone())
                .get(second.id)
                .await
                .unwrap()
                .last_connected_at,
            None
        );
        assert_eq!(services.active_connection_for_server(second.id), None);

        let third = create_server(&services, AuthType::Password).await;
        let failure_attempt = FakeAttempt {
            outcome: Err(CoreError::new(
                CoreErrorCode::SshAuthentication,
                "fixture authentication failed",
                false,
            )),
        };
        assert!(
            connect_server_at(&services, &failure_attempt, third.id, 1_700_000_300)
                .await
                .is_err()
        );
        assert_eq!(
            ServerRepository::new(services.database.clone())
                .get(third.id)
                .await
                .unwrap()
                .last_connected_at,
            None
        );
        assert_eq!(services.active_connection_for_server(third.id), None);
    }

    #[tokio::test]
    async fn a_registration_conflict_does_not_mark_the_server_or_retain_a_second_binding() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let first = create_server(&services, AuthType::Password).await;
        let second = create_server(&services, AuthType::Password).await;
        let connection_id = Id::new();
        let first_handle = ConnectionHandle::new(first.id, connection_id);
        let second_handle = ConnectionHandle::new(second.id, connection_id);

        connect_server_at(
            &services,
            &FakeAttempt {
                outcome: Ok(ConnectOutcome::Ready {
                    connection: first_handle.clone(),
                }),
            },
            first.id,
            1_700_000_100,
        )
        .await
        .unwrap();
        let error = connect_server_at(
            &services,
            &FakeAttempt {
                outcome: Ok(ConnectOutcome::Ready {
                    connection: second_handle.clone(),
                }),
            },
            second.id,
            1_700_000_200,
        )
        .await
        .expect_err("one connection id cannot be registered for two servers");

        assert_eq!(error.code(), CoreErrorCode::Conflict);
        assert!(
            services
                .terminal_manager
                .is_connection_registered(&first_handle)
                .await
        );
        assert!(
            !services
                .terminal_manager
                .is_connection_registered(&second_handle)
                .await
        );
        assert_eq!(
            services.active_connection_for_server(first.id),
            Some(first_handle)
        );
        assert_eq!(services.active_connection_for_server(second.id), None);
        assert_eq!(
            ServerRepository::new(services.database.clone())
                .get(second.id)
                .await
                .unwrap()
                .last_connected_at,
            None
        );
    }

    #[tokio::test]
    async fn active_connections_track_register_remove_and_shutdown() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let server_a = Id::new();
        let server_b = Id::new();
        let handle_a1 = ConnectionHandle::new(server_a, Id::new());
        let handle_a2 = ConnectionHandle::new(server_a, Id::new());
        let handle_b = ConnectionHandle::new(server_b, Id::new());

        services.register_connection(&handle_a1).await.unwrap();
        assert_eq!(
            services.active_connection_for_server(server_a),
            Some(handle_a1.clone())
        );

        services.record_active_connection(&handle_a2);
        // Removing a stale handle must not evict the newer active handle.
        services.remove_active_connection(&handle_a1);
        assert_eq!(
            services.active_connection_for_server(server_a),
            Some(handle_a2.clone())
        );

        services.register_connection(&handle_b).await.unwrap();
        assert_eq!(services.active_server_ids().len(), 2);

        services.shutdown().await;
        assert_eq!(services.active_connection_for_server(server_a), None);
        assert_eq!(services.active_connection_for_server(server_b), None);
        assert!(services.active_server_ids().is_empty());
    }

    #[tokio::test]
    async fn connection_event_broadcast_delivers_monotonic_per_server_sequences() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let mut sub_a = services.subscribe_connection_events();
        let mut sub_b = services.subscribe_connection_events();
        let server_id = Id::new();
        let connection_id = Id::new();

        emit_connection_state_event(&services, server_id, None, ConnectionState::Connecting).await;
        emit_connection_state_event(
            &services,
            server_id,
            Some(connection_id),
            ConnectionState::Ready,
        )
        .await;

        let ev1_a = sub_a.recv().await.unwrap();
        let ev2_a = sub_a.recv().await.unwrap();
        let ev1_b = sub_b.recv().await.unwrap();
        let ev2_b = sub_b.recv().await.unwrap();

        assert_eq!(ev1_a, ev1_b);
        assert_eq!(ev2_a, ev2_b);
        assert_eq!(ev1_a.sequence, 1);
        assert_eq!(ev1_a.state, ConnectionState::Connecting);
        assert_eq!(ev1_a.connection_id, None);
        assert_eq!(ev2_a.sequence, 2);
        assert_eq!(ev2_a.state, ConnectionState::Ready);
        assert_eq!(ev2_a.connection_id, Some(connection_id));
    }

    #[tokio::test]
    async fn connect_server_broadcasts_connecting_and_error_for_missing_server() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let mut events = services.subscribe_connection_events();
        let missing_id = Id::new();

        let err = services
            .connect_server(missing_id)
            .await
            .expect_err("missing server must fail");
        assert_eq!(err.code(), CoreErrorCode::NotFound);

        let connecting = events.recv().await.unwrap();
        let failed = events.recv().await.unwrap();
        assert_eq!(connecting.server_id, missing_id);
        assert_eq!(connecting.sequence, 1);
        assert_eq!(connecting.state, ConnectionState::Connecting);
        assert_eq!(failed.server_id, missing_id);
        assert_eq!(failed.sequence, 2);
        assert_eq!(
            failed.state,
            ConnectionState::Error {
                code: CoreErrorCode::NotFound,
                message: "服务器不存在或已被删除".to_owned(),
                retryable: false,
            }
        );
    }

    #[tokio::test]
    async fn a_pending_credential_fails_before_connection_attempt_or_timestamp_update() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let input = DomainServerInput::try_new(
            "pending",
            "pending.example.com",
            22,
            "deploy",
            AuthType::Password,
            None,
            None,
            false,
        )
        .unwrap();
        let server = ServerRepository::new(services.database.clone())
            .create(&input, 1_700_000_000)
            .await
            .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));

        let error = connect_server_at(
            &services,
            &CountingAttempt {
                calls: calls.clone(),
            },
            server.id,
            1_700_000_100,
        )
        .await
        .expect_err("a server without a Keychain reference must not attempt authentication");

        assert_eq!(error.code(), CoreErrorCode::SecretUnavailable);
        assert_eq!(
            error.message(),
            "该服务器的凭据尚未配置，请先补充密码或私钥"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            ServerRepository::new(services.database.clone())
                .get(server.id)
                .await
                .unwrap()
                .last_connected_at,
            None
        );
    }

    #[test]
    fn server_credentials_resolve_as_keyring_material_not_webview_auth() {
        let server = opspilot_domain::Server {
            id: Id::new(),
            name: "prod".to_owned(),
            host: "prod.example.com".to_owned(),
            port: 22,
            user: "deploy".to_owned(),
            auth_type: AuthType::Key,
            secret_ref: Some("secret-ref-fixture".to_owned()),
            group_id: None,
            favorite: false,
            last_connected_at: None,
            created_at: 1_700_000_000,
        };

        let auth = connection_auth(&server).unwrap();
        assert!(matches!(
            auth,
            opspilot_ssh_core::AuthRequest::PrivateKeyContent { .. }
        ));
        assert!(format!("{auth:?}").contains("PrivateKeyContent"));
        assert!(!format!("{auth:?}").contains("private-key-material"));
    }

    #[test]
    fn connection_state_events_serialize_with_the_shared_camel_case_contract() {
        let server_id = Id::new();
        let connection_id = Id::new();
        let message = super::connection_state_message(CoreErrorCode::SshHostKeyChanged);
        assert_eq!(
            serde_json::to_value(super::ConnectionStateEvent {
                server_id,
                connection_id: None,
                sequence: 4,
                state: super::ConnectionState::Error {
                    code: CoreErrorCode::SshHostKeyChanged,
                    message: message.to_owned(),
                    retryable: false,
                },
            })
            .unwrap(),
            serde_json::json!({
                "serverId": server_id,
                "connectionId": null,
                "sequence": 4,
                "state": {
                    "kind": "error",
                    "code": "SSH_HOST_KEY_CHANGED",
                    "message": "服务器主机指纹已变化，连接已阻断",
                    "retryable": false,
                },
            })
        );
        assert_eq!(
            super::connection_state_message(CoreErrorCode::SshAuthentication),
            "SSH 认证失败，请检查用户名与凭据"
        );
        assert_eq!(
            serde_json::to_value(super::ConnectionStateEvent {
                server_id,
                connection_id: Some(connection_id),
                sequence: 5,
                state: super::ConnectionState::Ready,
            })
            .unwrap(),
            serde_json::json!({
                "serverId": server_id,
                "connectionId": connection_id,
                "sequence": 5,
                "state": { "kind": "ready" },
            })
        );
    }

    async fn create_server<S>(
        services: &CoreServices<S>,
        auth_type: AuthType,
    ) -> opspilot_domain::Server
    where
        S: SecretStore + Send + Sync + 'static,
    {
        let secret_ref = services
            .secret_store
            .put(
                if auth_type == AuthType::Password {
                    SecretKind::Password
                } else {
                    SecretKind::PrivateKey
                },
                Id::new(),
                SecretValue::new("credential-fixture"),
            )
            .await
            .unwrap();
        let input = DomainServerInput::try_new(
            "fixture",
            &format!("{}.example.com", Id::new()),
            22,
            "deploy",
            auth_type,
            Some(secret_ref.as_str()),
            None,
            false,
        )
        .unwrap();
        ServerRepository::new(services.database.clone())
            .create(&input, 1_700_000_000)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn concurrent_connects_serialize_and_reuse_alive_matching_connection() {
        use std::sync::Mutex as StdMutex;
        use std::time::Duration;

        #[derive(Clone)]
        struct SlowReadyAttempt {
            calls: Arc<AtomicUsize>,
            alive: Arc<StdMutex<Vec<ConnectionHandle>>>,
        }

        #[async_trait]
        impl ConnectionAttempt for SlowReadyAttempt {
            async fn connect(
                &self,
                request: ConnectionRequest,
            ) -> Result<ConnectOutcome, CoreError> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(30)).await;
                let handle = ConnectionHandle::new(request.endpoint().server_id(), Id::new());
                self.alive.lock().unwrap().push(handle.clone());
                Ok(ConnectOutcome::Ready { connection: handle })
            }

            async fn is_alive(&self, handle: &ConnectionHandle) -> bool {
                self.alive.lock().unwrap().contains(handle)
            }
        }

        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let server = create_server(&services, AuthType::Password).await;
        let calls = Arc::new(AtomicUsize::new(0));
        let alive = Arc::new(StdMutex::new(Vec::new()));
        let attempt = SlowReadyAttempt {
            calls: calls.clone(),
            alive: alive.clone(),
        };

        let (r1, r2) = tokio::join!(
            super::connect_server_with_attempt(&services, &attempt, server.id, 1_700_000_100),
            super::connect_server_with_attempt(&services, &attempt, server.id, 1_700_000_101),
        );

        let ConnectOutcome::Ready { connection: c1 } = r1.unwrap() else {
            panic!("expected ready outcome from first connect");
        };
        let ConnectOutcome::Ready { connection: c2 } = r2.unwrap() else {
            panic!("expected ready outcome from second connect");
        };
        assert_eq!(c1, c2, "second connect must reuse the alive connection");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "concurrent connects must serialize and open only one SSH session"
        );

        // Once the transport dies, the next connect evicts it and opens a fresh one.
        alive.lock().unwrap().clear();
        let mut events = services.subscribe_connection_events();
        let ConnectOutcome::Ready { connection: c3 } =
            super::connect_server_with_attempt(&services, &attempt, server.id, 1_700_000_102)
                .await
                .unwrap()
        else {
            panic!("expected ready outcome after dead transport eviction");
        };
        assert_ne!(c3, c1);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let closed = events.recv().await.unwrap();
        assert_eq!(closed.connection_id, Some(c1.connection_id()));
        assert_eq!(closed.state, ConnectionState::Closed);
    }

    #[tokio::test]
    async fn dead_transport_is_evicted_and_broadcasts_closed() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let mut events = services.subscribe_connection_events();
        let server = create_server(&services, AuthType::Password).await;
        let handle = ConnectionHandle::new(server.id, Id::new());
        services.register_connection(&handle).await.unwrap();

        // Not registered in RusshConnectionManager::clients, so is_connection_alive is false.
        assert_eq!(
            services.active_connection_alive_for_server(server.id).await,
            None
        );
        assert_eq!(services.active_connection_for_server(server.id), None);
        assert!(
            !services
                .terminal_manager
                .is_connection_registered(&handle)
                .await
        );
        let ev = events.recv().await.unwrap();
        assert_eq!(ev.server_id, server.id);
        assert_eq!(ev.connection_id, Some(handle.connection_id()));
        assert_eq!(ev.state, ConnectionState::Closed);
    }

    #[tokio::test]
    async fn host_key_required_broadcasts_pending_host_key_state() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let mut events = services.subscribe_connection_events();
        let server = create_server(&services, AuthType::Password).await;
        let prompt = HostKeyPrompt {
            verification_id: Id::new(),
            algorithm: "ssh-ed25519".to_owned(),
            sha256: "SHA256:pending-fixture".to_owned(),
            expires_at: "2026-12-26T16:00:00.000Z".to_owned(),
        };
        let attempt = FakeAttempt {
            outcome: Ok(ConnectOutcome::HostKeyRequired {
                prompt: prompt.clone(),
            }),
        };

        let outcome =
            super::connect_server_with_attempt(&services, &attempt, server.id, 1_700_000_100)
                .await
                .unwrap();
        assert!(matches!(outcome, ConnectOutcome::HostKeyRequired { .. }));

        let connecting = events.recv().await.unwrap();
        let pending = events.recv().await.unwrap();
        assert_eq!(connecting.state, ConnectionState::Connecting);
        assert_eq!(pending.state, ConnectionState::PendingHostKey { prompt });
    }
}
