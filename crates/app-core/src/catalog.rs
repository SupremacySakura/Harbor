use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use opspilot_domain::{
    AuthType, CoreError, CoreErrorCode, Id, Server, ServerGroup, ServerInput as DomainServerInput,
};
use opspilot_persistence::{GroupRepository, ServerRepository};
use opspilot_secrets::{SecretKind, SecretRef, SecretStore, SecretValue};
use opspilot_ssh_core::validate_private_key_material;
use serde::{Deserialize, Serialize};

use crate::{CoreServices, connection::invalidate_active_connection_for_server};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerInput {
    pub name: String,
    pub host: String,
    pub port: u32,
    pub user: String,
    pub auth_type: AuthType,
    #[serde(default)]
    pub group_id: Option<Id>,
    pub favorite: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerCredentialInput {
    pub credential: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupInput {
    pub name: String,
    pub sort_order: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSaveOutcome {
    pub server: Server,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerDeleteOutcome {
    pub warning: Option<String>,
}

impl<S> CoreServices<S>
where
    S: SecretStore + Send + Sync + 'static,
{
    pub async fn list_servers(&self) -> Result<Vec<Server>, CoreError> {
        list_servers(self).await
    }

    pub async fn create_server(
        &self,
        input: ServerInput,
        credential: ServerCredentialInput,
    ) -> Result<Server, CoreError> {
        create_server(self, input, credential).await
    }

    pub async fn create_server_without_credential(
        &self,
        input: ServerInput,
    ) -> Result<Server, CoreError> {
        create_server_without_credential(self, input).await
    }

    pub async fn update_server(
        &self,
        id: Id,
        input: ServerInput,
        credential: Option<ServerCredentialInput>,
    ) -> Result<ServerSaveOutcome, CoreError> {
        update_server(self, id, input, credential).await
    }

    pub async fn delete_server(&self, id: Id) -> Result<ServerDeleteOutcome, CoreError> {
        delete_server(self, id).await
    }

    pub async fn set_server_credential(
        &self,
        id: Id,
        credential: ServerCredentialInput,
    ) -> Result<ServerSaveOutcome, CoreError> {
        set_server_credential(self, id, credential).await
    }

    pub async fn list_groups(&self) -> Result<Vec<ServerGroup>, CoreError> {
        list_groups(self).await
    }

    pub async fn create_group(&self, input: GroupInput) -> Result<ServerGroup, CoreError> {
        create_group(self, input).await
    }

    pub async fn update_group(&self, id: Id, input: GroupInput) -> Result<ServerGroup, CoreError> {
        update_group(self, id, input).await
    }

    pub async fn delete_group(&self, id: Id) -> Result<(), CoreError> {
        delete_group(self, id).await
    }
}

pub async fn list_servers<S>(services: &CoreServices<S>) -> Result<Vec<Server>, CoreError> {
    ServerRepository::new(services.database.clone())
        .list()
        .await
}

pub async fn list_groups<S>(services: &CoreServices<S>) -> Result<Vec<ServerGroup>, CoreError> {
    GroupRepository::new(services.database.clone()).list().await
}

pub async fn create_group<S>(
    services: &CoreServices<S>,
    input: GroupInput,
) -> Result<ServerGroup, CoreError> {
    GroupRepository::new(services.database.clone())
        .create(&input.name, input.sort_order)
        .await
}

pub async fn update_group<S>(
    services: &CoreServices<S>,
    id: Id,
    input: GroupInput,
) -> Result<ServerGroup, CoreError> {
    GroupRepository::new(services.database.clone())
        .update(id, &input.name, input.sort_order)
        .await
}

pub async fn delete_group<S>(services: &CoreServices<S>, id: Id) -> Result<(), CoreError> {
    GroupRepository::new(services.database.clone())
        .delete(id)
        .await
}

pub async fn create_server<S>(
    services: &CoreServices<S>,
    input: ServerInput,
    credential: ServerCredentialInput,
) -> Result<Server, CoreError>
where
    S: SecretStore,
{
    validate_group(services, input.group_id).await?;
    let created_at = unix_timestamp()?;
    let credential = credential.into_secret_value_for_auth(input.auth_type)?;
    let secret_ref = services
        .secret_store
        .put(secret_kind(input.auth_type), Id::new(), credential)
        .await?;
    let record = match input.into_domain(Some(secret_ref.as_str())) {
        Ok(record) => record,
        Err(error) => {
            let _ = services.secret_store.delete(&secret_ref).await;
            return Err(error);
        }
    };
    let created = ServerRepository::new(services.database.clone())
        .create(&record, created_at)
        .await;
    if created.is_err() {
        let _ = services.secret_store.delete(&secret_ref).await;
    }

    created
}

/// Creates a server record with `secret_ref = NULL` (ADR 0004 pending-credential state)
/// without reading or writing the OS credential store.
pub async fn create_server_without_credential<S>(
    services: &CoreServices<S>,
    input: ServerInput,
) -> Result<Server, CoreError> {
    validate_group(services, input.group_id).await?;
    let created_at = unix_timestamp()?;
    let record = input.into_domain(None)?;
    ServerRepository::new(services.database.clone())
        .create(&record, created_at)
        .await
}

pub async fn update_server<S>(
    services: &CoreServices<S>,
    id: Id,
    input: ServerInput,
    credential: Option<ServerCredentialInput>,
) -> Result<ServerSaveOutcome, CoreError>
where
    S: SecretStore + Send + Sync + 'static,
{
    let server_lock = services.server_lock(id);
    let _guard = server_lock.lock().await;
    validate_group(services, input.group_id).await?;
    let repository = ServerRepository::new(services.database.clone());
    let existing = repository.get(id).await?;
    let replacement_ref = match credential {
        Some(credential) => {
            let secret = credential.into_secret_value_for_auth(input.auth_type)?;
            Some(
                services
                    .secret_store
                    .put(secret_kind(input.auth_type), Id::new(), secret)
                    .await?,
            )
        }
        None if input.auth_type != existing.auth_type && existing.secret_ref.is_some() => {
            return Err(CoreError::new(
                CoreErrorCode::Validation,
                "更改认证方式时必须提供新凭据",
                false,
            ));
        }
        None => None,
    };
    let secret_ref = replacement_ref
        .as_ref()
        .map(SecretRef::as_str)
        .or(existing.secret_ref.as_deref());
    let record = match input.into_domain(secret_ref) {
        Ok(record) => record,
        Err(error) => {
            if let Some(secret_ref) = &replacement_ref {
                let _ = services.secret_store.delete(secret_ref).await;
            }
            return Err(error);
        }
    };
    let updated = repository.update(id, &record).await;
    match updated {
        Ok(server) => {
            let identity_changed = existing.host != server.host
                || existing.port != server.port
                || existing.user != server.user
                || existing.auth_type != server.auth_type
                || existing.secret_ref != server.secret_ref;
            if identity_changed {
                invalidate_active_connection_for_server(services, id).await;
            }
            let previous_ref = replacement_ref
                .as_ref()
                .and_then(|_| existing.secret_ref.clone());
            let warning = cleanup_previous_secret(
                &services.secret_store,
                previous_ref,
                "服务器已保存，但旧凭据未能从系统凭据库清理；请稍后在凭据设置中重试。",
            )
            .await;
            Ok(ServerSaveOutcome { server, warning })
        }
        Err(error) => {
            if let Some(secret_ref) = &replacement_ref {
                let _ = services.secret_store.delete(secret_ref).await;
            }
            Err(error)
        }
    }
}

pub async fn delete_server<S>(
    services: &CoreServices<S>,
    id: Id,
) -> Result<ServerDeleteOutcome, CoreError>
where
    S: SecretStore + Send + Sync + 'static,
{
    let server_lock = services.server_lock(id);
    let _guard = server_lock.lock().await;
    let repository = ServerRepository::new(services.database.clone());
    let server = repository.get(id).await?;
    repository.delete(id).await?;
    invalidate_active_connection_for_server(services, id).await;
    let warning = cleanup_previous_secret(
        &services.secret_store,
        server.secret_ref,
        "服务器已删除，但凭据未能从系统凭据库清理；请稍后手动检查系统凭据。",
    )
    .await;
    Ok(ServerDeleteOutcome { warning })
}

pub async fn set_server_credential<S>(
    services: &CoreServices<S>,
    id: Id,
    credential: ServerCredentialInput,
) -> Result<ServerSaveOutcome, CoreError>
where
    S: SecretStore + Send + Sync + 'static,
{
    let server_lock = services.server_lock(id);
    let _guard = server_lock.lock().await;
    let repository = ServerRepository::new(services.database.clone());
    let existing = repository.get(id).await?;
    let secret = credential.into_secret_value_for_auth(existing.auth_type)?;
    let replacement_ref = services
        .secret_store
        .put(secret_kind(existing.auth_type), Id::new(), secret)
        .await?;
    let record = match DomainServerInput::try_new(
        &existing.name,
        &existing.host,
        u32::from(existing.port),
        &existing.user,
        existing.auth_type,
        Some(replacement_ref.as_str()),
        existing.group_id,
        existing.favorite,
    ) {
        Ok(record) => record,
        Err(error) => {
            let _ = services.secret_store.delete(&replacement_ref).await;
            return Err(error);
        }
    };
    let updated = repository.update(id, &record).await;
    match updated {
        Ok(server) => {
            invalidate_active_connection_for_server(services, id).await;
            let warning = cleanup_previous_secret(
                &services.secret_store,
                existing.secret_ref.clone(),
                "凭据已保存，但旧凭据未能从系统凭据库清理；请稍后重试。",
            )
            .await;
            Ok(ServerSaveOutcome { server, warning })
        }
        Err(error) => {
            let _ = services.secret_store.delete(&replacement_ref).await;
            Err(error)
        }
    }
}

impl ServerInput {
    fn into_domain(self, secret_ref: Option<&str>) -> Result<DomainServerInput, CoreError> {
        DomainServerInput::try_new(
            &self.name,
            &self.host,
            self.port,
            &self.user,
            self.auth_type,
            secret_ref,
            self.group_id,
            self.favorite,
        )
    }
}

impl ServerCredentialInput {
    fn into_secret_value_for_auth(self, auth_type: AuthType) -> Result<SecretValue, CoreError> {
        if self.credential.is_empty() {
            return Err(CoreError::new(
                CoreErrorCode::Validation,
                "密码或私钥不能为空",
                false,
            ));
        }
        if auth_type == AuthType::Key {
            validate_private_key_material(&self.credential)?;
        }

        Ok(SecretValue::new(self.credential))
    }
}

async fn validate_group<S>(
    services: &CoreServices<S>,
    group_id: Option<Id>,
) -> Result<(), CoreError> {
    if let Some(group_id) = group_id {
        GroupRepository::new(services.database.clone())
            .get(group_id)
            .await?;
    }

    Ok(())
}

fn secret_kind(auth_type: AuthType) -> SecretKind {
    match auth_type {
        AuthType::Password => SecretKind::Password,
        AuthType::Key => SecretKind::PrivateKey,
    }
}

async fn cleanup_previous_secret<S>(
    store: &Arc<S>,
    persisted_ref: Option<String>,
    warning: &str,
) -> Option<String>
where
    S: SecretStore,
{
    let persisted_ref = persisted_ref?;
    let Ok(secret_ref) = SecretRef::from_persisted(persisted_ref) else {
        return Some(warning.to_owned());
    };
    store
        .delete(&secret_ref)
        .await
        .err()
        .map(|_| warning.to_owned())
}

fn unix_timestamp() -> Result<i64, CoreError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_error| {
            CoreError::new(
                CoreErrorCode::Internal,
                "系统时间无效，无法保存服务器",
                false,
            )
        })?
        .as_secs();
    i64::try_from(seconds).map_err(|_error| {
        CoreError::new(
            CoreErrorCode::Internal,
            "系统时间超出支持范围，无法保存服务器",
            false,
        )
    })
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use opspilot_domain::{AuthType, CoreErrorCode, ServerInput as DomainServerInput};
    use opspilot_persistence::Database;
    use opspilot_secrets::{MemorySecretStore, SecretKind, SecretRef, SecretStore, SecretValue};

    use super::{
        GroupInput, ServerCredentialInput, ServerInput, create_group, create_server,
        create_server_without_credential, delete_group, delete_server, list_groups, list_servers,
        set_server_credential, update_group, update_server,
    };
    use crate::CoreServices;

    const CREDENTIAL_FIXTURE: &str = "credential-fixture-value";
    const ROTATED_CREDENTIAL_FIXTURE: &str = "rotated-credential-fixture";

    #[derive(Default)]
    struct FailingDeleteStore {
        inner: MemorySecretStore,
    }

    #[async_trait]
    impl SecretStore for FailingDeleteStore {
        async fn put(
            &self,
            kind: SecretKind,
            owner_id: opspilot_domain::Id,
            value: SecretValue,
        ) -> Result<SecretRef, opspilot_domain::CoreError> {
            self.inner.put(kind, owner_id, value).await
        }

        async fn get(
            &self,
            secret_ref: &SecretRef,
        ) -> Result<SecretValue, opspilot_domain::CoreError> {
            self.inner.get(secret_ref).await
        }

        async fn delete(&self, _secret_ref: &SecretRef) -> Result<(), opspilot_domain::CoreError> {
            Err(opspilot_domain::CoreError::new(
                CoreErrorCode::SecretUnavailable,
                "fixture credential deletion failed",
                true,
            ))
        }
    }

    #[test]
    fn catalog_ipc_contracts_use_the_frontend_camel_case_shape() {
        let input: ServerInput = serde_json::from_value(serde_json::json!({
            "name": "prod-web-01",
            "host": "prod.example.com",
            "port": 22,
            "user": "deploy",
            "authType": "password",
            "groupId": null,
            "favorite": true
        }))
        .expect("frontend server input should deserialize");
        assert_eq!(input.auth_type, AuthType::Password);
        assert_eq!(input.group_id, None);

        let server = opspilot_domain::Server {
            id: opspilot_domain::Id::new(),
            name: "prod-web-01".to_owned(),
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
        let output = serde_json::to_value(server).expect("server output should serialize");

        assert_eq!(output["authType"], "key");
        assert_eq!(output["secretRef"], "secret-ref-fixture");
        assert!(output.get("auth_type").is_none());
        assert!(output.get("lastConnectedAt").is_none());

        let pending = serde_json::to_value(opspilot_domain::Server {
            id: opspilot_domain::Id::new(),
            name: "imported".to_owned(),
            host: "imported.example.com".to_owned(),
            port: 22,
            user: "deploy".to_owned(),
            auth_type: AuthType::Key,
            secret_ref: None,
            group_id: None,
            favorite: false,
            last_connected_at: None,
            created_at: 1_700_000_000,
        })
        .expect("pending server output should serialize");
        assert!(pending["secretRef"].is_null());
    }

    #[tokio::test]
    async fn creating_a_server_keeps_its_credential_out_of_sqlite() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());

        let created = create_server(
            &services,
            ServerInput {
                name: "prod-web-01".to_owned(),
                host: "prod.example.com".to_owned(),
                port: 22,
                user: "deploy".to_owned(),
                auth_type: AuthType::Password,
                group_id: None,
                favorite: true,
            },
            ServerCredentialInput {
                credential: CREDENTIAL_FIXTURE.to_owned(),
            },
        )
        .await
        .expect("server should be created");

        assert_eq!(created.name, "prod-web-01");
        assert_eq!(created.host, "prod.example.com");
        assert_eq!(created.auth_type, AuthType::Password);
        assert!(created.favorite);
        assert!(created.created_at > 1_700_000_000);

        let stored_ref = SecretRef::from_persisted(
            created
                .secret_ref
                .clone()
                .expect("created server should have a credential reference"),
        )
        .expect("persisted secret reference should be valid");
        let stored_credential = services
            .secret_store
            .get(&stored_ref)
            .await
            .expect("credential should be readable from the secret store");
        assert_eq!(stored_credential.expose(), CREDENTIAL_FIXTURE);

        let persisted_ref: String =
            sqlx::query_scalar("SELECT secret_ref FROM servers WHERE id = ?")
                .bind(created.id.to_string())
                .fetch_one(services.database.pool())
                .await
                .expect("server row should be readable");
        assert_eq!(Some(persisted_ref.as_str()), created.secret_ref.as_deref());
        assert_ne!(persisted_ref, CREDENTIAL_FIXTURE);

        let listed = list_servers(&services)
            .await
            .expect("created server should be listed");
        assert_eq!(listed, vec![created]);
    }

    #[tokio::test]
    async fn editing_without_a_new_credential_preserves_the_existing_secret() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let created = create_server(&services, server_input("prod-web-01"), credential_input())
            .await
            .expect("server should be created");

        let updated = update_server(
            &services,
            created.id,
            ServerInput {
                name: "prod-web-01-renamed".to_owned(),
                favorite: false,
                ..server_input("prod-web-01")
            },
            None,
        )
        .await
        .expect("server metadata should be updated");

        assert_eq!(updated.warning, None);
        assert_eq!(updated.server.name, "prod-web-01-renamed");
        assert!(!updated.server.favorite);
        assert_eq!(updated.server.secret_ref, created.secret_ref);
        let stored_ref = SecretRef::from_persisted(
            updated
                .server
                .secret_ref
                .clone()
                .expect("updated server should retain its credential reference"),
        )
        .expect("persisted reference should be valid");
        let stored = services
            .secret_store
            .get(&stored_ref)
            .await
            .expect("existing credential should remain readable");
        assert_eq!(stored.expose(), CREDENTIAL_FIXTURE);
    }

    #[tokio::test]
    async fn editing_with_a_new_credential_rotates_the_secret_reference() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let created = create_server(&services, server_input("prod-web-01"), credential_input())
            .await
            .expect("server should be created");
        let previous_ref = SecretRef::from_persisted(
            created
                .secret_ref
                .clone()
                .expect("created server should have a credential reference"),
        )
        .expect("persisted reference should be valid");

        let updated = update_server(
            &services,
            created.id,
            server_input("prod-web-01"),
            Some(ServerCredentialInput {
                credential: ROTATED_CREDENTIAL_FIXTURE.to_owned(),
            }),
        )
        .await
        .expect("credential should be rotated");

        assert_eq!(updated.warning, None);
        assert_ne!(updated.server.secret_ref, created.secret_ref);
        let rotated_ref = SecretRef::from_persisted(
            updated
                .server
                .secret_ref
                .clone()
                .expect("rotated server should have a credential reference"),
        )
        .expect("rotated reference should be valid");
        assert_eq!(
            services
                .secret_store
                .get(&rotated_ref)
                .await
                .expect("rotated credential should be readable")
                .expose(),
            ROTATED_CREDENTIAL_FIXTURE
        );
        assert_eq!(
            services
                .secret_store
                .get(&previous_ref)
                .await
                .unwrap_err()
                .code(),
            CoreErrorCode::SecretUnavailable
        );
    }

    #[tokio::test]
    async fn deleting_a_server_also_removes_its_credential() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let created = create_server(&services, server_input("retired"), credential_input())
            .await
            .expect("server should be created");
        let secret_ref = SecretRef::from_persisted(
            created
                .secret_ref
                .clone()
                .expect("created server should have a credential reference"),
        )
        .expect("persisted reference should be valid");

        let outcome = delete_server(&services, created.id)
            .await
            .expect("server should be deleted");
        assert_eq!(outcome.warning, None);

        assert!(
            list_servers(&services)
                .await
                .expect("servers should be listed")
                .is_empty()
        );
        assert_eq!(
            services
                .secret_store
                .get(&secret_ref)
                .await
                .unwrap_err()
                .code(),
            CoreErrorCode::SecretUnavailable
        );
    }

    #[tokio::test]
    async fn failed_credential_cleanup_reports_a_warning_after_the_database_delete() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, FailingDeleteStore::default());
        let created = create_server(&services, server_input("retired"), credential_input())
            .await
            .expect("server should be created");
        let secret_ref = SecretRef::from_persisted(
            created
                .secret_ref
                .clone()
                .expect("created server should have a credential reference"),
        )
        .expect("persisted reference should be valid");

        let outcome = delete_server(&services, created.id)
            .await
            .expect("the database is authoritative and the row must be deleted");

        assert!(outcome.warning.is_some());
        assert!(
            list_servers(&services)
                .await
                .expect("servers should be listed")
                .is_empty()
        );
        assert!(services.secret_store.get(&secret_ref).await.is_ok());
    }

    #[tokio::test]
    async fn database_delete_failure_leaves_the_credential_untouched() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let created = create_server(&services, server_input("retired"), credential_input())
            .await
            .expect("server should be created");
        let secret_ref = SecretRef::from_persisted(
            created
                .secret_ref
                .clone()
                .expect("created server should have a credential reference"),
        )
        .expect("persisted reference should be valid");
        sqlx::query("CREATE TRIGGER reject_server_delete BEFORE DELETE ON servers BEGIN SELECT RAISE(ABORT, 'blocked'); END")
            .execute(services.database.pool())
            .await
            .expect("delete trigger should be installed");

        let error = delete_server(&services, created.id)
            .await
            .expect_err("a database delete failure must fail the command");

        assert_eq!(error.code(), CoreErrorCode::Internal);
        assert_eq!(
            list_servers(&services)
                .await
                .expect("server should remain after a failed database delete"),
            vec![created]
        );
        assert!(services.secret_store.get(&secret_ref).await.is_ok());
    }

    #[tokio::test]
    async fn credential_rotation_warns_when_the_old_secret_cannot_be_deleted() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, FailingDeleteStore::default());
        let created = create_server(&services, server_input("prod-web-01"), credential_input())
            .await
            .expect("server should be created");

        let updated = update_server(
            &services,
            created.id,
            server_input("prod-web-01"),
            Some(ServerCredentialInput {
                credential: ROTATED_CREDENTIAL_FIXTURE.to_owned(),
            }),
        )
        .await
        .expect("the database update must still succeed");

        assert!(updated.warning.is_some());
        assert_ne!(updated.server.secret_ref, created.secret_ref);
        assert_eq!(
            list_servers(&services)
                .await
                .expect("servers should be listed"),
            vec![updated.server]
        );

        let replaced = set_server_credential(
            &services,
            created.id,
            ServerCredentialInput {
                credential: CREDENTIAL_FIXTURE.to_owned(),
            },
        )
        .await
        .expect("setting a credential must still succeed");
        assert!(replaced.warning.is_some());
    }

    #[tokio::test]
    async fn setting_a_credential_replaces_only_the_secret_reference() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let created = create_server(&services, server_input("prod-web-01"), credential_input())
            .await
            .expect("server should be created");
        let previous_ref = SecretRef::from_persisted(
            created
                .secret_ref
                .clone()
                .expect("created server should have a credential reference"),
        )
        .expect("persisted reference should be valid");

        let updated = set_server_credential(
            &services,
            created.id,
            ServerCredentialInput {
                credential: ROTATED_CREDENTIAL_FIXTURE.to_owned(),
            },
        )
        .await
        .expect("credential should be replaced");

        assert_eq!(updated.warning, None);
        assert_eq!(updated.server.id, created.id);
        assert_eq!(updated.server.name, created.name);
        assert_eq!(updated.server.created_at, created.created_at);
        assert_ne!(updated.server.secret_ref, created.secret_ref);
        assert_eq!(
            services
                .secret_store
                .get(&previous_ref)
                .await
                .unwrap_err()
                .code(),
            CoreErrorCode::SecretUnavailable
        );
    }

    #[tokio::test]
    async fn imported_pending_server_can_be_edited_then_gain_a_credential() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let pending = opspilot_persistence::ServerRepository::new(services.database.clone())
            .create(
                &DomainServerInput::try_new(
                    "imported",
                    "imported.example.com",
                    22,
                    "deploy",
                    AuthType::Key,
                    None,
                    None,
                    false,
                )
                .expect("pending input should be valid"),
                1_700_000_000,
            )
            .await
            .expect("pending server should be created");

        let edited = update_server(
            &services,
            pending.id,
            ServerInput {
                name: "imported-renamed".to_owned(),
                ..server_input("imported")
            },
            None,
        )
        .await
        .expect("pending server metadata should be editable");
        assert_eq!(edited.server.name, "imported-renamed");
        assert_eq!(edited.server.secret_ref, None);

        let configured = set_server_credential(
            &services,
            pending.id,
            ServerCredentialInput {
                credential: CREDENTIAL_FIXTURE.to_owned(),
            },
        )
        .await
        .expect("pending server should accept a credential");
        assert!(configured.server.secret_ref.is_some());

        delete_server(&services, pending.id)
            .await
            .expect("configured imported server should be deletable");
        assert!(
            list_servers(&services)
                .await
                .expect("servers should be listed")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn deleting_a_pending_server_does_not_touch_the_secret_store() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, FailingDeleteStore::default());
        let pending = opspilot_persistence::ServerRepository::new(services.database.clone())
            .create(
                &DomainServerInput::try_new(
                    "imported",
                    "imported.example.com",
                    22,
                    "deploy",
                    AuthType::Key,
                    None,
                    None,
                    false,
                )
                .expect("pending input should be valid"),
                1_700_000_000,
            )
            .await
            .expect("pending server should be created");

        delete_server(&services, pending.id)
            .await
            .expect("pending server should be deleted without credential cleanup");
        assert!(
            list_servers(&services)
                .await
                .expect("servers should be listed")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn groups_are_created_in_manual_order_and_keep_server_membership() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let production = create_group(
            &services,
            GroupInput {
                name: "生产".to_owned(),
                sort_order: 20,
            },
        )
        .await
        .expect("production group should be created");
        let testing = create_group(
            &services,
            GroupInput {
                name: "测试".to_owned(),
                sort_order: 10,
            },
        )
        .await
        .expect("testing group should be created");
        let mut input = server_input("prod-web-01");
        input.group_id = Some(production.id);
        let server = create_server(&services, input, credential_input())
            .await
            .expect("grouped server should be created");

        assert_eq!(
            list_groups(&services)
                .await
                .expect("groups should be listed"),
            vec![testing, production.clone()]
        );
        assert_eq!(server.group_id, Some(production.id));
    }

    #[tokio::test]
    async fn groups_can_be_renamed_and_reordered() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let group = create_group(
            &services,
            GroupInput {
                name: "生产".to_owned(),
                sort_order: 20,
            },
        )
        .await
        .expect("group should be created");

        let updated = update_group(
            &services,
            group.id,
            GroupInput {
                name: "核心生产".to_owned(),
                sort_order: 5,
            },
        )
        .await
        .expect("group should be updated");

        assert_eq!(updated.id, group.id);
        assert_eq!(updated.name, "核心生产");
        assert_eq!(updated.sort_order, 5);
        assert_eq!(
            list_groups(&services)
                .await
                .expect("groups should be listed"),
            vec![updated]
        );
    }

    #[tokio::test]
    async fn deleting_a_group_keeps_its_servers_ungrouped() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let group = create_group(
            &services,
            GroupInput {
                name: "生产".to_owned(),
                sort_order: 20,
            },
        )
        .await
        .expect("group should be created");
        let mut input = server_input("prod-web-01");
        input.group_id = Some(group.id);
        let server = create_server(&services, input, credential_input())
            .await
            .expect("grouped server should be created");
        let secret_ref = SecretRef::from_persisted(
            server
                .secret_ref
                .clone()
                .expect("grouped server should have a credential reference"),
        )
        .expect("persisted reference should be valid");

        delete_group(&services, group.id)
            .await
            .expect("group should be deleted");

        let remaining = list_servers(&services)
            .await
            .expect("servers should be listed");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].group_id, None);
        assert!(
            list_groups(&services)
                .await
                .expect("groups should be listed")
                .is_empty()
        );
        assert!(services.secret_store.get(&secret_ref).await.is_ok());
    }

    #[tokio::test]
    async fn changing_auth_type_without_a_credential_fails_closed() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let created = create_server(&services, server_input("prod-web-01"), credential_input())
            .await
            .expect("server should be created");
        let original_ref = SecretRef::from_persisted(
            created
                .secret_ref
                .clone()
                .expect("created server should have a credential reference"),
        )
        .expect("persisted reference should be valid");
        let mut changed = server_input("prod-web-01");
        changed.auth_type = AuthType::Key;

        let error = update_server(&services, created.id, changed, None)
            .await
            .expect_err("auth changes without a replacement credential must fail");

        assert_eq!(error.code(), CoreErrorCode::Validation);
        assert!(error.message().contains("必须提供新凭据"));
        assert_eq!(
            list_servers(&services)
                .await
                .expect("servers should be listed"),
            vec![created]
        );
        assert!(services.secret_store.get(&original_ref).await.is_ok());
    }

    #[tokio::test]
    async fn duplicate_server_identity_returns_an_actionable_conflict() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        let created = create_server(&services, server_input("prod-web-01"), credential_input())
            .await
            .expect("server should be created");

        let error = create_server(&services, server_input("prod-web-copy"), credential_input())
            .await
            .expect_err("duplicate host, port, and user must be rejected");

        assert_eq!(error.code(), CoreErrorCode::Conflict);
        assert!(error.message().contains("主机、端口和用户名"));
        assert_eq!(
            list_servers(&services)
                .await
                .expect("servers should be listed"),
            vec![created]
        );
    }

    #[tokio::test]
    async fn duplicate_group_name_returns_an_actionable_conflict() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());
        create_group(
            &services,
            GroupInput {
                name: "生产".to_owned(),
                sort_order: 1,
            },
        )
        .await
        .expect("initial group should be created");

        let error = create_group(
            &services,
            GroupInput {
                name: "生产".to_owned(),
                sort_order: 2,
            },
        )
        .await
        .expect_err("duplicate group names must be rejected");

        assert_eq!(error.code(), CoreErrorCode::Conflict);
        assert!(error.message().contains("分组名称"));
    }

    #[tokio::test]
    async fn pending_server_can_be_created_without_credential_and_change_auth_type() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());

        let created = create_server_without_credential(&services, server_input("pending-cli"))
            .await
            .expect("pending server should be created");
        assert_eq!(created.secret_ref, None);
        assert_eq!(created.auth_type, AuthType::Password);

        let mut changed = server_input("pending-cli");
        changed.auth_type = AuthType::Key;
        let updated = update_server(&services, created.id, changed, None)
            .await
            .expect("auth_type change should succeed while credential is pending");
        assert_eq!(updated.server.auth_type, AuthType::Key);
        assert_eq!(updated.server.secret_ref, None);
    }

    #[tokio::test]
    async fn invalid_private_key_is_rejected_without_replacing_existing_credential() {
        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let flattened_key = "-----BEGIN OPENSSH PRIVATE KEY----- b3BlbnNzaC1rZXktdjEAAAAABG5vbmU= -----END OPENSSH PRIVATE KEY-----";

        // create_server rejects malformed key before writing to secret store or SQLite.
        let mut key_input = server_input("key-server");
        key_input.auth_type = AuthType::Key;
        let create_err = create_server(
            &services,
            key_input.clone(),
            ServerCredentialInput {
                credential: flattened_key.to_owned(),
            },
        )
        .await
        .expect_err("flattened single-line key must be rejected");
        assert_eq!(create_err.code(), CoreErrorCode::Validation);
        assert!(list_servers(&services).await.unwrap().is_empty());

        // Seed an existing key server with a persisted secret ref.
        let original_ref = services
            .secret_store
            .put(
                SecretKind::PrivateKey,
                opspilot_domain::Id::new(),
                SecretValue::new("original-key-fixture"),
            )
            .await
            .unwrap();
        let existing = opspilot_persistence::ServerRepository::new(services.database.clone())
            .create(
                &DomainServerInput::try_new(
                    "key-server",
                    "key.example.com",
                    22,
                    "deploy",
                    AuthType::Key,
                    Some(original_ref.as_str()),
                    None,
                    false,
                )
                .unwrap(),
                1_700_000_000,
            )
            .await
            .unwrap();

        let update_err = update_server(
            &services,
            existing.id,
            ServerInput {
                host: "key.example.com".to_owned(),
                ..key_input
            },
            Some(ServerCredentialInput {
                credential: flattened_key.to_owned(),
            }),
        )
        .await
        .expect_err("update_server must reject malformed private key");
        assert_eq!(update_err.code(), CoreErrorCode::Validation);

        let set_err = set_server_credential(
            &services,
            existing.id,
            ServerCredentialInput {
                credential: flattened_key.to_owned(),
            },
        )
        .await
        .expect_err("set_server_credential must reject malformed private key");
        assert_eq!(set_err.code(), CoreErrorCode::Validation);

        assert_eq!(
            services
                .secret_store
                .get(&original_ref)
                .await
                .unwrap()
                .expose(),
            "original-key-fixture"
        );
        let reloaded = opspilot_persistence::ServerRepository::new(services.database.clone())
            .get(existing.id)
            .await
            .unwrap();
        assert_eq!(reloaded.secret_ref.as_deref(), Some(original_ref.as_str()));
    }

    #[tokio::test]
    async fn identity_change_credential_rotation_and_delete_invalidate_active_connection() {
        use crate::ConnectionState;

        let database = Database::open(":memory:").await.unwrap();
        let services = CoreServices::new(database, MemorySecretStore::default());
        let mut events = services.subscribe_connection_events();
        let created = create_server(&services, server_input("prod-web-01"), credential_input())
            .await
            .unwrap();

        // Metadata-only rename preserves the active connection.
        let handle =
            opspilot_ssh_core::ConnectionHandle::new(created.id, opspilot_domain::Id::new());
        services.register_connection(&handle).await.unwrap();
        update_server(
            &services,
            created.id,
            ServerInput {
                name: "prod-renamed".to_owned(),
                favorite: false,
                ..server_input("prod-web-01")
            },
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            services.active_connection_for_server(created.id),
            Some(handle.clone())
        );

        // Changing host invalidates the active connection and broadcasts Closed.
        update_server(
            &services,
            created.id,
            ServerInput {
                name: "prod-renamed".to_owned(),
                host: "new-host.example.com".to_owned(),
                ..server_input("prod-web-01")
            },
            None,
        )
        .await
        .unwrap();
        assert_eq!(services.active_connection_for_server(created.id), None);
        let closed = events.recv().await.unwrap();
        assert_eq!(closed.server_id, created.id);
        assert_eq!(closed.connection_id, Some(handle.connection_id()));
        assert_eq!(closed.state, ConnectionState::Closed);

        // Rotating credential invalidates the active connection.
        let handle2 =
            opspilot_ssh_core::ConnectionHandle::new(created.id, opspilot_domain::Id::new());
        services.register_connection(&handle2).await.unwrap();
        set_server_credential(
            &services,
            created.id,
            ServerCredentialInput {
                credential: ROTATED_CREDENTIAL_FIXTURE.to_owned(),
            },
        )
        .await
        .unwrap();
        assert_eq!(services.active_connection_for_server(created.id), None);
        let closed2 = events.recv().await.unwrap();
        assert_eq!(closed2.connection_id, Some(handle2.connection_id()));
        assert_eq!(closed2.state, ConnectionState::Closed);

        // Deleting the server invalidates the active connection.
        let handle3 =
            opspilot_ssh_core::ConnectionHandle::new(created.id, opspilot_domain::Id::new());
        services.register_connection(&handle3).await.unwrap();
        delete_server(&services, created.id).await.unwrap();
        assert_eq!(services.active_connection_for_server(created.id), None);
        let closed3 = events.recv().await.unwrap();
        assert_eq!(closed3.connection_id, Some(handle3.connection_id()));
        assert_eq!(closed3.state, ConnectionState::Closed);
    }

    fn server_input(name: &str) -> ServerInput {
        ServerInput {
            name: name.to_owned(),
            host: "prod.example.com".to_owned(),
            port: 22,
            user: "deploy".to_owned(),
            auth_type: AuthType::Password,
            group_id: None,
            favorite: true,
        }
    }

    fn credential_input() -> ServerCredentialInput {
        ServerCredentialInput {
            credential: CREDENTIAL_FIXTURE.to_owned(),
        }
    }
}
