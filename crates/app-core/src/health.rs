use opspilot_secrets::{SecretStore, SecretStoreReadiness};
use serde::Serialize;

use crate::CoreServices;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreHealth {
    pub version: &'static str,
    pub database_ready: bool,
    pub secret_store_ready: bool,
}

impl<S> CoreServices<S>
where
    S: SecretStore + SecretStoreReadiness + Send + Sync + 'static,
{
    pub async fn core_health(&self) -> CoreHealth {
        read_core_health(self).await
    }
}

pub async fn read_core_health<S>(services: &CoreServices<S>) -> CoreHealth
where
    S: SecretStoreReadiness,
{
    let database_ready = sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(services.database.pool())
        .await
        .is_ok();
    let secret_store_ready = services.secret_store.probe_readiness().await.is_ok();

    CoreHealth {
        version: env!("CARGO_PKG_VERSION"),
        database_ready,
        secret_store_ready,
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use opspilot_domain::{CoreError, CoreErrorCode, Id};
    use opspilot_persistence::Database;
    use opspilot_secrets::{
        MemorySecretStore, SecretKind, SecretRef, SecretStore, SecretStoreReadiness, SecretValue,
    };

    use super::{CoreServices, read_core_health};

    #[derive(Debug)]
    struct UnavailableSecretStore;

    #[async_trait]
    impl SecretStore for UnavailableSecretStore {
        async fn put(
            &self,
            _kind: SecretKind,
            _owner_id: Id,
            _value: SecretValue,
        ) -> Result<SecretRef, CoreError> {
            Err(unavailable())
        }

        async fn get(&self, _secret_ref: &SecretRef) -> Result<SecretValue, CoreError> {
            Err(unavailable())
        }

        async fn delete(&self, _secret_ref: &SecretRef) -> Result<(), CoreError> {
            Err(unavailable())
        }
    }

    impl SecretStoreReadiness for UnavailableSecretStore {
        async fn probe_readiness(&self) -> Result<(), CoreError> {
            Err(unavailable())
        }
    }

    fn unavailable() -> CoreError {
        CoreError::new(
            CoreErrorCode::SecretUnavailable,
            "credential store unavailable",
            false,
        )
    }

    #[tokio::test]
    async fn reports_explicit_database_and_secret_store_readiness() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, MemorySecretStore::default());

        let health = read_core_health(&services).await;

        assert_eq!(health.version, env!("CARGO_PKG_VERSION"));
        assert!(health.database_ready);
        assert!(health.secret_store_ready);
    }

    #[tokio::test]
    async fn reports_an_unavailable_secret_store_as_not_ready() {
        let database = Database::open(":memory:")
            .await
            .expect("in-memory database should open");
        let services = CoreServices::new(database, UnavailableSecretStore);

        let health = services.core_health().await;

        assert!(!health.secret_store_ready);
    }
}
