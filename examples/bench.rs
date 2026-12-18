//! Headless throughput benchmark.
//!
//!     cargo run --release --example bench -- <tuned|baseline> <SOURCE> <SECS> <WORKDIR>
//!
//! Starts a fresh session in WORKDIR (deleted first), adds SOURCE, samples
//! downloaded bytes once a second for SECS seconds, prints one CSV summary
//! line, then removes the torrent and its data.

use std::{path::PathBuf, time::{Duration, Instant}};

use rtt::engine::{Engine, Tuning};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(a.len() == 4, "usage: bench <tuned|baseline> <SOURCE> <SECS> <WORKDIR>");
    let tuning = match a[0].as_str() {
        "tuned" => Tuning::default(),
        "baseline" => Tuning::baseline(),
        o => anyhow::bail!("unknown profile {o}"),
    };
    let secs: u64 = a[2].parse()?;
    let work = PathBuf::from(&a[3]);
    let _ = std::fs::remove_dir_all(&work);
    let engine = Engine::start(work.join("dl"), work.join("data"), &tuning).await?;

    let t0 = Instant::now();
    let id = engine.add(&a[1], work.join("dl"), None, false).await?;
    let mut first_byte: Option<Duration> = None;
    let mut peak_peers = 0u32;
    let mut done = 0u64;
    while t0.elapsed() < Duration::from_secs(secs) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Some(t) = engine.snapshot(None).into_iter().find(|t| t.id == id) {
            done = t.done;
            peak_peers = peak_peers.max(t.peers_live);
            if done > 0 && first_byte.is_none() {
                first_byte = Some(t0.elapsed());
            }
        }
    }
    let el = t0.elapsed().as_secs_f64();
    println!(
        "profile={},secs={:.0},bytes={},avg_mib_s={:.2},first_byte_s={},peak_peers={},listen_port={:?}",
        a[0],
        el,
        done,
        done as f64 / el / 1048576.0,
        first_byte.map_or("none".into(), |d| format!("{:.1}", d.as_secs_f64())),
        peak_peers,
        engine.listen_port(),
    );
    engine.remove(id, true).await?;
    Ok(())
}
