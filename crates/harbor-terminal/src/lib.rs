#![forbid(unsafe_code)]

pub mod emulator;
pub mod history;
pub mod keymap;
pub mod osc7;
pub mod paste_guard;
pub mod view;

pub use emulator::{
    DEFAULT_SCROLLBACK_LINES, GridPoint, HarborTermListener, MAX_COLS, MAX_ROWS, MIN_COLS,
    MIN_ROWS, RenderedLine, RenderedSpan, TerminalEmulator, TerminalGridSnapshot, palette,
};
pub use history::{
    CommandHistoryEntry, CommandHistoryStore, DEFAULT_MAX_HISTORY_PER_SERVER, SafeCommandTracker,
    fuzzy_command_score,
};
pub use keymap::encode_keystroke;
pub use osc7::{Osc7Scanner, parse_osc7_working_directory};
pub use paste_guard::{
    PASTE_CONFIRM_BYTES, PasteInspection, exceeds_terminal_paste_limit, inspect_paste,
};
pub use view::{TerminalView, TerminalViewEvent};
