//! Colours, in one place. 256-colour indexes, which every modern terminal
//! supports; the values follow `reference/dashboard.py`.

use crate::format::{self, Level};
use ratatui::style::Color;

pub const ACCENT: Color = Color::Indexed(172); // orange: selection marker, logo
pub const BUSY: Color = Color::Indexed(33); // blue: busy sessions
pub const OK: Color = Color::Indexed(34); // green: idle, low context
pub const WARN: Color = Color::Indexed(178); // yellow: context 60–85%
pub const HOT: Color = Color::Indexed(160); // red: context above 85%
pub const BORDER: Color = Color::Indexed(240);
pub const LABEL: Color = Color::Indexed(247); // labels, column headers
pub const DIM: Color = Color::Indexed(244); // closed sessions, hints
pub const FAINT: Color = Color::Indexed(243); // folder after the name
pub const EMPTY_BAR: Color = Color::Indexed(237);
pub const SELECTED_BG: Color = Color::Indexed(235);

pub fn level_color(fraction: f64) -> Color {
    match format::level(fraction) {
        Level::Ok => OK,
        Level::Warn => WARN,
        Level::Hot => HOT,
    }
}
