# Rust Torrent TUI — Design

Date: 2026-12-18
Status: approved 2026-12-18, implemented

## Intent

A native terminal BitTorrent client written entirely in Rust. Engine is
`librqbit`; our code is the TUI, the file-system UX (picking torrents,
choosing where data lands, choosing which files to download), and session
persistence. No WASM, no C bindings to libtorrent.

## Goals

- Add torrents from a `.torrent` path, magnet link, or http(s) URL.
- Built-in file browser to pick `.torrent` files and the download folder.
- Per-file selection before download starts (tick/untick files in torrent).
- Live dashboard: list of torrents, progress, down/up speed, ETA, peers.
- Detail pane: file list with per-file progress, speed sparkline.
- Pause / resume / remove (keep data) / remove + delete data.
- Survive restart: torrents and their state come back on next launch.

## Non-goals (v1)

- Web UI, HTTP API, daemon mode, remote control.
- Torrent creation, RSS, search, streaming playback.
- Bandwidth scheduling beyond simple global rate limits.

## Anti-goals

- Blocking the UI on network or disk: the TUI must stay responsive at all times.
- Leaving the terminal broken on panic or Ctrl-C (raw mode must be restored).
- Pulling in C TLS (OpenSSL / native-tls).

## Constraints

- Pure-Rust dependency tree: `librqbit` with `default-features = false,
  features = ["rust-tls"]` (reqwest+rustls, SHA-1 via `ring`). Found during
  build: reqwest 0.13's `rustls` feature pulls `aws-lc-rs` (C/asm crypto core)
  as rustls provider. Avoiding it needs a librqbit patch; accepted for v1.
- Rust stable, edition 2024. Targets macOS + Linux.

## Approaches considered

1. Write the BitTorrent protocol from scratch — full control, most work.
2. **Wrap `librqbit` and build our TUI on top — chosen by user.** Mature
   pure-Rust engine with DHT, magnets, trackers, resume, persistence; we
   focus on UX.
3. Hybrid (own engine, borrow DHT crate) — middle ground, still large.

## Architecture

```
src/
  main.rs        CLI args (clap), terminal setup/teardown, panic hook
  app.rs         App state + event loop (tokio::select! over input, tick, engine)
  engine.rs      thin wrapper around librqbit::Session (add/pause/resume/remove,
                 snapshot of stats into plain structs for the UI)
  ui/
    mod.rs       layout + draw dispatch
    list.rs      torrent table
    detail.rs    files / peers / speed sparkline tabs
    browser.rs   file browser widget (dirs + *.torrent filter)
    add.rs       add-torrent dialog: source input, output dir, file checklist
    help.rs      keybinding overlay
  fsbrowse.rs    directory listing, sorting, hidden toggle (no UI code)
  config.rs      config file (download dir, rate limits, listen port)
```

- Event loop: one task polls crossterm `EventStream`, a 250 ms tick refreshes
  stats snapshots from `ManagedTorrent::stats()`. Draw once per event/tick.
- Engine calls (add, delete) run as spawned tasks; results come back over an
  mpsc channel as `AppEvent`s so the UI never awaits the network.
- Session persistence: librqbit `persistence` enabled, stored under the
  platform data dir (`directories` crate).
- Default download dir: `~/Downloads/rtorrent-tui` (overridable via config /
  `--dir`).

## TUI sketch

```
┌ Torrents ──────────────────────────────────────────────────────────┐
│ #  Name                    Size     Progress        ↓       ↑   ETA │
│ 1  debian-13.iso           3.7 GiB  ████████░░ 82%  12 MB/s 1 MB/s 1m│
│ 2  ubuntu-24.04.iso        5.9 GiB  ██░░░░░░░░ 21%  4 MB/s  0      9m│
├ Detail: debian-13.iso ─────────── [Files] Peers Speed ──────────────┤
│ [x] debian-13.iso                         3.7 GiB  82%               │
│ ↓ ▁▂▃▅▇▇▆▇█▇  peers 34/120                                          │
└ a add  p pause  r resume  d remove  D remove+data  tab pane  ? help ┘
```

Add dialog: `Tab` cycles Source / Output dir / Files. `Ctrl-O` opens the file
browser for whichever field is focused. Space toggles a file. Enter confirms.

## Decided by user

- Engine: librqbit (option 2).
- Native terminal app with a nice TUI; no WASM.

## My calls (correct if wrong)

- "File system" = in-app file browser + output-dir choice + per-file selection,
  on top of librqbit's normal disk storage. No custom storage backend.
- Magnets and DHT included (free from librqbit).
- Global rate limits in config only, not editable in UI for v1.
- Binary name `rtt` (rust torrent tui).

## Left to the builder

- Exact widget styling, colours, sparkline window length.
- Error toast vs status-line presentation.
- Test strategy details (unit tests for fsbrowse, formatting helpers, app
  state reducer; engine smoke test with a local tiny torrent).
