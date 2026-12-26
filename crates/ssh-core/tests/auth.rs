use opspilot_domain::CoreErrorCode;
use opspilot_domain::Id;
use opspilot_secrets::{MemorySecretStore, SecretKind, SecretStore, SecretValue};
use opspilot_ssh_core::{AuthRequest, AuthResolver, ResolvedAuth, validate_private_key_material};

#[test]
fn validate_private_key_material_accepts_valid_keys_and_rejects_corrupted_ones() {
    use russh::keys::ssh_key::{
        LineEnding, PrivateKey,
        private::{Ed25519Keypair, KeypairData},
    };

    let keypair = Ed25519Keypair::from_seed(&[7_u8; 32]);
    let private_key = PrivateKey::new(KeypairData::Ed25519(keypair), "harbor-test").unwrap();
    let openssh_pem = private_key.to_openssh(LineEnding::LF).unwrap().to_string();

    validate_private_key_material(&openssh_pem).expect("valid OpenSSH Ed25519 key must pass");

    let flattened = openssh_pem.lines().collect::<Vec<_>>().join(" ");
    let err = validate_private_key_material(&flattened)
        .expect_err("single-line space-flattened key must be rejected");
    assert_eq!(err.code(), CoreErrorCode::Validation);
    assert!(err.message().contains("完整换行"));

    for bad in [
        "",
        "   \n\t  ",
        "not-a-key",
        "-----BEGIN OPENSSH PRIVATE KEY-----\ngarbage\n-----END OPENSSH PRIVATE KEY-----\n",
    ] {
        assert_eq!(
            validate_private_key_material(bad).unwrap_err().code(),
            CoreErrorCode::Validation,
            "expected validation error for {bad:?}"
        );
    }

    let encrypted_pkcs8 = "-----BEGIN ENCRYPTED PRIVATE KEY-----\nMIIFDjBABgkqhkiG9w0BBQ0wMzAbBgkqhkiG9w0BBQwwDgQI\nYWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXo=\n-----END ENCRYPTED PRIVATE KEY-----\n";
    validate_private_key_material(encrypted_pkcs8)
        .expect("multi-line encrypted PKCS#8 block should pass format validation");
}

#[tokio::test]
async fn resolves_password_only_inside_the_rust_secret_boundary() {
    let store = MemorySecretStore::default();
    let secret_ref = store
        .put(
            SecretKind::Password,
            Id::new(),
            SecretValue::new("fixture-password-never-log"),
        )
        .await
        .expect("password fixture should be stored");
    let resolver = AuthResolver::new(&store);

    let resolved = resolver
        .resolve(AuthRequest::Password { secret_ref })
        .await
        .expect("password should resolve");

    match &resolved {
        ResolvedAuth::Password(value) => assert_eq!(value.expose(), "fixture-password-never-log"),
        other => panic!("expected password auth, got {other:?}"),
    }
    assert!(!format!("{resolved:?}").contains("fixture-password-never-log"));
}

#[tokio::test]
async fn private_key_material_is_read_from_the_secret_store_without_a_temp_file() {
    let store = MemorySecretStore::default();
    let secret_ref = store
        .put(
            SecretKind::PrivateKey,
            Id::new(),
            SecretValue::new("fixture-openssh-private-key-never-log"),
        )
        .await
        .expect("private-key fixture should be stored");
    let resolver = AuthResolver::new(&store);

    let resolved = resolver
        .resolve(AuthRequest::PrivateKeyContent { secret_ref })
        .await
        .expect("private-key material should resolve");

    match &resolved {
        ResolvedAuth::PrivateKeyContent { key } => {
            assert_eq!(key.expose(), "fixture-openssh-private-key-never-log");
        }
        other => panic!("expected private-key content auth, got {other:?}"),
    }
    assert!(!format!("{resolved:?}").contains("fixture-openssh-private-key-never-log"));
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_world_writable_private_key_files_before_reading_them() {
    use std::os::unix::fs::PermissionsExt;

    let store = MemorySecretStore::default();
    let resolver = AuthResolver::new(&store);
    let file = tempfile::NamedTempFile::new().expect("private-key fixture should be created");
    std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o666))
        .expect("fixture permissions should be set");

    let error = resolver
        .resolve(AuthRequest::PrivateKey {
            path: file.path().to_path_buf(),
            passphrase_ref: None,
        })
        .await
        .expect_err("world-writable private keys must be rejected");

    assert_eq!(error.code(), CoreErrorCode::RemotePermission);
    assert!(
        !error
            .message()
            .contains(file.path().to_string_lossy().as_ref())
    );
}
