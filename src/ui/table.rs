//! The session table: one row per session, with columns chosen to fit the
//! terminal width.

use super::app::App;
use super::draw::{bar, panel};
use super::style::*;
use crate::format;
use crate::snapshot::Session;
use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const SPARK: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// A table column, chosen by `columns` for the available width.
#[derive(Clone, Copy)]
enum Col {
    Marker,
    Session(u16),
    Status,
    /// Bar width, and whether to show `used/window`.
    Context(u16, bool),
    Trend(u16),
    Out,
    CacheRead,
    Agents,
    Last,
}

impl Col {
    fn width(self) -> u16 {
        match self {
            Col::Marker => 1,
            Col::Session(w) => w,
            Col::Status => 8,
            Col::Context(bar, true) => bar + 15,
            Col::Context(bar, false) => bar + 11,
            Col::Trend(w) => w,
            Col::Out => 5,
            Col::CacheRead => 8,
            Col::Agents => 6,
            Col::Last => 4,
        }
    }

    fn header(self) -> Cell<'static> {
        let right = |t: &'static str| Cell::from(Line::from(t).right_aligned());
        match self {
            Col::Marker => Cell::from(""),
            Col::Session(_) => Cell::from("Session"),
            Col::Status => Cell::from("Status"),
            Col::Context(..) => Cell::from("Context"),
            Col::Trend(_) => Cell::from("Trend"),
            Col::Out => right("Out"),
            Col::CacheRead => right("Cache rd"),
            Col::Agents => right("Agents"),
            Col::Last => right("Last"),
        }
    }
}

/// Picks columns for a table `inner` cells wide. Session takes what is left.
fn columns(inner: u16) -> Vec<Col> {
    let context = match inner {
        w if w >= 100 => Col::Context(14, true),
        w if w >= 70 => Col::Context(10, true),
        _ => Col::Context(6, false),
    };
    let mut cols = vec![Col::Marker, Col::Session(0), Col::Status, context];
    match inner {
        w if w >= 130 => cols.push(Col::Trend(16)),
        w if w >= 110 => cols.push(Col::Trend(12)),
        w if w >= 74 => cols.push(Col::Trend(6)),
        _ => {}
    }
    cols.push(Col::Out);
    if inner >= 120 {
        cols.push(Col::CacheRead);
    }
    if inner >= 100 {
        cols.push(Col::Agents);
    }
    cols.push(Col::Last);
    let used: u16 = cols.iter().map(|c| c.width()).sum::<u16>() + cols.len() as u16 - 1;
    cols[1] = Col::Session(inner.saturating_sub(used).max(8));
    cols
}

pub fn draw(frame: &mut Frame, app: &mut App, area: Rect) {
    let rows = app.visible();
    let plural = if rows.len() == 1 { "" } else { "s" };
    let mut title = format!(
        " {} session{plural} · sorted by {}",
        rows.len(),
        app.sort.label()
    );
    if !app.filter.is_empty() {
        title.push_str(&format!(" · matching “{}”", app.filter));
    }
    if app.all_history {
        title.push_str(" · all history");
    }
    title.push(' ');
    let block = panel(Line::styled(title, Style::new().fg(LABEL)));
    let inner = block.inner(area);

    if rows.is_empty() {
        let message = empty_message(app);
        frame.render_widget(
            Paragraph::new(Line::styled(message, Style::new().fg(DIM))).block(block),
            area,
        );
        app.table_rows = Rect::default();
        return;
    }

    let cols = columns(inner.width);
    let selected = app.selected_index();
    let table_rows: Vec<Row> = rows
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let cells = cols
                .iter()
                .map(|&c| cell(c, s, Some(i) == selected, app.tick, app.view().generated_at));
            let row = Row::new(cells.collect::<Vec<_>>());
            if Some(i) == selected {
                row.style(Style::new().bg(SELECTED_BG))
            } else {
                row
            }
        })
        .collect();
    let widths: Vec<Constraint> = cols.iter().map(|c| Constraint::Length(c.width())).collect();
    let table = Table::new(table_rows, widths)
        .header(Row::new(cols.iter().map(|c| c.header())).style(Style::new().fg(LABEL)))
        .column_spacing(1)
        .block(block);

    let mut state = TableState::default()
        .with_offset(app.table_offset)
        .with_selected(selected);
    frame.render_stateful_widget(table, area, &mut state);
    app.table_offset = state.offset();
    // Where data rows start, for mapping mouse clicks to rows.
    app.table_rows = Rect {
        y: inner.y + 1,
        height: inner.height.saturating_sub(1),
        ..inner
    };
}

fn empty_message(app: &App) -> String {
    let view = app.view();
    if !view.config_found {
        return format!(
            "Claude Code not found: no folder at {}",
            crate::config_dir::tilde(view.config_dir.as_ref())
        );
    }
    if !app.filter.is_empty() {
        return format!("No sessions match “{}”", app.filter);
    }
    if !app.show_closed && !view.sessions.is_empty() {
        return "No running sessions. Press c to show closed ones.".to_string();
    }
    if app.all_history {
        return "No sessions found".to_string();
    }
    format!("No sessions {}", app.since_label)
}

fn cell(col: Col, s: &Session, selected: bool, tick: usize, now: u64) -> Cell<'static> {
    let dim = if s.running {
        Style::new()
    } else {
        Style::new().fg(DIM)
    };
    match col {
        Col::Marker if selected => Cell::from(Span::styled("▌", Style::new().fg(ACCENT))),
        Col::Marker => Cell::from(""),
        Col::Session(width) => Cell::from(session_name(s, width as usize, dim)),
        Col::Status => Cell::from(status(s, tick)),
        Col::Context(bar_width, show_window) => Cell::from(context(
            s,
            bar_width as usize,
            show_window,
            col.width() as usize,
        )),
        Col::Trend(width) => Cell::from(sparkline(&s.history, s.context_window, width as usize)),
        Col::Out => right(format::tokens(s.all_output()), dim),
        Col::CacheRead => right(format::tokens(s.totals.cache_read), dim),
        Col::Agents => match s.subagents {
            0 => right("·".to_string(), Style::new().fg(LABEL)),
            n => right(n.to_string(), dim),
        },
        Col::Last => right(
            format::ago(now.saturating_sub(s.last_active)),
            Style::new().fg(LABEL),
        ),
    }
}

fn right(text: String, style: Style) -> Cell<'static> {
    Cell::from(Line::styled(text, style).right_aligned())
}

/// The session name, then the folder's last part in grey if the name does
/// not already say it.
fn session_name(s: &Session, width: usize, dim: Style) -> Line<'static> {
    let name_style = if s.running {
        dim.add_modifier(Modifier::BOLD)
    } else {
        dim
    };
    let name = format::truncate(&s.name, width);
    let mut spans = vec![Span::styled(name.clone(), name_style)];
    let base = s
        .folder
        .as_deref()
        .and_then(|f| f.rsplit('/').find(|p| !p.is_empty()));
    if let Some(base) = base
        && !s.name.contains(base)
    {
        let room = width.saturating_sub(name.chars().count() + 2);
        if room >= 4 {
            spans.push(Span::styled(
                format!("  {}", format::truncate(base, room)),
                Style::new().fg(FAINT),
            ));
        }
    }
    Line::from(spans)
}

pub fn status(s: &Session, tick: usize) -> Line<'static> {
    match s.status.as_str() {
        "busy" => Line::styled(
            format!("{} busy", SPINNER[tick % SPINNER.len()]),
            Style::new().fg(BUSY).add_modifier(Modifier::BOLD),
        ),
        "closed" => Line::styled("○ closed", Style::new().fg(DIM)),
        other => Line::styled(
            format!("● {}", format::truncate(other, 6)),
            Style::new().fg(OK),
        ),
    }
}

/// Bar, `used/window` and percent; or the compaction note.
fn context(s: &Session, bar_width: usize, show_window: bool, width: usize) -> Line<'static> {
    if s.compacted {
        return Line::styled(
            format::truncate("compacted, waiting for next turn", width),
            Style::new().fg(LABEL).add_modifier(Modifier::ITALIC),
        );
    }
    let fraction = s.context_fraction();
    let mut spans = bar(fraction, bar_width);
    let text_style = if s.running {
        Style::new().add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(DIM)
    };
    if show_window {
        let used = format!(
            "{}/{}",
            format::tokens(s.context),
            format::tokens(s.context_window)
        );
        spans.push(Span::styled(format!(" {used:>9}"), text_style));
    } else {
        spans.push(Span::styled(
            format!(" {:>5}", format::tokens(s.context)),
            text_style,
        ));
    }
    let percent_style = if s.running {
        Style::new().fg(level_color(fraction))
    } else {
        Style::new().fg(DIM)
    };
    spans.push(Span::styled(
        format!(" {:>3.0}%", fraction * 100.0),
        percent_style,
    ));
    Line::from(spans)
}

/// The latest `width` context samples as a sparkline, coloured by level and
/// right-aligned so the newest sample is always in the same place.
fn sparkline(history: &[u64], window: u64, width: usize) -> Line<'static> {
    let recent = &history[history.len().saturating_sub(width)..];
    let mut spans = vec![Span::raw(" ".repeat(width - recent.len()))];
    for &value in recent {
        let fraction = if window == 0 {
            0.0
        } else {
            value as f64 / window as f64
        };
        let index = ((fraction * 8.0).round() as usize).clamp(1, 8);
        spans.push(Span::styled(
            SPARK[index],
            Style::new().fg(level_color(fraction)),
        ));
    }
    Line::from(spans)
}
