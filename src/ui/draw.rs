//! Renders one frame: header, session table, detail pane and footer, in the
//! layout of the mock in `docs/PLAN.md`. Columns drop as the terminal narrows
//! so it stays usable at 80×24.

use super::app::App;
use super::detail;
use super::style::*;
use crate::format;
use crate::snapshot::Session;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Padding, Paragraph};

/// Draws the whole screen. `clock` is the local time shown in the header.
pub fn draw(frame: &mut Frame, app: &mut App, clock: &str) {
    let area = frame.area();
    // Below ~16 rows the detail pane would squeeze the table to nothing.
    let detail_height = if area.height >= 16 { 7 } else { 0 };
    let [header, table, detail_area, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(detail_height),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_header(frame, app, header, clock);
    super::table::draw(frame, app, table);
    if detail_height > 0 {
        detail::draw(frame, app, detail_area);
    }
    super::footer::draw(frame, app, footer);
    if app.help {
        super::footer::draw_help(frame, area);
    }
}

pub fn panel(title: Line<'static>) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(BORDER))
        .title(title)
        .padding(Padding::horizontal(1))
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect, clock: &str) {
    let view = app.view();
    let running: Vec<&Session> = view.running().collect();
    let busy = running.iter().filter(|s| s.status == "busy").count();
    let held: u64 = running.iter().map(|s| s.context).sum();
    let output: u64 = view.sessions.iter().map(Session::all_output).sum();
    let fullest = running
        .iter()
        .filter(|s| !s.compacted)
        .max_by(|a, b| a.context_fraction().total_cmp(&b.context_fraction()));

    let gap = || Span::raw("   ");
    let mut stats = vec![
        Span::styled(
            running.len().to_string(),
            Style::new().add_modifier(Modifier::BOLD),
        ),
        Span::styled(" running", Style::new().fg(LABEL)),
        gap(),
        Span::styled(
            busy.to_string(),
            Style::new().fg(BUSY).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" busy", Style::new().fg(LABEL)),
        gap(),
        Span::styled(
            format::tokens(held),
            Style::new().add_modifier(Modifier::BOLD),
        ),
        Span::styled(" context held", Style::new().fg(LABEL)),
        gap(),
        Span::styled(
            format::tokens(output),
            Style::new().add_modifier(Modifier::BOLD),
        ),
        Span::styled(" output", Style::new().fg(LABEL)),
    ];
    if let Some(s) = fullest {
        let fraction = s.context_fraction();
        stats.extend([
            gap(),
            Span::styled(
                format!("{:.0}%", fraction * 100.0),
                Style::new()
                    .fg(level_color(fraction))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" fullest: ", Style::new().fg(LABEL)),
            Span::raw(s.name.clone()),
        ]);
    }

    let mut title = vec![
        Span::styled(" ◆ ", Style::new().fg(ACCENT)),
        Span::styled("cctop ", Style::new().add_modifier(Modifier::BOLD)),
    ];
    if app.private {
        title.push(Span::styled("private ", Style::new().fg(ACCENT)));
    }
    let mut subtitle = String::from(" ");
    if !app.signed_in {
        subtitle.push_str("not signed in · ");
    }
    subtitle.push_str(&format!(
        "{} · {clock} ",
        crate::config_dir::tilde(view.config_dir.as_ref())
    ));
    let block = panel(Line::from(title))
        .title_bottom(Line::styled(subtitle, Style::new().fg(DIM)).right_aligned());
    frame.render_widget(Paragraph::new(Line::from(stats)).block(block), area);
}

/// A horizontal bar `width` cells wide, filled to `fraction`.
pub fn bar(fraction: f64, width: usize) -> Vec<Span<'static>> {
    let filled = ((fraction.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    vec![
        Span::styled("━".repeat(filled), Style::new().fg(level_color(fraction))),
        Span::styled("━".repeat(width - filled), Style::new().fg(EMPTY_BAR)),
    ]
}
