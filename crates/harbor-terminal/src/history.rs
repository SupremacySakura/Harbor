use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Default number of deduplicated commands retained per server.
pub const DEFAULT_MAX_HISTORY_PER_SERVER: usize = 200;

/// Maximum length of a single command stored in history.
const MAX_COMMAND_CHARS: usize = 4_096;

/// A command recorded for a specific server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandHistoryEntry {
    pub server_id: String,
    pub command: String,
    pub executed_at_ms: u64,
}

/// In-memory per-server command history store with deduplication and bounded retention.
#[derive(Clone, Debug)]
pub struct CommandHistoryStore {
    max_per_server: usize,
    entries_by_server: HashMap<String, Vec<CommandHistoryEntry>>,
}

impl Default for CommandHistoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandHistoryStore {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_HISTORY_PER_SERVER)
    }

    pub fn with_capacity(max_per_server: usize) -> Self {
        Self {
            max_per_server,
            entries_by_server: HashMap::new(),
        }
    }

    /// Record a command for `server_id` using the current wall-clock timestamp.
    ///
    /// Returns `true` if the command was valid and recorded, or `false` if rejected
    /// (empty, oversized, or containing control characters other than tab).
    pub fn add(&mut self, server_id: &str, command: &str) -> bool {
        self.add_at(server_id, command, current_unix_ms())
    }

    /// Record a command for `server_id` with an explicit timestamp in milliseconds.
    pub fn add_at(&mut self, server_id: &str, command: &str, executed_at_ms: u64) -> bool {
        if self.max_per_server == 0 {
            return false;
        }
        let Some(normalized) = normalize_command(command) else {
            return false;
        };

        let list = self
            .entries_by_server
            .entry(server_id.to_owned())
            .or_default();

        // Deduplicate by moving the command to the most recent slot.
        if let Some(index) = list.iter().position(|entry| entry.command == normalized) {
            list.remove(index);
        }

        list.push(CommandHistoryEntry {
            server_id: server_id.to_owned(),
            command: normalized,
            executed_at_ms,
        });

        while list.len() > self.max_per_server {
            list.remove(0);
        }

        true
    }

    /// Search a server's command history with exact, substring, and subsequence fuzzy matching.
    pub fn search(&self, server_id: &str, query: &str) -> Vec<CommandHistoryEntry> {
        let Some(entries) = self.entries_by_server.get(server_id) else {
            return Vec::new();
        };

        let mut scored: Vec<(usize, i64, &CommandHistoryEntry)> = entries
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| {
                let score = fuzzy_command_score(query, &entry.command)?;
                Some((idx, score, entry))
            })
            .collect();

        scored.sort_by(|left, right| {
            right
                .1
                .cmp(&left.1)
                .then_with(|| right.2.executed_at_ms.cmp(&left.2.executed_at_ms))
                .then_with(|| right.0.cmp(&left.0))
        });

        scored
            .into_iter()
            .map(|(_, _, entry)| entry.clone())
            .collect()
    }

    /// Return up to `limit` most recent commands for `server_id`.
    pub fn recent(&self, server_id: &str, limit: usize) -> Vec<CommandHistoryEntry> {
        let Some(entries) = self.entries_by_server.get(server_id) else {
            return Vec::new();
        };
        entries.iter().rev().take(limit).cloned().collect()
    }

    /// Clear all recorded history for a single server.
    pub fn clear_server(&mut self, server_id: &str) {
        self.entries_by_server.remove(server_id);
    }

    /// Return the number of stored commands for `server_id`.
    pub fn len_for_server(&self, server_id: &str) -> usize {
        self.entries_by_server.get(server_id).map_or(0, Vec::len)
    }
}

/// Score a candidate command against a query string. Returns `None` if it does not match.
pub fn fuzzy_command_score(query: &str, candidate: &str) -> Option<i64> {
    let needle = query.trim().to_lowercase();
    let haystack = candidate.to_lowercase();

    if needle.is_empty() {
        return Some(1);
    }
    if haystack == needle {
        return Some(10_000);
    }
    if let Some(pos) = haystack.find(&needle) {
        let byte_offset = pos as i64;
        let len_diff = (haystack.len() as i64) - (needle.len() as i64);
        return Some(5_000 - byte_offset * 8 - len_diff);
    }

    let needle_chars: Vec<char> = needle.chars().collect();
    let mut query_idx = 0usize;
    let mut first_match: Option<usize> = None;
    let mut last_match: Option<usize> = None;
    let mut gaps = 0i64;
    let mut haystack_len = 0usize;

    for (idx, ch) in haystack.chars().enumerate() {
        haystack_len += 1;
        if query_idx < needle_chars.len() && ch == needle_chars[query_idx] {
            if first_match.is_none() {
                first_match = Some(idx);
            }
            if let Some(prev) = last_match {
                gaps += (idx - prev - 1) as i64;
            }
            last_match = Some(idx);
            query_idx += 1;
        }
    }

    if query_idx != needle_chars.len() {
        return None;
    }

    let span = (last_match.unwrap_or(0) - first_match.unwrap_or(0) + 1) as i64;
    let len_diff = haystack_len.saturating_sub(needle_chars.len()) as i64;
    Some((1_000 - gaps * 10 - span - len_diff / 4).max(1))
}

/// Maximum number of characters retained on the active sanitized output line.
const MAX_OUTPUT_LINE_CHARS: usize = 4_096;

/// Maximum number of bytes accepted in a single CSI parameter buffer.
const MAX_CSI_PARAMS_BYTES: usize = 64;

/// Maximum number of output bytes allowed before an unconfirmed pending command is discarded.
const MAX_PENDING_ECHO_BYTES: usize = 1_024;

/// Echo-verified and sensitive-prompt-filtered tracker for interactive SSH command history.
///
/// Only emits a submitted command when:
/// 1. The line was not tainted by terminal escape sequences (arrows, vim/TUI navigation, etc.).
/// 2. The prompt line did not match sensitive prompt keywords (`password`, `passphrase`, `sudo`,
///    `pin`, `otp`, `verification code`, `secret`, `token`, `login:`, etc.).
/// 3. The command does not start with whitespace (shell history-ignore convention) and does not
///    contain inline secret assignments/flags (`PASSWORD=...`, `SECRET=...`, `TOKEN=...`,
///    `API_KEY=...`, `--password=...`, etc.).
/// 4. The typed command actually appeared in the sanitized terminal echo stream.
#[derive(Clone, Debug, Default)]
pub struct SafeCommandTracker {
    current_input: String,
    draft_baseline: Option<String>,
    suppress_current_line: bool,
    line_tainted: bool,
    input_esc: InputEscState,
    input_utf8_buf: Vec<u8>,

    output_esc: OutputEscState,
    csi_params: Vec<u8>,
    output_utf8_buf: Vec<u8>,
    output_chars: Vec<char>,
    output_cursor: usize,

    pending: Option<PendingCommand>,
    confirmed: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum InputEscState {
    #[default]
    Ground,
    Escape,
    Csi,
    Ss3,
    Osc,
    OscEscape,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum OutputEscState {
    #[default]
    Ground,
    Escape,
    Csi,
    Osc,
    OscEscape,
    StringSeq,
    StringSeqEscape,
    SkipOne,
}

#[derive(Clone, Debug)]
struct PendingCommand {
    baseline_line: String,
    command: String,
    bytes_seen: usize,
}

impl SafeCommandTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Process raw bytes typed by the user.
    ///
    /// Returns `Some(command)` immediately on Enter when the command passes all safety
    /// checks and was already echoed by the terminal. If the command has not yet been
    /// echoed (e.g. paste + Enter before remote echo arrives), it is held briefly in a
    /// pending slot for [`Self::on_output`] to verify or discard.
    pub fn on_input(&mut self, bytes: &[u8]) -> Option<String> {
        let mut first_confirmed = None;

        for &byte in bytes {
            match self.input_esc {
                InputEscState::Escape => {
                    self.input_esc = match byte {
                        b'[' => InputEscState::Csi,
                        b'O' => InputEscState::Ss3,
                        b']' => InputEscState::Osc,
                        0x1b => InputEscState::Escape,
                        _ => InputEscState::Ground,
                    };
                    continue;
                }
                InputEscState::Csi => {
                    if (0x40..=0x7e).contains(&byte) {
                        self.input_esc = InputEscState::Ground;
                    }
                    continue;
                }
                InputEscState::Ss3 => {
                    self.input_esc = InputEscState::Ground;
                    continue;
                }
                InputEscState::Osc => {
                    if byte == 0x07 {
                        self.input_esc = InputEscState::Ground;
                    } else if byte == 0x1b {
                        self.input_esc = InputEscState::OscEscape;
                    }
                    continue;
                }
                InputEscState::OscEscape => {
                    self.input_esc = if byte == b'\\' {
                        InputEscState::Ground
                    } else if byte == 0x1b {
                        InputEscState::OscEscape
                    } else {
                        InputEscState::Osc
                    };
                    continue;
                }
                InputEscState::Ground => {}
            }

            if byte == 0x1b {
                self.input_utf8_buf.clear();
                self.current_input.clear();
                self.line_tainted = true;
                self.pending = None;
                self.input_esc = InputEscState::Escape;
                continue;
            }

            if byte == b'\r' || byte == b'\n' {
                self.input_utf8_buf.clear();
                if let Some(cmd) = self.submit_current_line() {
                    if first_confirmed.is_none() {
                        first_confirmed = Some(cmd);
                    } else {
                        self.confirmed.push(cmd);
                    }
                }
                continue;
            }

            if byte == 0x03 {
                // Ctrl+C cancels the active command line.
                self.clear_draft(true);
                continue;
            }

            if byte == 0x15 {
                // Ctrl+U clears the current line buffer but preserves prompt suppression.
                self.clear_draft(false);
                continue;
            }

            if byte == 0x17 {
                // Ctrl+W deletes the previous word.
                self.input_utf8_buf.clear();
                if !self.line_tainted {
                    delete_last_word(&mut self.current_input);
                }
                continue;
            }

            if byte == 0x7f || byte == 0x08 {
                // Backspace removes the last character.
                self.input_utf8_buf.clear();
                if !self.line_tainted {
                    self.current_input.pop();
                }
                continue;
            }

            if byte < 0x20 && byte != b'\t' {
                self.input_utf8_buf.clear();
                continue;
            }

            if self.line_tainted {
                continue;
            }

            if let Some(ch) = decode_utf8_byte(&mut self.input_utf8_buf, byte) {
                self.push_input_char(ch);
            }
        }

        first_confirmed
    }

    /// Feed raw PTY output bytes into the ANSI stripper, sensitive-prompt detector,
    /// and pending echo verifier.
    pub fn on_output(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if let Some(pending) = self.pending.as_mut() {
                pending.bytes_seen = pending.bytes_seen.saturating_add(1);
                if pending.bytes_seen > MAX_PENDING_ECHO_BYTES {
                    self.pending = None;
                }
            }

            match self.output_esc {
                OutputEscState::Escape => {
                    self.output_esc = match byte {
                        b'[' => {
                            self.csi_params.clear();
                            OutputEscState::Csi
                        }
                        b']' => OutputEscState::Osc,
                        b'P' | b'X' | b'^' | b'_' => OutputEscState::StringSeq,
                        b'(' | b')' | b'*' | b'+' | b'O' => OutputEscState::SkipOne,
                        0x1b => OutputEscState::Escape,
                        _ => OutputEscState::Ground,
                    };
                    continue;
                }
                OutputEscState::Csi => {
                    if (0x40..=0x7e).contains(&byte) {
                        self.apply_csi(byte);
                        self.csi_params.clear();
                        self.output_esc = OutputEscState::Ground;
                    } else if self.csi_params.len() < MAX_CSI_PARAMS_BYTES {
                        self.csi_params.push(byte);
                    }
                    continue;
                }
                OutputEscState::Osc => {
                    if byte == 0x07 {
                        self.output_esc = OutputEscState::Ground;
                    } else if byte == 0x1b {
                        self.output_esc = OutputEscState::OscEscape;
                    }
                    continue;
                }
                OutputEscState::OscEscape => {
                    self.output_esc = if byte == b'\\' {
                        OutputEscState::Ground
                    } else if byte == 0x1b {
                        OutputEscState::OscEscape
                    } else {
                        OutputEscState::Osc
                    };
                    continue;
                }
                OutputEscState::StringSeq => {
                    if byte == 0x1b {
                        self.output_esc = OutputEscState::StringSeqEscape;
                    }
                    continue;
                }
                OutputEscState::StringSeqEscape => {
                    self.output_esc = if byte == b'\\' {
                        OutputEscState::Ground
                    } else if byte == 0x1b {
                        OutputEscState::StringSeqEscape
                    } else {
                        OutputEscState::StringSeq
                    };
                    continue;
                }
                OutputEscState::SkipOne => {
                    self.output_esc = OutputEscState::Ground;
                    continue;
                }
                OutputEscState::Ground => {}
            }

            match byte {
                0x1b => {
                    self.output_utf8_buf.clear();
                    self.output_esc = OutputEscState::Escape;
                }
                b'\r' => {
                    self.output_utf8_buf.clear();
                    self.output_cursor = 0;
                }
                b'\n' => {
                    self.output_utf8_buf.clear();
                    self.pending = None;
                    self.output_chars.clear();
                    self.output_cursor = 0;
                }
                0x08 => {
                    self.output_utf8_buf.clear();
                    self.output_cursor = self.output_cursor.saturating_sub(1);
                }
                b'\t' => {
                    self.output_utf8_buf.clear();
                    self.write_output_char(' ');
                    self.try_confirm_pending();
                }
                0x00..=0x1f | 0x7f => {
                    self.output_utf8_buf.clear();
                }
                _ => {
                    if let Some(ch) = decode_utf8_byte(&mut self.output_utf8_buf, byte) {
                        self.write_output_char(ch);
                        self.try_confirm_pending();
                    }
                }
            }
        }
    }

    /// Drain any commands whose delayed echo was verified during [`Self::on_output`].
    pub fn take_confirmed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.confirmed)
    }

    /// Reset all tracking state (e.g. on terminal clear or disconnect).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn push_input_char(&mut self, ch: char) {
        if self.current_input.is_empty() && self.draft_baseline.is_none() {
            let baseline = self.current_output_line();
            if is_sensitive_prompt(&baseline) {
                self.suppress_current_line = true;
            }
            self.draft_baseline = Some(baseline);
            self.pending = None;
        }
        if self.current_input.chars().count() < MAX_COMMAND_CHARS {
            self.current_input.push(ch);
        }
    }

    fn submit_current_line(&mut self) -> Option<String> {
        let raw_line = std::mem::take(&mut self.current_input);
        let baseline = self.draft_baseline.take();
        let suppressed = self.suppress_current_line;
        let tainted = self.line_tainted;

        self.suppress_current_line = false;
        self.line_tainted = false;

        if tainted || suppressed || raw_line.is_empty() {
            return None;
        }

        // Respect shell leading-space privacy convention (e.g. ` secret_cmd`).
        if raw_line.starts_with(' ') || raw_line.starts_with('\t') {
            return None;
        }

        let normalized = normalize_command(&raw_line)?;
        if has_inline_secret(&normalized) {
            return None;
        }

        let baseline_line = baseline.unwrap_or_default();
        if is_sensitive_prompt(&baseline_line) {
            return None;
        }

        let current_output = self.current_output_line();
        if command_appears_in_echo(&baseline_line, &current_output, &normalized) {
            self.pending = None;
            Some(normalized)
        } else {
            self.pending = Some(PendingCommand {
                baseline_line,
                command: normalized,
                bytes_seen: 0,
            });
            None
        }
    }

    fn clear_draft(&mut self, reset_suppression: bool) {
        self.input_utf8_buf.clear();
        self.current_input.clear();
        self.draft_baseline = None;
        self.line_tainted = false;
        self.pending = None;
        if reset_suppression {
            self.suppress_current_line = false;
        }
    }

    fn current_output_line(&self) -> String {
        self.output_chars.iter().collect()
    }

    fn write_output_char(&mut self, ch: char) {
        if self.output_cursor < self.output_chars.len() {
            self.output_chars[self.output_cursor] = ch;
            self.output_cursor += 1;
        } else if self.output_chars.len() < MAX_OUTPUT_LINE_CHARS {
            self.output_chars.push(ch);
            self.output_cursor = self.output_chars.len();
        }
    }

    fn apply_csi(&mut self, final_byte: u8) {
        let param = parse_first_csi_param(&self.csi_params);
        match final_byte {
            b'K' => match param.unwrap_or(0) {
                0 => self.output_chars.truncate(self.output_cursor),
                1 => {
                    let end = self.output_cursor.min(self.output_chars.len());
                    for ch in &mut self.output_chars[..end] {
                        *ch = ' ';
                    }
                }
                2 => {
                    self.output_chars.clear();
                    self.output_cursor = 0;
                }
                _ => {}
            },
            b'D' => {
                let n = param.unwrap_or(1).max(1);
                self.output_cursor = self.output_cursor.saturating_sub(n);
            }
            b'C' => {
                let n = param.unwrap_or(1).max(1);
                self.output_cursor = (self.output_cursor + n).min(self.output_chars.len());
            }
            b'P' => {
                let n = param.unwrap_or(1).max(1);
                let start = self.output_cursor.min(self.output_chars.len());
                let end = start.saturating_add(n).min(self.output_chars.len());
                self.output_chars.drain(start..end);
            }
            _ => {}
        }
    }

    fn try_confirm_pending(&mut self) {
        let Some(pending) = self.pending.as_ref() else {
            return;
        };
        let current_output = self.current_output_line();
        if command_appears_in_echo(&pending.baseline_line, &current_output, &pending.command) {
            let confirmed = self.pending.take().map(|p| p.command);
            if let Some(cmd) = confirmed {
                self.confirmed.push(cmd);
            }
        }
    }
}

fn parse_first_csi_param(params: &[u8]) -> Option<usize> {
    let mut value = 0usize;
    let mut saw_digit = false;
    for &b in params {
        if b.is_ascii_digit() {
            saw_digit = true;
            value = value
                .saturating_mul(10)
                .saturating_add(usize::from(b - b'0'));
        } else {
            break;
        }
    }
    saw_digit.then_some(value)
}

fn decode_utf8_byte(buf: &mut Vec<u8>, byte: u8) -> Option<char> {
    if byte.is_ascii() {
        buf.clear();
        return Some(byte as char);
    }

    // Start of a new multi-byte UTF-8 sequence.
    if (byte & 0b1100_0000) != 0b1000_0000 {
        buf.clear();
        buf.push(byte);
        return None;
    }

    if buf.is_empty() {
        return None;
    }
    buf.push(byte);
    if buf.len() > 4 {
        buf.clear();
        return None;
    }

    match std::str::from_utf8(buf) {
        Ok(s) => {
            let ch = s.chars().next();
            buf.clear();
            ch
        }
        Err(err) if err.error_len().is_some() => {
            buf.clear();
            None
        }
        Err(_) => None,
    }
}

fn delete_last_word(input: &mut String) {
    while input.ends_with(|ch: char| ch.is_whitespace()) {
        input.pop();
    }
    while input.ends_with(|ch: char| !ch.is_whitespace()) {
        input.pop();
    }
}

fn command_appears_in_echo(baseline_line: &str, current_line: &str, command: &str) -> bool {
    let normalized_baseline = normalize_for_echo(baseline_line);
    let normalized_line = normalize_for_echo(current_line);
    let normalized_command = normalize_for_echo(command);

    if normalized_command.is_empty()
        || normalized_line == normalized_baseline
        || !normalized_line.starts_with(&normalized_baseline)
        || is_sensitive_prompt(&normalized_baseline)
    {
        return false;
    }

    let Some(suffix) = normalized_line.get(normalized_baseline.len()..) else {
        return false;
    };
    suffix.trim() == normalized_command
}

fn normalize_for_echo(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_sensitive_prompt(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }

    if ["密码", "口令", "私钥", "验证码"]
        .iter()
        .any(|kw| trimmed.contains(kw))
    {
        return true;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("login:") {
        return true;
    }

    const PHRASES: &[&str] = &[
        "password",
        "passphrase",
        "passcode",
        "passwd",
        "sudo",
        "pin",
        "otp",
        "2fa",
        "mfa",
        "secret",
        "token",
        "verification code",
        "auth code",
        "one-time",
        "credential",
    ];
    PHRASES
        .iter()
        .any(|phrase| contains_ascii_word_phrase(&lower, phrase))
}

fn contains_ascii_word_phrase(haystack: &str, phrase: &str) -> bool {
    let hay = haystack.as_bytes();
    let needle = phrase.as_bytes();
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }

    let mut offset = 0usize;
    while let Some(rel_pos) = haystack.get(offset..).and_then(|s| s.find(phrase)) {
        let start = offset + rel_pos;
        let end = start + needle.len();
        let left_ok = start == 0 || !is_word_byte(hay[start - 1]);
        let right_ok = end == hay.len() || !is_word_byte(hay[end]);
        if left_ok && right_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn has_inline_secret(command: &str) -> bool {
    const SECRET_ENV_KEYS: &[&str] = &[
        "PASSWORD",
        "PASSWD",
        "PASSPHRASE",
        "SECRET",
        "TOKEN",
        "API_KEY",
        "APIKEY",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "AUTH_KEY",
        "CREDENTIAL",
    ];
    const SECRET_FLAGS: &[&str] = &[
        "--password=",
        "--passwd=",
        "--passphrase=",
        "--secret=",
        "--token=",
        "--api-key=",
        "--apikey=",
        "--private-key=",
        "--access-key=",
    ];

    for token in command.split_whitespace() {
        let lower_token = token.to_ascii_lowercase();
        if SECRET_FLAGS
            .iter()
            .any(|flag| lower_token.starts_with(flag))
        {
            return true;
        }
        if let Some((key, _val)) = token.split_once('=') {
            let key = key.trim_start_matches(['\'', '"']);
            if !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                let upper_key = key.to_ascii_uppercase();
                if SECRET_ENV_KEYS
                    .iter()
                    .any(|needle| upper_key.contains(needle))
                {
                    return true;
                }
            }
        }
    }
    false
}

fn normalize_command(command: &str) -> Option<String> {
    let normalized = command.trim();
    if normalized.is_empty() || normalized.chars().count() > MAX_COMMAND_CHARS {
        return None;
    }
    if normalized.chars().any(|ch| {
        let code = ch as u32;
        (code < 32 && code != 9) || code == 127
    }) {
        return None;
    }
    Some(normalized.to_owned())
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |dur| dur.as_millis().min(u64::MAX as u128) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_and_bounds_history_per_server() {
        let mut store = CommandHistoryStore::with_capacity(3);
        assert!(store.add_at("srv-1", "ls -la", 1));
        assert!(store.add_at("srv-1", "pwd", 2));
        assert!(store.add_at("srv-1", "  ls -la  ", 3));
        assert!(store.add_at("srv-1", "uname -a", 4));
        assert!(store.add_at("srv-1", "df -h", 5));

        assert_eq!(store.len_for_server("srv-1"), 3);
        let recent = store.recent("srv-1", 10);
        assert_eq!(
            recent
                .iter()
                .map(|e| e.command.as_str())
                .collect::<Vec<_>>(),
            vec!["df -h", "uname -a", "ls -la"]
        );
        // Isolated per server
        assert_eq!(store.len_for_server("srv-2"), 0);
    }

    #[test]
    fn rejects_empty_oversized_and_control_char_commands() {
        let mut store = CommandHistoryStore::new();
        assert!(!store.add("srv-1", "   "));
        assert!(!store.add("srv-1", "echo\x07hi"));
        assert!(!store.add("srv-1", "echo\nhi"));
        assert!(!store.add("srv-1", &"a".repeat(MAX_COMMAND_CHARS + 1)));
        assert!(store.add("srv-1", "printf 'a\\tb'"));
        assert_eq!(store.len_for_server("srv-1"), 1);
    }

    #[test]
    fn search_ranks_exact_then_substring_then_fuzzy() {
        let mut store = CommandHistoryStore::new();
        store.add_at("srv-1", "docker compose up -d", 1);
        store.add_at("srv-1", "sudo systemctl restart docker", 2);
        store.add_at("srv-1", "docker", 3);
        store.add_at("srv-1", "doc-check-err", 4);
        store.add_at("srv-1", "ls -la", 5);

        let results = store.search("srv-1", "docker");
        let commands: Vec<&str> = results.iter().map(|e| e.command.as_str()).collect();
        assert_eq!(
            commands,
            vec![
                "docker",
                "docker compose up -d",
                "sudo systemctl restart docker",
                "doc-check-err",
            ]
        );

        let empty_query = store.search("srv-1", "");
        assert_eq!(empty_query.len(), 5);
        assert_eq!(empty_query[0].command, "ls -la");
    }

    #[test]
    fn tracker_records_echoed_command_on_normal_prompt() {
        let mut tracker = SafeCommandTracker::new();
        tracker.on_output(b"user@host:~$ ");
        for b in b"docker ps" {
            assert_eq!(tracker.on_input(&[*b]), None);
            tracker.on_output(&[*b]);
        }
        assert_eq!(tracker.on_input(b"\r"), Some("docker ps".to_owned()));
        assert!(tracker.take_confirmed().is_empty());

        // ANSI syntax highlighting in echo is stripped before matching.
        tracker.on_output(b"\r\nuser@host:~$ ");
        tracker.on_input(b"ls -la");
        tracker.on_output(b"\x1b[32mls\x1b[0m -la");
        assert_eq!(tracker.on_input(b"\r"), Some("ls -la".to_owned()));
    }

    #[test]
    fn tracker_handles_editing_and_word_boundaries_in_prompt() {
        let mut tracker = SafeCommandTracker::new();
        // "alpine" must not false-positive on "pin".
        tracker.on_output(b"deploy@alpine-01:~$ ");
        tracker.on_input(b"git statux");
        tracker.on_output(b"git statux");
        tracker.on_input(b"\x7f");
        tracker.on_output(b"\x08 \x08");
        tracker.on_input(b"s");
        tracker.on_output(b"s");
        assert_eq!(tracker.on_input(b"\r"), Some("git status".to_owned()));

        // Ctrl+W deletes the last word cleanly.
        tracker.on_output(b"\r\nuser@host:~$ ");
        tracker.on_input(b"docker wrong");
        tracker.on_output(b"docker wrong");
        tracker.on_input(b"\x17");
        tracker.on_output(b"\x08\x08\x08\x08\x08\x1b[K");
        tracker.on_input(b"ps");
        tracker.on_output(b"ps");
        assert_eq!(tracker.on_input(b"\r"), Some("docker ps".to_owned()));

        // Delayed echo confirms via take_confirmed() when Enter arrives before echo.
        tracker.on_output(b"\r\nuser@host:~$ ");
        assert_eq!(tracker.on_input(b"uname -a\r"), None);
        tracker.on_output(b"uname -a\r\n");
        assert_eq!(tracker.take_confirmed(), vec!["uname -a".to_owned()]);
    }

    #[test]
    fn tracker_never_records_sensitive_prompts_even_with_echo() {
        for prompt in [
            "[sudo] password for deploy: ".as_bytes(),
            b"Enter passphrase for key: ",
            b"Verification code: ",
            b"OTP: ",
            b"Enter PIN: ",
            b"API secret: ",
            b"MFA token: ",
            b"server login: ",
            "请输入密码: ".as_bytes(),
        ] {
            let mut tracker = SafeCommandTracker::new();
            tracker.on_output(prompt);
            tracker.on_input(b"MySecretPass");
            assert_eq!(
                tracker.on_input(b"\r"),
                None,
                "prompt {prompt:?} must suppress recording"
            );
            tracker.on_output(b"\r\n");
            assert!(
                tracker.take_confirmed().is_empty(),
                "prompt {prompt:?} must not confirm pending command"
            );

            // Even if echoed, sensitive prompt still suppresses recording.
            tracker.reset();
            tracker.on_output(prompt);
            tracker.on_input(b"MySecretPass");
            tracker.on_output(b"MySecretPass");
            assert_eq!(tracker.on_input(b"\r"), None);
            assert!(tracker.take_confirmed().is_empty());
        }
    }

    #[test]
    fn tracker_never_records_non_echoed_input_without_sensitive_prompt() {
        let mut tracker = SafeCommandTracker::new();
        tracker.on_output(b"user@host:~$ ");
        tracker.on_input(b"read -s val");
        tracker.on_output(b"read -s val");
        assert_eq!(tracker.on_input(b"\r"), Some("read -s val".to_owned()));

        // Next prompt has no "password" keyword, yet echo is disabled.
        tracker.on_output(b"\r\n");
        tracker.on_input(b"supersecret");
        assert_eq!(tracker.on_input(b"\r"), None);
        tracker.on_output(b"\r\n");
        assert!(tracker.take_confirmed().is_empty());

        // Prior echoed output containing the exact same text must not fake verification.
        tracker.on_output(b"user@host:~$ ls\r\n");
        tracker.on_output(b"Enter value: ");
        tracker.on_input(b"ls");
        assert_eq!(tracker.on_input(b"\r"), None);
        tracker.on_output(b"\r\n");
        assert!(tracker.take_confirmed().is_empty());
    }

    #[test]
    fn tracker_rejects_leading_space_and_inline_secrets() {
        let mut tracker = SafeCommandTracker::new();
        for cmd in [
            " ls -la",
            "\tsecret_cmd",
            "PASSWORD=abc cmd",
            "MY_SECRET=xyz ./run.sh",
            "export GITHUB_TOKEN=ghp_123",
            "API_KEY=k123 curl https://example.com",
            "curl --password=abc https://example.com",
        ] {
            tracker.reset();
            tracker.on_output(b"user@host:~$ ");
            tracker.on_input(cmd.as_bytes());
            tracker.on_output(cmd.as_bytes());
            assert_eq!(
                tracker.on_input(b"\r"),
                None,
                "command {cmd:?} must be rejected"
            );
            assert!(tracker.take_confirmed().is_empty());
        }
    }

    #[test]
    fn tracker_discards_escape_and_tui_sequences() {
        let mut tracker = SafeCommandTracker::new();
        tracker.on_output(b"user@host:~$ ");
        tracker.on_input(b"echo hi");
        tracker.on_output(b"echo hi");
        // Left arrow taints the line buffer.
        tracker.on_input(b"\x1b[D");
        tracker.on_input(b"x");
        assert_eq!(tracker.on_input(b"\r"), None);
        assert!(tracker.take_confirmed().is_empty());

        // Up-arrow recall followed by Enter is discarded cleanly.
        tracker.on_output(b"\r\nuser@host:~$ ");
        tracker.on_input(b"\x1b[A\r");
        assert!(tracker.take_confirmed().is_empty());

        // Standalone Escape (e.g. vim) discards subsequent input until Enter.
        tracker.on_output(b"\r\nuser@host:~$ ");
        tracker.on_input(b"vim file");
        tracker.on_output(b"vim file");
        tracker.on_input(b"\x1b:q\r");
        assert!(tracker.take_confirmed().is_empty());

        // Ctrl+C resets cleanly so the next normal command is tracked.
        tracker.on_output(b"\r\nuser@host:~$ ");
        tracker.on_input(b"bad\x03");
        tracker.on_output(b"^C\r\nuser@host:~$ ");
        tracker.on_input(b"pwd");
        tracker.on_output(b"pwd");
        assert_eq!(tracker.on_input(b"\r"), Some("pwd".to_owned()));
    }

    #[test]
    fn tracker_handles_split_utf8_and_reset() {
        let mut tracker = SafeCommandTracker::new();
        tracker.on_output(b"user@host:~$ ");
        let cmd = "echo 你好";
        for chunk in cmd.as_bytes().chunks(2) {
            tracker.on_input(chunk);
            tracker.on_output(chunk);
        }
        assert_eq!(tracker.on_input(b"\r"), Some(cmd.to_owned()));

        tracker.on_input(b"partial");
        tracker.reset();
        assert_eq!(tracker.on_input(b"\r"), None);
        assert!(tracker.take_confirmed().is_empty());
    }
}
