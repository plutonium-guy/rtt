//! Offline torrent inspection: parse a .torrent with networking disabled and
//! print what the add dialog would show. Never contacts trackers, DHT or peers.
//!
//!     cargo run --release --example inspect -- <FILE.torrent>

use rtt::{
    engine::{Engine, Tuning},
    fmt,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let src = std::env::args().nth(1).ok_or_else(|| anyhow::anyhow!("usage: inspect <FILE.torrent>"))?;
    let work = tempfile_dir()?;
    let engine = Engine::start(work.join("dl"), work.join("data"), &Tuning::offline()).await?;
    let t0 = std::time::Instant::now();
    let p = engine.preview(&src).await?;
    let total: u64 = p.files.iter().map(|(_, l)| l).sum();
    println!("name:   {}", p.name);
    println!("files:  {}", p.files.len());
    println!("total:  {}", fmt::bytes(total));
    println!("parsed: {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
    for (i, (n, l)) in p.files.iter().enumerate().take(20) {
        println!("  [{i:>3}] {:>10}  {n}", fmt::bytes(*l));
    }
    if p.files.len() > 20 {
        println!("  … {} more", p.files.len() - 20);
    }
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

fn tempfile_dir() -> anyhow::Result<std::path::PathBuf> {
    let d = std::env::temp_dir().join(format!("rtt-inspect-{}", std::process::id()));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
