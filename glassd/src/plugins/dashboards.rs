//! Background-only plugins: widgets kept fresh from a homelab's services, with no tools of their own.

#[cfg(any(feature = "prometheus", feature = "pulse"))]
use crate::plugin::{Host, Plugin};

/// Readouts from Prometheus, listed in readouts.toml (readouts.rs).
#[cfg(feature = "prometheus")]
pub struct Prometheus;

#[cfg(feature = "prometheus")]
impl Plugin for Prometheus {
    fn name(&self) -> &str {
        "prometheus"
    }
    fn start(&self, host: &Host) {
        tokio::spawn(crate::readouts::run(host.cfg.prometheus.clone(), host.widgets.clone()));
    }
}

/// The Pulse dashboard: the fleet, what's being played, hot repos (pulse.rs).
#[cfg(feature = "pulse")]
pub struct Pulse;

#[cfg(feature = "pulse")]
impl Plugin for Pulse {
    fn name(&self) -> &str {
        "pulse"
    }
    fn start(&self, host: &Host) {
        tokio::spawn(crate::pulse::run(host.cfg.pulse.clone(), host.widgets.clone(), host.art.clone()));
    }
}
