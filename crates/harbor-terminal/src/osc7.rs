use opspilot_ssh_core::RemoteDirectoryPath;

const MAX_OSC7_PAYLOAD_BYTES: usize = 4_096;

/// Parse an OSC-7 working directory URI (e.g. `file://host/var/log`) into a validated
/// absolute POSIX directory path.
///
/// Rejects non-`file://` schemes, query/fragment suffixes, invalid percent encoding,
/// control characters, relative paths, and `..` path traversal segments.
pub fn parse_osc7_working_directory(raw: &str) -> Option<String> {
    if raw.len() > MAX_OSC7_PAYLOAD_BYTES {
        return None;
    }

    if !raw
        .as_bytes()
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"file://"))
    {
        return None;
    }

    let rest = raw.get(7..)?;
    if rest.contains('?') || rest.contains('#') {
        return None;
    }

    let path_start = rest.find('/')?;
    let host = rest.get(..path_start)?;
    if host.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return None;
    }

    let raw_path = rest.get(path_start..)?;
    let decoded = percent_decode_utf8(raw_path)?;
    RemoteDirectoryPath::try_new(&decoded)
        .ok()
        .map(|path| path.as_str().to_owned())
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'%' {
            let hi = hex_value(*bytes.get(i + 1)?)?;
            let lo = hex_value(*bytes.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(byte);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Incremental scanner that extracts OSC-7 working directory sequences
/// (`\x1b]7;<uri>\x07` or `\x1b]7;<uri>\x1b\\`) across arbitrary byte chunk boundaries.
#[derive(Clone, Debug, Default)]
pub struct Osc7Scanner {
    state: ScanState,
    buffer: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ScanState {
    #[default]
    Ground,
    Escape,
    OscStart,
    Osc7AwaitSemi,
    Osc7Payload,
    Osc7Escape,
}

impl Osc7Scanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a chunk of raw PTY output bytes and return the last valid OSC-7 path observed.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<String> {
        let mut last_cwd = None;

        for &byte in bytes {
            match self.state {
                ScanState::Ground => {
                    if byte == 0x1b {
                        self.state = ScanState::Escape;
                    }
                }
                ScanState::Escape => {
                    self.state = if byte == b']' {
                        ScanState::OscStart
                    } else if byte == 0x1b {
                        ScanState::Escape
                    } else {
                        ScanState::Ground
                    };
                }
                ScanState::OscStart => {
                    self.state = if byte == b'7' {
                        ScanState::Osc7AwaitSemi
                    } else if byte == 0x1b {
                        ScanState::Escape
                    } else {
                        ScanState::Ground
                    };
                }
                ScanState::Osc7AwaitSemi => {
                    if byte == b';' {
                        self.buffer.clear();
                        self.state = ScanState::Osc7Payload;
                    } else if byte == 0x1b {
                        self.state = ScanState::Escape;
                    } else {
                        self.state = ScanState::Ground;
                    }
                }
                ScanState::Osc7Payload => {
                    if byte == 0x07 {
                        if let Some(cwd) = self.finish_payload() {
                            last_cwd = Some(cwd);
                        }
                        self.state = ScanState::Ground;
                    } else if byte == 0x1b {
                        self.state = ScanState::Osc7Escape;
                    } else if self.buffer.len() < MAX_OSC7_PAYLOAD_BYTES {
                        self.buffer.push(byte);
                    } else {
                        self.buffer.clear();
                        self.state = ScanState::Ground;
                    }
                }
                ScanState::Osc7Escape => {
                    if byte == b'\\' {
                        if let Some(cwd) = self.finish_payload() {
                            last_cwd = Some(cwd);
                        }
                        self.state = ScanState::Ground;
                    } else {
                        self.buffer.clear();
                        self.state = if byte == b']' {
                            ScanState::OscStart
                        } else if byte == 0x1b {
                            ScanState::Escape
                        } else {
                            ScanState::Ground
                        };
                    }
                }
            }
        }

        last_cwd
    }

    fn finish_payload(&mut self) -> Option<String> {
        let payload = std::str::from_utf8(&self.buffer).ok()?;
        let parsed = parse_osc7_working_directory(payload);
        self.buffer.clear();
        parsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_file_uri() {
        assert_eq!(
            parse_osc7_working_directory("file://prod-01/var/log/nginx"),
            Some("/var/log/nginx".to_owned())
        );
        assert_eq!(
            parse_osc7_working_directory("file:///root/"),
            Some("/root".to_owned())
        );
        assert_eq!(
            parse_osc7_working_directory("file://localhost/"),
            Some("/".to_owned())
        );
    }

    #[test]
    fn percent_decodes_spaces_and_utf8() {
        assert_eq!(
            parse_osc7_working_directory("file://host/srv/my%20app/%E9%83%A8%E7%BD%B2"),
            Some("/srv/my app/部署".to_owned())
        );
    }

    #[test]
    fn rejects_invalid_schemes_queries_traversal_and_controls() {
        assert_eq!(parse_osc7_working_directory("http://host/tmp"), None);
        assert_eq!(
            parse_osc7_working_directory("file://host/tmp?foo=bar"),
            None
        );
        assert_eq!(parse_osc7_working_directory("file://host/tmp#frag"), None);
        assert_eq!(parse_osc7_working_directory("file://host/a/../b"), None);
        assert_eq!(parse_osc7_working_directory("file://host/tmp%00bad"), None);
        assert_eq!(parse_osc7_working_directory("file://host/tmp%0Abad"), None);
        assert_eq!(parse_osc7_working_directory("file://host/tmp%2"), None);
        assert_eq!(parse_osc7_working_directory("file://host/tmp%ZZ"), None);
        assert_eq!(parse_osc7_working_directory("file://host"), None);
        assert_eq!(parse_osc7_working_directory("file://bad host/tmp"), None);
    }

    #[test]
    fn scanner_handles_bel_st_and_split_chunks() {
        let mut scanner = Osc7Scanner::new();
        assert_eq!(scanner.feed(b"hello \x1b]7;file://srv"), None);
        assert_eq!(
            scanner.feed(b"/etc/nginx\x07world"),
            Some("/etc/nginx".to_owned())
        );
        assert_eq!(scanner.feed(b"\x1b]7;file://srv/opt/app\x1b"), None);
        assert_eq!(scanner.feed(b"\\done"), Some("/opt/app".to_owned()));
        // Non-OSC-7 escape sequences are ignored
        assert_eq!(scanner.feed(b"\x1b]0;Window Title\x07"), None);
    }

    #[test]
    fn handles_multibyte_utf8_crossing_scheme_boundary_and_mixed_case() {
        // Multi-byte Chinese and emoji payloads that previously panicked on `&raw[..7]`.
        assert_eq!(parse_osc7_working_directory("中文目录路径/foo"), None);
        assert_eq!(parse_osc7_working_directory("🚀🎉abc"), None);
        assert_eq!(parse_osc7_working_directory("ab中文"), None);
        assert_eq!(parse_osc7_working_directory("f中e://host/tmp"), None);

        // Mixed-case ASCII scheme succeeds cleanly.
        assert_eq!(
            parse_osc7_working_directory("FiLe://localhost/tmp"),
            Some("/tmp".to_owned())
        );

        // Invalid UTF-8 percent-encoded bytes are rejected cleanly.
        assert_eq!(parse_osc7_working_directory("file://host/%FF%FE"), None);
        assert_eq!(parse_osc7_working_directory("file://host/%C0%AF"), None);
    }

    #[test]
    fn scanner_handles_chunked_multibyte_and_non_osc7_sequences() {
        let mut scanner = Osc7Scanner::new();
        // Multi-byte UTF-8 non-OSC7 output split across chunks.
        let non_osc = "输出🚀\x1b]0;标题🎉\x07".as_bytes();
        for chunk in non_osc.chunks(2) {
            assert_eq!(scanner.feed(chunk), None);
        }

        // Malformed multi-byte OSC-7 payload crossing byte index 7 must not panic.
        let bad_osc = "\x1b]7;中文目录路径/foo\x07".as_bytes();
        for chunk in bad_osc.chunks(3) {
            assert_eq!(scanner.feed(chunk), None);
        }

        // Raw invalid UTF-8 bytes inside OSC-7 payload must return None cleanly.
        assert_eq!(scanner.feed(b"\x1b]7;\xff\xfe\x80\x07"), None);

        // Scanner recovers and parses the next valid OSC-7 sequence.
        assert_eq!(
            scanner.feed(b"\x1b]7;FiLe://srv/var/log\x07"),
            Some("/var/log".to_owned())
        );
    }
}
