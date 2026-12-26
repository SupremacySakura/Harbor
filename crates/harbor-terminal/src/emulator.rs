use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, Rgb};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::osc7::Osc7Scanner;

/// Default number of scrollback lines retained by [`TerminalEmulator`].
pub const DEFAULT_SCROLLBACK_LINES: usize = 10_000;

/// Minimum allowed terminal column count.
pub const MIN_COLS: u16 = 2;
/// Maximum allowed terminal column count.
pub const MAX_COLS: u16 = 1_000;
/// Minimum allowed terminal row count.
pub const MIN_ROWS: u16 = 2;
/// Maximum allowed terminal row count.
pub const MAX_ROWS: u16 = 1_000;

/// Harbor Obsidian dark terminal palette.
pub mod palette {
    pub const BG: [u8; 3] = [0x09, 0x0A, 0x0D];
    pub const FG: [u8; 3] = [0xE6, 0xEA, 0xF2];
    pub const CURSOR: [u8; 3] = [0x38, 0xBD, 0xF8];

    pub const BLACK: [u8; 3] = [0x12, 0x15, 0x1C];
    pub const RED: [u8; 3] = [0xF8, 0x71, 0x71];
    pub const GREEN: [u8; 3] = [0x34, 0xD3, 0x99];
    pub const YELLOW: [u8; 3] = [0xFB, 0xBF, 0x24];
    pub const BLUE: [u8; 3] = [0x7C, 0x87, 0xF2];
    pub const MAGENTA: [u8; 3] = [0xA7, 0x8B, 0xFA];
    pub const CYAN: [u8; 3] = [0x38, 0xBD, 0xF8];
    pub const WHITE: [u8; 3] = [0xE6, 0xEA, 0xF2];

    pub const BRIGHT_BLACK: [u8; 3] = [0x6E, 0x76, 0x8A];
    pub const BRIGHT_RED: [u8; 3] = [0xFC, 0xA5, 0xA5];
    pub const BRIGHT_GREEN: [u8; 3] = [0x6E, 0xE7, 0xB7];
    pub const BRIGHT_YELLOW: [u8; 3] = [0xFD, 0xE0, 0x47];
    pub const BRIGHT_BLUE: [u8; 3] = [0xA5, 0xB4, 0xFC];
    pub const BRIGHT_MAGENTA: [u8; 3] = [0xC4, 0xB5, 0xFD];
    pub const BRIGHT_CYAN: [u8; 3] = [0x7D, 0xD3, 0xFC];
    pub const BRIGHT_WHITE: [u8; 3] = [0xF8, 0xFA, 0xFC];
}

/// Viewport-relative cell coordinate (`col`, `row`), ordered in reading order `(row, col)`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct GridPoint {
    pub col: usize,
    pub row: usize,
}

impl Ord for GridPoint {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.row, self.col).cmp(&(other.row, other.col))
    }
}

impl PartialOrd for GridPoint {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// A contiguous run of visible terminal text sharing the same style.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RenderedSpan {
    pub text: String,
    pub fg: [u8; 3],
    pub bg: Option<[u8; 3]>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// A single visible terminal row composed of merged styled spans.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RenderedLine {
    pub spans: Vec<RenderedSpan>,
}

/// Immutable snapshot of the visible terminal grid ready for rendering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalGridSnapshot {
    pub cols: u16,
    pub rows: u16,
    pub lines: Vec<RenderedLine>,
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub display_offset: usize,
    pub scrollback_lines: usize,
    pub revision: u64,
}

/// Event listener attached to `alacritty_terminal::Term`.
#[derive(Clone, Debug, Default)]
pub struct HarborTermListener {
    title: Arc<Mutex<Option<String>>>,
}

impl HarborTermListener {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the most recent window title reported via OSC 0/2, if any.
    pub fn title(&self) -> Option<String> {
        self.title.lock().ok().and_then(|guard| guard.clone())
    }
}

impl EventListener for HarborTermListener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Title(title) => {
                if let Ok(mut guard) = self.title.lock() {
                    *guard = Some(title);
                }
            }
            Event::ResetTitle => {
                if let Ok(mut guard) = self.title.lock() {
                    *guard = None;
                }
            }
            _ => {}
        }
    }
}

struct TermSize {
    cols: usize,
    rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

struct EmulatorInner {
    term: Term<HarborTermListener>,
    processor: Processor,
    osc7: Osc7Scanner,
    listener: HarborTermListener,
    current_cwd: Option<String>,
    cols: u16,
    rows: u16,
}

/// Thread-safe, cheaply cloneable SSH terminal emulator backed by `alacritty_terminal`.
///
/// Emits revision bumps through a `tokio::sync::watch` channel whenever terminal
/// content, dimensions, or scroll position change so both `harbor-cli` and GPUI
/// views can react immediately without polling.
#[derive(Clone)]
pub struct TerminalEmulator {
    inner: Arc<Mutex<EmulatorInner>>,
    revision_tx: Arc<watch::Sender<u64>>,
}

impl Default for TerminalEmulator {
    fn default() -> Self {
        Self::new(80, 24, DEFAULT_SCROLLBACK_LINES)
    }
}

impl TerminalEmulator {
    /// Create a new terminal emulator with clamped dimensions and configured scrollback.
    pub fn new(cols: u16, rows: u16, scrollback_lines: usize) -> Self {
        let cols = cols.clamp(MIN_COLS, MAX_COLS);
        let rows = rows.clamp(MIN_ROWS, MAX_ROWS);
        let listener = HarborTermListener::new();
        let config = Config {
            scrolling_history: scrollback_lines,
            ..Config::default()
        };
        let size = TermSize {
            cols: usize::from(cols),
            rows: usize::from(rows),
        };
        let term = Term::new(config, &size, listener.clone());
        let (revision_tx, _) = watch::channel(0u64);

        Self {
            inner: Arc::new(Mutex::new(EmulatorInner {
                term,
                processor: Processor::new(),
                osc7: Osc7Scanner::new(),
                listener,
                current_cwd: None,
                cols,
                rows,
            })),
            revision_tx: Arc::new(revision_tx),
        }
    }

    /// Feed raw PTY output bytes into the VTE state machine and scan for OSC-7 CWD updates.
    pub fn feed_bytes(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        {
            let mut inner = self.lock_inner();
            if let Some(cwd) = inner.osc7.feed(bytes) {
                inner.current_cwd = Some(cwd);
            }
            let EmulatorInner {
                term, processor, ..
            } = &mut *inner;
            processor.advance(term, bytes);
        }
        self.bump_revision();
    }

    /// Resize the terminal grid (clamped to `2..=1000` in each axis).
    pub fn resize(&self, cols: u16, rows: u16) {
        let cols = cols.clamp(MIN_COLS, MAX_COLS);
        let rows = rows.clamp(MIN_ROWS, MAX_ROWS);
        let changed = {
            let mut inner = self.lock_inner();
            if inner.cols == cols && inner.rows == rows {
                false
            } else {
                inner.cols = cols;
                inner.rows = rows;
                inner.term.resize(TermSize {
                    cols: usize::from(cols),
                    rows: usize::from(rows),
                });
                true
            }
        };
        if changed {
            self.bump_revision();
        }
    }

    /// Return current terminal dimensions as `(cols, rows)`.
    pub fn dimensions(&self) -> (u16, u16) {
        let inner = self.lock_inner();
        (inner.cols, inner.rows)
    }

    /// Return the latest validated working directory announced via OSC-7, if any.
    pub fn current_cwd(&self) -> Option<String> {
        self.lock_inner().current_cwd.clone()
    }

    /// Return the latest window title announced via OSC 0/2, if any.
    pub fn title(&self) -> Option<String> {
        self.lock_inner().listener.title()
    }

    /// Return the current monotonic revision counter.
    pub fn revision(&self) -> u64 {
        *self.revision_tx.borrow()
    }

    /// Subscribe to revision updates pushed whenever output, resize, or scrolling occurs.
    pub fn subscribe_updates(&self) -> watch::Receiver<u64> {
        self.revision_tx.subscribe()
    }

    /// Extract up to the last `max_lines` of scrollback + visible text with trailing
    /// spaces and trailing blank lines trimmed.
    pub fn snapshot_text(&self, max_lines: usize) -> String {
        if max_lines == 0 {
            return String::new();
        }

        let inner = self.lock_inner();
        let grid = inner.term.grid();
        let history = grid.history_size() as i32;
        let screen_lines = grid.screen_lines() as i32;
        let cols = grid.columns();

        let mut lines = Vec::with_capacity((history + screen_lines).max(0) as usize);
        for line_idx in -history..screen_lines {
            let row = &grid[Line(line_idx)];
            let mut text = String::new();
            for col_idx in 0..cols {
                let cell = &row[Column(col_idx)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                push_visible_cell(&mut text, cell);
            }
            let trimmed_len = text.trim_end_matches(' ').len();
            text.truncate(trimmed_len);
            lines.push(text);
        }

        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }

        let start = lines.len().saturating_sub(max_lines);
        lines[start..].join("\n")
    }

    /// Capture the visible viewport grid as styled spans for rendering.
    pub fn render_snapshot(&self) -> TerminalGridSnapshot {
        let revision = self.revision();
        let inner = self.lock_inner();
        let content = inner.term.renderable_content();
        let grid = inner.term.grid();
        let cols = grid.columns();
        let rows = grid.screen_lines();
        let display_offset = content.display_offset;
        let scrollback_lines = grid.history_size();
        let colors = content.colors;

        let mut lines: Vec<RenderedLine> = (0..rows).map(|_| RenderedLine::default()).collect();
        let mut current_span: Option<RenderedSpan> = None;
        let mut current_row = 0usize;

        for indexed in content.display_iter {
            let visual_row_i32 = indexed.point.line.0 + display_offset as i32;
            if visual_row_i32 < 0 || visual_row_i32 >= rows as i32 {
                continue;
            }
            let visual_row = visual_row_i32 as usize;

            if visual_row != current_row {
                if let Some(span) = current_span.take() {
                    lines[current_row].spans.push(span);
                }
                current_row = visual_row;
            }

            let cell = indexed.cell;
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }

            let (fg, bg) = resolve_cell_colors(cell.fg, cell.bg, cell.flags, colors);
            let bold = cell.flags.contains(Flags::BOLD);
            let italic = cell.flags.contains(Flags::ITALIC);
            let underline = cell.flags.intersects(
                Flags::UNDERLINE
                    | Flags::DOUBLE_UNDERLINE
                    | Flags::UNDERCURL
                    | Flags::DOTTED_UNDERLINE
                    | Flags::DASHED_UNDERLINE,
            );

            let same_style = current_span.as_ref().is_some_and(|span| {
                span.fg == fg
                    && span.bg == bg
                    && span.bold == bold
                    && span.italic == italic
                    && span.underline == underline
            });

            if !same_style {
                if let Some(span) = current_span.take() {
                    lines[current_row].spans.push(span);
                }
                current_span = Some(RenderedSpan {
                    text: String::new(),
                    fg,
                    bg,
                    bold,
                    italic,
                    underline,
                });
            }

            if let Some(span) = current_span.as_mut() {
                push_visible_cell(&mut span.text, cell);
            }
        }

        if let Some(span) = current_span.take()
            && current_row < lines.len()
        {
            lines[current_row].spans.push(span);
        }

        // Trim trailing empty default-background spaces to avoid unnecessary shaping work.
        for line in &mut lines {
            while let Some(last) = line.spans.last_mut() {
                if last.bg.is_none() && !last.underline {
                    let trimmed = last.text.trim_end_matches(' ').len();
                    last.text.truncate(trimmed);
                    if last.text.is_empty() {
                        line.spans.pop();
                        continue;
                    }
                }
                break;
            }
        }

        let cursor_visual_row = content.cursor.point.line.0 + display_offset as i32;
        let cursor_visible = content.cursor.shape != CursorShape::Hidden
            && cursor_visual_row >= 0
            && cursor_visual_row < rows as i32;
        let cursor_col = content.cursor.point.column.0.min(cols.saturating_sub(1)) as u16;
        let cursor_row = cursor_visual_row.clamp(0, rows.saturating_sub(1) as i32) as u16;

        TerminalGridSnapshot {
            cols: inner.cols,
            rows: inner.rows,
            lines,
            cursor: (cursor_col, cursor_row),
            cursor_visible,
            display_offset,
            scrollback_lines,
            revision,
        }
    }

    /// Scroll the viewport relative to its current position. Positive values scroll up into history.
    pub fn scroll_display(&self, delta_lines: i32) {
        if delta_lines == 0 {
            return;
        }
        let changed = {
            let mut inner = self.lock_inner();
            let before = inner.term.grid().display_offset();
            inner.term.scroll_display(Scroll::Delta(delta_lines));
            inner.term.grid().display_offset() != before
        };
        if changed {
            self.bump_revision();
        }
    }

    /// Jump the viewport back to the bottom (live output).
    pub fn scroll_to_bottom(&self) {
        let changed = {
            let mut inner = self.lock_inner();
            let before = inner.term.grid().display_offset();
            if before == 0 {
                false
            } else {
                inner.term.scroll_display(Scroll::Bottom);
                inner.term.grid().display_offset() != before
            }
        };
        if changed {
            self.bump_revision();
        }
    }

    /// Extract selected text between two viewport-relative [`GridPoint`] coordinates.
    pub fn extract_selection_text(&self, start: GridPoint, end: GridPoint) -> String {
        let inner = self.lock_inner();
        let grid = inner.term.grid();
        let cols = grid.columns();
        let rows = grid.screen_lines();
        if cols == 0 || rows == 0 {
            return String::new();
        }

        let max_row = rows - 1;
        let max_col = cols - 1;
        let p1 = GridPoint {
            col: start.col.min(max_col),
            row: start.row.min(max_row),
        };
        let p2 = GridPoint {
            col: end.col.min(max_col),
            row: end.row.min(max_row),
        };
        let (first, last) = if p1 <= p2 { (p1, p2) } else { (p2, p1) };

        let display_offset = grid.display_offset() as i32;
        let mut out_lines = Vec::with_capacity(last.row - first.row + 1);

        for visual_row in first.row..=last.row {
            let grid_line = Line(visual_row as i32 - display_offset);
            let col_start = if visual_row == first.row {
                first.col
            } else {
                0
            };
            let col_end = if visual_row == last.row {
                last.col
            } else {
                max_col
            };

            let row = &grid[grid_line];
            let mut line_text = String::new();
            for col in col_start..=col_end {
                let cell = &row[Column(col)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                push_visible_cell(&mut line_text, cell);
            }
            let trimmed = line_text.trim_end_matches(' ').len();
            line_text.truncate(trimmed);
            out_lines.push(line_text);
        }

        out_lines.join("\n")
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, EmulatorInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn bump_revision(&self) {
        self.revision_tx
            .send_modify(|rev| *rev = rev.wrapping_add(1));
    }
}

fn visible_cell_char(cell: &alacritty_terminal::term::cell::Cell) -> char {
    if cell.flags.contains(Flags::HIDDEN) {
        ' '
    } else {
        cell.c
    }
}

fn push_visible_cell(target: &mut String, cell: &alacritty_terminal::term::cell::Cell) {
    target.push(visible_cell_char(cell));
    if !cell.flags.contains(Flags::HIDDEN)
        && let Some(zerowidth) = cell.zerowidth()
    {
        for zw in zerowidth {
            target.push(*zw);
        }
    }
}

fn resolve_cell_colors(
    raw_fg: Color,
    raw_bg: Color,
    flags: Flags,
    colors: &Colors,
) -> ([u8; 3], Option<[u8; 3]>) {
    let mut fg = resolve_color(raw_fg, colors);
    let mut bg = match raw_bg {
        Color::Named(NamedColor::Background) => None,
        other => Some(resolve_color(other, colors)),
    };

    if flags.contains(Flags::INVERSE) {
        let new_fg = bg.unwrap_or(palette::BG);
        let new_bg = fg;
        fg = new_fg;
        bg = Some(new_bg);
    }

    if flags.contains(Flags::DIM) {
        fg = [
            ((fg[0] as u16 * 2) / 3) as u8,
            ((fg[1] as u16 * 2) / 3) as u8,
            ((fg[2] as u16 * 2) / 3) as u8,
        ];
    }

    (fg, bg)
}

fn resolve_color(color: Color, colors: &Colors) -> [u8; 3] {
    match color {
        Color::Spec(rgb) => [rgb.r, rgb.g, rgb.b],
        Color::Indexed(idx) => {
            if let Some(rgb) = colors[idx as usize] {
                return [rgb.r, rgb.g, rgb.b];
            }
            ansi_256_color(idx)
        }
        Color::Named(named) => {
            if let Some(rgb) = colors[named] {
                return [rgb.r, rgb.g, rgb.b];
            }
            named_color(named)
        }
    }
}

fn named_color(color: NamedColor) -> [u8; 3] {
    match color {
        NamedColor::Black | NamedColor::DimBlack => palette::BLACK,
        NamedColor::Red | NamedColor::DimRed => palette::RED,
        NamedColor::Green | NamedColor::DimGreen => palette::GREEN,
        NamedColor::Yellow | NamedColor::DimYellow => palette::YELLOW,
        NamedColor::Blue | NamedColor::DimBlue => palette::BLUE,
        NamedColor::Magenta | NamedColor::DimMagenta => palette::MAGENTA,
        NamedColor::Cyan | NamedColor::DimCyan => palette::CYAN,
        NamedColor::White | NamedColor::DimWhite => palette::WHITE,
        NamedColor::BrightBlack => palette::BRIGHT_BLACK,
        NamedColor::BrightRed => palette::BRIGHT_RED,
        NamedColor::BrightGreen => palette::BRIGHT_GREEN,
        NamedColor::BrightYellow => palette::BRIGHT_YELLOW,
        NamedColor::BrightBlue => palette::BRIGHT_BLUE,
        NamedColor::BrightMagenta => palette::BRIGHT_MAGENTA,
        NamedColor::BrightCyan => palette::BRIGHT_CYAN,
        NamedColor::BrightWhite => palette::BRIGHT_WHITE,
        NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::DimForeground => {
            palette::FG
        }
        NamedColor::Background => palette::BG,
        NamedColor::Cursor => palette::CURSOR,
    }
}

fn ansi_256_color(idx: u8) -> [u8; 3] {
    match idx {
        0 => palette::BLACK,
        1 => palette::RED,
        2 => palette::GREEN,
        3 => palette::YELLOW,
        4 => palette::BLUE,
        5 => palette::MAGENTA,
        6 => palette::CYAN,
        7 => palette::WHITE,
        8 => palette::BRIGHT_BLACK,
        9 => palette::BRIGHT_RED,
        10 => palette::BRIGHT_GREEN,
        11 => palette::BRIGHT_YELLOW,
        12 => palette::BRIGHT_BLUE,
        13 => palette::BRIGHT_MAGENTA,
        14 => palette::BRIGHT_CYAN,
        15 => palette::BRIGHT_WHITE,
        16..=231 => {
            const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
            let offset = idx - 16;
            let r = LEVELS[(offset / 36) as usize];
            let g = LEVELS[((offset % 36) / 6) as usize];
            let b = LEVELS[(offset % 6) as usize];
            [r, g, b]
        }
        232..=255 => {
            let v = 8 + (idx - 232) * 10;
            let rgb = Rgb { r: v, g: v, b: v };
            [rgb.r, rgb.g, rgb.b]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ansi_colors_styles_and_cursor() {
        let emu = TerminalEmulator::new(40, 10, 100);
        emu.feed_bytes(b"\x1b[1;36mHarbor\x1b[0m \x1b[32;4mOK\x1b[0m");

        let snap = emu.render_snapshot();
        assert_eq!(snap.cols, 40);
        assert_eq!(snap.rows, 10);
        assert!(snap.cursor_visible);
        assert_eq!(snap.cursor, (9, 0));

        let spans = &snap.lines[0].spans;
        assert_eq!(spans[0].text, "Harbor");
        assert_eq!(spans[0].fg, palette::CYAN);
        assert!(spans[0].bold);
        assert_eq!(spans[1].text, " ");
        assert_eq!(spans[1].fg, palette::FG);
        assert_eq!(spans[2].text, "OK");
        assert_eq!(spans[2].fg, palette::GREEN);
        assert!(spans[2].underline);
    }

    #[test]
    fn handles_cjk_wide_characters_and_selection() {
        let emu = TerminalEmulator::new(40, 5, 100);
        emu.feed_bytes("你好Harbor\r\n第二行".as_bytes());

        assert_eq!(emu.snapshot_text(10), "你好Harbor\n第二行");
        let selected =
            emu.extract_selection_text(GridPoint { col: 0, row: 0 }, GridPoint { col: 5, row: 0 });
        assert_eq!(selected, "你好Ha");

        let multi =
            emu.extract_selection_text(GridPoint { col: 4, row: 0 }, GridPoint { col: 3, row: 1 });
        assert_eq!(multi, "Harbor\n第二");
    }

    #[test]
    fn scrollback_snapshot_and_scroll_display() {
        let emu = TerminalEmulator::new(20, 3, 50);
        for i in 1..=6 {
            emu.feed_bytes(format!("line {i}\r\n").as_bytes());
        }

        assert_eq!(emu.snapshot_text(2), "line 5\nline 6");
        assert_eq!(
            emu.snapshot_text(10),
            "line 1\nline 2\nline 3\nline 4\nline 5\nline 6"
        );

        let before = emu.render_snapshot();
        assert_eq!(before.display_offset, 0);
        assert!(before.scrollback_lines >= 3);

        emu.scroll_display(2);
        let scrolled = emu.render_snapshot();
        assert_eq!(scrolled.display_offset, 2);
        assert!(!scrolled.cursor_visible);

        emu.scroll_to_bottom();
        assert_eq!(emu.render_snapshot().display_offset, 0);
    }

    #[test]
    fn resize_clamps_dimensions_and_notifies_watchers() {
        let emu = TerminalEmulator::new(80, 24, 100);
        let mut rx = emu.subscribe_updates();
        assert_eq!(emu.dimensions(), (80, 24));
        assert_eq!(*rx.borrow(), 0);

        emu.resize(1, 5_000);
        assert_eq!(emu.dimensions(), (MIN_COLS, MAX_ROWS));
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 1);

        // No-op resize does not bump revision.
        emu.resize(MIN_COLS, MAX_ROWS);
        assert!(!rx.has_changed().unwrap());
    }

    #[test]
    fn osc7_updates_current_cwd_and_revisions() {
        let emu = TerminalEmulator::new(80, 24, 100);
        let rx = emu.subscribe_updates();
        emu.feed_bytes(b"\x1b]7;file://srv-01/var/log/my%20app\x07$ ");
        assert_eq!(emu.current_cwd().as_deref(), Some("/var/log/my app"));
        assert!(*rx.borrow() >= 1);

        // Invalid traversal OSC-7 is ignored.
        emu.feed_bytes(b"\x1b]7;file://srv-01/var/../etc\x07");
        assert_eq!(emu.current_cwd().as_deref(), Some("/var/log/my app"));
    }

    #[test]
    fn inverse_and_dim_colors_resolve_correctly() {
        let emu = TerminalEmulator::new(20, 4, 100);
        emu.feed_bytes(b"\x1b[7mINV\x1b[0m\x1b[2mDIM\x1b[0m");
        let snap = emu.render_snapshot();
        let inv = &snap.lines[0].spans[0];
        assert_eq!(inv.text, "INV");
        assert_eq!(inv.fg, palette::BG);
        assert_eq!(inv.bg, Some(palette::FG));

        let dim = &snap.lines[0].spans[1];
        assert_eq!(dim.text, "DIM");
        assert!(dim.fg[0] < palette::FG[0]);
    }

    #[test]
    fn hidden_text_and_combining_marks_are_omitted_everywhere() {
        let emu = TerminalEmulator::new(40, 6, 100);
        emu.feed_bytes("before \x1b[8mHIDDEN_TOKENe\u{0301}\x1b[0m after\r\n".as_bytes());

        let snap = emu.render_snapshot();
        let rendered_line0: String = snap.lines[0]
            .spans
            .iter()
            .map(|span| span.text.as_str())
            .collect();
        let text_snapshot = emu.snapshot_text(50);
        let selection_text =
            emu.extract_selection_text(GridPoint { col: 0, row: 0 }, GridPoint { col: 39, row: 0 });

        for (surface, content) in [
            ("render_snapshot", rendered_line0.as_str()),
            ("snapshot_text", text_snapshot.as_str()),
            ("extract_selection_text", selection_text.as_str()),
        ] {
            assert!(
                !content.contains("HIDDEN_TOKEN"),
                "{surface} leaked hidden token: {content:?}"
            );
            assert!(
                !content.contains('\u{0301}'),
                "{surface} leaked hidden combining mark: {content:?}"
            );
            assert!(
                content.contains("before") && content.contains("after"),
                "{surface} lost visible text: {content:?}"
            );
        }
    }
}
