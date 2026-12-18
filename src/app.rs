//! Pure application state and reducer. No I/O except cheap filesystem reads
//! (directory listing, free space) done by the browser model: `update`
//! returns commands for the main loop to run against the engine.

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::{
    engine::{Preview, TorrentState, TorrentView},
    fsbrowse::{self, BrowseMode, Browser},
};

pub const HIST_LEN: usize = 120;
pub const MAX_RECENT: usize = 5;
const STATUS_TTL: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Files,
    Peers,
    Speed,
    Info,
}

impl DetailTab {
    pub const ALL: [DetailTab; 4] = [DetailTab::Files, DetailTab::Peers, DetailTab::Speed, DetailTab::Info];
    pub fn title(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Peers => "Peers",
            Self::Speed => "Speed",
            Self::Info => "Info",
        }
    }
    fn next(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Smoothed transfer rate for one peer, derived from its byte counters.
#[derive(Debug, Clone, Copy)]
pub struct PeerRate {
    last_down: u64,
    last_up: u64,
    at: Instant,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}

/// Which control has focus on the "what & where" step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailsFocus {
    SaveTo,
    Files,
    Start,
    StartPaused,
}

impl DetailsFocus {
    const ORDER: [DetailsFocus; 4] = [Self::SaveTo, Self::Files, Self::Start, Self::StartPaused];
    fn step(self, by: isize) -> Self {
        let i = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0) as isize;
        Self::ORDER[(i + by).rem_euclid(4) as usize]
    }
}

#[derive(Debug, Clone)]
pub enum AddStep {
    /// Step 1: paste/type a source or pick a .torrent in the browser.
    Source,
    /// Step 2: choose files and destination.
    Details,
    /// Folder picker opened from step 2.
    PickFolder(Browser),
}

#[derive(Debug, Clone)]
pub struct AddFlow {
    pub step: AddStep,
    pub input: String,
    pub browser: Browser,
    /// Source currently being resolved (preview requested).
    pub pending: Option<String>,
    pub preview: Option<Preview>,
    pub checked: Vec<bool>,
    pub file_sel: usize,
    pub out_dir: PathBuf,
    pub free: Option<u64>,
    /// Quick-pick destinations shown as `1`..`5`.
    pub recent: Vec<PathBuf>,
    pub focus: DetailsFocus,
    pub adding: bool,
}

impl AddFlow {
    pub fn new(out_dir: PathBuf, recent: Vec<PathBuf>) -> Self {
        let start = directories::UserDirs::new()
            .and_then(|u| u.download_dir().map(Path::to_path_buf))
            .unwrap_or_else(|| out_dir.clone());
        let free = fsbrowse::free_space(&out_dir);
        Self {
            step: AddStep::Source,
            input: String::new(),
            browser: Browser::new(start, BrowseMode::TorrentFile),
            pending: None,
            preview: None,
            checked: Vec::new(),
            file_sel: 0,
            out_dir,
            free,
            recent,
            focus: DetailsFocus::Start,
            adding: false,
        }
    }

    pub fn resolving(&self) -> bool {
        self.pending.is_some()
    }

    pub fn selected_bytes(&self) -> u64 {
        self.preview.as_ref().map_or(0, |p| {
            p.files
                .iter()
                .zip(&self.checked)
                .filter(|(_, c)| **c)
                .map(|((_, l), _)| *l)
                .sum()
        })
    }

    /// `Some(false)` when the selection is known not to fit.
    pub fn fits(&self) -> Option<bool> {
        self.free.map(|f| self.selected_bytes() <= f)
    }

    fn set_out_dir(&mut self, dir: PathBuf) {
        self.free = fsbrowse::free_space(&dir);
        self.out_dir = dir;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveChoice {
    Keep,
    Delete,
    Cancel,
}

impl RemoveChoice {
    pub const ALL: [RemoveChoice; 3] = [Self::Keep, Self::Delete, Self::Cancel];
    fn step(self, by: isize) -> Self {
        let i = Self::ALL.iter().position(|c| *c == self).unwrap_or(0) as isize;
        Self::ALL[(i + by).rem_euclid(3) as usize]
    }
}

#[derive(Debug, Clone)]
pub enum Modal {
    Add(Box<AddFlow>),
    Remove { id: usize, name: String, choice: RemoveChoice },
    Help,
}

/// What a mouse click on a screen region does. The UI records
/// `(Rect, Click)` pairs while drawing; the reducer looks them up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Click {
    /// Same as pressing this key (buttons, hints, folder chips).
    Key(KeyEvent),
    /// Main torrent list row.
    Row(usize),
    Tab(DetailTab),
    /// Browser entry: first click selects, clicking it again opens/chooses.
    Entry(usize),
    /// File checkbox on the "what & where" step.
    File(usize),
    /// Start / Start paused buttons.
    Button(DetailsFocus),
    Remove(RemoveChoice),
}

/// Clickable regions from the last frame, topmost last.
pub type Hits = RefCell<Vec<(Rect, Click)>>;

#[derive(Debug)]
pub enum AppEvent {
    Key(KeyEvent),
    Paste(String),
    Mouse(MouseEvent),
    Resize(u16, u16),
    Tick(Vec<TorrentView>),
    Preview(Result<Preview, String>),
    Added(Result<usize, String>),
    Op(Result<(), String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    Preview(String),
    Add { src: String, out: PathBuf, only: Option<Vec<usize>>, paused: bool },
    Pause(usize),
    Resume(usize),
    Remove(usize, bool),
    OpenFolder(PathBuf),
    SaveRecent(Vec<PathBuf>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Error,
}

pub struct App {
    pub torrents: Vec<TorrentView>,
    pub selected: usize,
    pub detail_tab: DetailTab,
    pub file_scroll: usize,
    pub modal: Option<Modal>,
    pub status: Option<(String, StatusKind, Instant)>,
    pub down_hist: HashMap<usize, VecDeque<u64>>,
    pub up_hist: HashMap<usize, VecDeque<u64>>,
    pub should_quit: bool,
    pub default_dir: PathBuf,
    /// Most recent first; never contains `default_dir`.
    pub recent_dirs: Vec<PathBuf>,
    pub listen_port: Option<u16>,
    /// Terminal size, for mouse hit-testing.
    pub screen: Rect,
    /// Set when the next frame would differ from the last one drawn.
    pub dirty: bool,
    /// Clickable regions recorded by the last draw.
    pub hits: Hits,
    /// Per-peer rates for the selected torrent, keyed by (torrent id, address).
    pub peer_rates: HashMap<(usize, String), PeerRate>,
    status_visible: bool,
    pending_add_dir: Option<PathBuf>,
}

impl App {
    pub fn new(default_dir: PathBuf) -> Self {
        Self {
            torrents: Vec::new(),
            selected: 0,
            detail_tab: DetailTab::Files,
            file_scroll: 0,
            modal: None,
            status: None,
            down_hist: HashMap::new(),
            up_hist: HashMap::new(),
            should_quit: false,
            default_dir,
            recent_dirs: Vec::new(),
            listen_port: None,
            screen: Rect::new(0, 0, 120, 40),
            dirty: true,
            hits: RefCell::new(Vec::new()),
            peer_rates: HashMap::new(),
            status_visible: false,
            pending_add_dir: None,
        }
    }

    pub fn selected_torrent(&self) -> Option<&TorrentView> {
        self.torrents.get(self.selected)
    }

    pub fn selected_id(&self) -> Option<usize> {
        self.selected_torrent().map(|t| t.id)
    }

    pub fn status_text(&self) -> Option<(&str, StatusKind)> {
        self.status
            .as_ref()
            .filter(|(_, _, t)| t.elapsed() < STATUS_TTL)
            .map(|(s, k, _)| (s.as_str(), *k))
    }

    /// Default folder first, then recent ones, deduplicated, max 5.
    pub fn quick_dirs(&self) -> Vec<PathBuf> {
        let mut v = vec![self.default_dir.clone()];
        for d in &self.recent_dirs {
            if !v.contains(d) {
                v.push(d.clone());
            }
        }
        v.truncate(MAX_RECENT);
        v
    }

    fn info(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), StatusKind::Info, Instant::now()));
        self.status_visible = true;
    }

    fn error(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), StatusKind::Error, Instant::now()));
        self.status_visible = true;
    }

    fn open_add(&mut self) -> &mut AddFlow {
        let out = self.recent_dirs.first().cloned().unwrap_or_else(|| self.default_dir.clone());
        self.modal = Some(Modal::Add(Box::new(AddFlow::new(out, self.quick_dirs()))));
        match &mut self.modal {
            Some(Modal::Add(f)) => f,
            _ => unreachable!(),
        }
    }

    pub fn update(&mut self, ev: AppEvent) -> Vec<Cmd> {
        if !matches!(ev, AppEvent::Tick(_)) {
            self.dirty = true;
        }
        match ev {
            AppEvent::Tick(views) => {
                self.on_tick(views, Instant::now());
                let visible = self.status_text().is_some();
                if visible != self.status_visible {
                    self.status_visible = visible;
                    self.dirty = true;
                }
                vec![]
            }
            AppEvent::Resize(w, h) => {
                self.screen = Rect::new(0, 0, w, h);
                vec![]
            }
            AppEvent::Preview(r) => {
                self.on_preview(r);
                vec![]
            }
            AppEvent::Added(r) => self.on_added(r),
            AppEvent::Op(r) => {
                if let Err(e) = r {
                    self.error(e);
                }
                vec![]
            }
            AppEvent::Paste(s) => self.on_paste(&s),
            AppEvent::Mouse(m) => self.on_mouse(m),
            AppEvent::Key(k) => self.on_key(k),
        }
    }

    /// (down, up) bytes/s for a peer of torrent `id`.
    pub fn peer_rate(&self, id: usize, addr: &str) -> (f64, f64) {
        self.peer_rates.get(&(id, addr.to_owned())).map_or((0.0, 0.0), |r| (r.down, r.up))
    }

    fn update_peer_rates(&mut self, views: &[TorrentView], now: Instant) {
        let mut seen = std::collections::HashSet::new();
        for t in views {
            for p in &t.peers {
                let k = (t.id, p.addr.clone());
                seen.insert(k.clone());
                match self.peer_rates.get_mut(&k) {
                    Some(r) => {
                        let dt = now.duration_since(r.at).as_secs_f64();
                        if dt >= 0.2 {
                            let d = p.downloaded.saturating_sub(r.last_down) as f64 / dt;
                            let u = p.uploaded.saturating_sub(r.last_up) as f64 / dt;
                            // Exponential smoothing so the table doesn't flicker.
                            r.down = 0.5 * r.down + 0.5 * d;
                            r.up = 0.5 * r.up + 0.5 * u;
                            r.last_down = p.downloaded;
                            r.last_up = p.uploaded;
                            r.at = now;
                        }
                    }
                    None => {
                        self.peer_rates.insert(
                            k,
                            PeerRate { last_down: p.downloaded, last_up: p.uploaded, at: now, down: 0.0, up: 0.0 },
                        );
                    }
                }
            }
        }
        self.peer_rates.retain(|k, _| seen.contains(k));
    }

    fn on_tick(&mut self, views: Vec<TorrentView>, now: Instant) {
        self.update_peer_rates(&views, now);
        for t in &views {
            let push = |h: &mut HashMap<usize, VecDeque<u64>>, v: f64| {
                let q = h.entry(t.id).or_default();
                q.push_back((v * 1024.0 * 1024.0) as u64);
                while q.len() > HIST_LEN {
                    q.pop_front();
                }
            };
            push(&mut self.down_hist, t.down_mib_s);
            push(&mut self.up_hist, t.up_mib_s);
        }
        self.down_hist.retain(|id, _| views.iter().any(|t| t.id == *id));
        self.up_hist.retain(|id, _| views.iter().any(|t| t.id == *id));
        let graph_moving = self.detail_tab == DetailTab::Speed
            && self.selected_id().is_some_and(|id| {
                [&self.down_hist, &self.up_hist]
                    .iter()
                    .any(|h| h.get(&id).is_some_and(|q| q.iter().any(|v| *v > 0)))
            });
        if graph_moving || views != self.torrents {
            self.dirty = true;
        }
        self.torrents = views;
        self.selected = self.selected.min(self.torrents.len().saturating_sub(1));
    }

    fn on_preview(&mut self, r: Result<Preview, String>) {
        let Some(Modal::Add(f)) = &mut self.modal else { return };
        // Ignore results for a source the user has since abandoned.
        let matches = match (&r, &f.pending) {
            (Ok(p), Some(src)) => &p.src == src,
            (Err(_), Some(_)) => true,
            _ => false,
        };
        if !matches {
            return;
        }
        f.pending = None;
        match r {
            Ok(p) => {
                f.checked = vec![true; p.files.len()];
                f.file_sel = 0;
                f.preview = Some(p);
                f.focus = DetailsFocus::Start;
                f.step = AddStep::Details;
            }
            Err(e) => {
                f.preview = None;
                self.error(format!("cannot read torrent: {e}"));
            }
        }
    }

    fn on_added(&mut self, r: Result<usize, String>) -> Vec<Cmd> {
        match r {
            Ok(_) => {
                if matches!(self.modal, Some(Modal::Add(_))) {
                    self.modal = None;
                }
                self.info("torrent added");
                if let Some(dir) = self.pending_add_dir.take() {
                    // Default folder is always quick-pick #1, so it is not stored.
                    if dir != self.default_dir {
                        self.recent_dirs.retain(|d| *d != dir);
                        self.recent_dirs.insert(0, dir);
                        self.recent_dirs.truncate(MAX_RECENT - 1);
                    }
                    // Select the new torrent (highest id); next tick clamps.
                    self.selected = self.torrents.len();
                    return vec![Cmd::SaveRecent(self.recent_dirs.clone())];
                }
            }
            Err(e) => {
                if let Some(Modal::Add(f)) = &mut self.modal {
                    f.adding = false;
                }
                self.error(format!("add failed: {e}"));
            }
        }
        vec![]
    }

    fn on_paste(&mut self, raw: &str) -> Vec<Cmd> {
        let src = fsbrowse::normalize_source(raw);
        if src.is_empty() {
            return vec![];
        }
        let f = match &mut self.modal {
            None => self.open_add(),
            Some(Modal::Add(f)) if matches!(f.step, AddStep::Source) => f,
            _ => return vec![],
        };
        f.input = src.clone();
        f.preview = None;
        f.pending = Some(src.clone());
        vec![Cmd::Preview(src)]
    }

    fn on_key(&mut self, k: KeyEvent) -> Vec<Cmd> {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            self.should_quit = true;
            return vec![];
        }
        match self.modal.take() {
            None => self.on_key_main(k),
            Some(Modal::Help) => {
                if !matches!(k.code, KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter) {
                    self.modal = Some(Modal::Help);
                }
                vec![]
            }
            Some(Modal::Remove { id, name, choice }) => self.on_key_remove(id, name, choice, k),
            Some(Modal::Add(f)) => self.on_key_add(f, k),
        }
    }

    fn on_key_remove(&mut self, id: usize, name: String, choice: RemoveChoice, k: KeyEvent) -> Vec<Cmd> {
        let choice = match k.code {
            KeyCode::Esc | KeyCode::Char('n') => return vec![],
            KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => choice.step(-1),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => choice.step(1),
            KeyCode::Char('k') => RemoveChoice::Keep,
            KeyCode::Char('x') => RemoveChoice::Delete,
            KeyCode::Enter | KeyCode::Char('y') => {
                return match choice {
                    RemoveChoice::Cancel => vec![],
                    c => {
                        let del = c == RemoveChoice::Delete;
                        self.info(if del { format!("removing {name} and its files") } else { format!("removing {name}") });
                        vec![Cmd::Remove(id, del)]
                    }
                };
            }
            _ => choice,
        };
        self.modal = Some(Modal::Remove { id, name, choice });
        vec![]
    }

    fn on_key_main(&mut self, k: KeyEvent) -> Vec<Cmd> {
        let sel = self.selected_torrent().map(|t| (t.id, t.name.clone(), t.state, t.out_dir.clone()));
        match k.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.select(self.selected as isize + 1),
            KeyCode::Char('k') | KeyCode::Up => self.select(self.selected as isize - 1),
            KeyCode::Home | KeyCode::Char('g') => self.select(0),
            KeyCode::End | KeyCode::Char('G') => self.select(self.torrents.len() as isize - 1),
            KeyCode::Char('J') | KeyCode::PageDown => self.file_scroll += 1,
            KeyCode::Char('K') | KeyCode::PageUp => self.file_scroll = self.file_scroll.saturating_sub(1),
            KeyCode::Tab => self.detail_tab = self.detail_tab.next(),
            KeyCode::Char('1') => self.detail_tab = DetailTab::Files,
            KeyCode::Char('2') => self.detail_tab = DetailTab::Peers,
            KeyCode::Char('3') => self.detail_tab = DetailTab::Speed,
            KeyCode::Char('4') => self.detail_tab = DetailTab::Info,
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('a') | KeyCode::Char('+') => {
                self.open_add();
            }
            // A dropped file arriving as typed text (terminal without
            // bracketed paste): start the add box with what's being typed.
            KeyCode::Char(c @ ('/' | '~' | '\'' | '"')) => {
                self.open_add().input.push(c);
            }
            KeyCode::Char(' ') => {
                if let Some((id, _, state, _)) = sel {
                    return vec![match state {
                        TorrentState::Paused | TorrentState::Error => Cmd::Resume(id),
                        _ => Cmd::Pause(id),
                    }];
                }
            }
            KeyCode::Char('p') => {
                if let Some((id, ..)) = sel {
                    return vec![Cmd::Pause(id)];
                }
            }
            KeyCode::Char('r') => {
                if let Some((id, ..)) = sel {
                    return vec![Cmd::Resume(id)];
                }
            }
            KeyCode::Char('o') | KeyCode::Enter => {
                if let Some((.., dir)) = sel {
                    return vec![Cmd::OpenFolder(dir)];
                }
            }
            KeyCode::Char('d' | 'D') | KeyCode::Delete => {
                let delete = k.code == KeyCode::Char('D');
                if let Some((id, name, ..)) = sel {
                    self.modal = Some(Modal::Remove {
                        id,
                        name,
                        choice: if delete { RemoveChoice::Delete } else { RemoveChoice::Keep },
                    });
                }
            }
            _ => {}
        }
        vec![]
    }

    fn select(&mut self, i: isize) {
        let max = self.torrents.len() as isize - 1;
        let n = i.clamp(0, max.max(0)) as usize;
        if n != self.selected {
            self.selected = n;
            self.file_scroll = 0;
        }
    }

    fn on_key_add(&mut self, mut f: Box<AddFlow>, k: KeyEvent) -> Vec<Cmd> {
        let cmds = match std::mem::replace(&mut f.step, AddStep::Source) {
            AddStep::Source => {
                let (keep, cmds) = add_source_key(&mut f, k);
                if !keep {
                    return cmds;
                }
                cmds
            }
            AddStep::Details => {
                f.step = AddStep::Details;
                match add_details_key(&mut f, k, &mut self.pending_add_dir) {
                    Ok(cmds) => cmds,
                    Err(msg) => {
                        self.error(msg);
                        vec![]
                    }
                }
            }
            AddStep::PickFolder(mut b) => {
                pick_folder_key(&mut f, &mut b, k);
                if matches!(f.step, AddStep::Source) {
                    // Not chosen/cancelled yet: stay in the picker.
                    f.step = AddStep::PickFolder(b);
                }
                vec![]
            }
        };
        self.modal = Some(Modal::Add(f));
        cmds
    }

    fn on_mouse(&mut self, m: MouseEvent) -> Vec<Cmd> {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let c = self.hits.borrow().iter().rev().find(|(r, _)| r.contains(pos)).map(|(_, c)| c.clone());
                match c {
                    Some(c) => self.on_click(c),
                    None => vec![],
                }
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let down = matches!(m.kind, MouseEventKind::ScrollDown);
                if let Some(Modal::Add(f)) = &mut self.modal {
                    let b = match &mut f.step {
                        AddStep::Source => &mut f.browser,
                        AddStep::PickFolder(b) => b,
                        AddStep::Details => {
                            let n = f.checked.len();
                            f.file_sel = if down { (f.file_sel + 1).min(n.saturating_sub(1)) } else { f.file_sel.saturating_sub(1) };
                            return vec![];
                        }
                    };
                    if down { b.down() } else { b.up() }
                    return vec![];
                }
                if self.modal.is_some() {
                    return vec![];
                }
                let lay = crate::ui::main_layout(self.screen, self);
                if lay.list.contains(pos) {
                    self.select(self.selected as isize + if down { 1 } else { -1 });
                } else if lay.detail.contains(pos) {
                    self.file_scroll = if down { self.file_scroll + 1 } else { self.file_scroll.saturating_sub(1) };
                }
                vec![]
            }
            _ => vec![],
        }
    }

    fn on_click(&mut self, c: Click) -> Vec<Cmd> {
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        match c {
            Click::Key(k) => self.on_key(k),
            Click::Row(i) => {
                self.select(i as isize);
                vec![]
            }
            Click::Tab(t) => {
                self.detail_tab = t;
                vec![]
            }
            Click::Entry(i) => {
                let Some(Modal::Add(f)) = &mut self.modal else { return vec![] };
                let open = match &mut f.step {
                    AddStep::Source => {
                        let again = f.browser.selected == i;
                        f.browser.selected = i;
                        if again {
                            // Choosing from the browser, not the text box.
                            f.input.clear();
                        }
                        again
                    }
                    AddStep::PickFolder(b) => {
                        let again = b.selected == i;
                        b.selected = i;
                        again
                    }
                    AddStep::Details => false,
                };
                if open { self.on_key(enter) } else { vec![] }
            }
            Click::File(i) => {
                if let Some(Modal::Add(f)) = &mut self.modal
                    && let Some(c) = f.checked.get_mut(i)
                {
                    *c = !*c;
                    f.file_sel = i;
                    f.focus = DetailsFocus::Files;
                }
                vec![]
            }
            Click::Button(b) => {
                if let Some(Modal::Add(f)) = &mut self.modal {
                    f.focus = b;
                }
                self.on_key(enter)
            }
            Click::Remove(choice) => {
                if let Some(Modal::Remove { choice: c, .. }) = &mut self.modal {
                    *c = choice;
                }
                self.on_key(enter)
            }
        }
    }
}

/// Returns (keep modal open, commands).
fn add_source_key(f: &mut AddFlow, k: KeyEvent) -> (bool, Vec<Cmd>) {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let b = &mut f.browser;
    let mut cmds = vec![];
    match k.code {
        KeyCode::Esc => return (false, vec![]),
        KeyCode::Up => b.up(),
        KeyCode::Down => b.down(),
        KeyCode::PageUp => (0..10).for_each(|_| b.up()),
        KeyCode::PageDown => (0..10).for_each(|_| b.down()),
        KeyCode::Home => b.selected = 0,
        KeyCode::End => b.selected = b.entries.len().saturating_sub(1),
        KeyCode::Left => b.parent(),
        KeyCode::Right => {
            if b.entries.get(b.selected).is_some_and(|e| e.is_dir) {
                b.enter();
            }
        }
        KeyCode::Char('h') if ctrl => b.toggle_hidden(),
        KeyCode::Char('u') if ctrl => f.input.clear(),
        KeyCode::Backspace => {
            if f.input.pop().is_none() {
                b.parent();
            }
        }
        KeyCode::Char(c) if !ctrl => f.input.push(c),
        KeyCode::Enter if f.pending.is_none() => {
            let src = if f.input.trim().is_empty() {
                b.enter().map(|p| p.display().to_string())
            } else {
                Some(fsbrowse::normalize_source(&f.input))
            };
            if let Some(src) = src {
                f.pending = Some(src.clone());
                cmds.push(Cmd::Preview(src));
            }
        }
        _ => {}
    }
    f.step = AddStep::Source;
    (true, cmds)
}

fn add_details_key(f: &mut AddFlow, k: KeyEvent, pending_dir: &mut Option<PathBuf>) -> Result<Vec<Cmd>, String> {
    let n_files = f.checked.len();
    match k.code {
        KeyCode::Esc => {
            f.step = AddStep::Source;
            f.preview = None;
        }
        KeyCode::Tab => f.focus = f.focus.step(1),
        KeyCode::BackTab => f.focus = f.focus.step(-1),
        KeyCode::Up | KeyCode::Char('k') => match f.focus {
            DetailsFocus::Files if f.file_sel > 0 => f.file_sel -= 1,
            DetailsFocus::Files => f.focus = DetailsFocus::SaveTo,
            DetailsFocus::Start | DetailsFocus::StartPaused => f.focus = DetailsFocus::Files,
            DetailsFocus::SaveTo => {}
        },
        KeyCode::Down | KeyCode::Char('j') => match f.focus {
            DetailsFocus::SaveTo => f.focus = DetailsFocus::Files,
            DetailsFocus::Files if f.file_sel + 1 < n_files => f.file_sel += 1,
            DetailsFocus::Files => f.focus = DetailsFocus::Start,
            _ => {}
        },
        KeyCode::Left | KeyCode::Right if matches!(f.focus, DetailsFocus::Start | DetailsFocus::StartPaused) => {
            f.focus = if f.focus == DetailsFocus::Start { DetailsFocus::StartPaused } else { DetailsFocus::Start };
        }
        KeyCode::Char(' ') if f.focus == DetailsFocus::Files => {
            if let Some(c) = f.checked.get_mut(f.file_sel) {
                *c = !*c;
            }
        }
        KeyCode::Char('a') => {
            let all = f.checked.iter().all(|c| *c);
            f.checked.iter_mut().for_each(|c| *c = !all);
        }
        KeyCode::Char(c @ '1'..='5') => {
            let i = c as usize - '1' as usize;
            if let Some(d) = f.recent.get(i).cloned() {
                f.set_out_dir(d);
            }
        }
        KeyCode::Char('c') => open_picker(f),
        KeyCode::Enter | KeyCode::Char(' ') => match f.focus {
            DetailsFocus::SaveTo => open_picker(f),
            _ if f.adding => {}
            focus => {
                let Some(p) = &f.preview else { return Ok(vec![]) };
                let picked: Vec<usize> = f.checked.iter().enumerate().filter_map(|(i, c)| c.then_some(i)).collect();
                if picked.is_empty() {
                    return Err("select at least one file (space toggles, a = all)".into());
                }
                let only = (picked.len() != f.checked.len()).then_some(picked);
                f.adding = true;
                *pending_dir = Some(f.out_dir.clone());
                return Ok(vec![Cmd::Add {
                    src: p.src.clone(),
                    out: f.out_dir.clone(),
                    only,
                    paused: focus == DetailsFocus::StartPaused,
                }]);
            }
        },
        _ => {}
    }
    Ok(vec![])
}

fn open_picker(f: &mut AddFlow) {
    let mut start = f.out_dir.as_path();
    while !start.is_dir() {
        match start.parent() {
            Some(p) => start = p,
            None => break,
        }
    }
    f.step = AddStep::PickFolder(Browser::new(start.to_path_buf(), BrowseMode::Directory));
}

/// Sets `f.step` to Details when the picker closes; leaves it as Source
/// (the placeholder) while the picker should stay open.
fn pick_folder_key(f: &mut AddFlow, b: &mut Browser, k: KeyEvent) {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    match k.code {
        KeyCode::Esc => f.step = AddStep::Details,
        KeyCode::Up | KeyCode::Char('k') => b.up(),
        KeyCode::Down | KeyCode::Char('j') => b.down(),
        KeyCode::PageUp => (0..10).for_each(|_| b.up()),
        KeyCode::PageDown => (0..10).for_each(|_| b.down()),
        KeyCode::Home | KeyCode::Char('g') => b.selected = 0,
        KeyCode::End | KeyCode::Char('G') => b.selected = b.entries.len().saturating_sub(1),
        KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') if !ctrl => b.parent(),
        KeyCode::Char('h') if ctrl => b.toggle_hidden(),
        KeyCode::Char('~') => {
            if let Some(u) = directories::UserDirs::new() {
                b.cd(u.home_dir());
            }
        }
        KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
            b.enter();
        }
        KeyCode::Char('s') | KeyCode::Char(' ') => {
            f.set_out_dir(b.cwd.clone());
            f.focus = DetailsFocus::Start;
            f.step = AddStep::Details;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::FileView;

    fn key(c: KeyCode) -> AppEvent {
        AppEvent::Key(KeyEvent::new(c, KeyModifiers::NONE))
    }
    fn ch(c: char) -> AppEvent {
        key(KeyCode::Char(c))
    }
    fn ctrl(c: char) -> AppEvent {
        AppEvent::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
    }

    pub(crate) fn tv(id: usize) -> TorrentView {
        TorrentView {
            id,
            name: format!("t{id}"),
            total: 100,
            done: 50,
            uploaded: 0,
            down_mib_s: 1.0,
            up_mib_s: 0.0,
            eta: None,
            peers_live: 0,
            peers_seen: 0,
            state: TorrentState::Live,
            file_count: 1,
            files: vec![FileView { name: "f".into(), len: 100, done: 50 }],
            peers: vec![],
            out_dir: PathBuf::from("/tmp"),
            error: None,
        }
    }

    fn preview(src: &str, n: usize) -> Preview {
        Preview { name: "x".into(), files: (0..n).map(|i| (format!("f{i}"), 10)).collect(), src: src.into() }
    }

    fn flow(app: &App) -> &AddFlow {
        match &app.modal {
            Some(Modal::Add(f)) => f,
            m => panic!("expected add flow, got {m:?}"),
        }
    }

    fn type_str(app: &mut App, s: &str) {
        for c in s.chars() {
            app.update(ch(c));
        }
    }

    /// Opens add, types a source, resolves it with `n` files → Details step.
    fn to_details(app: &mut App, n: usize) {
        app.update(ch('a'));
        type_str(app, "/a/x.torrent");
        assert_eq!(app.update(key(KeyCode::Enter)), vec![Cmd::Preview("/a/x.torrent".into())]);
        app.update(AppEvent::Preview(Ok(preview("/a/x.torrent", n))));
        assert!(matches!(flow(app).step, AddStep::Details));
    }

    #[test]
    fn enter_starts_with_defaults() {
        let mut app = App::new("/dl".into());
        to_details(&mut app, 2);
        assert_eq!(flow(&app).focus, DetailsFocus::Start);
        let cmds = app.update(key(KeyCode::Enter));
        assert_eq!(
            cmds,
            vec![Cmd::Add { src: "/a/x.torrent".into(), out: "/dl".into(), only: None, paused: false }]
        );
        assert!(app.update(key(KeyCode::Enter)).is_empty(), "no double add");
        assert_eq!(app.update(AppEvent::Added(Ok(0))), vec![Cmd::SaveRecent(vec![])]);
        assert!(app.modal.is_none());
    }

    #[test]
    fn partial_selection_and_start_paused() {
        let mut app = App::new("/dl".into());
        to_details(&mut app, 3);
        app.update(key(KeyCode::Tab)); // StartPaused
        app.update(key(KeyCode::Tab)); // SaveTo
        app.update(key(KeyCode::Tab)); // Files
        assert_eq!(flow(&app).focus, DetailsFocus::Files);
        app.update(key(KeyCode::Down));
        app.update(ch(' '));
        app.update(key(KeyCode::Down));
        app.update(key(KeyCode::Down)); // past last → Start
        app.update(key(KeyCode::Right)); // StartPaused
        let cmds = app.update(key(KeyCode::Enter));
        assert_eq!(
            cmds,
            vec![Cmd::Add { src: "/a/x.torrent".into(), out: "/dl".into(), only: Some(vec![0, 2]), paused: true }]
        );
    }

    #[test]
    fn none_selected_refuses() {
        let mut app = App::new("/dl".into());
        to_details(&mut app, 2);
        app.update(ch('a'));
        assert!(app.update(key(KeyCode::Enter)).is_empty());
        assert_eq!(app.status_text().unwrap().1, StatusKind::Error);
    }

    #[test]
    fn preview_error_stays_on_source() {
        let mut app = App::new("/dl".into());
        app.update(ch('a'));
        type_str(&mut app, "zzz");
        app.update(key(KeyCode::Enter));
        assert!(flow(&app).resolving());
        assert!(app.update(key(KeyCode::Enter)).is_empty(), "no re-issue while resolving");
        app.update(AppEvent::Preview(Err("bad bencode".into())));
        assert!(matches!(flow(&app).step, AddStep::Source));
        assert!(!flow(&app).resolving());
        assert!(app.status_text().unwrap().0.contains("bad bencode"));
    }

    #[test]
    fn stale_preview_ignored() {
        let mut app = App::new("/dl".into());
        app.update(ch('a'));
        type_str(&mut app, "/new");
        app.update(key(KeyCode::Enter));
        app.update(AppEvent::Preview(Ok(preview("/old", 1))));
        assert!(matches!(flow(&app).step, AddStep::Source));
        assert!(flow(&app).resolving());
    }

    #[test]
    fn esc_in_details_goes_back_then_closes() {
        let mut app = App::new("/dl".into());
        to_details(&mut app, 1);
        app.update(key(KeyCode::Esc));
        assert!(matches!(flow(&app).step, AddStep::Source));
        assert_eq!(flow(&app).input, "/a/x.torrent");
        app.update(key(KeyCode::Esc));
        assert!(app.modal.is_none());
    }

    #[test]
    fn source_browser_picks_newest_torrent() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("z.torrent"), b"x").unwrap();
        let mut app = App::new(tmp.path().to_path_buf());
        app.update(ch('a'));
        if let Some(Modal::Add(f)) = &mut app.modal {
            f.browser.cd(tmp.path());
        }
        app.update(key(KeyCode::Down)); // past ".."
        let want = tmp.path().join("z.torrent").display().to_string();
        assert_eq!(app.update(key(KeyCode::Enter)), vec![Cmd::Preview(want)]);
    }

    #[test]
    fn backspace_on_empty_input_goes_up() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("sub")).unwrap();
        let mut app = App::new("/dl".into());
        app.update(ch('a'));
        if let Some(Modal::Add(f)) = &mut app.modal {
            f.browser.cd(&tmp.path().join("sub"));
        }
        type_str(&mut app, "x");
        app.update(key(KeyCode::Backspace));
        assert_eq!(flow(&app).browser.cwd, tmp.path().join("sub"));
        app.update(key(KeyCode::Backspace));
        assert_eq!(flow(&app).browser.cwd, tmp.path());
    }

    #[test]
    fn folder_picker_and_recent() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("movies")).unwrap();
        let mut app = App::new(tmp.path().to_path_buf());
        to_details(&mut app, 1);
        app.update(ch('c'));
        assert!(matches!(flow(&app).step, AddStep::PickFolder(_)));
        app.update(key(KeyCode::Down)); // past ".."
        app.update(key(KeyCode::Enter)); // into movies
        app.update(ch('s'));
        assert!(matches!(flow(&app).step, AddStep::Details));
        assert_eq!(flow(&app).out_dir, tmp.path().join("movies"));
        assert!(flow(&app).free.is_some());
        app.update(key(KeyCode::Enter));
        let cmds = app.update(AppEvent::Added(Ok(1)));
        assert_eq!(cmds, vec![Cmd::SaveRecent(vec![tmp.path().join("movies")])]);

        // Next add defaults to the last used folder; `1` = default dir.
        app.update(ch('a'));
        assert_eq!(flow(&app).out_dir, tmp.path().join("movies"));
        assert_eq!(flow(&app).recent, vec![tmp.path().to_path_buf(), tmp.path().join("movies")]);
        type_str(&mut app, "/a/x.torrent");
        app.update(key(KeyCode::Enter));
        app.update(AppEvent::Preview(Ok(preview("/a/x.torrent", 1))));
        app.update(ch('1'));
        assert_eq!(flow(&app).out_dir, tmp.path());
    }

    #[test]
    fn picker_esc_returns_without_change() {
        let mut app = App::new("/dl".into());
        to_details(&mut app, 1);
        app.update(key(KeyCode::Tab));
        app.update(key(KeyCode::Tab)); // SaveTo
        app.update(key(KeyCode::Enter));
        assert!(matches!(flow(&app).step, AddStep::PickFolder(_)));
        app.update(key(KeyCode::Esc));
        assert!(matches!(flow(&app).step, AddStep::Details));
        assert_eq!(flow(&app).out_dir, PathBuf::from("/dl"));
    }

    #[test]
    fn paste_on_main_opens_add_and_resolves() {
        let mut app = App::new("/dl".into());
        let cmds = app.update(AppEvent::Paste("'/a/My\\ x.torrent'\n".into()));
        assert_eq!(cmds, vec![Cmd::Preview("/a/My x.torrent".into())]);
        assert_eq!(flow(&app).input, "/a/My x.torrent");
        assert!(flow(&app).resolving());
    }

    #[test]
    fn typed_path_on_main_opens_add() {
        let mut app = App::new("/dl".into());
        type_str(&mut app, "/a/x.torrent");
        assert_eq!(flow(&app).input, "/a/x.torrent");
        assert_eq!(app.update(key(KeyCode::Enter)), vec![Cmd::Preview("/a/x.torrent".into())]);
    }

    #[test]
    fn space_toggles_pause_resume() {
        let mut app = App::new("/dl".into());
        let mut paused = tv(2);
        paused.state = TorrentState::Paused;
        app.update(AppEvent::Tick(vec![tv(1), paused]));
        assert_eq!(app.update(ch(' ')), vec![Cmd::Pause(1)]);
        app.update(ch('j'));
        assert_eq!(app.update(ch(' ')), vec![Cmd::Resume(2)]);
        assert_eq!(app.update(ch('o')), vec![Cmd::OpenFolder("/tmp".into())]);
    }

    #[test]
    fn remove_dialog_choices() {
        let mut app = App::new("/dl".into());
        app.update(AppEvent::Tick(vec![tv(7)]));
        app.update(ch('d'));
        assert!(matches!(app.modal, Some(Modal::Remove { choice: RemoveChoice::Keep, .. })));
        assert_eq!(app.update(key(KeyCode::Enter)), vec![Cmd::Remove(7, false)]);
        app.update(ch('d'));
        app.update(key(KeyCode::Right));
        assert_eq!(app.update(key(KeyCode::Enter)), vec![Cmd::Remove(7, true)]);
        app.update(ch('D'));
        app.update(key(KeyCode::Right)); // Cancel
        assert!(app.update(key(KeyCode::Enter)).is_empty());
        assert!(app.modal.is_none());
        app.update(ch('d'));
        assert!(app.update(key(KeyCode::Esc)).is_empty());
        assert!(app.modal.is_none());
    }

    #[test]
    fn tabs_by_number() {
        let mut app = App::new("/dl".into());
        app.update(ch('2'));
        assert_eq!(app.detail_tab, DetailTab::Peers);
        app.update(ch('3'));
        assert_eq!(app.detail_tab, DetailTab::Speed);
        app.update(ch('4'));
        assert_eq!(app.detail_tab, DetailTab::Info);
        app.update(key(KeyCode::Tab));
        assert_eq!(app.detail_tab, DetailTab::Files);
    }

    #[test]
    fn peer_rates_from_counters() {
        use crate::engine::PeerView;
        let peer = |down, up| PeerView {
            addr: "1.2.3.4:6881".into(),
            client: None,
            via: "TCP".into(),
            downloaded: down,
            uploaded: up,
            pieces: 0,
            incoming: false,
        };
        let mut app = App::new("/dl".into());
        let t0 = Instant::now();
        let mut v = tv(1);
        v.peers = vec![peer(0, 0)];
        app.on_tick(vec![v.clone()], t0);
        assert_eq!(app.peer_rate(1, "1.2.3.4:6881"), (0.0, 0.0));
        v.peers = vec![peer(1_000_000, 100_000)];
        app.on_tick(vec![v.clone()], t0 + Duration::from_secs(1));
        let (d, u) = app.peer_rate(1, "1.2.3.4:6881");
        assert_eq!((d, u), (500_000.0, 50_000.0), "half-weight smoothing of 1 MB/s");
        // Peer disconnects → entry dropped.
        v.peers = vec![];
        app.on_tick(vec![v], t0 + Duration::from_secs(2));
        assert!(app.peer_rates.is_empty());
    }

    #[test]
    fn tick_clamps_selection_and_caps_history() {
        let mut app = App::new("/dl".into());
        app.update(AppEvent::Tick(vec![tv(1), tv(2), tv(3)]));
        app.update(ch('G'));
        assert_eq!(app.selected, 2);
        app.update(AppEvent::Tick(vec![tv(1)]));
        assert_eq!(app.selected, 0);
        for _ in 0..200 {
            app.update(AppEvent::Tick(vec![tv(1)]));
        }
        assert_eq!(app.down_hist[&1].len(), HIST_LEN);
        app.update(AppEvent::Tick(vec![]));
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn empty_list_actions_noop() {
        let mut app = App::new("/dl".into());
        for c in [' ', 'p', 'r', 'd', 'D', 'o'] {
            assert!(app.update(ch(c)).is_empty());
        }
        assert!(app.modal.is_none());
    }

    #[test]
    fn dirty_only_on_change() {
        let mut app = App::new("/dl".into());
        app.update(AppEvent::Tick(vec![tv(1)]));
        app.dirty = false;
        let mut idle = tv(1);
        idle.down_mib_s = 0.0;
        app.update(AppEvent::Tick(vec![idle.clone()]));
        assert!(app.dirty);
        app.dirty = false;
        app.update(AppEvent::Tick(vec![idle.clone()]));
        assert!(!app.dirty);
        app.update(ch('j'));
        assert!(app.dirty);
    }

    /// Draw `app` into a test terminal (fills `app.hits`) and click the
    /// first region whose action matches `want`.
    fn click(app: &mut App, want: impl Fn(&Click) -> bool) -> Vec<Cmd> {
        use ratatui::{Terminal, backend::TestBackend};
        let mut t = Terminal::new(TestBackend::new(app.screen.width, app.screen.height)).unwrap();
        t.draw(|f| crate::ui::draw(f, app)).unwrap();
        let r = app.hits.borrow().iter().find(|(_, c)| want(c)).map(|(r, _)| *r).expect("no such clickable region");
        app.update(AppEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: r.x + r.width / 2,
            row: r.y,
            modifiers: KeyModifiers::NONE,
        }))
    }

    fn is_key(c: &Click, code: KeyCode) -> bool {
        matches!(c, Click::Key(k) if k.code == code)
    }

    #[test]
    fn click_rows_tabs_and_footer() {
        let mut app = App::new("/dl".into());
        app.update(AppEvent::Resize(120, 40));
        app.update(AppEvent::Tick(vec![tv(1), tv(2), tv(3)]));
        click(&mut app, |c| *c == Click::Row(2));
        assert_eq!(app.selected, 2);
        click(&mut app, |c| *c == Click::Tab(DetailTab::Info));
        assert_eq!(app.detail_tab, DetailTab::Info);
        assert_eq!(click(&mut app, |c| is_key(c, KeyCode::Char(' '))), vec![Cmd::Pause(3)]);
        click(&mut app, |c| is_key(c, KeyCode::Char('a')));
        assert!(matches!(app.modal, Some(Modal::Add(_))));
        // Main-screen regions are not clickable under a dialog.
        let before = app.selected;
        let r = {
            use ratatui::{Terminal, backend::TestBackend};
            let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
            t.draw(|f| crate::ui::draw(f, &app)).unwrap();
            app.hits.borrow().iter().any(|(_, c)| matches!(c, Click::Row(_)))
        };
        assert!(!r);
        assert_eq!(app.selected, before);
    }

    #[test]
    fn click_through_add_flow() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("z.torrent"), b"x").unwrap();
        std::fs::create_dir(tmp.path().join("movies")).unwrap();
        let mut app = App::new(tmp.path().to_path_buf());
        app.update(AppEvent::Resize(120, 40));
        app.update(ch('a'));
        if let Some(Modal::Add(f)) = &mut app.modal {
            f.browser.cd(tmp.path());
        }
        // entries: .., movies/, z.torrent → click z twice (select, then choose).
        assert!(click(&mut app, |c| *c == Click::Entry(2)).is_empty());
        let want = tmp.path().join("z.torrent").display().to_string();
        assert_eq!(click(&mut app, |c| *c == Click::Entry(2)), vec![Cmd::Preview(want.clone())]);
        app.update(AppEvent::Preview(Ok(preview(&want, 2))));

        click(&mut app, |c| *c == Click::File(1));
        assert_eq!(flow(&app).checked, vec![true, false]);

        // Folder: click "change", click movies twice to open, click "Use".
        click(&mut app, |c| is_key(c, KeyCode::Char('c')));
        assert!(matches!(flow(&app).step, AddStep::PickFolder(_)));
        click(&mut app, |c| *c == Click::Entry(1));
        click(&mut app, |c| *c == Click::Entry(1));
        click(&mut app, |c| is_key(c, KeyCode::Char('s')));
        assert_eq!(flow(&app).out_dir, tmp.path().join("movies"));

        // Quick-pick chip 1 = the default folder.
        click(&mut app, |c| is_key(c, KeyCode::Char('1')));
        assert_eq!(flow(&app).out_dir, tmp.path());

        let cmds = click(&mut app, |c| *c == Click::Button(DetailsFocus::StartPaused));
        assert_eq!(cmds, vec![Cmd::Add { src: want, out: tmp.path().to_path_buf(), only: Some(vec![0]), paused: true }]);
    }

    #[test]
    fn click_remove_choices() {
        let mut app = App::new("/dl".into());
        app.update(AppEvent::Resize(120, 40));
        app.update(AppEvent::Tick(vec![tv(5)]));
        app.update(ch('d'));
        assert_eq!(click(&mut app, |c| *c == Click::Remove(RemoveChoice::Delete)), vec![Cmd::Remove(5, true)]);
        app.update(ch('d'));
        assert!(click(&mut app, |c| *c == Click::Remove(RemoveChoice::Cancel)).is_empty());
        assert!(app.modal.is_none());
        app.update(ch('?'));
        click(&mut app, |c| is_key(c, KeyCode::Esc));
        assert!(app.modal.is_none());
    }

    #[test]
    fn ctrl_c_quits_from_modal() {
        let mut app = App::new("/dl".into());
        app.update(ch('a'));
        app.update(ctrl('c'));
        assert!(app.should_quit);
    }
}
