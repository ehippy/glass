//! The network, watched so a problem shows on the glass instead of her just going quiet: which
//! interface the Pi is on, the Wi-Fi signal, and whether the servers she needs answer. Every
//! `STEP` it reads the kernel's route table and Wi-Fi stats (no subprocesses) and opens a TCP
//! connection to each server (a connect, nothing sent). A problem has to last two checks before
//! it shows, and clears on the first good one. The page gets
//! {"t":"network","issues":[{"title","detail","level":"offline"|"warn"}]}; [] when all is well.

use std::time::Duration;

use serde_json::{Value, json};

use crate::config;
use crate::hub::Hub;

const STEP: Duration = Duration::from_secs(15);
const CONNECT: Duration = Duration::from_secs(3);

/// One thing wrong, for the widget and for her.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub title: String,
    pub detail: String,
    /// Offline is attention-level; the rest sit quietly in a corner.
    pub offline: bool,
}

/// What the Pi's links look like right now.
#[derive(Debug, Default, PartialEq)]
pub struct Links {
    /// The interface the default route uses (lowest metric), if any.
    pub route: Option<String>,
    /// Wi-Fi signal in dBm, when the radio is associated.
    pub wifi_dbm: Option<i32>,
}

/// The default route's interface from /proc/net/route: destination 0, lowest metric.
pub fn default_route(table: &str) -> Option<String> {
    table
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() > 6 && f[1] == "00000000").then(|| (f[6].parse::<u32>().unwrap_or(u32::MAX), f[0].to_string()))
        })
        .min()
        .map(|(_, iface)| iface)
}

/// The signal level from /proc/net/wireless ("wlan0: 0000 48. -62. -256 ..."), in dBm.
pub fn wifi_signal(wireless: &str) -> Option<i32> {
    wireless.lines().skip(2).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        f.get(3)
            .and_then(|s| s.trim_end_matches('.').parse::<f32>().ok())
            .filter(|&d| d < 0.0)
            .map(|d| d.round() as i32)
    })
}

/// What's wrong, given the links and which servers didn't answer.
pub fn judge(cfg: &config::Network, links: &Links, unreachable: &[String]) -> Vec<Issue> {
    let mut out = Vec::new();
    let Some(route) = &links.route else {
        return vec![Issue { title: "Offline".into(), detail: "No network connection".into(), offline: true }];
    };
    let wifi = route.starts_with("wl");
    if !cfg.expect.is_empty() && route != &cfg.expect {
        let on = if wifi {
            links.wifi_dbm.map(|d| format!("On Wi-Fi ({d} dBm)")).unwrap_or("On Wi-Fi".into())
        } else {
            format!("On {route}")
        };
        out.push(Issue {
            title: format!("{} unplugged", if cfg.expect.starts_with("eth") { "Ethernet" } else { &cfg.expect }),
            detail: on,
            offline: false,
        });
    } else if wifi && let Some(d) = links.wifi_dbm.filter(|&d| d < cfg.weak_dbm) {
        out.push(Issue { title: "Weak Wi-Fi".into(), detail: format!("{d} dBm"), offline: false });
    }
    if !unreachable.is_empty() {
        let all = unreachable.len() == cfg.reach.len();
        out.push(Issue {
            title: if all {
                "Can't reach the servers".into()
            } else {
                format!("Can't reach {}", unreachable.join(", "))
            },
            detail: if all { unreachable.join(", ") } else { "Some answers may fail".into() },
            offline: all,
        });
    }
    out
}

fn host(target: &str) -> String {
    target.rsplit_once(':').map(|(h, _)| h).unwrap_or(target).trim_end_matches(".local").to_string()
}

async fn answers(target: &str) -> bool {
    matches!(tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect(target)).await, Ok(Ok(_)))
}

fn links() -> Links {
    Links {
        route: std::fs::read_to_string("/proc/net/route").ok().and_then(|t| default_route(&t)),
        wifi_dbm: std::fs::read_to_string("/proc/net/wireless").ok().and_then(|t| wifi_signal(&t)),
    }
}

/// What a change in the network's issues reads as, for a moment: the new worst problem, or that
/// it's over (back online after being offline, otherwise just fine again).
fn change_pop(was: &[Issue], now: &[Issue]) -> Option<(String, crate::pop::Kind)> {
    use crate::pop::Kind;
    match now.first() {
        None if was.is_empty() => None,
        None if was.iter().any(|i| i.offline) => Some(("Back online".into(), Kind::Ok)),
        None => Some(("Network's fine again".into(), Kind::Ok)),
        Some(_) => {
            let worst = now.iter().find(|i| i.offline).unwrap_or(&now[0]);
            (!was.contains(worst)).then(|| (worst.title.clone(), if worst.offline { Kind::Off } else { Kind::Warn }))
        }
    }
}

pub fn to_json(issues: &[Issue]) -> Value {
    json!(
        issues
            .iter()
            .map(|i| json!({"title": i.title, "detail": i.detail, "level": if i.offline { "offline" } else { "warn" }}))
            .collect::<Vec<_>>()
    )
}

pub async fn run(cfg: config::Network, hub: Hub) {
    if !cfg.enabled {
        return;
    }
    let mut shown: Vec<Issue> = Vec::new();
    let mut last: Vec<Issue> = Vec::new();
    hub.send(json!({"t": "network", "issues": []}));
    loop {
        let links = links();
        let mut unreachable = Vec::new();
        if links.route.is_some() {
            for target in &cfg.reach {
                if !answers(target).await {
                    unreachable.push(host(target));
                }
            }
        }
        let now = judge(&cfg, &links, &unreachable);
        // a problem shows once it's lasted two checks; good news shows at once
        let next = if now.is_empty() || now == last { now.clone() } else { shown.clone() };
        if next != shown {
            if next.is_empty() {
                tracing::info!("network: all good again");
            } else {
                tracing::warn!(
                    "network: {}",
                    next.iter().map(|i| format!("{}: {}", i.title, i.detail)).collect::<Vec<_>>().join("; ")
                );
            }
            // the moment it changes; the widget stays up for as long as it lasts
            if let Some((text, kind)) = change_pop(&shown, &next) {
                crate::pop::note(&text, kind);
            }
            hub.send(json!({"t": "network", "issues": to_json(&next)}));
            shown = next;
        }
        last = now;
        tokio::time::sleep(STEP).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> config::Network {
        config::Network {
            expect: "eth0".into(),
            reach: vec!["modelbox:13305".into(), "broker.local:1883".into()],
            ..Default::default()
        }
    }

    #[test]
    fn reads_the_kernel_tables() {
        let route = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
                     wlan0\t00000000\t0132A8C0\t0003\t0\t0\t600\t00000000\n\
                     eth0\t00000000\t0132A8C0\t0003\t0\t0\t100\t00000000\n\
                     eth0\t0032A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\n";
        assert_eq!(default_route(route).as_deref(), Some("eth0"));
        assert_eq!(default_route("Iface\tDestination\n"), None);
        let wireless = "Inter-| sta-|   Quality        |   Discarded packets\n face | tus | link level noise |  nwid\n wlan0: 0000   48.  -62.  -256        0\n";
        assert_eq!(wifi_signal(wireless), Some(-62));
    }

    #[test]
    fn says_what_is_wrong() {
        let eth = Links { route: Some("eth0".into()), wifi_dbm: Some(-62) };
        assert!(judge(&cfg(), &eth, &[]).is_empty());
        let off = judge(&cfg(), &Links::default(), &[]);
        assert!(off[0].offline && off[0].title == "Offline");
        let wifi = judge(&cfg(), &Links { route: Some("wlan0".into()), wifi_dbm: Some(-62) }, &[]);
        assert_eq!((wifi[0].title.as_str(), wifi[0].detail.as_str()), ("Ethernet unplugged", "On Wi-Fi (-62 dBm)"));
        let one = judge(&cfg(), &eth, &["modelbox".into()]);
        assert_eq!(one[0].title, "Can't reach modelbox");
        assert!(!one[0].offline);
        assert!(judge(&cfg(), &eth, &["modelbox".into(), "broker".into()])[0].offline);
        let weak = config::Network { expect: String::new(), ..cfg() };
        assert_eq!(
            judge(&weak, &Links { route: Some("wlan0".into()), wifi_dbm: Some(-80) }, &[])[0].title,
            "Weak Wi-Fi"
        );
    }

    #[test]
    fn pops_only_when_it_changes() {
        let eth = Links { route: Some("eth0".into()), wifi_dbm: None };
        let off = judge(&cfg(), &Links::default(), &[]);
        let slow = judge(&cfg(), &eth, &["modelbox".into()]);
        assert_eq!(change_pop(&[], &off).map(|p| p.0).as_deref(), Some("Offline"));
        assert!(change_pop(&off, &off).is_none());
        assert_eq!(change_pop(&off, &[]).map(|p| p.0).as_deref(), Some("Back online"));
        assert_eq!(change_pop(&slow, &[]).map(|p| p.0).as_deref(), Some("Network's fine again"));
        assert!(change_pop(&[], &[]).is_none());
    }
}
