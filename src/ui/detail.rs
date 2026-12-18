use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Cell, LineGauge, Paragraph, Row, Sparkline, Table, Wrap},
};

use super::{ACCENT, BAD, DIM, MainLayout, OK, SEL_BG, WARN, clickable_line, dim, list::{bar, eta_text}, state_icon, tab_label, tilde, title};
use crate::{
    app::{App, Click, DetailTab},
    engine::TorrentView,
    fmt,
};

pub fn draw(f: &mut Frame, app: &App, lay: &MainLayout) {
    let area = lay.detail;
    let Some(t) = app.selected_torrent() else { return };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .title(title(&t.name));
    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.height < 2 {
        return;
    }

    // Tab bar: " 1 Files " " 2 Speed " " 3 Info " — positions match MainLayout::tab_at.
    let mut parts = vec![];
    for (i, tab) in DetailTab::ALL.iter().enumerate() {
        if i > 0 {
            parts.push((Span::raw(" "), None));
        }
        let st = if *tab == app.detail_tab {
            Style::new().fg(ratatui::style::Color::Black).bg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(DIM)
        };
        parts.push((Span::styled(tab_label(i, *tab), st), Some(Click::Tab(*tab))));
    }
    clickable_line(f, lay.tabs, parts, &app.hits);

    let body = Rect::new(inner.x + 1, inner.y + 2, inner.width.saturating_sub(2), inner.height.saturating_sub(2));
    match app.detail_tab {
        DetailTab::Files => files(f, app, t, body),
        DetailTab::Peers => peers(f, app, t, body),
        DetailTab::Speed => speed(f, app, t, body),
        DetailTab::Info => info(f, t, body),
    }
}

fn overview(f: &mut Frame, t: &TorrentView, area: Rect) {
    let [head, g, stats] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let (icon, color) = state_icon(t.state);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("{icon} {}", t.state.label()), Style::new().fg(color).add_modifier(Modifier::BOLD)),
            Span::styled(format!("   {:.1}%", t.ratio() * 100.0), Style::new().add_modifier(Modifier::BOLD)),
            dim(format!("   {} of {}", fmt::bytes(t.done), fmt::bytes(t.total))),
        ])),
        head,
    );
    f.render_widget(
        LineGauge::default()
            .ratio(t.ratio())
            .label("")
            .filled_style(Style::new().fg(color))
            .unfilled_style(Style::new().fg(SEL_BG))
            .filled_symbol(ratatui::symbols::line::THICK_HORIZONTAL)
            .unfilled_symbol(ratatui::symbols::line::THICK_HORIZONTAL),
        g,
    );
    let ratio = if t.done == 0 { 0.0 } else { t.uploaded as f64 / t.done as f64 };
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("↓ {}", fmt::speed(t.down_mib_s)), Style::new().fg(OK)),
            dim("   "),
            Span::styled(format!("↑ {}", fmt::speed(t.up_mib_s)), Style::new().fg(WARN)),
            dim("   ETA "),
            Span::raw(eta_text(t)),
            dim("   peers "),
            Span::raw(format!("{}", t.peers_live)),
            dim(format!(" of {}", t.peers_seen)),
            dim("   ratio "),
            Span::raw(format!("{ratio:.2}")),
        ])),
        stats,
    );
}

fn files(f: &mut Frame, app: &App, t: &TorrentView, area: Rect) {
    if area.height < 5 {
        overview(f, t, area);
        return;
    }
    let [ov, _, head, list] =
        Layout::vertical([Constraint::Length(3), Constraint::Length(1), Constraint::Length(1), Constraint::Min(0)]).areas(area);
    overview(f, t, ov);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("Files ({})", t.file_count), Style::new().fg(DIM).add_modifier(Modifier::BOLD)),
            dim(format!("   in {}", tilde(&t.out_dir))),
        ])),
        head,
    );
    if t.files.is_empty() {
        let msg = if t.file_count == 0 { "resolving metadata…" } else { "loading…" };
        f.render_widget(Paragraph::new(dim(msg)), list);
        return;
    }
    let max_scroll = t.files.len().saturating_sub(list.height as usize);
    let skip = app.file_scroll.min(max_scroll);
    let w = list.width as usize;
    let lines: Vec<Line> = t
        .files
        .iter()
        .skip(skip)
        .take(list.height as usize)
        .map(|file| {
            let ratio = if file.len == 0 { 1.0 } else { file.done as f64 / file.len as f64 };
            let right = format!("{:>10}  {}", fmt::bytes(file.len), bar(ratio, 16));
            let name_w = w.saturating_sub(right.chars().count() + 2);
            let mut name: String = file.name.chars().take(name_w).collect();
            if file.name.chars().count() > name_w && name_w > 1 {
                name.pop();
                name.push('…');
            }
            let pad = name_w.saturating_sub(name.chars().count());
            let color = if ratio >= 1.0 { OK } else if file.done > 0 { WARN } else { DIM };
            Line::from(vec![Span::raw(name), Span::raw(" ".repeat(pad + 2)), Span::styled(right, Style::new().fg(color))])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), list);
    if t.files.len() > list.height as usize {
        let more = Span::styled(format!(" {}–{} of {} · J/K scroll ", skip + 1, skip + list.height as usize, t.files.len()), Style::new().fg(DIM));
        let r = Rect::new(list.x + list.width.saturating_sub(more.width() as u16), list.y + list.height, more.width() as u16, 1);
        if r.y < area.y + area.height + 1 {
            f.render_widget(Paragraph::new(more), r);
        }
    }
}

fn rate(bps: f64) -> String {
    if bps < 1.0 { "—".into() } else { format!("{}/s", fmt::bytes(bps as u64)) }
}

fn peers(f: &mut Frame, app: &App, t: &TorrentView, area: Rect) {
    if area.height < 2 {
        return;
    }
    let [head, table_area] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let incoming = t.peers.iter().filter(|p| p.incoming).count();
    let tcp = t.peers.iter().filter(|p| p.via == "TCP").count();
    let utp = t.peers.iter().filter(|p| p.via == "uTP").count();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("{} connected", t.peers.len()), Style::new().fg(OK).add_modifier(Modifier::BOLD)),
            dim(format!("   {} known · {tcp} TCP · {utp} uTP · {incoming} incoming", t.peers_seen)),
        ])),
        head,
    );
    if t.peers.is_empty() {
        let why = match t.state {
            crate::engine::TorrentState::Paused => "paused — no peer connections",
            crate::engine::TorrentState::Init => "checking existing data…",
            crate::engine::TorrentState::Error => "torrent failed — see Info",
            _ if t.file_count == 0 => "resolving metadata…",
            _ => "looking for peers…",
        };
        f.render_widget(Paragraph::new(dim(format!("\n{why}"))), table_area);
        return;
    }

    // Fastest first, then by amount received.
    let mut rows: Vec<(&crate::engine::PeerView, f64, f64)> =
        t.peers.iter().map(|p| { let (d, u) = app.peer_rate(t.id, &p.addr); (p, d, u) }).collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.downloaded.cmp(&a.0.downloaded)).then(a.0.addr.cmp(&b.0.addr)));

    let wide = table_area.width >= 96;
    let mid = table_area.width >= 72;
    let visible = table_area.height.saturating_sub(1) as usize;
    let skip = app.file_scroll.min(rows.len().saturating_sub(visible));
    let body = rows.iter().skip(skip).take(visible).map(|(p, d, u)| {
        let mut cells = vec![
            Cell::from(Line::from(vec![
                Span::raw(p.addr.clone()),
                if p.incoming { dim(" ←") } else { Span::raw("") },
            ])),
        ];
        if mid {
            cells.push(Cell::from(p.client.clone().unwrap_or_else(|| "—".into())));
        }
        cells.push(Cell::from(dim(p.via.clone())));
        cells.push(Cell::from(Span::styled(rate(*d), Style::new().fg(if *d >= 1.0 { OK } else { DIM }))));
        cells.push(Cell::from(Span::styled(rate(*u), Style::new().fg(if *u >= 1.0 { WARN } else { DIM }))));
        cells.push(Cell::from(fmt::bytes(p.downloaded)));
        if wide {
            cells.push(Cell::from(fmt::bytes(p.uploaded)));
            cells.push(Cell::from(p.pieces.to_string()));
        }
        Row::new(cells)
    });
    let mut header = vec!["Address"];
    let mut widths = vec![Constraint::Fill(1)];
    if mid {
        header.push("Client");
        widths.push(Constraint::Fill(1));
    }
    header.extend(["Via", "↓ Down", "↑ Up", "Received"]);
    widths.extend([Constraint::Length(5), Constraint::Length(11), Constraint::Length(11), Constraint::Length(10)]);
    if wide {
        header.extend(["Sent", "Pieces"]);
        widths.extend([Constraint::Length(10), Constraint::Length(6)]);
    }
    let table = Table::new(body, widths)
        .header(Row::new(header).style(Style::new().fg(DIM).add_modifier(Modifier::BOLD)))
        .column_spacing(1);
    f.render_widget(table, table_area);
    if rows.len() > visible && visible > 0 {
        let more = format!(" {}–{} of {} · J/K or wheel to scroll ", skip + 1, (skip + visible).min(rows.len()), rows.len());
        let w = more.chars().count() as u16;
        if head.width > w {
            f.render_widget(Paragraph::new(dim(more)), Rect::new(head.x + head.width - w, head.y, w, 1));
        }
    }
}

fn speed(f: &mut Frame, app: &App, t: &TorrentView, area: Rect) {
    let [d_label, d_area, u_label, u_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(2), Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    let take_last = |h: Option<&std::collections::VecDeque<u64>>| -> Vec<u64> {
        let v: Vec<u64> = h.map(|q| q.iter().copied().collect()).unwrap_or_default();
        v[v.len().saturating_sub(area.width as usize)..].to_vec()
    };
    let down = take_last(app.down_hist.get(&t.id));
    let up = take_last(app.up_hist.get(&t.id));
    let peak = |v: &[u64]| v.iter().copied().max().unwrap_or(0);
    // One scale for both graphs so heights are comparable; avoid a flat
    // line filling the box when speed is constant.
    let scale = peak(&down).max(peak(&up)).max(64 * 1024);

    let label = |arrow: &str, name: &str, cur: f64, pk: u64, color| {
        Paragraph::new(Line::from(vec![
            Span::styled(format!("{arrow} {name} "), Style::new().fg(color).add_modifier(Modifier::BOLD)),
            Span::raw(fmt::speed(cur)),
            dim(format!("   peak {}/s   last {}s", fmt::bytes(pk), down.len() / 4)),
        ]))
    };
    f.render_widget(label("↓", "download", t.down_mib_s, peak(&down), OK), d_label);
    f.render_widget(Sparkline::default().data(&down).max(scale).style(Style::new().fg(OK)), d_area);
    f.render_widget(label("↑", "upload", t.up_mib_s, peak(&up), WARN), u_label);
    f.render_widget(Sparkline::default().data(&up).max(scale).style(Style::new().fg(WARN)), u_area);
}

fn info(f: &mut Frame, t: &TorrentView, area: Rect) {
    let k = |s: &'static str| dim(format!("{s:<12}"));
    let ratio = if t.done == 0 { 0.0 } else { t.uploaded as f64 / t.done as f64 };
    let mut lines = vec![
        Line::from(vec![k("Location"), Span::raw(tilde(&t.out_dir)), dim("   (o opens it)")]),
        Line::from(vec![k("Size"), Span::raw(format!("{} in {} files", fmt::bytes(t.total), t.file_count))]),
        Line::from(vec![k("Downloaded"), Span::raw(format!("{} ({:.1}%)", fmt::bytes(t.done), t.ratio() * 100.0))]),
        Line::from(vec![k("Uploaded"), Span::raw(format!("{}  · ratio {ratio:.2}", fmt::bytes(t.uploaded)))]),
        Line::from(vec![k("Peers"), Span::raw(format!("{} connected, {} known", t.peers_live, t.peers_seen))]),
        Line::from(vec![k("State"), Span::raw(t.state.label())]),
    ];
    if let Some(e) = &t.error {
        lines.push(Line::from(vec![k("Error"), Span::styled(e.as_str(), Style::new().fg(BAD))]));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}
