use std::io::Read as _;
use std::path::{Path, PathBuf};

use opspilot_domain::{CoreError, CoreErrorCode};
use opspilot_ssh_core::{
    MAX_FILE_UPLOAD_BYTES, MAX_UPLOAD_BATCH_BYTES, MAX_UPLOAD_BATCH_FILES, RemoteRenameResult,
    RemoteUploadFile, RemoteUploadOutcome, RenameStatus, UploadBatchStatus,
};

/// Maximum accepted local SSH private key file size when importing from disk (256 KiB).
pub const MAX_PRIVATE_KEY_FILE_BYTES: u64 = 256 * 1024;

/// Formats a structured SFTP batch upload outcome into `(is_error, user_message)`.
pub fn format_upload_outcome(outcome: &RemoteUploadOutcome) -> (bool, String) {
    match outcome.status {
        UploadBatchStatus::Succeeded => {
            let mut msg = if outcome.committed.is_empty() {
                "文件上传完成".to_owned()
            } else {
                format!("文件上传完成（{} 个）", outcome.committed.len())
            };
            if let Some(warning) = outcome.warning.as_deref().map(str::trim)
                && !warning.is_empty()
            {
                msg.push_str(&format!("；警告：{warning}"));
            }
            (false, msg)
        }
        UploadBatchStatus::FailedRolledBack => {
            let detail = outcome
                .error
                .as_ref()
                .map(CoreError::message)
                .unwrap_or("未知错误");
            let mut msg = format!("上传失败（已自动回滚）：{detail}");
            if let Some(warning) = outcome.warning.as_deref().map(str::trim)
                && !warning.is_empty()
            {
                msg.push_str(&format!("；{warning}"));
            }
            (true, msg)
        }
        UploadBatchStatus::FailedWithResidue => {
            let detail = outcome
                .error
                .as_ref()
                .map(CoreError::message)
                .unwrap_or("未知错误");
            let mut msg = format!("上传失败且存在远端残留文件：{detail}");
            if !outcome.residual.is_empty() {
                msg.push_str(&format!("；残留：{}", outcome.residual.join(", ")));
            }
            if let Some(warning) = outcome.warning.as_deref().map(str::trim)
                && !warning.is_empty()
            {
                msg.push_str(&format!("；{warning}"));
            }
            (true, msg)
        }
    }
}

/// Formats a structured SFTP rename outcome into `(is_error, user_message)`.
pub fn format_rename_outcome(outcome: &RemoteRenameResult) -> (bool, String) {
    match outcome.status {
        RenameStatus::Renamed => {
            let mut msg = "已重命名".to_owned();
            if let Some(warning) = outcome.warning.as_deref().map(str::trim)
                && !warning.is_empty()
            {
                msg.push_str(&format!("；警告：{warning}"));
            }
            (false, msg)
        }
        RenameStatus::Partial => {
            let detail = outcome
                .error
                .as_ref()
                .map(CoreError::message)
                .or_else(|| outcome.warning.as_deref().filter(|w| !w.trim().is_empty()))
                .unwrap_or("请手动核对远端源路径与目标路径");
            let mut msg = format!("重命名仅部分完成，请检查远端文件状态：{detail}");
            if let Some(warning) = outcome.warning.as_deref().map(str::trim)
                && outcome.error.is_some()
                && !warning.is_empty()
            {
                msg.push_str(&format!("；{warning}"));
            }
            (true, msg)
        }
    }
}

/// Formats an SFTP rename error (distinguishing target conflicts from other failures).
pub fn format_rename_error(err: &CoreError) -> (bool, String) {
    if err.code() == CoreErrorCode::Conflict {
        (true, format!("重命名冲突：{}", err.message()))
    } else {
        (true, format!("重命名失败：{}", err.message()))
    }
}

/// Reads a batch of local files for SFTP upload using bounded streaming reads.
///
/// Enforces [`MAX_UPLOAD_BATCH_FILES`], [`MAX_FILE_UPLOAD_BYTES`], and [`MAX_UPLOAD_BATCH_BYTES`]
/// without ever reading an oversized file completely into memory.
pub fn read_upload_batch_bounded(paths: &[PathBuf]) -> Result<Vec<RemoteUploadFile>, CoreError> {
    if paths.is_empty() {
        return Err(CoreError::new(
            CoreErrorCode::Validation,
            "未选择任何要上传的文件",
            false,
        ));
    }
    if paths.len() > MAX_UPLOAD_BATCH_FILES {
        return Err(CoreError::new(
            CoreErrorCode::Validation,
            format!(
                "单批最多上传 {MAX_UPLOAD_BATCH_FILES} 个文件（当前选择了 {} 个）",
                paths.len()
            ),
            false,
        ));
    }

    let mut total_bytes: u64 = 0;
    let mut files = Vec::with_capacity(paths.len());

    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| {
                CoreError::new(
                    CoreErrorCode::Validation,
                    format!("无效的文件名：{}", path.display()),
                    false,
                )
            })?
            .to_owned();

        let file = std::fs::File::open(path).map_err(|err| {
            CoreError::new(
                CoreErrorCode::Validation,
                format!("无法打开本地文件 {name}：{err}"),
                false,
            )
        })?;
        let meta = file.metadata().map_err(|err| {
            CoreError::new(
                CoreErrorCode::Validation,
                format!("无法读取本地文件信息 {name}：{err}"),
                false,
            )
        })?;
        if !meta.is_file() {
            return Err(CoreError::new(
                CoreErrorCode::Validation,
                format!("不支持上传目录或非普通文件：{name}"),
                false,
            ));
        }

        let batch_remaining = MAX_UPLOAD_BATCH_BYTES.saturating_sub(total_bytes);
        let limit = MAX_FILE_UPLOAD_BYTES.min(batch_remaining);
        let mut buf = Vec::new();
        file.take(limit.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| {
                CoreError::new(
                    CoreErrorCode::Validation,
                    format!("读取本地文件失败 {name}：{err}"),
                    false,
                )
            })?;

        if (buf.len() as u64) > limit {
            let reason = if MAX_FILE_UPLOAD_BYTES <= batch_remaining {
                format!(
                    "单个文件 {name} 超过上传上限（{} MiB）",
                    MAX_FILE_UPLOAD_BYTES / (1024 * 1024)
                )
            } else {
                format!(
                    "所选文件总大小超过单批上传上限（{} MiB）",
                    MAX_UPLOAD_BATCH_BYTES / (1024 * 1024)
                )
            };
            return Err(CoreError::new(CoreErrorCode::Validation, reason, false));
        }

        total_bytes = total_bytes.saturating_add(buf.len() as u64);
        files.push(RemoteUploadFile { name, bytes: buf });
    }

    Ok(files)
}

/// Reads a local SSH private key file with a strict 256 KiB ceiling.
///
/// The returned contents must only be placed in memory/form state and persisted to the OS
/// credential store, never logged or written to SQLite.
pub fn read_private_key_file_bounded(path: &Path) -> Result<String, CoreError> {
    let file = std::fs::File::open(path).map_err(|err| {
        CoreError::new(
            CoreErrorCode::Validation,
            format!("无法打开私钥文件：{err}"),
            false,
        )
    })?;
    let meta = file.metadata().map_err(|err| {
        CoreError::new(
            CoreErrorCode::Validation,
            format!("无法读取私钥文件信息：{err}"),
            false,
        )
    })?;
    if !meta.is_file() {
        return Err(CoreError::new(
            CoreErrorCode::Validation,
            "请选择普通私钥文件（不能是目录）",
            false,
        ));
    }

    let mut buf = Vec::new();
    file.take(MAX_PRIVATE_KEY_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|err| {
            CoreError::new(
                CoreErrorCode::Validation,
                format!("读取私钥文件失败：{err}"),
                false,
            )
        })?;

    if (buf.len() as u64) > MAX_PRIVATE_KEY_FILE_BYTES {
        return Err(CoreError::new(
            CoreErrorCode::Validation,
            format!(
                "私钥文件超过大小上限（{} KiB）",
                MAX_PRIVATE_KEY_FILE_BYTES / 1024
            ),
            false,
        ));
    }

    String::from_utf8(buf).map_err(|_| {
        CoreError::new(
            CoreErrorCode::Validation,
            "私钥文件必须是有效的 UTF-8 文本",
            false,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn format_upload_outcome_covers_all_statuses() {
        let ok = RemoteUploadOutcome {
            status: UploadBatchStatus::Succeeded,
            committed: vec!["/tmp/a.txt".to_owned()],
            residual: Vec::new(),
            warning: None,
            error: None,
        };
        let (is_err, msg) = format_upload_outcome(&ok);
        assert!(!is_err);
        assert!(msg.contains('1'));

        let ok_warn = RemoteUploadOutcome {
            warning: Some("大文件提示".to_owned()),
            ..ok
        };
        let (is_err, msg) = format_upload_outcome(&ok_warn);
        assert!(!is_err);
        assert!(msg.contains("大文件提示"));

        let rolled_back = RemoteUploadOutcome {
            status: UploadBatchStatus::FailedRolledBack,
            committed: Vec::new(),
            residual: Vec::new(),
            warning: None,
            error: Some(CoreError::new(
                CoreErrorCode::Conflict,
                "目标文件已存在",
                false,
            )),
        };
        let (is_err, msg) = format_upload_outcome(&rolled_back);
        assert!(is_err);
        assert!(msg.contains("已自动回滚"));
        assert!(msg.contains("目标文件已存在"));

        let residue = RemoteUploadOutcome {
            status: UploadBatchStatus::FailedWithResidue,
            committed: vec!["/tmp/a.txt".to_owned()],
            residual: vec![
                "/tmp/.harbor-tmp-1".to_owned(),
                "/tmp/.harbor-tmp-2".to_owned(),
            ],
            warning: Some("请手动清理".to_owned()),
            error: Some(CoreError::new(
                CoreErrorCode::SshConnection,
                "连接中断",
                true,
            )),
        };
        let (is_err, msg) = format_upload_outcome(&residue);
        assert!(is_err);
        assert!(msg.contains("连接中断"));
        assert!(msg.contains("/tmp/.harbor-tmp-1"));
        assert!(msg.contains("/tmp/.harbor-tmp-2"));
        assert!(msg.contains("请手动清理"));
    }

    #[test]
    fn format_rename_outcome_and_conflict_error() {
        let renamed = RemoteRenameResult {
            status: RenameStatus::Renamed,
            source_path: "/tmp/a".to_owned(),
            target_path: "/tmp/b".to_owned(),
            target_created: true,
            warning: None,
            error: None,
        };
        let (is_err, msg) = format_rename_outcome(&renamed);
        assert!(!is_err);
        assert!(msg.contains("已重命名"));

        let partial = RemoteRenameResult {
            status: RenameStatus::Partial,
            source_path: "/tmp/a".to_owned(),
            target_path: "/tmp/b".to_owned(),
            target_created: true,
            warning: Some("源路径删除失败".to_owned()),
            error: Some(CoreError::new(
                CoreErrorCode::RemotePermission,
                "permission denied",
                false,
            )),
        };
        let (is_err, msg) = format_rename_outcome(&partial);
        assert!(is_err);
        assert!(msg.contains("部分完成"));
        assert!(msg.contains("permission denied"));

        let conflict = CoreError::new(CoreErrorCode::Conflict, "目标路径已存在", false);
        let (is_err, msg) = format_rename_error(&conflict);
        assert!(is_err);
        assert!(msg.contains("重命名冲突"));
        assert!(msg.contains("目标路径已存在"));
    }

    #[test]
    fn read_upload_batch_bounded_rejects_too_many_files_without_reading() {
        let paths: Vec<PathBuf> = (0..=MAX_UPLOAD_BATCH_FILES)
            .map(|i| PathBuf::from(format!("/nonexistent/harbor-test-{i}.bin")))
            .collect();
        let err = read_upload_batch_bounded(&paths).unwrap_err();
        assert_eq!(err.code(), CoreErrorCode::Validation);
        assert!(err.message().contains(&MAX_UPLOAD_BATCH_FILES.to_string()));
    }

    #[test]
    fn read_upload_batch_bounded_rejects_oversized_single_file() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("huge.bin");
        let file = std::fs::File::create(&file_path).unwrap();
        file.set_len(MAX_FILE_UPLOAD_BYTES + 1024 * 1024).unwrap();

        let err = read_upload_batch_bounded(&[file_path]).unwrap_err();
        assert_eq!(err.code(), CoreErrorCode::Validation);
        assert!(err.message().contains("单个文件"));
    }

    #[test]
    fn read_upload_batch_bounded_rejects_cumulative_batch_overflow() {
        let dir = tempfile::tempdir().unwrap();
        let p1 = dir.path().join("part1.bin");
        let p2 = dir.path().join("part2.bin");
        let f1 = std::fs::File::create(&p1).unwrap();
        f1.set_len(9 * 1024 * 1024).unwrap();
        let f2 = std::fs::File::create(&p2).unwrap();
        f2.set_len(9 * 1024 * 1024).unwrap();

        let err = read_upload_batch_bounded(&[p1, p2]).unwrap_err();
        assert_eq!(err.code(), CoreErrorCode::Validation);
        assert!(err.message().contains("总大小"));
    }

    #[test]
    fn read_upload_batch_bounded_rejects_empty_and_directory() {
        assert_eq!(
            read_upload_batch_bounded(&[]).unwrap_err().code(),
            CoreErrorCode::Validation
        );
        let dir = tempfile::tempdir().unwrap();
        let err = read_upload_batch_bounded(&[dir.path().to_path_buf()]).unwrap_err();
        assert_eq!(err.code(), CoreErrorCode::Validation);
    }

    #[test]
    fn read_private_key_file_bounded_validates_size_and_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let valid_path = dir.path().join("id_ed25519");
        let mut f = std::fs::File::create(&valid_path).unwrap();
        writeln!(f, "-----BEGIN OPENSSH PRIVATE KEY-----").unwrap();
        writeln!(f, "-----END OPENSSH PRIVATE KEY-----").unwrap();
        let loaded = read_private_key_file_bounded(&valid_path).unwrap();
        assert!(loaded.contains("BEGIN OPENSSH PRIVATE KEY"));

        let huge_path = dir.path().join("huge.key");
        let huge = std::fs::File::create(&huge_path).unwrap();
        huge.set_len(MAX_PRIVATE_KEY_FILE_BYTES + 1).unwrap();
        let err = read_private_key_file_bounded(&huge_path).unwrap_err();
        assert_eq!(err.code(), CoreErrorCode::Validation);
    }
}
