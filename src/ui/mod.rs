//! Rendering. `draw` paints `App` and records clickable regions into
//! `app.hits`, which the reducer uses to turn mouse clicks into actions.

mod detail;
mod list;
mod modals;

use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::{App, Click, DetailTab, Hits, Modal, StatusKind},
    engine::TorrentState,
    fmt,
};

pub(crate) const ACCENT: Color = Color::Cyan;
pub(crate) const DIM: Color = Color::DarkGray;
pub(crate) const OK: Color = Color::Green;
pub(crate) const WARN: Color = Color::Yellow;
pub(crate) const BAD: Color = Color::Red;
pub(crate) const SEL_BG: Color = Color::Rgb(38, 44, 56);

pub(crate) fn title(s: &str) -> Span<'_> {
    Span::styled(format!(" {s} "), Style::new().fg(ACCENT).add_modifier(Modifier::BOLD))
}

pub(crate) fn key(k: &str) -> Span<'static> {
    Span::styled(k.to_owned(), Style::new().fg(ACCENT).add_modifier(Modifier::BOLD))
}

pub(crate) fn dim(s: impl Into<String>) -> Span<'static> {
    Span::styled(s.into(), Style::new().fg(DIM))
}

/// Record a clickable region.
pub(crate) fn hit(hits: &Hits, r: Rect, c: Click) {
    if r.width > 0 && r.height > 0 {
        hits.borrow_mut().push((r, c));
    }
}

/// Render `parts` as one line in `area`; parts carrying a `Click` become
/// clickable at exactly the columns they occupy.
pub(crate) fn clickable_line(f: &mut Frame, area: Rect, parts: Vec<(Span<'static>, Option<Click>)>, hits: &Hits) {
    if area.height == 0 {
        return;
    }
    let right = area.x + area.width;
    let mut x = area.x;
    for (s, c) in &parts {
        let w = s.width() as u16;
        if let Some(c) = c {
            hit(hits, Rect::new(x, area.y, w.min(right.saturating_sub(x)), 1), c.clone());
        }
        x = x.saturating_add(w);
    }
    let spans: Vec<Span> = parts.into_iter().map(|(s, _)| s).collect();
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// The key a hint label stands for, so clicking the hint presses it.
pub(crate) fn key_for(k: &str) -> Option<KeyEvent> {
    let plain = |c| Some(KeyEvent::new(c, KeyModifiers::NONE));
    match k {
        "space" => plain(KeyCode::Char(' ')),
        "enter" | "enter →" => plain(KeyCode::Enter),
        "esc" => plain(KeyCode::Esc),
        "tab" | "tab ↑↓" => plain(KeyCode::Tab),
        "←" => plain(KeyCode::Left),
        "ctrl-h" => Some(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL)),
        k if k.chars().count() == 1 => plain(KeyCode::Char(k.chars().next()?)),
        _ => None,
    }
}

/// `key label  key label` hint bar; every hint is clickable.
pub(crate) fn hint_bar(f: &mut Frame, area: Rect, pairs: &[(&str, &str)], hits: &Hits) {
    let mut parts = vec![(Span::raw(" "), None)];
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            parts.push((dim("  "), None));
        }
        let c = key_for(k).map(Click::Key);
        parts.push((key(k), c.clone()));
        parts.push((dim(format!(" {v}")), c));
    }
    clickable_line(f, area, parts, hits);
}

/// Replace the home directory prefix with `~`.
pub(crate) fn tilde(p: &Path) -> String {
    if let Some(u) = directories::UserDirs::new()
        && let Ok(rest) = p.strip_prefix(u.home_dir())
    {
        return if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.display()) };
    }
    p.display().to_string()
}

pub(crate) fn state_icon(s: TorrentState) -> (&'static str, Color) {
    match s {
        TorrentState::Live => ("▶", OK),
        TorrentState::Done => ("✓", ACCENT),
        TorrentState::Paused => ("‖", DIM),
        TorrentState::Init => ("⟳", WARN),
        TorrentState::Error => ("✗", BAD),
    }
}

/// Screen regions of the main view.
#[derive(Debug, Clone, Copy)]
pub struct MainLayout {
    pub header: Rect,
    pub list: Rect,
    pub detail: Rect,
    /// Tab bar row inside the detail block.
    pub tabs: Rect,
    pub footer: Rect,
}

pub(crate) fn tab_label(i: usize, t: DetailTab) -> String {
    format!(" {} {} ", i + 1, t.title())
}

pub fn main_layout(area: Rect, app: &App) -> MainLayout {
    let [header, body, footer] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)]).areas(area);
    if app.torrents.is_empty() {
        return MainLayout { header, list: body, detail: Rect::default(), tabs: Rect::default(), footer };
    }
    let max_h = (body.height / 2 + 1).max(4).min(body.height);
    let list_h = (app.torrents.len() as u16 + 3).clamp(4.min(max_h), max_h);
    let [list, detail] = Layout::vertical([Constraint::Length(list_h), Constraint::Min(0)]).areas(body);
    let tabs = if detail.height >= 3 && detail.width > 2 {
        Rect::new(detail.x + 2, detail.y + 1, detail.width - 3, 1)
    } else {
        Rect::default()
    };
    MainLayout { header, list, detail, tabs, footer }
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    if area.width < 30 || area.height < 8 {
        f.render_widget(Paragraph::new("rtt: terminal too small"), area);
        return;
    }
    app.hits.borrow_mut().clear();
    let lay = main_layout(area, app);
    draw_header(f, app, lay.header);
    if app.torrents.is_empty() {
        list::welcome(f, app, lay.list);
    } else {
        list::draw(f, app, lay.list);
        detail::draw(f, app, &lay);
    }
    draw_footer(f, app, lay.footer);

    if app.modal.is_some() {
        // Only the dialog on top is clickable.
        app.hits.borrow_mut().clear();
    }
    let hits = &app.hits;
    match &app.modal {
        None => {}
        Some(Modal::Help) => modals::help(f, area, hits),
        Some(Modal::Add(flow)) => modals::add(f, flow, area, hits),
        Some(Modal::Remove { name, choice, .. }) => {
            let dir = app.selected_torrent().map(|t| tilde(&t.out_dir)).unwrap_or_default();
            modals::remove(f, name, *choice, &dir, area, hits)
        }
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let down: f64 = app.torrents.iter().map(|t| t.down_mib_s).sum();
    let up: f64 = app.torrents.iter().map(|t| t.up_mib_s).sum();
    let count = |s: TorrentState| app.torrents.iter().filter(|t| t.state == s).count();
    let mut spans = vec![
        Span::styled(" ⇣ rtt ", Style::new().fg(Color::Black).bg(ACCENT).add_modifier(Modifier::BOLD)),
        Span::raw("  "),
        Span::styled(format!("↓ {}", fmt::speed(down)), Style::new().fg(OK).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(format!("↑ {}", fmt::speed(up)), Style::new().fg(WARN).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
    ];
    let parts: Vec<String> = [
        (count(TorrentState::Live), "downloading"),
        (count(TorrentState::Done), "seeding"),
        (count(TorrentState::Paused), "paused"),
        (count(TorrentState::Init), "checking"),
        (count(TorrentState::Error), "failed"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, s)| format!("{n} {s}"))
    .collect();
    if !parts.is_empty() {
        spans.push(dim(parts.join(" · ")));
    }
    if let Some(p) = app.listen_port {
        spans.push(dim(format!("   port {p}")));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    if app.modal.is_none() {
        match app.selected_torrent() {
            None => hint_bar(f, area, &[("a", "add torrent"), ("paste", "magnet or file"), ("?", "help"), ("q", "quit")], &app.hits),
            Some(t) => {
                let toggle = match t.state {
                    TorrentState::Paused | TorrentState::Error => "resume",
                    _ => "pause",
                };
                hint_bar(
                    f,
                    area,
                    &[("space", toggle), ("a", "add"), ("o", "open folder"), ("d", "remove"), ("?", "help"), ("q", "quit")],
                    &app.hits,
                )
            }
        }
    }
    // Status sits on the right so the hints stay visible and clickable.
    if let Some((msg, kind)) = app.status_text() {
        let (icon, color) = if kind == StatusKind::Error { ("✗", BAD) } else { ("✓", OK) };
        let text = format!(" {icon} {msg} ");
        let w = (text.chars().count() as u16).min(area.width);
        let r = Rect::new(area.x + area.width - w, area.y, w, area.height.min(1));
        f.render_widget(Paragraph::new(Span::styled(text, Style::new().fg(color).add_modifier(Modifier::BOLD))), r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{AddFlow, AddStep, AppEvent, RemoveChoice},
        engine::{FileView, Preview, TorrentView},
        fsbrowse::{BrowseMode, Browser},
    };
    use ratatui::{Terminal, backend::TestBackend};
    use std::path::PathBuf;

    fn torrent(state: TorrentState) -> TorrentView {
        TorrentView {
            id: 0,
            name: "debian-13.iso".into(),
            total: 4_000_000_000,
            done: 3_000_000_000,
            uploaded: 10,
            down_mib_s: 12.0,
            up_mib_s: 1.0,
            eta: Some(std::time::Duration::from_secs(70)),
            peers_live: 30,
            peers_seen: 100,
            state,
            file_count: 1,
            files: vec![FileView { name: "debian-13.iso".into(), len: 4_000_000_000, done: 3_000_000_000 }],
            peers: (0..30)
                .map(|i| crate::engine::PeerView {
                    addr: format!("10.0.0.{i}:6881"),
                    client: Some("qBittorrent 5.0.1".into()),
                    via: if i % 3 == 0 { "uTP".into() } else { "TCP".into() },
                    downloaded: i * 1_000_000,
                    uploaded: 0,
                    pieces: i as u32,
                    incoming: i % 7 == 0,
                })
                .collect(),
            out_dir: PathBuf::from("/dl"),
            error: None,
        }
    }

    fn app_with_torrent() -> App {
        let mut app = App::new("/dl".into());
        app.update(AppEvent::Tick(vec![torrent(TorrentState::Live)]));
        app
    }

    fn render(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn flows() -> Vec<AddFlow> {
        let mut src = AddFlow::new("/dl".into(), vec!["/dl".into(), "/movies".into()]);
        src.input = "magnet:?xt=urn:btih:abc".into();
        let mut det = src.clone();
        det.step = AddStep::Details;
        det.preview = Some(Preview { name: "x".into(), files: vec![("a".into(), 1), ("b/c".into(), 2)], src: "/x.torrent".into() });
        det.checked = vec![true, false];
        det.free = Some(0);
        let mut pick = det.clone();
        pick.step = AddStep::PickFolder(Browser::new("/".into(), BrowseMode::Directory));
        vec![src, det, pick]
    }

    fn modals() -> Vec<Option<Modal>> {
        let mut v = vec![None, Some(Modal::Help)];
        v.extend(flows().into_iter().map(|f| Some(Modal::Add(Box::new(f)))));
        for c in RemoveChoice::ALL {
            v.push(Some(Modal::Remove { id: 0, name: "debian".into(), choice: c }));
        }
        v
    }

    #[test]
    fn renders_main_view() {
        let s = render(&app_with_torrent(), 120, 40);
        assert!(s.contains("debian-13.iso"));
        assert!(s.contains("75%"));
        assert!(s.contains("space pause"));
        assert!(s.contains("1 Files"));
    }

    #[test]
    fn peers_tab_lists_peers() {
        let mut app = app_with_torrent();
        app.detail_tab = DetailTab::Peers;
        let s = render(&app, 120, 40);
        assert!(s.contains("30 connected"));
        assert!(s.contains("qBittorrent 5.0.1"));
        assert!(s.contains("uTP"));
        assert!(s.contains("Received"));
        // Biggest downloader first when no rate yet.
        assert!(s.find("10.0.0.29:6881").unwrap() < s.find("10.0.0.28:6881").unwrap());
        assert!(s.contains("of 30"), "scroll hint when peers overflow");
        for (w, h) in [(80, 24), (40, 10)] {
            render(&app, w, h);
        }
    }

    #[test]
    fn footer_offers_resume_when_paused() {
        let mut app = App::new("/dl".into());
        app.update(AppEvent::Tick(vec![torrent(TorrentState::Paused)]));
        let s = render(&app, 120, 40);
        assert!(s.contains("space resume"));
        assert!(s.contains("‖"));
    }

    #[test]
    fn details_step_shows_destination_and_warning() {
        let mut app = app_with_torrent();
        app.modal = Some(Modal::Add(Box::new(flows().remove(1))));
        let s = render(&app, 120, 40);
        assert!(s.contains("Save to"));
        assert!(s.contains("Start download"));
        assert!(s.contains("not enough space"));
    }

    #[test]
    fn tiny_terminals_do_not_panic() {
        for m in modals() {
            for empty in [false, true] {
                let mut app = if empty { App::new("/dl".into()) } else { app_with_torrent() };
                app.modal = m.clone();
                for (w, h) in [(160, 50), (120, 40), (80, 24), (60, 16), (40, 10), (30, 8), (10, 3), (1, 1)] {
                    render(&app, w, h);
                }
            }
        }
    }

    #[test]
    fn empty_state_welcome() {
        let s = render(&App::new("/dl".into()), 100, 30);
        assert!(s.contains("No torrents yet"));
        assert!(s.contains("paste"));
    }
}
