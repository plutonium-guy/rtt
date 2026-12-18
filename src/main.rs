use std::{io, path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use clap::Parser;
use crossterm::{
    event::{
        DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, EventStream, KeyEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use futures::StreamExt;
use ratatui::{Terminal, backend::CrosstermBackend};
use tokio::sync::mpsc;

use rtt::{
    app::{App, AppEvent, Cmd},
    config,
    engine::Engine,
    ui,
};

/// rtt — a terminal BitTorrent client.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// Download directory (overrides config).
    #[arg(short, long)]
    dir: Option<PathBuf>,
    /// TCP listen port for incoming peers.
    #[arg(short, long)]
    port: Option<u16>,
    /// .torrent files, magnet links or URLs to add on start.
    sources: Vec<String>,
}

type Term = Terminal<CrosstermBackend<io::Stdout>>;

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
}

fn setup_terminal() -> Result<Term> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        hook(info);
    }));
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste, EnableMouseCapture)?;
    Ok(Terminal::new(CrosstermBackend::new(io::stdout()))?)
}

fn init_logging(data_dir: &std::path::Path) -> Result<PathBuf> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join("rtt.log");
    let file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    let filter = tracing_subscriber::EnvFilter::try_from_env("RTT_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(std::sync::Mutex::new(file))
        .init();
    Ok(path)
}

fn open_folder(dir: &std::path::Path) -> Result<()> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(opener)
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .with_context(|| format!("could not run {opener}"))?;
    Ok(())
}

fn spawn_cmd(engine: &Engine, data_dir: &std::path::Path, tx: &mpsc::UnboundedSender<AppEvent>, cmd: Cmd) {
    let engine = engine.clone();
    let tx = tx.clone();
    let data_dir = data_dir.to_path_buf();
    tokio::spawn(async move {
        let err = |e: anyhow::Error| format!("{e:#}");
        let ev = match cmd {
            Cmd::Preview(src) => AppEvent::Preview(engine.preview(&src).await.map_err(err)),
            Cmd::Add { src, out, only, paused } => {
                AppEvent::Added(engine.add(&src, out, only, paused).await.map_err(err))
            }
            Cmd::OpenFolder(dir) => AppEvent::Op(open_folder(&dir).map_err(err)),
            Cmd::SaveRecent(dirs) => AppEvent::Op(config::save_recent(&data_dir, &dirs).map_err(err)),
            Cmd::Pause(id) => AppEvent::Op(engine.pause(id).await.map_err(err)),
            Cmd::Resume(id) => AppEvent::Op(engine.resume(id).await.map_err(err)),
            Cmd::Remove(id, del) => AppEvent::Op(engine.remove(id, del).await.map_err(err)),
        };
        let _ = tx.send(ev);
    });
}

async fn run(
    term: &mut Term,
    engine: Engine,
    mut app: App,
    initial: Vec<String>,
    data_dir: &std::path::Path,
) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel::<AppEvent>();
    for src in initial {
        spawn_cmd(
            &engine,
            data_dir,
            &tx,
            Cmd::Add { src, out: app.default_dir.clone(), only: None, paused: false },
        );
    }
    let size = term.size()?;
    app.update(AppEvent::Resize(size.width, size.height));
    let mut events = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        if app.dirty {
            term.draw(|f| ui::draw(f, &app))?;
            app.dirty = false;
        }
        let ev = tokio::select! {
            _ = tick.tick() => AppEvent::Tick(engine.snapshot(app.selected_id())),
            Some(ev) = rx.recv() => ev,
            maybe = events.next() => match maybe {
                Some(Ok(Event::Key(k))) if k.kind != KeyEventKind::Release => AppEvent::Key(k),
                Some(Ok(Event::Paste(s))) => AppEvent::Paste(s),
                Some(Ok(Event::Mouse(m))) => AppEvent::Mouse(m),
                Some(Ok(Event::Resize(w, h))) => AppEvent::Resize(w, h),
                Some(Ok(_)) => continue,
                Some(Err(e)) => return Err(e.into()),
                None => return Ok(()),
            },
        };
        let was_selected = app.selected_id();
        for cmd in app.update(ev) {
            spawn_cmd(&engine, data_dir, &tx, cmd);
        }
        // New selection: fetch its file list now instead of on the next tick.
        if app.selected_id() != was_selected {
            app.update(AppEvent::Tick(engine.snapshot(app.selected_id())));
        }
        if app.should_quit {
            return Ok(());
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let dirs = config::dirs()?;
    let cfg = config::load(&dirs.config_file)?;
    let log_path = init_logging(&dirs.data_dir)?;

    let download_dir = cli
        .dir
        .map(|d| config::expand_tilde(&d))
        .or(cfg.download_dir.clone())
        .unwrap_or(dirs.default_download);
    let download_dir = std::path::absolute(&download_dir).unwrap_or(download_dir);
    let sources = cli
        .sources
        .into_iter()
        .map(|s| {
            let p = PathBuf::from(&s);
            if p.is_file() {
                std::path::absolute(&p).map(|p| p.display().to_string()).unwrap_or(s)
            } else {
                s
            }
        })
        .collect();

    eprintln!("starting session (logs: {})…", log_path.display());
    let mut tuning = cfg.tuning();
    if let Some(p) = cli.port {
        tuning.listen_port = p;
    }
    let engine = Engine::start(download_dir.clone(), dirs.data_dir.clone(), &tuning)
        .await
        .context("could not start the torrent engine")?;
    if let Some(p) = engine.listen_port() {
        eprintln!("listening for peers on port {p}");
    }

    let mut app = App::new(download_dir);
    app.listen_port = engine.listen_port();
    app.recent_dirs = config::load_recent(&dirs.data_dir);
    let mut term = setup_terminal()?;
    let res = run(&mut term, engine, app, sources, &dirs.data_dir).await;
    restore_terminal();
    res
}
