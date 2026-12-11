//! The bottom line (key hints, a status message, or a prompt) and the `?`
//! help overlay.

use super::app::App;
use super::style::*;
use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

const KEYS: &[(&str, &str)] = &[
    ("↑↓", "select"),
    ("⏎", "open"),
    ("/", "filter"),
    ("s", "sort"),
    ("c", "closed"),
    ("a", "all"),
    ("p", "private"),
    ("?", "help"),
    ("q", "quit"),
];

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let line = if app.editing_filter {
        Line::from(vec![
            Span::styled(" / ", Style::new().add_modifier(Modifier::BOLD)),
            Span::raw(app.filter.clone()),
            Span::styled("▏", Style::new().fg(ACCENT)),
            Span::styled("  ⏎ done · esc clear", Style::new().fg(DIM)),
        ])
    } else if let Some(message) = &app.message {
        Line::styled(format!(" {message}"), Style::new().fg(LABEL))
    } else {
        let mut spans = Vec::new();
        for (key, what) in KEYS {
            spans.push(Span::styled(
                format!(" {key}"),
                Style::new().add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(format!(" {what} "), Style::new().fg(DIM)));
        }
        Line::from(spans)
    };
    frame.render_widget(Paragraph::new(line), area);
}

const HELP: &[(&str, &str)] = &[
    ("↑ ↓  j k", "select a session"),
    ("⏎  double-click", "open it with claude --resume"),
    ("/", "filter by name or folder (esc clears)"),
    ("s", "cycle sort: recent, context %, output, folder"),
    ("c", "show or hide closed sessions"),
    ("a", "toggle --since window and all history"),
    ("p", "privacy mode: hide names and folders"),
    ("?", "show or hide this help"),
    ("q  ctrl-c", "quit"),
];

pub fn draw_help(frame: &mut Frame, area: Rect) {
    let mut lines: Vec<Line> = HELP
        .iter()
        .map(|(key, what)| {
            Line::from(vec![
                Span::styled(
                    format!("{key:<16}"),
                    Style::new().add_modifier(Modifier::BOLD),
                ),
                Span::styled(*what, Style::new().fg(LABEL)),
            ])
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        "Mouse: click selects, scroll moves. To select text, hold",
        Style::new().fg(DIM),
    ));
    lines.push(Line::styled(
        "Option (macOS) or Shift (most Linux terminals).",
        Style::new().fg(DIM),
    ));
    lines.push(Line::styled(
        "Token counts come from local files; they are not billing figures.",
        Style::new().fg(DIM),
    ));

    let width = 72.min(area.width);
    let height = (lines.len() as u16 + 2).min(area.height);
    let [popup] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(area);
    let [popup] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(popup);
    let block = super::draw::panel(Line::styled(
        " Help ",
        Style::new().add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Clear, popup);
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}
