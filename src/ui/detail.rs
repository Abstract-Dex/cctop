//! The detail pane for the selected session: where its context goes, its
//! token totals, and (on wide terminals) its id, folder, model and process.

use super::app::App;
use super::draw::{bar, panel};
use super::style::*;
use crate::format::tokens;
use crate::snapshot::Session;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let Some(s) = app.selected() else {
        let block = panel(Line::raw(""));
        frame.render_widget(
            Paragraph::new(Line::styled("Nothing selected", Style::new().fg(DIM))).block(block),
            area,
        );
        return;
    };
    let title = Line::from(vec![
        Span::styled(" ▌ ", Style::new().fg(ACCENT)),
        Span::styled(
            format!("{} ", s.name),
            Style::new().add_modifier(Modifier::BOLD),
        ),
    ]);
    let block = panel(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width >= 116 {
        // The info column fits a full session id; the numbers get the rest.
        let [left, right] = Layout::horizontal([Constraint::Length(46), Constraint::Fill(1)])
            .spacing(3)
            .areas(inner);
        frame.render_widget(Paragraph::new(numbers(s, right.width, false)), right);
        frame.render_widget(Paragraph::new(info(s)), left);
    } else {
        frame.render_widget(Paragraph::new(numbers(s, inner.width, true)), inner);
    }
}

fn label(text: &str) -> Span<'static> {
    Span::styled(format!("{text:<9}"), Style::new().fg(LABEL))
}

fn value(text: String) -> Span<'static> {
    Span::styled(
        format!("{text:>6}  "),
        Style::new().add_modifier(Modifier::BOLD),
    )
}

fn note(text: String) -> Span<'static> {
    Span::styled(text, Style::new().fg(DIM))
}

/// Context and token lines, as in the PLAN mock. `with_calls` adds the API
/// call count when there is no info column to show it.
fn numbers(s: &Session, width: u16, with_calls: bool) -> Vec<Line<'static>> {
    let fraction = s.context_fraction();
    let context = if s.compacted {
        Line::from(vec![
            label("context"),
            value("—".into()),
            note("compacted, waiting for next turn".into()),
        ])
    } else {
        let bar_width = (width as usize).saturating_sub(17 + 18).clamp(6, 20);
        let mut spans = vec![label("context"), value(tokens(s.context))];
        spans.extend(bar(fraction, bar_width));
        spans.push(Span::styled(
            format!(" {:.1}% of {}", fraction * 100.0, tokens(s.context_window)),
            Style::new().fg(level_color(fraction)),
        ));
        Line::from(spans)
    };
    let t = &s.totals;
    let mut session = format!(
        "output · {} input · {} cache read",
        tokens(t.input + t.cache_write),
        tokens(t.cache_read),
    );
    if with_calls {
        session.push_str(&format!(" · {} API calls", s.api_calls));
    }
    let subagents = match s.subagents {
        0 => Line::from(vec![label("subagents"), value("—".into())]),
        n => Line::from(vec![
            label("subagents"),
            value(tokens(s.subagent_totals.output)),
            note(format!(
                "output across {n} transcript{}",
                if n == 1 { "" } else { "s" }
            )),
        ]),
    };
    vec![
        context,
        Line::from(vec![
            label("  cached"),
            value(tokens(s.last_turn.cache_read)),
            note("read from cache last turn".into()),
        ]),
        Line::from(vec![
            label("  new"),
            value(tokens(s.last_turn.input + s.last_turn.cache_write)),
            note("added last turn".into()),
        ]),
        Line::from(vec![
            label("session"),
            value(tokens(t.output)),
            note(session),
        ]),
        subagents,
    ]
}

/// Identity lines, shown on wide terminals only.
fn info(s: &Session) -> Vec<Line<'static>> {
    let row = |name: &str, text: String| Line::from(vec![label(name), Span::raw(text)]);
    let folder = s
        .folder
        .as_deref()
        .map(|f| crate::config_dir::tilde(f.as_ref()));
    let mut model = s.model.clone().unwrap_or_else(|| "—".into());
    if let Some(v) = &s.version {
        model.push_str(&format!(" · v{v}"));
    }
    let process = match (s.pid, &s.entrypoint) {
        (Some(pid), Some(e)) => format!("pid {pid} · {e}"),
        (Some(pid), None) => format!("pid {pid}"),
        _ => "not running".into(),
    };
    let activity = format!(
        "{} API calls · {} compaction{}",
        s.api_calls,
        s.compactions,
        if s.compactions == 1 { "" } else { "s" }
    );
    vec![
        row("id", s.id.clone()),
        row("folder", folder.unwrap_or_else(|| "—".into())),
        row("model", model),
        row("process", process),
        row("activity", activity),
    ]
}
