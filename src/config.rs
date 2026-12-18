//! Config file + platform directories.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub download_dir: Option<PathBuf>,
    pub listen_port: Option<u16>,
    pub peer_limit: Option<usize>,
    pub utp: Option<bool>,
    pub upnp: Option<bool>,
    pub extra_trackers: Option<bool>,
}

impl Config {
    /// Tuned defaults, overridden by whatever the config file sets.
    pub fn tuning(&self) -> crate::engine::Tuning {
        let mut t = crate::engine::Tuning::default();
        if let Some(p) = self.listen_port {
            t.listen_port = p;
        }
        if let Some(n) = self.peer_limit {
            t.peer_limit = n.max(1);
        }
        if let Some(b) = self.utp {
            t.utp = b;
        }
        if let Some(b) = self.upnp {
            t.upnp = b;
        }
        if let Some(b) = self.extra_trackers {
            t.extra_trackers = b;
        }
        t
    }
}

pub struct Dirs {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub default_download: PathBuf,
}

pub fn dirs() -> Result<Dirs> {
    let proj = directories::ProjectDirs::from("", "", "rtt").context("no home directory")?;
    let downloads = directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(Path::to_path_buf))
        .unwrap_or_else(|| proj.data_dir().join("downloads"));
    Ok(Dirs {
        config_file: proj.config_dir().join("config.toml"),
        data_dir: proj.data_dir().to_path_buf(),
        default_download: downloads.join("rtorrent-tui"),
    })
}

#[derive(Debug, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(default)]
struct State {
    recent_dirs: Vec<PathBuf>,
}

fn state_file(data_dir: &Path) -> PathBuf {
    data_dir.join("state.toml")
}

/// Recently used download folders (most recent first). Missing/corrupt → empty.
pub fn load_recent(data_dir: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(state_file(data_dir))
        .ok()
        .and_then(|s| toml::from_str::<State>(&s).ok())
        .map(|s| s.recent_dirs)
        .unwrap_or_default()
}

pub fn save_recent(data_dir: &Path, dirs: &[PathBuf]) -> Result<()> {
    let s = toml::to_string(&State { recent_dirs: dirs.to_vec() })?;
    let path = state_file(data_dir);
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, s)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn load(path: &Path) -> Result<Config> {
    match std::fs::read_to_string(path) {
        Ok(s) => parse(&s).with_context(|| format!("parsing {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

pub fn parse(s: &str) -> Result<Config> {
    let mut c: Config = toml::from_str(s)?;
    if let Some(d) = &c.download_dir {
        c.download_dir = Some(expand_tilde(d));
    }
    Ok(c)
}

pub fn expand_tilde(p: &Path) -> PathBuf {
    if let Ok(rest) = p.strip_prefix("~")
        && let Some(u) = directories::UserDirs::new()
    {
        return u.home_dir().join(rest);
    }
    p.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_missing() {
        let c = parse("download_dir = \"/x\"\nlisten_port = 6881\n").unwrap();
        assert_eq!(c.download_dir, Some(PathBuf::from("/x")));
        assert_eq!(c.listen_port, Some(6881));
        assert_eq!(parse("").unwrap(), Config::default());
        assert!(parse("bogus = 1").is_err());
        assert_eq!(load(Path::new("/definitely/missing.toml")).unwrap(), Config::default());
    }

    #[test]
    fn tuning_overrides() {
        let t = parse("peer_limit = 50\nutp = false\nlisten_port = 7000").unwrap().tuning();
        assert_eq!(t.peer_limit, 50);
        assert!(!t.utp);
        assert!(t.upnp);
        assert_eq!(t.listen_port, 7000);
        assert_eq!(Config::default().tuning().peer_limit, 200);
    }

    #[test]
    fn recent_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        assert!(load_recent(d.path()).is_empty());
        let v = vec![PathBuf::from("/a b"), PathBuf::from("/c")];
        save_recent(d.path(), &v).unwrap();
        assert_eq!(load_recent(d.path()), v);
        std::fs::write(d.path().join("state.toml"), "garbage = [").unwrap();
        assert!(load_recent(d.path()).is_empty());
    }

    #[test]
    fn tilde() {
        let c = parse("download_dir = \"~/dl\"").unwrap();
        assert!(!c.download_dir.unwrap().starts_with("~"));
    }
}
