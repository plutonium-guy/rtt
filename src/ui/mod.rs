//! Rendering. `draw` is a pure function of `App`; `main_layout` is shared
//! with the reducer for mouse hit-testing.

mod detail;
mod list;
mod modals;

use std::path::Path;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::{App, DetailTab, Modal, StatusKind},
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

/// `key label · key label` hint line.
pub(crate) fn hints(pairs: &[(&str, &str)]) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            spans.push(dim("  "));
        }
        spans.push(key(k));
        spans.push(dim(format!(" {v}")));
    }
    Line::from(spans)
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

fn tab_label(i: usize, t: DetailTab) -> String {
    format!(" {} {} ", i + 1, t.title())
}

impl MainLayout {
    /// Torrent index under `p`, mirroring the table's scroll offset.
    pub fn row_at(&self, p: Position, selected: usize, n: usize) -> Option<usize> {
        if !self.list.contains(p) || n == 0 {
            return None;
        }
        let first = self.list.y + 2; // border + header
        let visible = self.list.height.saturating_sub(3) as usize;
        if p.y < first || visible == 0 {
            return None;
        }
        let offset = (selected + 1).saturating_sub(visible);
        let i = offset + (p.y - first) as usize;
        (i < n).then_some(i)
    }

    fn tab_ranges(&self) -> Vec<(DetailTab, u16, u16)> {
        let mut x = self.tabs.x;
        DetailTab::ALL
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let w = tab_label(i, *t).chars().count() as u16;
                let r = (*t, x, x + w);
                x += w + 1;
                r
            })
            .collect()
    }

    pub fn tab_at(&self, p: Position) -> Option<DetailTab> {
        if !self.tabs.contains(p) {
            return None;
        }
        self.tab_ranges().into_iter().find(|(_, a, b)| p.x >= *a && p.x < *b).map(|(t, ..)| t)
    }

    /// A clickable point on tab `t` (for tests).
    pub fn tab_pos(&self, t: DetailTab) -> (u16, u16) {
        let (_, a, _) = self.tab_ranges().into_iter().find(|(x, ..)| *x == t).unwrap();
        (a + 1, self.tabs.y)
    }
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
    let lay = main_layout(area, app);
    draw_header(f, app, lay.header);
    if app.torrents.is_empty() {
        list::welcome(f, app, lay.list);
    } else {
        list::draw(f, app, lay.list);
        detail::draw(f, app, &lay);
    }
    draw_footer(f, app, lay.footer);

    match &app.modal {
        None => {}
        Some(Modal::Help) => modals::help(f, area),
        Some(Modal::Add(flow)) => modals::add(f, flow, area),
        Some(Modal::Remove { name, choice, .. }) => {
            let dir = app.selected_torrent().map(|t| tilde(&t.out_dir)).unwrap_or_default();
            modals::remove(f, name, *choice, &dir, area)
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
    if let Some((msg, kind)) = app.status_text() {
        let (icon, color) = if kind == StatusKind::Error { ("✗", BAD) } else { ("✓", OK) };
        f.render_widget(Paragraph::new(Span::styled(format!(" {icon} {msg}"), Style::new().fg(color))), area);
        return;
    }
    if app.modal.is_some() {
        return;
    }
    let line = match app.selected_torrent() {
        None => hints(&[("a", "add torrent"), ("paste", "magnet or file"), ("?", "help"), ("q", "quit")]),
        Some(t) => {
            let toggle = match t.state {
                TorrentState::Paused | TorrentState::Error => "resume",
                _ => "pause",
            };
            hints(&[
                ("space", toggle),
                ("a", "add"),
                ("o", "open folder"),
                ("d", "remove"),
                ("1-3", "tabs"),
                ("?", "help"),
                ("q", "quit"),
            ])
        }
    };
    f.render_widget(Paragraph::new(line), area);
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
