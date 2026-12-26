use std::fmt;
#[cfg(any(unix, test))]
use std::path::{Path, PathBuf};

#[cfg(unix)]
use directories::BaseDirs;
use thiserror::Error;

/// Environment variable that overrides the default IPC endpoint path/name.
pub const IPC_ENDPOINT_ENV: &str = "HARBOR_IPC_ENDPOINT";

/// Application data subdirectory used for the default Unix socket.
pub const DEFAULT_APP_DIR: &str = "com.harbor.desktop";

/// Default Unix socket file name.
pub const DEFAULT_SOCKET_NAME: &str = "harbor.sock";

/// Errors produced when resolving or validating an [`IpcEndpoint`].
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum EndpointError {
    #[error("unable to determine the current user's data directory")]
    DataDirUnavailable,
    #[error("invalid IPC endpoint: {0}")]
    Invalid(String),
}

/// Local OS-user IPC endpoint (never TCP/network).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IpcEndpoint {
    #[cfg(unix)]
    UnixSocket(PathBuf),
    #[cfg(windows)]
    NamedPipe(String),
}

impl IpcEndpoint {
    /// Resolve the default IPC endpoint for the current OS user.
    ///
    /// Respects [`IPC_ENDPOINT_ENV`] if set to a non-empty value.
    pub fn default_for_current_user() -> Result<Self, EndpointError> {
        if let Ok(raw) = std::env::var(IPC_ENDPOINT_ENV) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Self::from_raw(trimmed);
            }
        }

        Self::default_platform_endpoint()
    }

    /// Construct an endpoint from a raw override string (e.g. from env var or CLI flag).
    pub fn from_raw(raw: &str) -> Result<Self, EndpointError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err(EndpointError::Invalid(
                "endpoint must be non-empty and must not contain NUL bytes".to_owned(),
            ));
        }

        #[cfg(unix)]
        {
            Ok(Self::UnixSocket(PathBuf::from(trimmed)))
        }

        #[cfg(windows)]
        {
            if !trimmed.starts_with(r"\\.\pipe\") || trimmed.len() <= r"\\.\pipe\".len() {
                return Err(EndpointError::Invalid(
                    r"Windows named pipe endpoint must start with \\.\pipe\".to_owned(),
                ));
            }
            Ok(Self::NamedPipe(trimmed.to_owned()))
        }
    }

    #[cfg(unix)]
    fn default_platform_endpoint() -> Result<Self, EndpointError> {
        let base_dirs = BaseDirs::new().ok_or(EndpointError::DataDirUnavailable)?;
        Ok(Self::UnixSocket(default_unix_socket_path(
            base_dirs.data_dir(),
        )))
    }

    #[cfg(windows)]
    fn default_platform_endpoint() -> Result<Self, EndpointError> {
        let username = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_owned());
        Ok(Self::NamedPipe(default_windows_pipe_name(&username)))
    }

    /// Create a Unix domain socket endpoint.
    #[cfg(unix)]
    pub fn unix_socket(path: impl Into<PathBuf>) -> Self {
        Self::UnixSocket(path.into())
    }

    /// Return the underlying Unix socket path.
    #[cfg(unix)]
    pub fn as_path(&self) -> &Path {
        match self {
            Self::UnixSocket(path) => path.as_path(),
        }
    }

    /// Create a Windows named pipe endpoint.
    #[cfg(windows)]
    pub fn named_pipe(name: impl Into<String>) -> Self {
        Self::NamedPipe(name.into())
    }

    /// Return the underlying Windows named pipe name.
    #[cfg(windows)]
    pub fn as_pipe_name(&self) -> &str {
        match self {
            Self::NamedPipe(name) => name.as_str(),
        }
    }

    /// Human-readable endpoint label suitable for status bars and diagnostics.
    pub fn display_label(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for IpcEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(unix)]
            Self::UnixSocket(path) => write!(formatter, "{}", path.display()),
            #[cfg(windows)]
            Self::NamedPipe(name) => formatter.write_str(name),
        }
    }
}

/// Build the default Unix socket path beneath the platform user data directory:
/// - macOS: `~/Library/Application Support/com.harbor.desktop/harbor.sock`
/// - Linux: `$XDG_DATA_HOME/com.harbor.desktop/harbor.sock` or `~/.local/share/com.harbor.desktop/harbor.sock`
#[cfg(any(unix, test))]
pub(crate) fn default_unix_socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join(DEFAULT_APP_DIR).join(DEFAULT_SOCKET_NAME)
}

/// Build the default Windows named pipe path scoped to the sanitized username.
#[cfg(any(windows, test))]
pub(crate) fn default_windows_pipe_name(username: &str) -> String {
    let sanitized = sanitize_pipe_component(username);
    format!(r"\\.\pipe\harbor-desktop-{sanitized}")
}

#[cfg(any(windows, test))]
fn sanitize_pipe_component(raw: &str) -> String {
    let sanitized: String = raw
        .chars()
        .take(64)
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();

    let trimmed = sanitized.trim_matches('_');
    if trimmed.is_empty() {
        "user".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_unix_socket_appends_app_dir_and_socket_name() {
        let path = default_unix_socket_path(Path::new("/Users/alice/Library/Application Support"));
        assert_eq!(
            path,
            PathBuf::from(
                "/Users/alice/Library/Application Support/com.harbor.desktop/harbor.sock"
            )
        );
    }

    #[test]
    fn default_windows_pipe_sanitizes_username() {
        assert_eq!(
            default_windows_pipe_name("Alice.Smith"),
            r"\\.\pipe\harbor-desktop-Alice_Smith"
        );
        assert_eq!(
            default_windows_pipe_name("bob@corp/dev"),
            r"\\.\pipe\harbor-desktop-bob_corp_dev"
        );
        assert_eq!(
            default_windows_pipe_name("   "),
            r"\\.\pipe\harbor-desktop-user"
        );
        assert_eq!(
            default_windows_pipe_name("user-01_ok"),
            r"\\.\pipe\harbor-desktop-user-01_ok"
        );
    }

    #[test]
    fn from_raw_rejects_empty_and_nul() {
        assert!(IpcEndpoint::from_raw("").is_err());
        assert!(IpcEndpoint::from_raw("   ").is_err());
        assert!(IpcEndpoint::from_raw("/tmp/a\0b.sock").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn display_label_matches_socket_path() {
        let ep = IpcEndpoint::unix_socket("/tmp/harbor-test.sock");
        assert_eq!(ep.display_label(), "/tmp/harbor-test.sock");
        assert_eq!(ep.as_path(), Path::new("/tmp/harbor-test.sock"));
    }
}
