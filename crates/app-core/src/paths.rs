use std::{
    fs,
    path::{Path, PathBuf},
};

use directories::{BaseDirs, ProjectDirs};
use opspilot_domain::{CoreError, CoreErrorCode};

/// Bundle identifier shared with the Tauri shell for data directory compatibility.
pub const APP_IDENTIFIER: &str = "com.harbor.desktop";
pub const DATABASE_FILENAME: &str = "harbor.sqlite3";
pub const IPC_SOCKET_FILENAME: &str = "harbor.sock";

/// Resolved filesystem paths for Harbor's local state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppPaths {
    data_dir: PathBuf,
}

impl AppPaths {
    /// Resolves Harbor's app data directory matching `com.harbor.desktop`:
    /// - macOS: `~/Library/Application Support/com.harbor.desktop`
    /// - Windows: `%APPDATA%\com.harbor.desktop`
    /// - Linux: `$XDG_DATA_HOME/com.harbor.desktop` or `~/.local/share/com.harbor.desktop`
    pub fn resolve() -> Result<Self, CoreError> {
        let base_data_dir = BaseDirs::new().map(|dirs| dirs.data_dir().to_path_buf());
        #[cfg(windows)]
        let base_data_dir = base_data_dir.or_else(|| {
            std::env::var_os("APPDATA")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        });
        let project_data_dir =
            ProjectDirs::from("com", "harbor", "desktop").map(|dirs| dirs.data_dir().to_path_buf());
        resolve_with(base_data_dir, project_data_dir)
    }

    pub fn from_data_dir(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join(DATABASE_FILENAME)
    }

    pub fn ipc_socket_path(&self) -> PathBuf {
        self.data_dir.join(IPC_SOCKET_FILENAME)
    }

    pub fn ensure_data_dir(&self) -> Result<(), CoreError> {
        fs::create_dir_all(&self.data_dir).map_err(|error| {
            CoreError::new(
                CoreErrorCode::Internal,
                format!("无法创建 Harbor 数据目录: {error}"),
                false,
            )
        })
    }
}

fn resolve_with(
    base_data_dir: Option<PathBuf>,
    project_data_dir: Option<PathBuf>,
) -> Result<AppPaths, CoreError> {
    let data_dir = base_data_dir
        .map(|dir| dir.join(APP_IDENTIFIER))
        .or(project_data_dir)
        .ok_or_else(|| {
            CoreError::new(
                CoreErrorCode::Internal,
                "无法确定 Harbor 应用数据目录",
                false,
            )
        })?;
    Ok(AppPaths::from_data_dir(data_dir))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use opspilot_domain::CoreErrorCode;

    use super::{APP_IDENTIFIER, AppPaths, DATABASE_FILENAME, IPC_SOCKET_FILENAME, resolve_with};

    #[test]
    fn derives_database_and_socket_paths_inside_data_dir() {
        let dir = PathBuf::from("/tmp/harbor-test-data");
        let paths = AppPaths::from_data_dir(dir.clone());

        assert_eq!(paths.data_dir(), dir.as_path());
        assert_eq!(paths.database_path(), dir.join(DATABASE_FILENAME));
        assert_eq!(paths.ipc_socket_path(), dir.join(IPC_SOCKET_FILENAME));
        assert_eq!(
            paths.database_path().file_name().and_then(|v| v.to_str()),
            Some("harbor.sqlite3")
        );
        assert_eq!(
            paths.ipc_socket_path().file_name().and_then(|v| v.to_str()),
            Some("harbor.sock")
        );
    }

    #[test]
    fn resolve_prefers_base_data_dir_with_bundle_identifier() {
        let paths = resolve_with(
            Some(PathBuf::from("/custom/data")),
            Some(PathBuf::from("/fallback/project")),
        )
        .expect("base data dir should resolve");

        assert_eq!(
            paths.data_dir(),
            PathBuf::from("/custom/data").join(APP_IDENTIFIER)
        );
    }

    #[test]
    fn resolve_falls_back_to_project_dirs_and_errors_when_unavailable() {
        let paths = resolve_with(None, Some(PathBuf::from("/fallback/com.harbor.desktop")))
            .expect("project fallback should resolve");
        assert_eq!(
            paths.data_dir(),
            PathBuf::from("/fallback/com.harbor.desktop")
        );

        let error = resolve_with(None, None).expect_err("missing dirs must fail explicitly");
        assert_eq!(error.code(), CoreErrorCode::Internal);
    }

    #[test]
    fn resolve_uses_platform_app_identifier_directory() {
        let paths = AppPaths::resolve().expect("current environment should resolve app paths");
        assert_eq!(
            paths.data_dir().file_name().and_then(|v| v.to_str()),
            Some(APP_IDENTIFIER)
        );
        #[cfg(target_os = "macos")]
        assert!(
            paths
                .data_dir()
                .ends_with("Library/Application Support/com.harbor.desktop"),
            "unexpected macOS data dir: {}",
            paths.data_dir().display()
        );
    }

    #[test]
    fn ensure_data_dir_creates_missing_directories() {
        let temp = tempfile::tempdir().expect("tempdir should open");
        let nested = temp.path().join("nested").join(APP_IDENTIFIER);
        let paths = AppPaths::from_data_dir(nested.clone());

        assert!(!nested.exists());
        paths
            .ensure_data_dir()
            .expect("ensure_data_dir should succeed");
        assert!(nested.is_dir());
    }
}
