//! Host memory / swap pressure gate (must-pass residual after logan-a8 freeze).
//!
//! Under heavy swap, WebKit/GTK freezes are more likely. Prefer Electron until
//! Cap’n cutover. Override: `BF_TAURI_IGNORE_MEM_GATE=1`.

use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressure {
    Ok,
    Warn,
    Hard,
}

#[derive(Debug, Clone)]
pub struct MemSnapshot {
    pub mem_available_kb: u64,
    pub mem_total_kb: u64,
    pub swap_total_kb: u64,
    pub swap_free_kb: u64,
    pub pressure: Pressure,
}

impl MemSnapshot {
    pub fn swap_used_kb(&self) -> u64 {
        self.swap_total_kb.saturating_sub(self.swap_free_kb)
    }

    pub fn summary(&self) -> String {
        format!(
            "pressure={:?} MemAvailable={}MiB MemTotal={}MiB SwapUsed={}MiB/{}MiB",
            self.pressure,
            self.mem_available_kb / 1024,
            self.mem_total_kb / 1024,
            self.swap_used_kb() / 1024,
            self.swap_total_kb / 1024
        )
    }
}

fn ignore_gate() -> bool {
    std::env::var("BF_TAURI_IGNORE_MEM_GATE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn parse_meminfo(text: &str) -> Option<(u64, u64, u64, u64)> {
    let mut avail = None;
    let mut total = None;
    let mut swap_total = None;
    let mut swap_free = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next()?;
        let val: u64 = parts.next()?.parse().ok()?;
        match key {
            "MemAvailable:" => avail = Some(val),
            "MemTotal:" => total = Some(val),
            "SwapTotal:" => swap_total = Some(val),
            "SwapFree:" => swap_free = Some(val),
            _ => {}
        }
    }
    Some((avail?, total?, swap_total.unwrap_or(0), swap_free.unwrap_or(0)))
}

fn classify(avail_kb: u64, swap_used_kb: u64) -> Pressure {
    // Hard: like logan-a8 incident (~11Gi swap used / <1Gi available).
    if swap_used_kb >= 4 * 1024 * 1024 || avail_kb < 768 * 1024 {
        return Pressure::Hard;
    }
    if swap_used_kb >= 1024 * 1024 || avail_kb < 2 * 1024 * 1024 {
        return Pressure::Warn;
    }
    Pressure::Ok
}

/// Read `/proc/meminfo` (Linux). Other OS → Ok / zeros.
pub fn snapshot() -> MemSnapshot {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = fs::read_to_string("/proc/meminfo") {
            if let Some((avail, total, st, sf)) = parse_meminfo(&text) {
                let used = st.saturating_sub(sf);
                let pressure = if ignore_gate() {
                    Pressure::Ok
                } else {
                    classify(avail, used)
                };
                return MemSnapshot {
                    mem_available_kb: avail,
                    mem_total_kb: total,
                    swap_total_kb: st,
                    swap_free_kb: sf,
                    pressure,
                };
            }
        }
    }
    MemSnapshot {
        mem_available_kb: 0,
        mem_total_kb: 0,
        swap_total_kb: 0,
        swap_free_kb: 0,
        pressure: Pressure::Ok,
    }
}

pub fn should_skip_pirate(snap: &MemSnapshot) -> bool {
    matches!(snap.pressure, Pressure::Hard) && !ignore_gate()
}

/// Cap’n Soft language for pirate throttle events (`warn` gate → `soft`).
pub fn pirate_level(pressure: Pressure) -> &'static str {
    match pressure {
        Pressure::Ok => "ok",
        Pressure::Warn => "soft",
        Pressure::Hard => "hard",
    }
}

pub fn pirate_payload(snap: &MemSnapshot) -> serde_json::Value {
    serde_json::json!({
        "level": pirate_level(snap.pressure),
        "pressure": match snap.pressure {
            Pressure::Ok => "ok",
            Pressure::Warn => "warn",
            Pressure::Hard => "hard",
        },
        "summary": snap.summary(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_hard_on_heavy_swap() {
        assert_eq!(classify(2 * 1024 * 1024, 5 * 1024 * 1024), Pressure::Hard);
        assert_eq!(classify(500 * 1024, 0), Pressure::Hard);
        assert_eq!(classify(3 * 1024 * 1024, 2 * 1024 * 1024), Pressure::Warn);
        assert_eq!(classify(4 * 1024 * 1024, 100), Pressure::Ok);
    }

    #[test]
    fn parse_sample_meminfo() {
        let sample = "MemTotal:       14400000 kB\nMemAvailable:    900000 kB\nSwapTotal:      23000000 kB\nSwapFree:       12000000 kB\n";
        let (a, t, st, sf) = parse_meminfo(sample).unwrap();
        assert_eq!(a, 900_000);
        assert_eq!(t, 14_400_000);
        assert_eq!(st, 23_000_000);
        assert_eq!(sf, 12_000_000);
    }

    #[test]
    fn pirate_level_maps_warn_to_soft() {
        assert_eq!(pirate_level(Pressure::Ok), "ok");
        assert_eq!(pirate_level(Pressure::Warn), "soft");
        assert_eq!(pirate_level(Pressure::Hard), "hard");
    }
}
