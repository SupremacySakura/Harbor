use opspilot_ssh_core::MAX_TERMINAL_WRITE_BYTES;

/// Threshold above which pasting requires explicit user confirmation.
pub const PASTE_CONFIRM_BYTES: usize = 4_096;

/// Reserve bytes for bracketed-paste escape sequences (`\x1b[200~` / `\x1b[201~`).
const BRACKETED_PASTE_OVERHEAD: usize = 32;

/// Outcome of inspecting clipboard text before sending it to a remote PTY.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PasteInspection {
    /// Clipboard text is empty; nothing should be written to the terminal.
    Empty,
    /// Single-line text within safe size bounds without unsafe control characters.
    Safe(String),
    /// Multi-line, oversized (>4 KiB), or control-character-bearing text that needs confirmation.
    NeedsConfirmation {
        text: String,
        lines: usize,
        bytes: usize,
    },
    /// Text exceeds `MAX_TERMINAL_WRITE_BYTES` and must be rejected.
    TooLarge { bytes: usize, max_bytes: usize },
}

/// Inspect clipboard text for multi-line, control-character, or size hazards.
pub fn inspect_paste(text: &str) -> PasteInspection {
    if text.is_empty() {
        return PasteInspection::Empty;
    }

    let bytes = text.len();
    let max_bytes = MAX_TERMINAL_WRITE_BYTES;
    if bytes > max_bytes {
        return PasteInspection::TooLarge { bytes, max_bytes };
    }

    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let content = normalized.strip_suffix('\n').unwrap_or(&normalized);
    let lines = if content.is_empty() {
        1
    } else {
        content.split('\n').count()
    };

    let has_newlines = text.contains('\n') || text.contains('\r');
    let needs_confirmation =
        has_newlines || bytes > PASTE_CONFIRM_BYTES || has_unsafe_control_char(text);

    if needs_confirmation {
        PasteInspection::NeedsConfirmation {
            text: text.to_owned(),
            lines,
            bytes,
        }
    } else {
        PasteInspection::Safe(text.to_owned())
    }
}

/// Returns `true` when sending `text` wrapped in bracketed paste (with `\n` -> `\r\n` expansion)
/// would exceed `MAX_TERMINAL_WRITE_BYTES`.
pub fn exceeds_terminal_paste_limit(text: &str) -> bool {
    let bare_line_feeds = text.bytes().filter(|&b| b == b'\n').count();
    text.len()
        .saturating_add(bare_line_feeds)
        .saturating_add(BRACKETED_PASTE_OVERHEAD)
        > MAX_TERMINAL_WRITE_BYTES
}

fn has_unsafe_control_char(text: &str) -> bool {
    text.chars().any(|ch| {
        let code = ch as u32;
        (code < 32 && code != 9 && code != 10 && code != 13) || (127..=159).contains(&code)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_paste_is_empty() {
        assert_eq!(inspect_paste(""), PasteInspection::Empty);
    }

    #[test]
    fn single_line_paste_is_safe() {
        let text = "ls -la /var/log";
        assert_eq!(inspect_paste(text), PasteInspection::Safe(text.to_owned()));
    }

    #[test]
    fn multi_line_paste_requires_confirmation() {
        let text = "echo one\necho two\n";
        assert_eq!(
            inspect_paste(text),
            PasteInspection::NeedsConfirmation {
                text: text.to_owned(),
                lines: 2,
                bytes: text.len(),
            }
        );

        let cr_only = "echo one\recho two";
        assert_eq!(
            inspect_paste(cr_only),
            PasteInspection::NeedsConfirmation {
                text: cr_only.to_owned(),
                lines: 2,
                bytes: cr_only.len(),
            }
        );

        let trailing_cr = "whoami\r";
        assert_eq!(
            inspect_paste(trailing_cr),
            PasteInspection::NeedsConfirmation {
                text: trailing_cr.to_owned(),
                lines: 1,
                bytes: trailing_cr.len(),
            }
        );
    }

    #[test]
    fn unsafe_control_char_requires_confirmation() {
        let text = "echo\x1b[2J";
        assert_eq!(
            inspect_paste(text),
            PasteInspection::NeedsConfirmation {
                text: text.to_owned(),
                lines: 1,
                bytes: text.len(),
            }
        );
    }

    #[test]
    fn paste_over_4kb_requires_confirmation() {
        let text = "a".repeat(PASTE_CONFIRM_BYTES);
        assert_eq!(inspect_paste(&text), PasteInspection::Safe(text));

        let large = "a".repeat(PASTE_CONFIRM_BYTES + 1);
        assert_eq!(
            inspect_paste(&large),
            PasteInspection::NeedsConfirmation {
                text: large.clone(),
                lines: 1,
                bytes: large.len(),
            }
        );
    }

    #[test]
    fn paste_over_1mb_is_too_large() {
        let boundary = "x".repeat(MAX_TERMINAL_WRITE_BYTES);
        assert!(matches!(
            inspect_paste(&boundary),
            PasteInspection::NeedsConfirmation { bytes, .. } if bytes == MAX_TERMINAL_WRITE_BYTES
        ));

        let too_large = "x".repeat(MAX_TERMINAL_WRITE_BYTES + 1);
        assert_eq!(
            inspect_paste(&too_large),
            PasteInspection::TooLarge {
                bytes: MAX_TERMINAL_WRITE_BYTES + 1,
                max_bytes: MAX_TERMINAL_WRITE_BYTES,
            }
        );
    }

    #[test]
    fn bracketed_paste_limit_accounts_for_overhead() {
        let near_limit = "a".repeat(MAX_TERMINAL_WRITE_BYTES - 16);
        assert!(exceeds_terminal_paste_limit(&near_limit));
    }
}
