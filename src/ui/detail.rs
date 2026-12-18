use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, LineGauge, Paragraph, Sparkline, Wrap},
};

use super::{ACCENT, BAD, DIM, MainLayout, OK, SEL_BG, WARN, dim, list::{bar, eta_text}, state_icon, tab_label, tilde, title};
use crate::{
    app::{App, DetailTab},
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
    let mut spans = vec![];
    for (i, tab) in DetailTab::ALL.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(" "));
        }
        let st = if *tab == app.detail_tab {
            Style::new().fg(ratatui::style::Color::Black).bg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(DIM)
        };
        spans.push(Span::styled(tab_label(i, *tab), st));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), lay.tabs);

    let body = Rect::new(inner.x + 1, inner.y + 2, inner.width.saturating_sub(2), inner.height.saturating_sub(2));
    match app.detail_tab {
        DetailTab::Files => files(f, app, t, body),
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
