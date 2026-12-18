//! Render the UI with fake data to stdout (no network). For design review.
//!
//!     cargo run --example snapshot -- [WIDTH] [HEIGHT]

use std::{path::PathBuf, time::Duration};

use ratatui::{Terminal, backend::TestBackend};
use rtt::{
    app::{AddFlow, AddStep, App, AppEvent, DetailTab, Modal, RemoveChoice},
    engine::Preview,
    engine::{FileView, TorrentState, TorrentView},
    ui,
};

#[allow(clippy::too_many_arguments)]
fn tv(id: usize, name: &str, total: u64, ratio: f64, down: f64, up: f64, state: TorrentState, files: &[(&str, u64)]) -> TorrentView {
    let done = (total as f64 * ratio) as u64;
    TorrentView {
        id,
        name: name.into(),
        total,
        done,
        uploaded: done / 7,
        down_mib_s: down,
        up_mib_s: up,
        eta: rtt::engine::eta_of(total - done, down),
        peers_live: if down > 0.0 { 42 } else { 0 },
        peers_seen: 180,
        state,
        file_count: files.len(),
        peers: if down > 0.0 {
            [("185.21.216.140:51413", "Transmission 4.0.6", "uTP"), ("91.121.83.12:6881", "qBittorrent 5.0.1", "TCP"), ("[2a01:4f8::2]:6881", "libtorrent 2.0.10", "TCP"), ("77.88.12.9:43211", "Deluge 2.1.1", "TCP"), ("203.0.113.7:6881", "", "TCP")]
                .iter()
                .enumerate()
                .map(|(i, (a, c, v))| rtt::engine::PeerView {
                    addr: (*a).into(),
                    client: (!c.is_empty()).then(|| (*c).into()),
                    via: (*v).into(),
                    downloaded: ((5 - i as u64) * 180) << 20,
                    uploaded: (i as u64) << 20,
                    pieces: (5 - i as u32) * 45,
                    incoming: i == 3,
                })
                .collect()
        } else {
            vec![]
        },
        files: files.iter().enumerate().map(|(i, (n, l))| FileView { name: (*n).into(), len: *l, done: if i == 0 { *l } else { (*l as f64 * ratio) as u64 } }).collect(),
        out_dir: PathBuf::from("/Users/me/Downloads/rtorrent-tui"),
        error: None,
    }
}

fn main() {
    let a: Vec<u16> = std::env::args().skip(1).filter_map(|s| s.parse().ok()).collect();
    let (w, h) = (a.first().copied().unwrap_or(120), a.get(1).copied().unwrap_or(36));
    let mut app = App::new("/Users/me/Downloads/rtorrent-tui".into());
    let g = 1u64 << 30;
    let views = vec![
        tv(0, "ubuntu-26.10-desktop-amd64.iso", 6 * g + g / 5, 0.62, 3.6, 0.4, TorrentState::Live, &[("ubuntu-26.10-desktop-amd64.iso", 6 * g + g / 5)]),
        tv(1, "debian-13.8.0-amd64-netinst.iso", 754 << 20, 1.0, 0.0, 0.9, TorrentState::Done, &[("debian-13.8.0-amd64-netinst.iso", 754 << 20)]),
        tv(2, "blender-open-movies-4k", 38 * g, 0.18, 0.0, 0.0, TorrentState::Paused, &[("README.txt", 4096), ("sprite_fright_4k.mkv", 9 * g), ("charge_4k.mkv", 7 * g), ("wing_it_4k.mkv", 6 * g)]),
        tv(3, "archlinux-2026.12.01-x86_64.iso", 1300 << 20, 0.03, 0.0, 0.0, TorrentState::Init, &[("archlinux-2026.12.01-x86_64.iso", 1300 << 20)]),
    ];
    for i in 0..120u64 {
        let mut v = views.clone();
        v[0].down_mib_s = 2.5 + ((i as f64) / 6.0).sin().abs() * 2.0;
        app.update(AppEvent::Tick(v));
    }
    let _ = Duration::ZERO;
    let show = |label: &str, app: &App| {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| ui::draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        println!("── {label}, {w}x{h} ──");
        for y in 0..h {
            let line: String = (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect();
            println!("{}", line.trim_end());
        }
    };
    let only = std::env::var("SHOW").unwrap_or_default();
    let want = |k: &str| only.is_empty() || only.split(',').any(|o| o == k);
    if want("empty") {
        show("empty", &App::new("/Users/me/Downloads/rtorrent-tui".into()));
    }
    for (k, tab) in [("files", DetailTab::Files), ("peers", DetailTab::Peers), ("speed", DetailTab::Speed), ("info", DetailTab::Info)] {
        if want(k) {
            app.detail_tab = tab;
            show(k, &app);
        }
    }
    app.detail_tab = DetailTab::Files;
    let mut flow = AddFlow::new("/Users/me/Downloads/rtorrent-tui".into(), vec!["/Users/me/Downloads/rtorrent-tui".into(), "/Volumes/ext/torrents".into()]);
    if want("add1") {
        app.modal = Some(Modal::Add(Box::new(flow.clone())));
        show("add step 1", &app);
    }
    flow.step = AddStep::Details;
    flow.preview = Some(Preview {
        name: "blender-open-movies-4k".into(),
        files: vec![("README.txt".into(), 4096), ("sprite_fright_4k.mkv".into(), 9 * g), ("charge_4k.mkv".into(), 7 * g), ("wing_it_4k.mkv".into(), 6 * g)],
        src: "x".into(),
    });
    flow.checked = vec![true, true, false, true];
    flow.free = Some(412 * g);
    if want("add2") {
        app.modal = Some(Modal::Add(Box::new(flow.clone())));
        show("add step 2", &app);
    }
    if want("remove") {
        app.modal = Some(Modal::Remove { id: 0, name: "ubuntu-26.10-desktop-amd64.iso".into(), choice: RemoveChoice::Keep });
        show("remove", &app);
    }
}
