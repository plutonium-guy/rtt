//! Thin wrapper over `librqbit::Session` that hands the UI plain data.

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, ListenerMode,
    ListenerOptions, ManagedTorrent, PeerConnectionOptions, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState, api::TorrentIdOrHash,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub name: String,
    pub files: Vec<(String, u64)>,
    pub src: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorrentState {
    Init,
    Live,
    Paused,
    Error,
    Done,
}

impl TorrentState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Init => "checking",
            Self::Live => "downloading",
            Self::Paused => "paused",
            Self::Error => "error",
            Self::Done => "seeding",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileView {
    pub name: String,
    pub len: u64,
    pub done: u64,
}

/// One connected peer. Speeds are not reported by librqbit; the app derives
/// them from byte counters between snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerView {
    pub addr: String,
    /// From the peer's extended handshake, e.g. "qBittorrent 5.0.1".
    pub client: Option<String>,
    /// "TCP", "uTP" or "SOCKS".
    pub via: String,
    pub downloaded: u64,
    pub uploaded: u64,
    pub pieces: u32,
    pub incoming: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TorrentView {
    pub id: usize,
    pub name: String,
    pub total: u64,
    pub done: u64,
    pub uploaded: u64,
    pub down_mib_s: f64,
    pub up_mib_s: f64,
    pub eta: Option<Duration>,
    pub peers_live: u32,
    pub peers_seen: u32,
    pub state: TorrentState,
    pub file_count: usize,
    /// Empty unless this torrent was requested via `snapshot(files_for)`.
    pub files: Vec<FileView>,
    /// Connected peers; same rule as `files`.
    pub peers: Vec<PeerView>,
    pub out_dir: PathBuf,
    pub error: Option<String>,
}

impl TorrentView {
    pub fn ratio(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f64 / self.total as f64).clamp(0.0, 1.0)
        }
    }
}

#[derive(Clone)]
pub struct Engine {
    session: Arc<Session>,
}

/// Torrent file path → bytes; otherwise magnet / URL / info-hash.
async fn parse_source(src: &str) -> Result<AddTorrent<'static>> {
    let path = PathBuf::from(src);
    if path.is_file() {
        let bytes = tokio::fs::read(&path)
            .await
            .with_context(|| format!("reading {}", path.display()))?;
        return Ok(AddTorrent::TorrentFileBytes(bytes.into()));
    }
    let owned = src.trim().to_owned();
    // from_cli_argument borrows; re-wrap as an owned URL when it is one.
    match AddTorrent::from_cli_argument(&owned)? {
        AddTorrent::Url(u) => Ok(AddTorrent::Url(u.into_owned().into())),
        AddTorrent::TorrentFileBytes(b) => Ok(AddTorrent::TorrentFileBytes(b)),
    }
}

/// Well-known public UDP trackers appended to public torrents (librqbit skips
/// them for torrents flagged private).
pub const PUBLIC_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://tracker.openbittorrent.com:6969/announce",
];

/// Network tuning. `Default` is the tuned profile; `baseline()` is what v0.1
/// shipped with (librqbit defaults), kept for A/B benchmarking.
#[derive(Debug, Clone)]
pub struct Tuning {
    /// Accept incoming peer connections.
    pub listen: bool,
    /// Listen (and connect) over uTP as well as TCP.
    pub utp: bool,
    /// Ask the router to forward the listen port via UPnP.
    pub upnp: bool,
    /// 0 = let the OS pick.
    pub listen_port: u16,
    /// Max connected peers per torrent (librqbit default 128).
    pub peer_limit: usize,
    /// Append `PUBLIC_TRACKERS` to public torrents.
    pub extra_trackers: bool,
    /// Outgoing TCP/uTP connect timeout.
    pub connect_timeout: Duration,
    /// DHT, trackers, LSD. Off only for offline tests.
    pub network: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            listen: true,
            utp: true,
            upnp: true,
            listen_port: 0,
            peer_limit: 200,
            extra_trackers: true,
            connect_timeout: Duration::from_secs(6),
            network: true,
        }
    }
}

impl Tuning {
    pub fn baseline() -> Self {
        Self {
            listen: false,
            utp: false,
            upnp: false,
            listen_port: 0,
            peer_limit: 128,
            extra_trackers: false,
            connect_timeout: Duration::from_secs(10),
            network: true,
        }
    }

    pub fn offline() -> Self {
        Self { listen: false, upnp: false, extra_trackers: false, network: false, ..Self::default() }
    }

    fn apply(&self, opts: &mut SessionOptions) {
        opts.peer_limit = Some(self.peer_limit);
        opts.connect = Some(ConnectionOptions {
            enable_tcp: true,
            proxy_url: None,
            peer_opts: Some(PeerConnectionOptions {
                connect_timeout: Some(self.connect_timeout),
                ..Default::default()
            }),
        });
        if self.listen {
            opts.listen = Some(ListenerOptions {
                mode: if self.utp { ListenerMode::TcpAndUtp } else { ListenerMode::TcpOnly },
                listen_addr: (std::net::Ipv6Addr::UNSPECIFIED, self.listen_port).into(),
                enable_upnp_port_forwarding: self.upnp,
                ..Default::default()
            });
        }
        if self.extra_trackers {
            opts.trackers = PUBLIC_TRACKERS.iter().filter_map(|t| t.parse().ok()).collect();
        }
        if !self.network {
            opts.dht = None;
            opts.listen = None;
            opts.disable_trackers = true;
            opts.disable_local_service_discovery = true;
        }
    }
}

impl Engine {
    pub async fn start(download_dir: PathBuf, data_dir: PathBuf, tuning: &Tuning) -> Result<Self> {
        std::fs::create_dir_all(&download_dir)
            .with_context(|| format!("creating {}", download_dir.display()))?;
        std::fs::create_dir_all(&data_dir)?;
        let mut opts = SessionOptions {
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json {
                folder: Some(data_dir.join("session")),
            }),
            ..Default::default()
        };
        tuning.apply(&mut opts);
        let session = Session::new_with_opts(download_dir, opts)
            .await
            .context("starting torrent session")?;
        Ok(Self { session })
    }

    /// Port actually bound for incoming peers, if listening.
    pub fn listen_port(&self) -> Option<u16> {
        self.session.announce_port()
    }

    pub async fn preview(&self, src: &str) -> Result<Preview> {
        let add = parse_source(src).await?;
        let resp = self
            .session
            .add_torrent(
                add,
                Some(AddTorrentOptions {
                    list_only: true,
                    ..Default::default()
                }),
            )
            .await?;
        let info = match resp {
            AddTorrentResponse::ListOnly(l) => l.info,
            AddTorrentResponse::AlreadyManaged(..) => anyhow::bail!("torrent already added"),
            AddTorrentResponse::Added(..) => anyhow::bail!("unexpected: torrent was added"),
        };
        let name = info.name().map(|n| n.into_owned()).unwrap_or_else(|| "unnamed".into());
        let files = info
            .iter_file_details()
            .map(|f| (f.filename.to_pathbuf().display().to_string(), f.len))
            .collect();
        Ok(Preview {
            name,
            files,
            src: src.to_owned(),
        })
    }

    pub async fn add(
        &self,
        src: &str,
        out_dir: PathBuf,
        only_files: Option<Vec<usize>>,
        paused: bool,
    ) -> Result<usize> {
        let add = parse_source(src).await?;
        let resp = self
            .session
            .add_torrent(
                add,
                Some(AddTorrentOptions {
                    output_folder: Some(out_dir.display().to_string()),
                    only_files,
                    overwrite: true,
                    paused,
                    ..Default::default()
                }),
            )
            .await?;
        match resp {
            AddTorrentResponse::Added(id, _) => Ok(id),
            AddTorrentResponse::AlreadyManaged(..) => anyhow::bail!("torrent already added"),
            AddTorrentResponse::ListOnly(_) => anyhow::bail!("unexpected list-only response"),
        }
    }

    fn handle(&self, id: usize) -> Result<Arc<ManagedTorrent>> {
        self.session
            .get(TorrentIdOrHash::Id(id))
            .with_context(|| format!("no torrent with id {id}"))
    }

    pub async fn pause(&self, id: usize) -> Result<()> {
        let h = self.handle(id)?;
        self.session.pause(&h).await
    }

    pub async fn resume(&self, id: usize) -> Result<()> {
        let h = self.handle(id)?;
        self.session.unpause(&h).await
    }

    /// Remove a torrent, optionally deleting its files. The save folder the
    /// user picked is always kept: librqbit removes a non-default output
    /// folder once it is empty, which would delete e.g. an empty ~/Movies.
    pub async fn remove(&self, id: usize, delete_files: bool) -> Result<()> {
        let folder = self.handle(id).ok().map(|h| h.output_folder().to_path_buf());
        let existed = folder.as_ref().is_some_and(|f| f.is_dir());
        self.session.delete(TorrentIdOrHash::Id(id), delete_files).await?;
        if let Some(f) = folder
            && existed
            && !f.exists()
        {
            std::fs::create_dir_all(&f).with_context(|| format!("re-creating {}", f.display()))?;
        }
        Ok(())
    }

    /// Stats for every torrent. Per-file lists are built only for
    /// `files_for` (the selected torrent): big torrents have thousands of
    /// files and the list is only shown for one torrent at a time.
    pub fn snapshot(&self, files_for: Option<usize>) -> Vec<TorrentView> {
        let mut v: Vec<TorrentView> = self.session.with_torrents(|it| {
            it.map(|(id, h)| view_of(id, h, files_for == Some(id))).collect()
        });
        v.sort_by_key(|t| t.id);
        v
    }
}

fn peers_of(h: &Arc<ManagedTorrent>) -> Vec<PeerView> {
    let Some(live) = h.live() else { return Vec::new() };
    let snap = live.per_peer_stats_snapshot(Default::default());
    let mut v: Vec<PeerView> = snap
        .peers
        .into_iter()
        .map(|(addr, p)| PeerView {
            addr,
            client: p.client_name.filter(|c| !c.trim().is_empty()),
            via: match p.conn_kind.map(|k| format!("{k:?}")).as_deref() {
                Some("Tcp") => "TCP".into(),
                Some("Utp") => "uTP".into(),
                Some("Socks") => "SOCKS".into(),
                Some(o) => o.to_owned(),
                None => "—".into(),
            },
            downloaded: p.counters.fetched_bytes,
            uploaded: p.counters.uploaded_bytes,
            pieces: p.counters.downloaded_and_checked_pieces,
            incoming: p.counters.incoming_connections > 0,
        })
        .collect();
    v.sort_by(|a, b| a.addr.cmp(&b.addr));
    v
}

/// Remaining bytes at `mib_s` MiB/s; None when stalled.
pub fn eta_of(remaining: u64, mib_s: f64) -> Option<Duration> {
    let bps = mib_s * 1024.0 * 1024.0;
    if bps < 1.0 {
        return None;
    }
    Some(Duration::from_secs_f64(remaining as f64 / bps))
}

fn view_of(id: usize, h: &Arc<ManagedTorrent>, with_files: bool) -> TorrentView {
    let st = h.stats();
    let name = h.name().unwrap_or_else(|| format!("{:?}", h.info_hash()));
    let (file_count, files) = h
        .with_metadata(|m| {
            let n = m.file_infos.iter().filter(|f| !f.attrs.padding).count();
            if !with_files {
                return (n, Vec::new());
            }
            let files = 
            m.file_infos
                .iter()
                .enumerate()
                .filter(|(_, f)| !f.attrs.padding)
                .map(|(i, f)| FileView {
                    name: f.relative_filename.display().to_string(),
                    len: f.len,
                    done: st.file_progress.get(i).copied().unwrap_or(0),
                })
                .collect();
            (n, files)
        })
        .unwrap_or_default();
    let state = match st.state {
        _ if st.error.is_some() => TorrentState::Error,
        TorrentStatsState::Error => TorrentState::Error,
        TorrentStatsState::Initializing { .. } => TorrentState::Init,
        TorrentStatsState::Paused => TorrentState::Paused,
        TorrentStatsState::Live if st.finished => TorrentState::Done,
        TorrentStatsState::Live => TorrentState::Live,
    };
    let (down, up, live, seen) = match &st.live {
        Some(l) => (
            l.download_speed.mbps,
            l.upload_speed.mbps,
            l.snapshot.peer_stats.live,
            l.snapshot.peer_stats.seen,
        ),
        None => (0.0, 0.0, 0, 0),
    };
    let eta = eta_of(st.total_bytes.saturating_sub(st.progress_bytes), down);
    TorrentView {
        id,
        name,
        total: st.total_bytes,
        done: st.progress_bytes,
        uploaded: st.uploaded_bytes,
        down_mib_s: down,
        up_mib_s: up,
        eta: if state == TorrentState::Done { None } else { eta },
        peers_live: live,
        peers_seen: seen,
        state,
        file_count,
        files,
        peers: if with_files { peers_of(h) } else { Vec::new() },
        out_dir: h.output_folder().to_path_buf(),
        error: st.error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn make_torrent(dir: &std::path::Path) -> PathBuf {
        let content = dir.join("payload.bin");
        std::fs::write(&content, vec![7u8; 300_000]).unwrap();
        let spawner = librqbit::spawn_utils::BlockingSpawner::new(4);
        let res = librqbit::create_torrent(
            &content,
            librqbit::CreateTorrentOptions {
                name: None,
                trackers: vec![],
                piece_length: Some(32 * 1024),
            },
            &spawner,
        )
        .await
        .unwrap();
        let tpath = dir.join("payload.torrent");
        std::fs::write(&tpath, res.as_bytes().unwrap()).unwrap();
        tpath
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn preview_and_add_existing_data_completes() {
        let d = tempfile::tempdir().unwrap();
        let tpath = make_torrent(d.path()).await;
        let eng = Engine::start(d.path().join("dl"), d.path().join("data"), &Tuning::offline())
            .await
            .unwrap();

        let p = eng.preview(tpath.to_str().unwrap()).await.unwrap();
        assert_eq!(p.name, "payload.bin");
        assert_eq!(p.files, vec![("payload.bin".to_string(), 300_000)]);

        let id = eng
            .add(tpath.to_str().unwrap(), d.path().to_path_buf(), None, false)
            .await
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let s = eng.snapshot(Some(id));
            let t = s.iter().find(|t| t.id == id).unwrap();
            if t.state == TorrentState::Done {
                assert_eq!(t.done, 300_000);
                assert_eq!(t.files.len(), 1);
                assert_eq!(t.file_count, 1);
                // Without files_for, list is skipped but count is kept.
                let lean = eng.snapshot(None);
                assert!(lean[0].files.is_empty());
                assert_eq!(lean[0].file_count, 1);
                break;
            }
            assert!(std::time::Instant::now() < deadline, "stuck in {:?}", t.state);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        eng.pause(id).await.unwrap();
        eng.remove(id, false).await.unwrap();
        assert!(eng.snapshot(None).is_empty());
        assert!(d.path().join("payload.bin").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn delete_files_keeps_chosen_folder() {
        let d = tempfile::tempdir().unwrap();
        let tpath = make_torrent(d.path()).await;
        let chosen = d.path().join("chosen");
        std::fs::create_dir(&chosen).unwrap();
        std::fs::copy(d.path().join("payload.bin"), chosen.join("payload.bin")).unwrap();
        let eng = Engine::start(d.path().join("dl"), d.path().join("data"), &Tuning::offline())
            .await
            .unwrap();
        let id = eng.add(tpath.to_str().unwrap(), chosen.clone(), None, false).await.unwrap();
        // Wait for the initial hash check so the file is in use.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while eng.snapshot(None)[0].state != TorrentState::Done {
            assert!(std::time::Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        eng.remove(id, true).await.unwrap();
        assert!(!chosen.join("payload.bin").exists(), "file deleted");
        assert!(chosen.is_dir(), "chosen folder kept");
    }

    #[test]
    fn eta_math() {
        assert_eq!(eta_of(1024 * 1024 * 10, 1.0), Some(Duration::from_secs(10)));
        assert_eq!(eta_of(100, 0.0), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn preview_bad_source_errors() {
        let d = tempfile::tempdir().unwrap();
        let bad = d.path().join("bad.torrent");
        std::fs::write(&bad, b"not bencode").unwrap();
        let eng = Engine::start(d.path().join("dl"), d.path().join("data"), &Tuning::offline())
            .await
            .unwrap();
        assert!(eng.preview(bad.to_str().unwrap()).await.is_err());
        assert!(eng.preview("magnet:?garbage").await.is_err());
    }
}
