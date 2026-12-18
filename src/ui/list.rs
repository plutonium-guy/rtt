use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Cell, Paragraph, Row, Table, TableState},
};

use super::{ACCENT, DIM, OK, SEL_BG, WARN, dim, hit, key, state_icon, tilde, title};
use crate::{
    app::{App, Click},
    engine::{TorrentState, TorrentView},
    fmt,
};

/// Text progress bar, e.g. `██████░░░░ 62%`.
pub(crate) fn bar(ratio: f64, width: usize) -> String {
    let filled = ((ratio * width as f64).round() as usize).min(width);
    format!("{}{} {:>3}%", "█".repeat(filled), "░".repeat(width - filled), (ratio * 100.0).floor() as u32)
}

const DASH: &str = "—";

fn speed_or_dash(v: f64) -> String {
    if v > 0.0 { fmt::speed(v) } else { DASH.into() }
}

pub(crate) fn eta_text(t: &TorrentView) -> String {
    match t.state {
        TorrentState::Done => "done".into(),
        TorrentState::Live if t.eta.is_some() => fmt::eta(t.eta),
        TorrentState::Live => "stalled".into(),
        _ => DASH.into(),
    }
}

/// Optional columns that fit in `width`, most important kept longest.
struct Cols {
    size: bool,
    up: bool,
    eta: bool,
    peers: bool,
    state: bool,
}

impl Cols {
    fn for_width(w: u16) -> Self {
        Self { size: w >= 70, eta: w >= 76, up: w >= 92, peers: w >= 100, state: w >= 112 }
    }
}

fn row<'a>(t: &'a TorrentView, c: &Cols) -> Row<'a> {
    let (icon, color) = state_icon(t.state);
    let mut cells = vec![
        Cell::from(Span::styled(format!(" {icon}"), Style::new().fg(color).add_modifier(Modifier::BOLD))),
        Cell::from(t.name.as_str()),
        Cell::from(Span::styled(bar(t.ratio(), 12), Style::new().fg(color))),
    ];
    if c.size {
        cells.push(Cell::from(fmt::bytes(t.total)));
    }
    let sp = |v: f64, col| Cell::from(Span::styled(speed_or_dash(v), Style::new().fg(if v > 0.0 { col } else { DIM })));
    cells.push(sp(t.down_mib_s, OK));
    if c.up {
        cells.push(sp(t.up_mib_s, WARN));
    }
    if c.eta {
        cells.push(Cell::from(eta_text(t)));
    }
    if c.peers {
        cells.push(Cell::from(if t.peers_live > 0 { t.peers_live.to_string() } else { DASH.into() }));
    }
    if c.state {
        cells.push(Cell::from(Span::styled(t.state.label(), Style::new().fg(color))));
    }
    Row::new(cells)
}

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let heading = format!("Torrents ({})", app.torrents.len());
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .title(title(&heading));
    let c = Cols::for_width(area.width);
    let mut header = vec!["", "Name", "Progress"];
    let mut widths = vec![Constraint::Length(2), Constraint::Fill(1), Constraint::Length(17)];
    let mut add = |on: bool, h: &'static str, w: u16| {
        if on {
            header.push(h);
            widths.push(Constraint::Length(w));
        }
    };
    add(c.size, "Size", 10);
    add(true, "↓ Down", 11);
    add(c.up, "↑ Up", 11);
    add(c.eta, "ETA", 8);
    add(c.peers, "Peers", 6);
    add(c.state, "State", 11);

    let table = Table::new(app.torrents.iter().map(|t| row(t, &c)), widths)
        .header(Row::new(header).style(Style::new().fg(DIM).add_modifier(Modifier::BOLD)))
        .block(block)
        .column_spacing(1)
        .row_highlight_style(Style::new().bg(SEL_BG).add_modifier(Modifier::BOLD));
    let mut st = TableState::default().with_selected(Some(app.selected));
    f.render_stateful_widget(table, area, &mut st);
    // Rows start below the border and header; mirror the table's scroll offset.
    let visible = area.height.saturating_sub(3) as usize;
    for i in 0..visible.min(app.torrents.len().saturating_sub(st.offset())) {
        let r = Rect::new(area.x + 1, area.y + 2 + i as u16, area.width.saturating_sub(2), 1);
        hit(&app.hits, r, Click::Row(st.offset() + i));
    }
}

pub fn welcome(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(DIM));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let row = |k: &str, text: &str| Line::from(vec![key(&format!("{k:>8}")), Span::raw("   "), Span::raw(text.to_owned())]);
    let lines = vec![
        Line::from(Span::styled("No torrents yet", Style::new().fg(ACCENT).add_modifier(Modifier::BOLD))),
        Line::raw(""),
        row("a", "add a .torrent file or magnet link"),
        row("paste", "drop a .torrent file or paste a magnet into this window"),
        row("?", "all shortcuts"),
        Line::raw(""),
        Line::from(vec![dim("Downloads go to "), Span::raw(tilde(&app.default_dir)), dim(" — you can pick another folder when adding")]),
    ];
    let h = lines.len() as u16;
    let w = lines.iter().map(|l| l.width() as u16).max().unwrap_or(0);
    let [v] = Layout::vertical([Constraint::Length(h.min(inner.height))]).flex(Flex::Center).areas(inner);
    let [r] = Layout::horizontal([Constraint::Length(w.min(inner.width))]).flex(Flex::Center).areas(v);
    f.render_widget(Paragraph::new(lines), r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_shapes() {
        assert_eq!(bar(0.0, 4), "░░░░   0%");
        assert_eq!(bar(0.5, 4), "██░░  50%");
        assert_eq!(bar(1.0, 4), "████ 100%");
        assert_eq!(bar(0.999, 4), "████  99%");
    }
}
