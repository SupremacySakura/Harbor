use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use harbor_ipc::{ClientError, IPC_ENDPOINT_ENV, IpcClient, IpcEndpoint};

/// Environment variable overriding the Harbor desktop executable spawned by `--launch`.
pub const DESKTOP_BIN_ENV: &str = "HARBOR_DESKTOP_BIN";

const INITIAL_BACKOFF: Duration = Duration::from_millis(50);
const MAX_BACKOFF: Duration = Duration::from_millis(500);

#[cfg(unix)]
const DESKTOP_BINARY_NAME: &str = "harbor-desktop";
#[cfg(windows)]
const DESKTOP_BINARY_NAME: &str = "harbor-desktop.exe";

/// Describes how the CLI attempted to launch Harbor desktop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LaunchStrategy {
    Binary(PathBuf),
    #[cfg(target_os = "macos")]
    MacOsOpenApp(&'static str),
}

/// Resolve the preferred desktop launch strategy.
///
/// Order:
/// 1. `HARBOR_DESKTOP_BIN` environment variable (if set and non-empty).
/// 2. Sibling `harbor-desktop` (or `harbor-desktop.exe` on Windows) next to the `harbor` binary.
/// 3. On macOS, `open -a Harbor`.
pub fn resolve_launch_strategy() -> Result<LaunchStrategy, String> {
    let env_bin = std::env::var_os(DESKTOP_BIN_ENV).map(PathBuf::from);
    let current_exe = std::env::current_exe().ok();
    resolve_launch_strategy_with(env_bin.as_deref(), current_exe.as_deref())
}

pub(crate) fn resolve_launch_strategy_with(
    env_bin: Option<&Path>,
    current_exe: Option<&Path>,
) -> Result<LaunchStrategy, String> {
    if let Some(path) = env_bin
        && !path.as_os_str().is_empty()
    {
        return Ok(LaunchStrategy::Binary(path.to_path_buf()));
    }

    if let Some(exe_dir) = current_exe.and_then(Path::parent) {
        let sibling = exe_dir.join(DESKTOP_BINARY_NAME);
        if sibling.is_file() {
            return Ok(LaunchStrategy::Binary(sibling));
        }
    }

    #[cfg(target_os = "macos")]
    {
        Ok(LaunchStrategy::MacOsOpenApp("Harbor"))
    }

    #[cfg(not(target_os = "macos"))]
    {
        Err(format!(
            "could not locate {DESKTOP_BINARY_NAME} beside the harbor binary; set {DESKTOP_BIN_ENV} to the Harbor desktop executable"
        ))
    }
}

/// Spawn Harbor desktop in the background with detached stdio so piping `--json` never hangs.
pub fn spawn_desktop(endpoint: &IpcEndpoint, custom_endpoint: bool) -> Result<(), String> {
    let strategy = resolve_launch_strategy()?;
    let mut cmd = match &strategy {
        LaunchStrategy::Binary(path) => {
            let mut cmd = Command::new(path);
            if custom_endpoint {
                cmd.env(IPC_ENDPOINT_ENV, endpoint.display_label());
            }
            cmd
        }
        #[cfg(target_os = "macos")]
        LaunchStrategy::MacOsOpenApp(app_name) => {
            let mut cmd = Command::new("open");
            cmd.arg("-a").arg(app_name);
            cmd
        }
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    cmd.spawn().map_err(|err| match strategy {
        LaunchStrategy::Binary(path) => {
            format!(
                "failed to launch Harbor desktop at '{}': {err}",
                path.display()
            )
        }
        #[cfg(target_os = "macos")]
        LaunchStrategy::MacOsOpenApp(app_name) => {
            format!("failed to launch Harbor desktop via `open -a {app_name}`: {err}")
        }
    })?;

    Ok(())
}

/// Spawn Harbor desktop and retry connecting with exponential backoff until `timeout_ms` elapses.
pub async fn launch_and_connect(
    endpoint: &IpcEndpoint,
    custom_endpoint: bool,
    timeout_ms: u64,
) -> Result<IpcClient, ClientError> {
    if let Err(reason) = spawn_desktop(endpoint, custom_endpoint) {
        return Err(ClientError::Protocol(reason));
    }

    wait_for_server(endpoint, Duration::from_millis(timeout_ms)).await
}

pub(crate) async fn wait_for_server(
    endpoint: &IpcEndpoint,
    timeout: Duration,
) -> Result<IpcClient, ClientError> {
    let deadline = Instant::now() + timeout;
    let mut backoff = INITIAL_BACKOFF;

    loop {
        match IpcClient::connect(endpoint).await {
            Ok(client) => return Ok(client),
            Err(err @ ClientError::NotRunning { .. }) => {
                let now = Instant::now();
                if now >= deadline {
                    return Err(err);
                }
                let sleep_for = backoff.min(deadline - now);
                tokio::time::sleep(sleep_for).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::sync::Arc;

    #[cfg(unix)]
    use async_trait::async_trait;
    #[cfg(unix)]
    use harbor_ipc::{CliControlGate, ControlCommand, IpcError, IpcHandler, IpcServer};
    use tempfile::TempDir;

    #[cfg(unix)]
    struct PingHandler;

    #[cfg(unix)]
    #[async_trait]
    impl IpcHandler for PingHandler {
        async fn handle(&self, _command: ControlCommand) -> Result<serde_json::Value, IpcError> {
            Ok(serde_json::json!({ "pong": true }))
        }
    }

    #[test]
    fn resolve_launch_strategy_prefers_env_override() {
        let dir = TempDir::new().unwrap();
        let fake_exe = dir.path().join("harbor");
        let sibling = dir.path().join(DESKTOP_BINARY_NAME);
        std::fs::write(&sibling, b"").unwrap();
        let env_override = Path::new("/custom/path/to/harbor-desktop");

        let strategy = resolve_launch_strategy_with(Some(env_override), Some(&fake_exe)).unwrap();
        assert_eq!(strategy, LaunchStrategy::Binary(env_override.to_path_buf()));
    }

    #[test]
    fn resolve_launch_strategy_uses_sibling_binary() {
        let dir = TempDir::new().unwrap();
        let fake_exe = dir.path().join("harbor");
        let sibling = dir.path().join(DESKTOP_BINARY_NAME);
        std::fs::write(&sibling, b"").unwrap();

        let strategy = resolve_launch_strategy_with(None, Some(&fake_exe)).unwrap();
        assert_eq!(strategy, LaunchStrategy::Binary(sibling));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn resolve_launch_strategy_falls_back_to_macos_open() {
        let dir = TempDir::new().unwrap();
        let fake_exe = dir.path().join("harbor");
        let strategy = resolve_launch_strategy_with(None, Some(&fake_exe)).unwrap();
        assert_eq!(strategy, LaunchStrategy::MacOsOpenApp("Harbor"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wait_for_server_connects_after_delayed_startup() {
        let dir = TempDir::new().unwrap();
        let sock_path = dir.path().join("delayed.sock");
        let endpoint = IpcEndpoint::unix_socket(&sock_path);
        let server_endpoint = endpoint.clone();

        let server_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            IpcServer::bind(
                server_endpoint,
                CliControlGate::new(true),
                Arc::new(PingHandler),
            )
            .await
            .unwrap()
        });

        let mut client = wait_for_server(&endpoint, Duration::from_secs(3))
            .await
            .expect("should connect once delayed server starts");
        let res = client.request(ControlCommand::Status).await.unwrap();
        assert_eq!(res, serde_json::json!({ "pong": true }));

        let server = server_task.await.unwrap();
        server.shutdown().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wait_for_server_times_out_with_not_running() {
        let dir = TempDir::new().unwrap();
        let endpoint = IpcEndpoint::unix_socket(dir.path().join("missing.sock"));
        let err = match wait_for_server(&endpoint, Duration::from_millis(120)).await {
            Ok(_) => panic!("expected timeout NotRunning error"),
            Err(err) => err,
        };
        assert!(matches!(err, ClientError::NotRunning { .. }));
    }
}
