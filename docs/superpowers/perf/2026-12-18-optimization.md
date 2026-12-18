# Optimization pass — 2026-12-18

Machine: macOS arm64, home connection. Torrent: Debian 13.8.0 amd64 netinst
(public swarm, well seeded). All runs from a fresh session/data dir.

## Changes

1. **Network tuning** (`engine::Tuning`, defaults; config-overridable)
   - Incoming connections enabled. **Bug fix:** v0.1 never listened
     (librqbit default `listen: None`), so `--port` / `listen_port` did nothing.
   - TCP + uTP listener, UPnP port forwarding on.
   - Peer limit 128 → 200 per torrent.
   - Six public UDP trackers appended to public torrents (librqbit drops
     extras for torrents flagged private).
   - Connect timeout 6 s.
2. **UI CPU**
   - Redraw only when state changed (`App::dirty`); identical ticks draw nothing.
   - Per-file lists built only for the selected torrent (`snapshot(files_for)`);
     other torrents carry just `file_count`. Selection change triggers an
     immediate snapshot so the file list never lags a tick.
3. **Release profile**: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.

## Results

### Throughput — `examples/bench.rs`, 60 s each, alternating

| run | profile | avg MiB/s | first byte | peak peers |
|---|---|---|---|---|
| 1 | baseline | 3.01 | 5.8 s | 94 |
| 2 | tuned | 3.57 | 3.5 s | 147 |
| 3 | baseline | 3.51 | 4.4 s | 93 |
| 4 | tuned | 3.63 | 3.5 s | 170 |

Mean 3.26 → 3.60 MiB/s (+10%), ranges overlap. Peers +70%, time to first
byte −30%. Plausibly near the line's capacity; a slower swarm should benefit
more from extra peers/trackers. Two samples per arm: indicative, not conclusive.

### Binary size

| build | bytes |
|---|---|
| v0.1 release | 15,747,200 |
| new code, default release profile | 16,541,480 |
| new code, tuned profile | 8,230,944 (−48%) |

Release build time 42 s → 84 s (fat LTO, 1 codegen unit).

### CPU — TUI in a 140x40 pty, after 5 s warm-up

Idle (no torrents), 30 s, 2 runs each:

| build | CPU | bytes written to terminal |
|---|---|---|
| v0.1 | 0.23 % | ~3,000 |
| new, default profile | 0.07 % | 0 |
| new, tuned profile | 0.07–0.10 % | 0 |

Downloading, 40 s, 1 run each (CPU s per MiB on disk):

| build | CPU s | MiB on disk | s/MiB |
|---|---|---|---|
| v0.1 | 2.89 | 226 | 0.0128 |
| new, default profile | 3.90 | 305 | 0.0128 |
| new, tuned profile | 4.04 | 383 | 0.0105 |

More peers → more total CPU but proportionally more data. Per-MiB gain from
LTO is a single sample each; treat as indicative.

## Reproduce

```sh
cargo build --release --example bench
target/release/examples/bench tuned    <torrent-url> 60 /tmp/w   # or baseline
```
