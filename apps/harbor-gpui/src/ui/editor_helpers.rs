use opspilot_domain::Id;

/// Identifies the exact remote editor session a save request belongs to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaveRequestKey {
    pub connection_id: Id,
    pub path: String,
    pub instance_id: u64,
}

/// Pure reconciliation result returned when an async `file_write` finishes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SaveReconcileOutcome {
    /// Editor was closed or replaced by another file/connection/instance; ignore completion.
    IgnoredStale,
    /// Save succeeded against the active editor.
    Applied {
        new_sha256: String,
        new_saved_text: String,
        still_dirty: bool,
    },
    /// Save failed against the active editor; draft remains intact and dirty state stays unchanged.
    Failed,
}

/// Returns `true` when the editor buffer differs from the last saved snapshot.
pub fn is_editor_dirty(current_text: &str, saved_text: &str) -> bool {
    current_text != saved_text
}

/// Reconciles an async remote file save completion against the currently open editor.
///
/// If the active editor no longer matches `(connection_id, path, instance_id)`, the stale
/// completion is ignored so it can never overwrite metadata or clear `saving`/`dirty` for
/// a different file or connection. If edits occurred while the save was in flight,
/// `still_dirty` stays `true`.
pub fn reconcile_editor_save(
    active: Option<&SaveRequestKey>,
    request: &SaveRequestKey,
    current_text: &str,
    saving_content: &str,
    result_sha256: Result<&str, ()>,
) -> SaveReconcileOutcome {
    if active != Some(request) {
        return SaveReconcileOutcome::IgnoredStale;
    }

    match result_sha256 {
        Ok(new_sha256) => SaveReconcileOutcome::Applied {
            new_sha256: new_sha256.to_owned(),
            new_saved_text: saving_content.to_owned(),
            still_dirty: is_editor_dirty(current_text, saving_content),
        },
        Err(()) => SaveReconcileOutcome::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(conn: Id, path: &str, instance_id: u64) -> SaveRequestKey {
        SaveRequestKey {
            connection_id: conn,
            path: path.to_owned(),
            instance_id,
        }
    }

    #[test]
    fn stale_save_completion_is_ignored_after_switching_files() {
        let conn = Id::new();
        let req_a = key(conn, "/etc/a.conf", 1);
        let active_b = key(conn, "/etc/b.conf", 2);

        let outcome = reconcile_editor_save(
            Some(&active_b),
            &req_a,
            "file b edited",
            "file a saved",
            Ok("sha-a"),
        );
        assert_eq!(outcome, SaveReconcileOutcome::IgnoredStale);
    }

    #[test]
    fn stale_save_completion_is_ignored_when_editor_closed() {
        let conn = Id::new();
        let req_a = key(conn, "/etc/a.conf", 1);

        let outcome = reconcile_editor_save(None, &req_a, "", "saved", Ok("sha-a"));
        assert_eq!(outcome, SaveReconcileOutcome::IgnoredStale);
    }

    #[test]
    fn stale_save_completion_is_ignored_on_reopened_instance_or_new_connection() {
        let conn_a = Id::new();
        let conn_b = Id::new();
        let req = key(conn_a, "/etc/nginx.conf", 1);
        let reopened = key(conn_a, "/etc/nginx.conf", 2);
        let reconnected = key(conn_b, "/etc/nginx.conf", 1);

        assert_eq!(
            reconcile_editor_save(Some(&reopened), &req, "v2", "v1", Ok("sha-1")),
            SaveReconcileOutcome::IgnoredStale
        );
        assert_eq!(
            reconcile_editor_save(Some(&reconnected), &req, "v2", "v1", Ok("sha-1")),
            SaveReconcileOutcome::IgnoredStale
        );
    }

    #[test]
    fn clean_save_clears_dirty_flag() {
        let conn = Id::new();
        let req = key(conn, "/etc/hosts", 7);

        let outcome = reconcile_editor_save(
            Some(&req),
            &req,
            "127.0.0.1 localhost\n",
            "127.0.0.1 localhost\n",
            Ok("sha-new"),
        );
        assert_eq!(
            outcome,
            SaveReconcileOutcome::Applied {
                new_sha256: "sha-new".to_owned(),
                new_saved_text: "127.0.0.1 localhost\n".to_owned(),
                still_dirty: false,
            }
        );
    }

    #[test]
    fn mid_save_edits_keep_editor_dirty() {
        let conn = Id::new();
        let req = key(conn, "/etc/hosts", 7);

        let outcome = reconcile_editor_save(
            Some(&req),
            &req,
            "127.0.0.1 localhost\n10.0.0.2 db\n",
            "127.0.0.1 localhost\n",
            Ok("sha-mid"),
        );
        assert_eq!(
            outcome,
            SaveReconcileOutcome::Applied {
                new_sha256: "sha-mid".to_owned(),
                new_saved_text: "127.0.0.1 localhost\n".to_owned(),
                still_dirty: true,
            }
        );
    }

    #[test]
    fn failed_save_returns_failed_for_active_editor() {
        let conn = Id::new();
        let req = key(conn, "/etc/hosts", 7);

        let outcome = reconcile_editor_save(Some(&req), &req, "draft", "draft", Err(()));
        assert_eq!(outcome, SaveReconcileOutcome::Failed);
    }
}
