use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    App, BorderStyle, Bounds, Context, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, Font, FontStyle, FontWeight, Hsla, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Render, ScrollEvent, SharedString, Styled, Task, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, canvas, div, fill, outline, point, px, rgb, rgba, size,
};
use opspilot_ssh_core::MAX_TERMINAL_WRITE_BYTES;

use crate::emulator::{
    GridPoint, MAX_COLS, MAX_ROWS, MIN_COLS, MIN_ROWS, TerminalEmulator, palette,
};
use crate::keymap::encode_keystroke;
use crate::paste_guard::{PasteInspection, inspect_paste};

const DEFAULT_FONT_SIZE_PX: f32 = 13.0;
const LINE_HEIGHT_RATIO: f32 = 1.45;
const PADDING_X_PX: f32 = 12.0;
const PADDING_Y_PX: f32 = 10.0;

/// Events emitted by [`TerminalView`] for the hosting workspace shell to bridge to SSH/UI.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TerminalViewEvent {
    /// Raw bytes to write to the remote PTY.
    Input(Vec<u8>),
    /// Viewport resize requested after container/font metrics changed.
    Resize { cols: u16, rows: u16 },
    /// User interacted (typed, pasted, or sent Ctrl+C) while an agent controlled the terminal.
    HumanTakeover,
    /// Clipboard paste requires explicit user confirmation before writing.
    PasteConfirmationRequired {
        text: String,
        lines: usize,
        bytes: usize,
    },
    /// User requested copying the selected text to the clipboard.
    CopyText(String),
    /// User pressed `Ctrl+R` to open command history search.
    OpenCommandHistory,
}

#[derive(Clone, Copy, Debug)]
struct LayoutMetrics {
    bounds: Bounds<Pixels>,
    cell_width: f32,
    line_height: f32,
}

impl Default for LayoutMetrics {
    fn default() -> Self {
        Self {
            bounds: Bounds::default(),
            cell_width: 7.8,
            line_height: DEFAULT_FONT_SIZE_PX * LINE_HEIGHT_RATIO,
        }
    }
}

/// Interactive GPUI terminal view backed by [`TerminalEmulator`].
///
/// Renders Harbor's Obsidian dark terminal canvas (`#090A0D`), supports CJK IME input
/// via [`EntityInputHandler`], mouse drag selection, scrollback wheel navigation,
/// paste safety inspection, and agent-to-human takeover notifications.
pub struct TerminalView {
    emulator: TerminalEmulator,
    focus_handle: FocusHandle,
    font_family: SharedString,
    font_size_px: f32,
    is_agent: bool,
    selection_anchor: Option<GridPoint>,
    selection: Option<(GridPoint, GridPoint)>,
    is_selecting: bool,
    marked_text: Option<String>,
    marked_selected_range_utf16: Option<Range<usize>>,
    scroll_pixel_remainder: f32,
    metrics: Rc<Cell<LayoutMetrics>>,
    _update_task: Task<()>,
}

impl TerminalView {
    /// Create a new [`TerminalView`] bound to `emulator`.
    pub fn new(emulator: TerminalEmulator, cx: &mut Context<Self>) -> Self {
        let mut rx = emulator.subscribe_updates();
        let update_task = cx.spawn(async move |this, cx| {
            while rx.changed().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });

        Self {
            emulator,
            focus_handle: cx.focus_handle(),
            font_family: SharedString::from(default_mono_font_family()),
            font_size_px: DEFAULT_FONT_SIZE_PX,
            is_agent: false,
            selection_anchor: None,
            selection: None,
            is_selecting: false,
            marked_text: None,
            marked_selected_range_utf16: None,
            scroll_pixel_remainder: 0.0,
            metrics: Rc::new(Cell::new(LayoutMetrics::default())),
            _update_task: update_task,
        }
    }

    pub fn emulator(&self) -> &TerminalEmulator {
        &self.emulator
    }

    pub fn is_agent_active(&self) -> bool {
        self.is_agent
    }

    pub fn set_agent_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.is_agent != active {
            self.is_agent = active;
            cx.notify();
        }
    }

    pub fn set_font_size(&mut self, size_px: f32, cx: &mut Context<Self>) {
        let clamped = size_px.clamp(9.0, 32.0);
        if (self.font_size_px - clamped).abs() > f32::EPSILON {
            self.font_size_px = clamped;
            cx.notify();
        }
    }

    pub fn set_font_family(&mut self, family: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.font_family = family.into();
        cx.notify();
    }

    pub fn selection(&self) -> Option<(GridPoint, GridPoint)> {
        self.selection
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selection.take().is_some() || self.selection_anchor.take().is_some() {
            self.is_selecting = false;
            cx.notify();
        }
    }

    /// Write previously confirmed paste text to the terminal (rejecting empty or oversized payloads).
    pub fn confirm_paste(&mut self, text: String, cx: &mut Context<Self>) {
        if text.is_empty() || text.len() > MAX_TERMINAL_WRITE_BYTES {
            return;
        }
        self.send_user_input(text.into_bytes(), cx);
    }

    fn send_user_input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if bytes.is_empty() {
            return;
        }
        self.emulator.scroll_to_bottom();
        if self.is_agent {
            cx.emit(TerminalViewEvent::HumanTakeover);
        }
        cx.emit(TerminalViewEvent::Input(bytes));
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let mods = ks.modifiers;
        let lower_key = ks.key.to_ascii_lowercase();

        // While IME composition is active, let the platform IME handle navigation/commit keys.
        if self.marked_text.as_ref().is_some_and(|s| !s.is_empty()) {
            return;
        }

        // Copy / Interrupt: Cmd/Ctrl+C
        if (mods.platform || mods.control) && lower_key == "c" {
            if let Some((start, end)) = self.selection {
                let text = self.emulator.extract_selection_text(start, end);
                if !text.is_empty() {
                    self.selection = None;
                    self.selection_anchor = None;
                    self.is_selecting = false;
                    cx.emit(TerminalViewEvent::CopyText(text));
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
            }
            if mods.control {
                self.send_user_input(vec![0x03], cx);
                cx.stop_propagation();
                return;
            }
            cx.stop_propagation();
            return;
        }

        // Paste: Cmd/Ctrl+V
        if (mods.platform || mods.control) && lower_key == "v" {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(text) = item.text()
            {
                match inspect_paste(&text) {
                    PasteInspection::Empty | PasteInspection::TooLarge { .. } => {}
                    PasteInspection::Safe(safe_text) => {
                        self.send_user_input(safe_text.into_bytes(), cx);
                    }
                    PasteInspection::NeedsConfirmation { text, lines, bytes } => {
                        cx.emit(TerminalViewEvent::PasteConfirmationRequired {
                            text,
                            lines,
                            bytes,
                        });
                    }
                }
            }
            cx.stop_propagation();
            return;
        }

        // History search: Ctrl+R
        if mods.control && !mods.platform && !mods.alt && lower_key == "r" {
            cx.emit(TerminalViewEvent::OpenCommandHistory);
            cx.stop_propagation();
            return;
        }

        // Let unmodified printable text flow through `EntityInputHandler::replace_text_in_range`
        // so Latin and CJK IME input never double-types.
        let is_special_or_modified = mods.control || mods.alt || is_non_printable_key(&lower_key);
        if !is_special_or_modified {
            return;
        }

        if let Some(bytes) = encode_keystroke(ks) {
            self.send_user_input(bytes, cx);
            cx.stop_propagation();
        }
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let point = self.position_to_grid_point(event.position);
        self.selection_anchor = Some(point);
        self.selection = None;
        self.is_selecting = true;
        cx.notify();
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        if let Some(anchor) = self.selection_anchor {
            let current = self.position_to_grid_point(event.position);
            self.selection = Some((anchor, current));
            cx.notify();
        }
    }

    fn handle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        self.is_selecting = false;
        if let Some(anchor) = self.selection_anchor {
            let end = self.position_to_grid_point(event.position);
            if anchor == end {
                self.selection = None;
                self.selection_anchor = None;
            } else {
                self.selection = Some((anchor, end));
            }
            cx.notify();
        }
    }

    fn handle_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line_height = self.metrics.get().line_height.max(1.0);
        let pixel_delta: f32 = event.delta.pixel_delta(px(line_height)).y.into();
        let accumulated = self.scroll_pixel_remainder + pixel_delta;
        let whole_lines = (accumulated / line_height).trunc() as i32;
        self.scroll_pixel_remainder = accumulated - (whole_lines as f32 * line_height);

        if whole_lines != 0 {
            self.emulator.scroll_display(whole_lines);
            cx.notify();
        }
    }

    fn position_to_grid_point(&self, pos: Point<Pixels>) -> GridPoint {
        let metrics = self.metrics.get();
        let origin_x: f32 = metrics.bounds.origin.x.into();
        let origin_y: f32 = metrics.bounds.origin.y.into();
        let px_x: f32 = pos.x.into();
        let px_y: f32 = pos.y.into();

        let (cols, rows) = self.emulator.dimensions();
        let max_col = usize::from(cols.saturating_sub(1));
        let max_row = usize::from(rows.saturating_sub(1));

        let local_x = (px_x - origin_x - PADDING_X_PX).max(0.0);
        let local_y = (px_y - origin_y - PADDING_Y_PX).max(0.0);

        let col = ((local_x / metrics.cell_width.max(1.0)).floor() as usize).min(max_col);
        let row = ((local_y / metrics.line_height.max(1.0)).floor() as usize).min(max_row);

        GridPoint { col, row }
    }

    fn cursor_rect(&self, element_bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        let metrics = self.metrics.get();
        let snapshot = self.emulator.render_snapshot();
        let (col, row) = snapshot.cursor;
        let x = element_bounds.origin.x + px(PADDING_X_PX + f32::from(col) * metrics.cell_width);
        let y = element_bounds.origin.y + px(PADDING_Y_PX + f32::from(row) * metrics.line_height);
        Bounds::new(
            point(x, y),
            size(px(metrics.cell_width), px(metrics.line_height)),
        )
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<TerminalViewEvent> for TerminalView {}

impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let marked = self.marked_text.as_deref()?;
        let utf16_len = marked.encode_utf16().count();
        let start = range_utf16.start.min(utf16_len);
        let end = range_utf16.end.min(utf16_len);
        *adjusted_range = Some(start..end);
        Some(slice_utf16(marked, start..end))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self.marked_selected_range_utf16.clone().unwrap_or(0..0);
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let marked = self.marked_text.as_deref()?;
        if marked.is_empty() {
            None
        } else {
            Some(0..marked.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked_text = None;
        self.marked_selected_range_utf16 = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text = None;
        self.marked_selected_range_utf16 = None;
        if !text.is_empty() {
            self.send_user_input(text.as_bytes().to_vec(), cx);
        } else {
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if new_text.is_empty() {
            self.marked_text = None;
            self.marked_selected_range_utf16 = None;
        } else {
            let utf16_len = new_text.encode_utf16().count();
            self.marked_text = Some(new_text.to_owned());
            self.marked_selected_range_utf16 =
                Some(new_selected_range_utf16.unwrap_or(utf16_len..utf16_len));
        }
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(self.cursor_rect(element_bounds))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view_entity = cx.entity().clone();
        let focus_handle = self.focus_handle.clone();
        let is_focused = focus_handle.is_focused(window);
        let emulator = self.emulator.clone();
        let font_family = self.font_family.clone();
        let font_size_px = self.font_size_px;
        let selection = self.selection;
        let marked_text = self.marked_text.clone();
        let metrics_cell = self.metrics.clone();

        let term_canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                // Background fill (#090A0D)
                window.paint_quad(fill(bounds, rgb_u8(palette::BG)));

                let font_size = px(font_size_px);
                let base_font = Font {
                    family: font_family.clone(),
                    weight: FontWeight::NORMAL,
                    style: FontStyle::Normal,
                    ..Default::default()
                };
                let font_id = window.text_system().resolve_font(&base_font);
                let cell_width: f32 = window
                    .text_system()
                    .advance(font_id, font_size, 'M')
                    .map(|advance| advance.width.into())
                    .unwrap_or(font_size_px * 0.6)
                    .max(1.0);
                let line_height: f32 = (font_size_px * LINE_HEIGHT_RATIO).max(1.0);

                metrics_cell.set(LayoutMetrics {
                    bounds,
                    cell_width,
                    line_height,
                });

                // Calculate terminal grid dimensions from container bounds.
                let bounds_w: f32 = bounds.size.width.into();
                let bounds_h: f32 = bounds.size.height.into();
                let inner_w = (bounds_w - PADDING_X_PX * 2.0).max(cell_width);
                let inner_h = (bounds_h - PADDING_Y_PX * 2.0).max(line_height);
                let target_cols = ((inner_w / cell_width).floor() as u16).clamp(MIN_COLS, MAX_COLS);
                let target_rows =
                    ((inner_h / line_height).floor() as u16).clamp(MIN_ROWS, MAX_ROWS);

                if emulator.dimensions() != (target_cols, target_rows) {
                    emulator.resize(target_cols, target_rows);
                    let entity_for_resize = view_entity.clone();
                    window.defer(cx, move |_window, cx| {
                        entity_for_resize.update(cx, |_this, cx| {
                            cx.emit(TerminalViewEvent::Resize {
                                cols: target_cols,
                                rows: target_rows,
                            });
                        });
                    });
                }

                // Register IME input handler when focused.
                if is_focused {
                    window.handle_input(
                        &focus_handle,
                        ElementInputHandler::new(bounds, view_entity.clone()),
                        cx,
                    );
                }

                let snapshot = emulator.render_snapshot();
                let origin_x: f32 = bounds.origin.x.into();
                let origin_y: f32 = bounds.origin.y.into();
                let norm_selection = selection.map(|(a, b)| if a <= b { (a, b) } else { (b, a) });
                let selection_color = rgba(0x38BD_F844);

                for (row_idx, line) in snapshot.lines.iter().enumerate() {
                    let row_y = origin_y + PADDING_Y_PX + row_idx as f32 * line_height;

                    // Paint drag selection background for this row.
                    if let Some((sel_start, sel_end)) = norm_selection
                        && row_idx >= sel_start.row
                        && row_idx <= sel_end.row
                    {
                        let start_col = if row_idx == sel_start.row {
                            sel_start.col
                        } else {
                            0
                        };
                        let end_col = if row_idx == sel_end.row {
                            sel_end.col + 1
                        } else {
                            usize::from(snapshot.cols)
                        };
                        if end_col > start_col {
                            let sx = origin_x + PADDING_X_PX + start_col as f32 * cell_width;
                            let sw = (end_col - start_col) as f32 * cell_width;
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(px(sx), px(row_y)),
                                    size(px(sw), px(line_height)),
                                ),
                                selection_color,
                            ));
                        }
                    }

                    if line.spans.is_empty() {
                        continue;
                    }

                    let mut text_buf = String::new();
                    let mut runs = Vec::with_capacity(line.spans.len());
                    for span in &line.spans {
                        if span.text.is_empty() {
                            continue;
                        }
                        text_buf.push_str(&span.text);
                        runs.push(TextRun {
                            len: span.text.len(),
                            font: Font {
                                family: font_family.clone(),
                                weight: if span.bold {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                },
                                style: if span.italic {
                                    FontStyle::Italic
                                } else {
                                    FontStyle::Normal
                                },
                                ..Default::default()
                            },
                            color: rgb_u8(span.fg),
                            background_color: span.bg.map(rgb_u8),
                            underline: span.underline.then(|| UnderlineStyle {
                                thickness: px(1.0),
                                color: Some(rgb_u8(span.fg)),
                                wavy: false,
                            }),
                            strikethrough: None,
                        });
                    }

                    if text_buf.is_empty() || runs.is_empty() {
                        continue;
                    }

                    let shaped = window.text_system().shape_line(
                        SharedString::from(text_buf),
                        font_size,
                        &runs,
                        None,
                    );
                    let line_origin = point(px(origin_x + PADDING_X_PX), px(row_y));
                    let _ = shaped.paint(
                        line_origin,
                        px(line_height),
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }

                // Paint crisp cyan block cursor (#38BDF8) when visible.
                if snapshot.cursor_visible {
                    let (col, row) = snapshot.cursor;
                    let cx_px = origin_x + PADDING_X_PX + f32::from(col) * cell_width;
                    let cy_px = origin_y + PADDING_Y_PX + f32::from(row) * line_height;
                    let cursor_bounds = Bounds::new(
                        point(px(cx_px), px(cy_px)),
                        size(px(cell_width), px(line_height)),
                    );

                    if is_focused {
                        window.paint_quad(fill(cursor_bounds, rgba(0x38BD_F8CC)));
                    } else {
                        window.paint_quad(outline(
                            cursor_bounds,
                            rgb_u8(palette::CURSOR),
                            BorderStyle::Solid,
                        ));
                    }

                    // Overlay active IME composition preedit text at the cursor.
                    if let Some(preedit) = marked_text.as_deref()
                        && !preedit.is_empty()
                    {
                        let run = TextRun {
                            len: preedit.len(),
                            font: base_font.clone(),
                            color: rgb_u8(palette::FG),
                            background_color: Some(rgb_u8(palette::BLACK)),
                            underline: Some(UnderlineStyle {
                                thickness: px(1.0),
                                color: Some(rgb_u8(palette::CYAN)),
                                wavy: false,
                            }),
                            strikethrough: None,
                        };
                        let shaped = window.text_system().shape_line(
                            SharedString::from(preedit.to_owned()),
                            font_size,
                            &[run],
                            None,
                        );
                        let _ = shaped.paint(
                            point(px(cx_px), px(cy_px)),
                            px(line_height),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
            },
        )
        .size_full();

        div()
            .id("harbor-terminal-view")
            .size_full()
            .bg(rgb(0x090A0D))
            .track_focus(&self.focus_handle)
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .child(term_canvas)
    }
}

fn default_mono_font_family() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}

fn is_non_printable_key(lower_key: &str) -> bool {
    matches!(
        lower_key,
        "enter"
            | "return"
            | "backspace"
            | "tab"
            | "escape"
            | "esc"
            | "up"
            | "down"
            | "left"
            | "right"
            | "home"
            | "end"
            | "insert"
            | "delete"
            | "pageup"
            | "pagedown"
            | "f1"
            | "f2"
            | "f3"
            | "f4"
            | "f5"
            | "f6"
            | "f7"
            | "f8"
            | "f9"
            | "f10"
            | "f11"
            | "f12"
    )
}

fn rgb_u8(color: [u8; 3]) -> Hsla {
    let hex = ((color[0] as u32) << 16) | ((color[1] as u32) << 8) | (color[2] as u32);
    rgb(hex).into()
}

fn slice_utf16(text: &str, range: Range<usize>) -> String {
    let units: Vec<u16> = text
        .encode_utf16()
        .skip(range.start)
        .take(range.end.saturating_sub(range.start))
        .collect();
    String::from_utf16_lossy(&units)
}
