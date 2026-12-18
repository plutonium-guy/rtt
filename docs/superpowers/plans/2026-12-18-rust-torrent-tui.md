# rtt (Rust Torrent TUI) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Native terminal BitTorrent client `rtt`: librqbit engine + ratatui UI with file browser and per-file selection.

**Architecture:** Pure state (`App`) mutated by a reducer from `AppEvent`s; a tokio loop feeds input, ticks and engine results into it; `ui::draw(&App)` renders. Engine calls run in spawned tasks and report back over mpsc so drawing never awaits network.

**Tech Stack:** Rust 2024, tokio, librqbit 9.1 (`rust-tls`), ratatui 0.30, crossterm (event-stream), clap, directories, serde/toml, anyhow.

**Spec:** `docs/superpowers/specs/2026-12-18-rust-torrent-tui-design.md`

## Global Constraints

- `librqbit = { version = "9.1", default-features = false, features = ["rust-tls"] }` — no native-tls/OpenSSL in `cargo tree`.
- Binary name `rtt`. Default download dir `~/Downloads/rtorrent-tui`; `--dir` overrides config.
- Terminal raw mode/alt screen restored on normal exit, error, and panic.
- UI never awaits engine futures inline.

## Review Focus

- Non-existent / unreadable directory in browser → error shown in browser, stays on previous dir (test in Task 2).
- Malformed `.torrent` / bad magnet in add dialog → status-line error, dialog stays open (test in Task 4 reducer).
- Magnet whose metadata takes long → dialog shows "resolving…" and UI stays responsive (manual check, Task 5).
- Removing selected torrent when list becomes empty → selection clamps, no panic (test in Task 4).
- Tiny terminal (e.g. 40x10) → draw does not panic (test in Task 6 with `TestBackend`).

---

### Task 1: Scaffold + formatting helpers

**Files:** Create `Cargo.toml`, `src/main.rs`, `src/fmt.rs`

**Produces:** `fmt::bytes(u64) -> String` ("1.5 GiB", "512 B"), `fmt::speed(f64 mib_s) -> String` ("12.0 MiB/s", "0 B/s"), `fmt::eta(Option<Duration>) -> String` ("1h 02m", "3m 05s", "∞").

- [ ] Tests: `bytes(0)=="0 B"`, `bytes(1536)=="1.5 KiB"`, `bytes(3_972_844_748)=="3.7 GiB"`, `eta(None)=="∞"`, `eta(Some(65s))=="1m 05s"`, `eta(Some(3725s))=="1h 02m"`.
- [ ] Implement, `cargo test` passes, `cargo tree | grep -i openssl` empty.

### Task 2: File-system browser model (`src/fsbrowse.rs`)

**Produces:** `struct Browser { cwd: PathBuf, entries: Vec<Entry>, selected: usize, show_hidden: bool, mode: BrowseMode, error: Option<String> }`, `enum BrowseMode { TorrentFile, Directory }`, `struct Entry { name: String, path: PathBuf, is_dir: bool, size: u64 }`; methods `Browser::new(cwd, mode) -> Browser`, `refresh()`, `up()`, `down()`, `enter() -> Option<PathBuf>` (dir → navigate, returns None; matching file → Some(path)), `parent()`, `toggle_hidden()`.

- [ ] Tests (tempdir): dirs sorted before files, case-insensitive; `..` entry first unless at root; TorrentFile mode lists only dirs + `*.torrent`; hidden files excluded until toggled; `enter()` on `.torrent` returns its path; navigating into unreadable/nonexistent dir sets `error` and keeps `cwd`.

### Task 3: Engine wrapper (`src/engine.rs`)

**Produces:** `struct Engine { session: Arc<Session> }`; `Engine::start(download_dir: PathBuf, data_dir: PathBuf) -> Result<Engine>` (persistence Json under `data_dir`, fastresume on, DHT on); `async fn preview(&self, src: &str) -> Result<Preview>` (list_only add) where `Preview { name: String, files: Vec<(String, u64)>, src: String }`; `async fn add(&self, src: &str, out_dir: PathBuf, only_files: Option<Vec<usize>>) -> Result<usize>`; `pause(id)`, `resume(id)`, `remove(id, delete_files: bool)`; `fn snapshot(&self) -> Vec<TorrentView>` where `TorrentView { id, name, total, done, down_mib_s, up_mib_s, eta: Option<Duration>, peers_live: u32, state: TorrentState, files: Vec<FileView{name, len, done}>, error: Option<String> }`, `enum TorrentState { Init, Live, Paused, Error, Done }`.

- [ ] Source parse: existing path → read bytes (`AddTorrent::TorrentFileBytes`); else `AddTorrent::from_cli_argument`.
- [ ] Integration test (`#[tokio::test]`, network-free): create torrent from temp file via `librqbit::create_torrent`, `preview` returns 1 file with right len; `add` into same dir → reaches `Done` after hash check within 10 s.

### Task 4: App state + reducer (`src/app.rs`)

**Produces:** `struct App { torrents: Vec<TorrentView>, selected: usize, focus: Focus, detail_tab: DetailTab, modal: Option<Modal>, status: Option<(String, Instant)>, speed_hist: HashMap<usize, VecDeque<u64>>, should_quit: bool, default_dir: PathBuf }`; `enum Modal { Add(AddDialog), Browser(Browser, BrowseTarget), ConfirmRemove{id, delete_files}, Help }`; `struct AddDialog { source: String, out_dir: PathBuf, field: AddField, preview: Option<Preview>, checked: Vec<bool>, file_sel: usize, resolving: bool }`; `enum AppEvent { Key(KeyEvent), Tick(Vec<TorrentView>), Preview(Result<Preview,String>), Added(Result<usize,String>), Op(Result<(),String>) }`; `enum Cmd { Preview(String), Add{src, out, only}, Pause(usize), Resume(usize), Remove(usize,bool) }`; `fn update(&mut self, ev: AppEvent) -> Vec<Cmd>`.

Keys: `q` quit, `j/k`/arrows move, `a` add dialog, `p` pause, `r` resume, `d` remove confirm, `D` remove+data confirm, `Tab` detail tab / dialog field, `?` help, `Esc` close modal, `Ctrl-o` in add dialog opens browser for focused field, `Enter` in Source field → `Cmd::Preview`, `Space` toggles file, `Enter` on Files → `Cmd::Add` with `only` = None if all checked.

- [ ] Tests: `a` opens Add; typing chars builds `source`; Enter emits `Preview`; `Preview(Err)` sets status, dialog stays; `Preview(Ok)` fills `checked` all true; Space toggles; confirm with one unchecked emits `Add{only: Some([...])}`; `Tick` with fewer torrents clamps `selected`; empty list `p`/`d` emit nothing; speed history capped at 120.

### Task 5: Main loop + terminal (`src/main.rs`, `src/config.rs`)

**Produces:** `Config { download_dir: Option<PathBuf>, listen_port: Option<u16> }` loaded from `<config_dir>/rtt/config.toml` (missing → default). CLI: `rtt [--dir PATH] [TORRENT...]` (positional sources added at start into default dir).

- [ ] Panic hook restores terminal before printing. `tokio::select!` over crossterm `EventStream`, 250 ms interval (→ `Tick(engine.snapshot())`), and mpsc of engine results; each `Cmd` spawns a task. librqbit tracing logs go to a file in data dir, never stdout.
- [ ] Manual: `cargo run -- <some .torrent>` shows progress; Ctrl-C/`q` leaves terminal clean.

### Task 6: UI (`src/ui/{mod,list,detail,add,browser,help}.rs`)

**Consumes:** `App`. **Produces:** `ui::draw(f: &mut Frame, app: &App)`.

- [ ] Layout per spec sketch: torrent table (Name, Size, Progress gauge, ↓, ↑, ETA, State), detail block with tabs Files / Speed (sparkline from `speed_hist`), footer key hints, status line. Modals centred; Add shows 3 fields + file checklist; Browser shows cwd, list with dir icons/sizes, error line.
- [ ] Tests: `TestBackend` 120x40 renders torrent name and "a add"; 40x10 and 10x3 render without panic for every modal.
