//! Human-readable formatting helpers.

use std::time::Duration;

const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];

pub fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", UNITS[i])
}

/// `mib_s` is MiB per second, as reported by librqbit's `Speed::mbps`.
pub fn speed(mib_s: f64) -> String {
    if mib_s <= 0.0 {
        return "0 B/s".into();
    }
    format!("{}/s", bytes((mib_s * 1024.0 * 1024.0) as u64))
}

pub fn eta(d: Option<Duration>) -> String {
    let Some(d) = d else { return "∞".into() };
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_formats() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1.5 KiB");
        assert_eq!(bytes(3_972_844_748), "3.7 GiB");
    }

    #[test]
    fn speed_formats() {
        assert_eq!(speed(0.0), "0 B/s");
        assert_eq!(speed(12.0), "12.0 MiB/s");
    }

    #[test]
    fn eta_formats() {
        assert_eq!(eta(None), "∞");
        assert_eq!(eta(Some(Duration::from_secs(5))), "5s");
        assert_eq!(eta(Some(Duration::from_secs(65))), "1m 05s");
        assert_eq!(eta(Some(Duration::from_secs(3725))), "1h 02m");
    }
}
