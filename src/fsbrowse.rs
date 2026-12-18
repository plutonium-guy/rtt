//! File-system browser model: directory listing and navigation, no UI code.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseMode {
    /// Pick a `.torrent` file.
    TorrentFile,
    /// Pick a directory (download destination).
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone)]
pub struct Browser {
    pub cwd: PathBuf,
    pub entries: Vec<Entry>,
    pub selected: usize,
    pub show_hidden: bool,
    pub mode: BrowseMode,
    pub error: Option<String>,
}

impl Browser {
    pub fn new(cwd: PathBuf, mode: BrowseMode) -> Self {
        let mut b = Self {
            cwd: PathBuf::new(),
            entries: Vec::new(),
            selected: 0,
            show_hidden: false,
            mode,
            error: None,
        };
        let start = if cwd.is_dir() {
            cwd
        } else {
            directories::UserDirs::new()
                .map(|u| u.home_dir().to_path_buf())
                .unwrap_or_else(|| PathBuf::from("/"))
        };
        if let Err(e) = b.load(&start) {
            b.cwd = start;
            b.error = Some(e);
        }
        b
    }

    fn list(&self, dir: &Path) -> Result<Vec<Entry>, String> {
        let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut out: Vec<Entry> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if !self.show_hidden && name.starts_with('.') {
                    return None;
                }
                let path = e.path();
                // Follow symlinks so linked dirs are navigable.
                let meta = std::fs::metadata(&path).ok()?;
                let is_dir = meta.is_dir();
                if !is_dir
                    && self.mode == BrowseMode::TorrentFile
                    && !name.to_ascii_lowercase().ends_with(".torrent")
                {
                    return None;
                }
                if !is_dir && self.mode == BrowseMode::Directory {
                    return None;
                }
                Some(Entry {
                    name,
                    path,
                    is_dir,
                    size: if is_dir { 0 } else { meta.len() },
                    modified: meta.modified().ok(),
                })
            })
            .collect();
        // Folders by name, then files newest first (the torrent you just
        // downloaded is at the top), ties by name.
        out.sort_by(|a, b| {
            b.is_dir.cmp(&a.is_dir).then_with(|| {
                if a.is_dir {
                    a.name.to_lowercase().cmp(&b.name.to_lowercase())
                } else {
                    b.modified
                        .cmp(&a.modified)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                }
            })
        });
        if let Some(parent) = dir.parent() {
            out.insert(
                0,
                Entry {
                    name: "..".into(),
                    path: parent.to_path_buf(),
                    is_dir: true,
                    size: 0,
                    modified: None,
                },
            );
        }
        Ok(out)
    }

    fn load(&mut self, dir: &Path) -> Result<(), String> {
        let entries = self.list(dir)?;
        self.cwd = dir.to_path_buf();
        self.entries = entries;
        self.selected = 0;
        self.error = None;
        Ok(())
    }

    /// Navigate to `dir`; on failure keep current dir and record the error.
    pub fn cd(&mut self, dir: &Path) {
        if let Err(e) = self.load(dir) {
            self.error = Some(e);
        }
    }

    pub fn refresh(&mut self) {
        let sel = self.selected;
        let cwd = self.cwd.clone();
        self.cd(&cwd);
        self.selected = sel.min(self.entries.len().saturating_sub(1));
    }

    pub fn up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn down(&mut self) {
        if self.selected + 1 < self.entries.len() {
            self.selected += 1;
        }
    }

    pub fn parent(&mut self) {
        if let Some(p) = self.cwd.parent().map(Path::to_path_buf) {
            self.cd(&p);
        }
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.refresh();
    }

    /// Dir → navigate into it, returns None. Matching file → Some(path).
    pub fn enter(&mut self) -> Option<PathBuf> {
        let e = self.entries.get(self.selected)?.clone();
        if e.is_dir {
            self.cd(&e.path);
            None
        } else {
            Some(e.path)
        }
    }
}

/// Bytes available to unprivileged users on the filesystem holding `path`
/// (or its nearest existing ancestor, since the folder may not exist yet).
pub fn free_space(path: &Path) -> Option<u64> {
    let mut p = path;
    loop {
        if p.exists() {
            let st = rustix::fs::statvfs(p).ok()?;
            return Some(st.f_bavail.saturating_mul(st.f_frsize));
        }
        p = p.parent()?;
    }
}

/// Turn pasted / drag-and-dropped text into a source string: trims
/// whitespace, strips matching quotes, `file://` prefixes and shell
/// backslash escapes (`My\ File.torrent`). Magnets and URLs pass through.
pub fn normalize_source(raw: &str) -> String {
    let s = raw.trim();
    let s = if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    };
    if s.starts_with("magnet:") || s.starts_with("http://") || s.starts_with("https://") {
        return s.to_owned();
    }
    let s = s.strip_prefix("file://").unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    let p = PathBuf::from(&out);
    if let Ok(rest) = p.strip_prefix("~")
        && let Some(u) = directories::UserDirs::new()
    {
        return u.home_dir().join(rest).display().to_string();
    }
    out
}

/// "today", "yesterday", "3 days ago", or a date-ish fallback.
pub fn age(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let Ok(d) = SystemTime::now().duration_since(t) else { return "today".into() };
    match d.as_secs() / 86_400 {
        0 => "today".into(),
        1 => "yesterday".into(),
        n if n < 30 => format!("{n} days ago"),
        n if n < 365 => format!("{} months ago", n / 30),
        n => format!("{} years ago", n / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn touch_at(p: &Path, secs_ago: u64) {
        let f = fs::File::options().write(true).open(p).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(secs_ago)).unwrap();
    }

    fn setup() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("Zeta")).unwrap();
        fs::create_dir(d.path().join("alpha")).unwrap();
        fs::write(d.path().join("b.torrent"), b"x").unwrap();
        fs::write(d.path().join("A.TORRENT"), b"xy").unwrap();
        fs::write(d.path().join("notes.txt"), b"z").unwrap();
        fs::write(d.path().join(".hidden.torrent"), b"h").unwrap();
        touch_at(&d.path().join("A.TORRENT"), 3 * 86_400);
        touch_at(&d.path().join("b.torrent"), 60);
        d
    }

    fn names(b: &Browser) -> Vec<&str> {
        b.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn torrent_mode_sorts_and_filters() {
        let d = setup();
        let b = Browser::new(d.path().to_path_buf(), BrowseMode::TorrentFile);
        // Folders by name, then newest file first.
        assert_eq!(names(&b), vec!["..", "alpha", "Zeta", "b.torrent", "A.TORRENT"]);
        assert_eq!(b.entries[4].size, 2);
        assert_eq!(age(b.entries[3].modified), "today");
        assert_eq!(age(b.entries[4].modified), "3 days ago");
    }

    #[test]
    fn directory_mode_only_dirs() {
        let d = setup();
        let b = Browser::new(d.path().to_path_buf(), BrowseMode::Directory);
        assert_eq!(names(&b), vec!["..", "alpha", "Zeta"]);
    }

    #[test]
    fn hidden_toggle() {
        let d = setup();
        let mut b = Browser::new(d.path().to_path_buf(), BrowseMode::TorrentFile);
        assert!(!names(&b).contains(&".hidden.torrent"));
        b.toggle_hidden();
        assert!(names(&b).contains(&".hidden.torrent"));
    }

    #[test]
    fn enter_file_returns_path_and_dir_navigates() {
        let d = setup();
        let mut b = Browser::new(d.path().to_path_buf(), BrowseMode::TorrentFile);
        b.selected = 3;
        assert_eq!(b.enter(), Some(d.path().join("b.torrent")));
        b.selected = 1;
        assert_eq!(b.enter(), None);
        assert_eq!(b.cwd, d.path().join("alpha"));
        assert_eq!(names(&b), vec![".."]);
        b.parent();
        assert_eq!(b.cwd, d.path());
    }

    #[test]
    fn bad_dir_keeps_cwd_and_sets_error() {
        let d = setup();
        let mut b = Browser::new(d.path().to_path_buf(), BrowseMode::TorrentFile);
        b.cd(&d.path().join("does-not-exist"));
        assert_eq!(b.cwd, d.path());
        assert!(b.error.is_some());
        assert_eq!(b.entries.len(), 5);
    }

    #[test]
    fn up_down_clamp() {
        let d = setup();
        let mut b = Browser::new(d.path().to_path_buf(), BrowseMode::Directory);
        b.up();
        assert_eq!(b.selected, 0);
        for _ in 0..10 {
            b.down();
        }
        assert_eq!(b.selected, 2);
    }

    #[test]
    fn normalize_pasted_sources() {
        assert_eq!(normalize_source("  /a/My\\ File.torrent \n"), "/a/My File.torrent");
        assert_eq!(normalize_source("'/a/b c.torrent'"), "/a/b c.torrent");
        assert_eq!(normalize_source("\"/a/b c.torrent\""), "/a/b c.torrent");
        assert_eq!(normalize_source("file:///a/x.torrent"), "/a/x.torrent");
        assert_eq!(normalize_source("magnet:?xt=urn:btih:abc&dn=a\\b"), "magnet:?xt=urn:btih:abc&dn=a\\b");
        assert!(!normalize_source("~/x.torrent").starts_with('~'));
    }

    #[test]
    fn free_space_walks_up() {
        let d = tempfile::tempdir().unwrap();
        let here = free_space(d.path()).unwrap();
        assert!(here > 0);
        assert!(free_space(&d.path().join("not/yet/created")).is_some());
    }
}
