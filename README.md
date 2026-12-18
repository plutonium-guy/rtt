# rtt — Rust Torrent TUI

Terminal BitTorrent client in Rust. Engine: [librqbit](https://github.com/ikatson/rqbit)
(DHT, magnets, HTTP/UDP trackers, uTP, fast-resume). UI: ratatui.

## Run

```sh
cargo run --release -- [--dir ~/Downloads/torrents] [--port 6881] [FILE.torrent | MAGNET | URL ...]
```

Sources given on the command line are added straight away (all files).
Torrents persist between runs.

## Using it

- **Add:** press `a` (or paste / drag a `.torrent` file or magnet into the window).
  1. *Choose source* — browser opens in `~/Downloads`, newest `.torrent` first.
     Type or paste a magnet/URL/path instead if you like. `enter` continues.
  2. *What & where* — **Save to** row shows the folder and free space (warns if
     it won't fit). `c` or `enter` on it opens a folder picker (`s` = use this
     folder); `1`–`5` quick-pick recent folders. Tick files with `space`.
     `enter` starts, or choose **Start paused**.
- **Main screen:** `space` pause/resume · `o` open folder · `d` remove (keep or
  delete files) · `1 2 3` files/speed/info · `?` all shortcuts · `q` quit.
  Mouse: click a row or tab, scroll wheel.

The footer always shows the keys that apply right now.

## Config

`config.toml` in the platform config dir (`~/Library/Application Support/rtt/` on
macOS, `~/.config/rtt/` on Linux):

```toml
download_dir = "~/Downloads/torrents"
listen_port = 6881      # 0 / unset = random port
peer_limit = 200        # max peers per torrent
utp = true              # uTP in addition to TCP
upnp = true             # ask router to forward listen port
extra_trackers = true   # add public UDP trackers to public torrents
```

Default download dir: `~/Downloads/rtorrent-tui`. Session state and `rtt.log`
live in the platform data dir. Set `RTT_LOG=info` for more logging.

## Benchmark

`cargo run --release --example bench -- <tuned|baseline> <SOURCE> <SECS> <WORKDIR>`
— headless throughput run. Results: `docs/superpowers/perf/2026-12-18-optimization.md`.

## Dependencies note

No OpenSSL / native-tls. TLS for HTTPS trackers goes through rustls, which
(via reqwest 0.13) uses `aws-lc-rs` — a Rust wrapper around a C/asm crypto core.
