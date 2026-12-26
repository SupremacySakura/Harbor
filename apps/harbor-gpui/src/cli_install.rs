use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::atomic::{AtomicU64, Ordering};

use opspilot_domain::{CoreError, CoreErrorCode};

#[cfg(unix)]
static TEMP_SYMLINK_SEQ: AtomicU64 = AtomicU64::new(0);

/// Result of attempting to expose the sibling `harbor` CLI binary on `PATH`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CliInstallOutcome {
    pub installed: bool,
    pub source_path: Option<PathBuf>,
    pub target_path: Option<PathBuf>,
    pub message: String,
}

/// Locates the sibling `harbor` CLI binary next to the current desktop executable.
pub fn locate_sibling_cli() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    locate_sibling_cli_in(dir)
}

/// Locates the `harbor` CLI binary inside `dir`.
pub fn locate_sibling_cli_in(dir: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "harbor.exe"
    } else {
        "harbor"
    };
    let candidate = dir.join(name);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// Installs the sibling `harbor` CLI binary into `~/.local/bin/harbor` on Unix,
/// or reports exact instructions on Windows.
pub fn install_cli_to_path() -> CliInstallOutcome {
    let Some(source) = locate_sibling_cli() else {
        return CliInstallOutcome {
            installed: false,
            source_path: None,
            target_path: None,
            message: "未在应用目录找到 harbor CLI 可执行文件，请先执行 cargo build -p harbor-cli"
                .to_owned(),
        };
    };

    #[cfg(unix)]
    {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return CliInstallOutcome {
                installed: false,
                source_path: Some(source),
                target_path: None,
                message: "无法解析 HOME 目录，无法安装到 ~/.local/bin/harbor".to_owned(),
            };
        };
        let target_dir = home.join(".local").join("bin");
        install_unix_cli_into(&source, &target_dir)
    }

    #[cfg(windows)]
    {
        let dir_display = source
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| source.display().to_string());
        CliInstallOutcome {
            installed: false,
            source_path: Some(source.clone()),
            target_path: Some(source),
            message: format!(
                "请将 {dir_display} 添加到 Windows 用户环境变量 PATH 中，即可直接运行 harbor"
            ),
        }
    }
}

#[cfg(unix)]
fn is_harbor_symlink_target(link_target: &Path, source: &Path) -> bool {
    if link_target == source {
        return true;
    }
    matches!(
        link_target.file_name().and_then(|name| name.to_str()),
        Some("harbor" | "harbor.exe")
    )
}

#[cfg(unix)]
fn conflict_error(target: &Path) -> CoreError {
    CoreError::new(
        CoreErrorCode::Conflict,
        format!(
            "目标路径 {} 已存在非 Harbor 文件，为防止覆盖用户文件已中止安装，请手动处理后重试",
            target.display()
        ),
        false,
    )
}

#[cfg(unix)]
fn replace_symlink_atomically(source: &Path, target: &Path) -> Result<(), CoreError> {
    use std::os::unix::fs::symlink;

    let parent = target.parent().ok_or_else(|| {
        CoreError::new(
            CoreErrorCode::Internal,
            format!("无法解析目标目录：{}", target.display()),
            false,
        )
    })?;
    let pid = std::process::id();

    let mut temp_link = None;
    for _ in 0..16 {
        let seq = TEMP_SYMLINK_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".harbor.install.{pid}.{seq}.tmp"));
        match symlink(source, &candidate) {
            Ok(()) => {
                temp_link = Some(candidate);
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(CoreError::new(
                    CoreErrorCode::Internal,
                    format!("创建临时 CLI 软链接失败：{err}"),
                    false,
                ));
            }
        }
    }

    let Some(temp_path) = temp_link else {
        return Err(CoreError::new(
            CoreErrorCode::Internal,
            "无法分配临时 CLI 软链接路径",
            false,
        ));
    };

    if let Err(err) = std::fs::rename(&temp_path, target) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(CoreError::new(
            CoreErrorCode::Internal,
            format!("原子替换 CLI 软链接失败：{err}"),
            false,
        ));
    }

    Ok(())
}

/// Installs the sibling `harbor` CLI binary into `target_dir/harbor` on Unix
/// without ever deleting or overwriting non-Harbor files or symlinks.
#[cfg(unix)]
pub fn install_unix_cli_checked(
    source: &Path,
    target_dir: &Path,
) -> Result<CliInstallOutcome, CoreError> {
    use std::os::unix::fs::symlink;

    std::fs::create_dir_all(target_dir).map_err(|err| {
        CoreError::new(
            CoreErrorCode::Internal,
            format!("创建 {} 失败：{err}", target_dir.display()),
            false,
        )
    })?;

    let target = target_dir.join("harbor");
    let method = match std::fs::symlink_metadata(&target) {
        Ok(meta) => {
            if !meta.file_type().is_symlink() {
                return Err(conflict_error(&target));
            }
            let link_target = std::fs::read_link(&target).map_err(|_| conflict_error(&target))?;
            if !is_harbor_symlink_target(&link_target, source) {
                return Err(conflict_error(&target));
            }
            replace_symlink_atomically(source, &target)?;
            "已原子更新软链接"
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => match symlink(source, &target) {
            Ok(()) => "已创建软链接",
            Err(link_err) if link_err.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(conflict_error(&target));
            }
            Err(link_err) => {
                return Err(CoreError::new(
                    CoreErrorCode::Internal,
                    format!("安装 harbor CLI 失败：{link_err}"),
                    false,
                ));
            }
        },
        Err(err) => {
            return Err(CoreError::new(
                CoreErrorCode::Internal,
                format!("检查目标路径 {} 失败：{err}", target.display()),
                false,
            ));
        }
    };

    let on_path = path_contains_dir(target_dir);
    let suffix = if on_path {
        ""
    } else {
        "（提示：请将 ~/.local/bin 加入 PATH）"
    };

    Ok(CliInstallOutcome {
        installed: true,
        source_path: Some(source.to_path_buf()),
        target_path: Some(target.clone()),
        message: format!("{method}：{}{suffix}", target.display()),
    })
}

#[cfg(unix)]
pub fn install_unix_cli_into(source: &Path, target_dir: &Path) -> CliInstallOutcome {
    match install_unix_cli_checked(source, target_dir) {
        Ok(outcome) => outcome,
        Err(err) => CliInstallOutcome {
            installed: false,
            source_path: Some(source.to_path_buf()),
            target_path: Some(target_dir.join("harbor")),
            message: err.message().to_owned(),
        },
    }
}

pub fn path_contains_dir(dir: &Path) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|entry| entry == dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_sibling_cli_finds_binary_in_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(locate_sibling_cli_in(dir.path()).is_none());

        let name = if cfg!(windows) {
            "harbor.exe"
        } else {
            "harbor"
        };
        let binary = dir.path().join(name);
        std::fs::write(&binary, b"#!/bin/sh\necho harbor\n").unwrap();
        assert_eq!(locate_sibling_cli_in(dir.path()), Some(binary));
    }

    #[cfg(unix)]
    #[test]
    fn install_unix_cli_creates_and_replaces_symlink() {
        let src_dir_a = tempfile::tempdir().unwrap();
        let src_dir_b = tempfile::tempdir().unwrap();
        let target_dir = tempfile::tempdir().unwrap();
        let source_a = src_dir_a.path().join("harbor");
        let source_b = src_dir_b.path().join("harbor");
        std::fs::write(&source_a, b"#!/bin/sh\necho a\n").unwrap();
        std::fs::write(&source_b, b"#!/bin/sh\necho b\n").unwrap();

        let first = install_unix_cli_checked(&source_a, target_dir.path()).unwrap();
        assert!(first.installed);
        let target = target_dir.path().join("harbor");
        assert!(target.exists());
        assert_eq!(std::fs::read_link(&target).unwrap(), source_a);

        // Installing again with a new Harbor path atomically replaces the existing Harbor symlink.
        let second = install_unix_cli_checked(&source_b, target_dir.path()).unwrap();
        assert!(second.installed);
        assert_eq!(std::fs::read_link(&target).unwrap(), source_b);
    }

    #[cfg(unix)]
    #[test]
    fn install_unix_cli_refuses_to_overwrite_regular_file() {
        let src_dir = tempfile::tempdir().unwrap();
        let target_dir = tempfile::tempdir().unwrap();
        let source = src_dir.path().join("harbor");
        std::fs::write(&source, b"#!/bin/sh\necho harbor\n").unwrap();

        let target = target_dir.path().join("harbor");
        let original = b"user custom script - do not delete\n";
        std::fs::write(&target, original).unwrap();

        let err = install_unix_cli_checked(&source, target_dir.path()).unwrap_err();
        assert_eq!(err.code(), CoreErrorCode::Conflict);
        assert_eq!(std::fs::read(&target).unwrap(), original);
        assert!(
            !std::fs::symlink_metadata(&target)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[cfg(unix)]
    #[test]
    fn install_unix_cli_refuses_to_overwrite_non_harbor_symlink() {
        use std::os::unix::fs::symlink;

        let src_dir = tempfile::tempdir().unwrap();
        let target_dir = tempfile::tempdir().unwrap();
        let source = src_dir.path().join("harbor");
        std::fs::write(&source, b"#!/bin/sh\necho harbor\n").unwrap();

        let foreign = Path::new("/usr/bin/other-tool");
        let target = target_dir.path().join("harbor");
        symlink(foreign, &target).unwrap();

        let err = install_unix_cli_checked(&source, target_dir.path()).unwrap_err();
        assert_eq!(err.code(), CoreErrorCode::Conflict);
        assert_eq!(std::fs::read_link(&target).unwrap(), foreign);
    }
}
