use std::{fmt, path::PathBuf};

use opspilot_domain::{CoreError, CoreErrorCode};
use opspilot_secrets::{SecretRef, SecretStore, SecretValue};

#[derive(Clone, Debug)]
pub enum AuthRequest {
    Password {
        secret_ref: SecretRef,
    },
    PrivateKey {
        path: PathBuf,
        passphrase_ref: Option<SecretRef>,
    },
    PrivateKeyContent {
        secret_ref: SecretRef,
    },
    SshAgent,
    Certificate {
        certificate_path: PathBuf,
        private_key_path: PathBuf,
        passphrase_ref: Option<SecretRef>,
        expected_principal: String,
    },
}

pub enum ResolvedAuth {
    Password(SecretValue),
    PrivateKey {
        path: PathBuf,
        passphrase: Option<SecretValue>,
    },
    PrivateKeyContent {
        key: SecretValue,
    },
    SshAgent,
    Certificate {
        certificate_path: PathBuf,
        private_key_path: PathBuf,
        passphrase: Option<SecretValue>,
        expected_principal: String,
    },
}

impl fmt::Debug for ResolvedAuth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Password(_) => "Password([REDACTED])",
            Self::PrivateKey { .. } => "PrivateKey([REDACTED])",
            Self::PrivateKeyContent { .. } => "PrivateKeyContent([REDACTED])",
            Self::SshAgent => "SshAgent",
            Self::Certificate { .. } => "Certificate([REDACTED])",
        };
        formatter.write_str(kind)
    }
}

pub struct AuthResolver<'a, S> {
    store: &'a S,
}

impl<'a, S> AuthResolver<'a, S>
where
    S: SecretStore,
{
    pub fn new(store: &'a S) -> Self {
        Self { store }
    }

    pub async fn resolve(&self, request: AuthRequest) -> Result<ResolvedAuth, CoreError> {
        match request {
            AuthRequest::Password { secret_ref } => {
                Ok(ResolvedAuth::Password(self.store.get(&secret_ref).await?))
            }
            AuthRequest::PrivateKey {
                path,
                passphrase_ref,
            } => {
                validate_private_key_path(&path)?;
                let passphrase = self.resolve_optional(passphrase_ref.as_ref()).await?;
                Ok(ResolvedAuth::PrivateKey { path, passphrase })
            }
            AuthRequest::PrivateKeyContent { secret_ref } => Ok(ResolvedAuth::PrivateKeyContent {
                key: self.store.get(&secret_ref).await?,
            }),
            AuthRequest::SshAgent => Ok(ResolvedAuth::SshAgent),
            AuthRequest::Certificate {
                certificate_path,
                private_key_path,
                passphrase_ref,
                expected_principal,
            } => {
                validate_certificate_path(&certificate_path)?;
                validate_private_key_path(&private_key_path)?;
                let expected_principal = expected_principal.trim();
                if expected_principal.is_empty() || expected_principal.chars().any(char::is_control)
                {
                    return Err(validation("certificate principal is invalid"));
                }
                let passphrase = self.resolve_optional(passphrase_ref.as_ref()).await?;
                Ok(ResolvedAuth::Certificate {
                    certificate_path,
                    private_key_path,
                    passphrase,
                    expected_principal: expected_principal.to_owned(),
                })
            }
        }
    }

    async fn resolve_optional(
        &self,
        secret_ref: Option<&SecretRef>,
    ) -> Result<Option<SecretValue>, CoreError> {
        match secret_ref {
            Some(secret_ref) => self.store.get(secret_ref).await.map(Some),
            None => Ok(None),
        }
    }
}

fn validate_certificate_path(path: &PathBuf) -> Result<(), CoreError> {
    let metadata = std::fs::metadata(path).map_err(|_| {
        CoreError::new(
            CoreErrorCode::SshAuthentication,
            "SSH certificate file is unavailable",
            false,
        )
    })?;
    if !metadata.is_file() {
        return Err(validation(
            "SSH certificate path must reference a regular file",
        ));
    }
    Ok(())
}

fn validate_private_key_path(path: &PathBuf) -> Result<(), CoreError> {
    let metadata = std::fs::metadata(path).map_err(|_| {
        CoreError::new(
            CoreErrorCode::SshAuthentication,
            "SSH private key file is unavailable",
            false,
        )
    })?;
    if !metadata.is_file() {
        return Err(validation(
            "SSH private key path must reference a regular file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        if metadata.permissions().mode() & 0o002 != 0 {
            return Err(CoreError::new(
                CoreErrorCode::RemotePermission,
                "SSH private key file must not be world-writable",
                false,
            ));
        }
    }
    Ok(())
}

/// Validates SSH private key material before storing or replacing a keyring credential.
///
/// Rejects empty/whitespace-only inputs, single-line corrupted keys (for example,
/// keys flattened by a single-line masked input), and malformed key blocks.
///
/// Passphrase-encrypted keys with valid multi-line PEM/OPENSSH/PKCS#8 block
/// structure are accepted by format validation; note that the current keyring
/// credential format still requires unencrypted keys when authenticating.
pub fn validate_private_key_material(raw: &str) -> Result<(), CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || (!trimmed.contains('\n') && !trimmed.contains('\r')) {
        return Err(invalid_private_key_error());
    }

    match russh::keys::decode_secret_key(trimmed, None) {
        Ok(_) => Ok(()),
        Err(russh::keys::Error::KeyIsEncrypted) if has_valid_pem_block(trimmed, true) => Ok(()),
        Err(_) if has_valid_encrypted_pkcs8_block(trimmed) => Ok(()),
        Err(_) => Err(invalid_private_key_error()),
    }
}

fn has_valid_encrypted_pkcs8_block(raw: &str) -> bool {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() < 3 {
        return false;
    }
    let first = lines[0];
    let last = lines[lines.len() - 1];
    if first != "-----BEGIN ENCRYPTED PRIVATE KEY-----"
        || last != "-----END ENCRYPTED PRIVATE KEY-----"
    {
        return false;
    }
    let body = &lines[1..lines.len() - 1];
    !body.is_empty() && body.iter().all(|line| is_base64_line(line))
}

fn has_valid_pem_block(raw: &str, allow_headers: bool) -> bool {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() < 3 {
        return false;
    }
    let Some(label) = lines[0]
        .strip_prefix("-----BEGIN ")
        .and_then(|rest| rest.strip_suffix("-----"))
    else {
        return false;
    };
    if label.is_empty() {
        return false;
    }
    let expected_end = format!("-----END {label}-----");
    if lines[lines.len() - 1] != expected_end {
        return false;
    }
    let mut saw_body = false;
    for line in &lines[1..lines.len() - 1] {
        if allow_headers
            && !saw_body
            && (line.starts_with("Proc-Type:") || line.starts_with("DEK-Info:"))
        {
            continue;
        }
        if !is_base64_line(line) {
            return false;
        }
        saw_body = true;
    }
    saw_body
}

fn is_base64_line(line: &str) -> bool {
    !line.is_empty()
        && line
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
}

fn invalid_private_key_error() -> CoreError {
    validation("SSH 私钥格式无效，请粘贴包含完整换行的 OpenSSH / PEM 私钥内容")
}

fn validation(message: &str) -> CoreError {
    CoreError::new(CoreErrorCode::Validation, message, false)
}
