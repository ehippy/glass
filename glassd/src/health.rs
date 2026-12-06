//! Read-only health metrics from the machine running glassd.
use std::time::Duration;

use serde_json::{Value, json};

use crate::widgets::Widgets;

/// How often the gauges read: lively rings. The sparklines keep one point per RECORD readings.
const INTERVAL: Duration = Duration::from_secs(5);
const RECORD: u32 = 6;

async fn command(program: &str, args: &[&str]) -> Option<String> {
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::process::Command::new(program).args(args).env("LC_ALL", "C").kill_on_drop(true).output(),
    )
    .await
    .ok()?
    .ok()?;
    result.status.success().then(|| String::from_utf8_lossy(&result.stdout).into_owned())
}

fn memory_percent(meminfo: &str) -> Option<u64> {
    let read = |key: &str| {
        meminfo.lines().find_map(|line| line.strip_prefix(key)?.split_whitespace().next()?.parse::<u64>().ok())
    };
    let total = read("MemTotal:")?;
    let available = read("MemAvailable:")?;
    (total > 0 && available <= total).then(|| (100.0 * (1.0 - available as f64 / total as f64)).round() as u64)
}

fn disk_space(df: &str) -> Option<(u64, u64)> {
    let row: Vec<_> = df.lines().nth(1)?.split_whitespace().collect();
    let available = row.get(3)?.parse().ok()?;
    let used = row.get(4)?.strip_suffix('%')?.parse().ok()?;
    Some((available, used))
}

// HailoRT 4.23's scheduler monitor exports device utilization as a percentage,
// updated once a second while HAILO_MONITOR is enabled in the inference process.
const HAILO_MONITOR_DIR: &str = "/tmp/nnc_utilization";
const HAILO_MAX_AGE: Duration = Duration::from_secs(5);

fn hailo_percent(text: &str) -> Option<f64> {
    let percent: f64 = text.trim().parse().ok()?;
    (0.0..=100.0).contains(&percent).then_some(percent)
}

async fn hailo_utilization() -> Option<f64> {
    let mut files = tokio::fs::read_dir(HAILO_MONITOR_DIR).await.ok()?;
    let mut newest = None;
    while let Some(file) = files.next_entry().await.ok()? {
        // HailoRT appends a random suffix each time the monitor starts.
        if !file.file_name().to_string_lossy().starts_with("nnc_utilization") {
            continue;
        }
        let Ok(metadata) = file.metadata().await else { continue };
        let Ok(modified) = metadata.modified() else { continue };
        if !metadata.is_file()
            || !(1..=32).contains(&metadata.len())
            || !modified.elapsed().is_ok_and(|age| age <= HAILO_MAX_AGE)
            || newest.as_ref().is_some_and(|(previous, _)| modified <= *previous)
        {
            continue;
        }
        if let Ok(text) = tokio::fs::read_to_string(file.path()).await
            && let Some(pct) = hailo_percent(&text)
        {
            newest = Some((modified, pct));
        }
    }
    newest.map(|(_, pct)| pct)
}

fn throttle_state(output: &str) -> Option<&'static str> {
    let bits = u32::from_str_radix(output.trim().strip_prefix("throttled=0x")?, 16).ok()?;
    if bits & 8 != 0 {
        Some("Thermal limit active")
    } else if bits & 4 != 0 {
        Some("Throttled now")
    } else {
        None
    }
}

/// Busy and total jiffies across all CPUs, from /proc/stat's first line.
fn cpu_times(stat: &str) -> Option<(u64, u64)> {
    let nums: Vec<u64> =
        stat.lines().next()?.strip_prefix("cpu ")?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    if nums.len() < 4 {
        return None;
    }
    let total: u64 = nums.iter().sum();
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0); // idle + iowait
    Some((total - idle, total))
}

/// "3 d", "5 h", "12 min" since boot, from /proc/uptime.
fn uptime(text: &str) -> Option<String> {
    let s = text.split_whitespace().next()?.parse::<f64>().ok()? as u64;
    Some(match s {
        0..3600 => format!("{} min", s / 60),
        3600..172_800 => format!("{} h", s / 3600),
        _ => format!("{} d", s / 86_400),
    })
}

/// How many points each sparkline keeps: twenty minutes at one every 30 s (every RECORD readings).
const KEEP: usize = 40;

#[derive(Default)]
struct History {
    cpu: Option<(u64, u64)>,
    series: [std::collections::VecDeque<f64>; 4],
    /// Readings taken; every RECORD-th goes into the series.
    taken: u32,
}

impl History {
    /// The sparkline for gauge `k`: the recorded points, then `v` as it is now.
    fn push(&mut self, k: usize, v: f64) -> Option<Vec<f64>> {
        let s = &mut self.series[k];
        if self.taken.is_multiple_of(RECORD) {
            s.push_back(v);
            while s.len() > KEEP {
                s.pop_front();
            }
        }
        let round = |x: f64| (x * 10.0).round() / 10.0;
        let mut points: Vec<f64> = s.iter().copied().map(round).collect();
        if !self.taken.is_multiple_of(RECORD) {
            points.push(round(v));
        }
        (points.len() >= 2).then_some(points)
    }
}

async fn sample(h: &mut History) -> Option<Value> {
    let (stat, load, memory, temp, disk, flags, up, ai) = tokio::join!(
        tokio::fs::read_to_string("/proc/stat"),
        tokio::fs::read_to_string("/proc/loadavg"),
        tokio::fs::read_to_string("/proc/meminfo"),
        tokio::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp"),
        command("df", &["-Pk", "."]),
        command("vcgencmd", &["get_throttled"]),
        tokio::fs::read_to_string("/proc/uptime"),
        hailo_utilization(),
    );
    let mut gauges = Vec::new();
    let mut warn = false;
    let state = |bad: bool, worse: bool| {
        if worse {
            Some("error")
        } else if bad {
            Some("warn")
        } else {
            None
        }
    };
    // CPU: busy share since the last sample
    if let Some(now) = stat.ok().as_deref().and_then(cpu_times)
        && let Some((busy0, total0)) = h.cpu.replace(now).filter(|(_, t)| now.1 > *t)
    {
        let pct = 100.0 * (now.0.saturating_sub(busy0)) as f64 / (now.1 - total0) as f64;
        let points = h.push(0, pct);
        warn |= pct >= 90.0;
        gauges.push(json!({"label":"CPU", "value":pct, "text":format!("{}%", pct.round()), "points":points, "state":state(pct >= 90.0, false)}));
    }
    let throttle = flags.as_deref().and_then(throttle_state);
    if let Some(milli) = temp.ok().and_then(|s| s.trim().parse::<i32>().ok()) {
        let c = milli as f64 / 1000.0;
        let points = h.push(1, c);
        let (hot, hotter) = (c >= 75.0 || throttle.is_some(), c >= 80.0 || throttle == Some("Thermal limit active"));
        warn |= hot;
        // the ring fills from 30 °C (cool) to 85 °C (the Pi's limit)
        gauges
            .push(json!({"label":if throttle.is_some() {"Throttled"} else {"Temp"}, "value":(c - 30.0) / 55.0 * 100.0,
            "text":format!("{}°C", c.round()), "points":points, "state":state(hot, hotter)}));
    }
    if let Some(used) = memory.ok().as_deref().and_then(memory_percent) {
        let points = h.push(2, used as f64);
        warn |= used >= 90;
        gauges.push(json!({"label":"Memory", "value":used, "text":format!("{used}%"), "points":points, "state":state(used >= 90, false)}));
    }
    if let Some(pct) = ai {
        let points = h.push(3, pct);
        gauges.push(json!({"label":"AI", "value":pct, "text":format!("{}%", pct.round()), "points":points}));
    }
    let low_disk =
        disk.as_deref().and_then(disk_space).is_some_and(|(available, used)| used >= 90 || available < 1024 * 1024);
    warn |= low_disk;
    h.taken = h.taken.wrapping_add(1);
    if gauges.is_empty() {
        return None;
    }
    let load = load.ok().and_then(|l| l.split_whitespace().next().map(str::to_string));
    let detail = [
        low_disk.then(|| "Low disk space".into()),
        load.map(|l| format!("load {l}")),
        up.ok().as_deref().and_then(uptime).map(|u| format!("up {u}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{00B7} ");
    Some(
        json!({"kind":"gauges", "label":"Glass health", "gauges":gauges, "detail":(!detail.is_empty()).then_some(detail),
        "icon":"cpu", "ttl":60, "size":"medium", "tier":if warn {"activity"} else {"ambient"}}),
    )
}

pub async fn run(widgets: Widgets) {
    if !cfg!(target_os = "linux") {
        return;
    }
    let mut history = History::default();
    loop {
        if let Some(data) = sample(&mut history).await
            && let Err(err) = serde_json::from_value(data)
                .map_err(|e| e.to_string())
                .and_then(|incoming| widgets.put_live("glass", "health", incoming))
        {
            tracing::warn!("glass health widget: {err}");
        }
        tokio::time::sleep(INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hailo_monitor_reads_percent_and_rejects_invalid_samples() {
        assert_eq!(hailo_percent("6.250000\n"), Some(6.25));
        assert_eq!(hailo_percent("0"), Some(0.0));
        assert_eq!(hailo_percent("100"), Some(100.0));
        for bad in ["", "-1", "100.1", "NaN", "inf", "50%", "2\n3"] {
            assert_eq!(hailo_percent(bad), None);
        }
    }

    #[test]
    fn health_parsers_only_report_current_throttling_and_available_resources() {
        assert_eq!(memory_percent("MemTotal: 8000 kB\nMemAvailable: 3000 kB\n"), Some(63));
        assert_eq!(memory_percent("MemTotal: 0 kB\nMemAvailable: 0 kB\n"), None);
        assert_eq!(
            disk_space(
                "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 100000 90000 10000 90% /\n"
            ),
            Some((10000, 90))
        );
        assert_eq!(throttle_state("throttled=0x80000"), None);
        assert_eq!(throttle_state("throttled=0x80008"), Some("Thermal limit active"));
        assert_eq!(throttle_state("throttled=0x4"), Some("Throttled now"));
    }

    #[test]
    fn cpu_busy_time_and_uptime() {
        assert_eq!(cpu_times("cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n"), Some((150, 1000)));
        assert_eq!(cpu_times("intr 1 2 3"), None);
        assert_eq!(uptime("200.5 300.0").as_deref(), Some("3 min"));
        assert_eq!(uptime("7300 1").as_deref(), Some("2 h"));
        assert_eq!(uptime("300000 1").as_deref(), Some("3 d"));
    }

    #[test]
    fn history_records_every_sixth_reading_and_ends_live() {
        let mut h = History::default();
        let mut last = None;
        for k in 0..600 {
            last = h.push(0, k as f64);
            h.taken += 1;
        }
        // 600 readings, every 6th kept, the last 40 of those, then the live one
        let p = last.unwrap();
        assert_eq!(p.len(), KEEP + 1);
        assert_eq!(*p.last().unwrap(), 599.0);
        assert_eq!(p[KEEP - 1], 594.0);
    }
}
