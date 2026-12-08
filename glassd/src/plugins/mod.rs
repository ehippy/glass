//! The plugins built into glassd (see plugin.rs for what a plugin is). Each wraps a module that
//! does the work (things.rs, sonos.rs, ...) and says what it offers: tools, background pollers,
//! a line of her prompt, hooks. The household-specific ones are cargo features, all on by default:
//! `cargo build --no-default-features --features things,sonos` builds a mirror with only those.

use std::sync::Arc;

use crate::config::Config;
use crate::plugin::Plugin;

mod dashboards;
#[cfg(feature = "eats")]
mod eats;
mod hermes;
mod holiday;
#[cfg(feature = "outfits")]
mod outfits;
mod pictures;
#[cfg(feature = "sonos")]
mod sonos;
#[cfg(feature = "things")]
mod things;
mod video;
mod volume;
mod web;

/// Every built-in plugin this build has, in the order they start. Constructing one does no I/O
/// and starts nothing (`Plugin::start` does), so tests can have the whole set.
pub fn builtin(cfg: &Config, hermes: Option<crate::hermes::Hermes>) -> Vec<Arc<dyn Plugin>> {
    #[allow(unused_mut)] // every feature off pushes nothing
    let mut all: Vec<Arc<dyn Plugin>> = vec![
        Arc::new(video::Video),
        Arc::new(web::Web),
        Arc::new(volume::Volume),
        Arc::new(pictures::Pictures),
        Arc::new(hermes::Hermes(hermes.filter(crate::hermes::Hermes::enabled))),
        Arc::new(holiday::Holiday(crate::holiday::init(cfg.scenes_file.with_file_name("holiday-mode.txt"), &cfg.holiday))),
    ];
    #[cfg(feature = "things")]
    all.push(Arc::new(things::Things(crate::things::Things::new(&cfg.things))));
    #[cfg(feature = "sonos")]
    all.push(Arc::new(sonos::Sonos(crate::sonos::Sonos::new(&cfg.sonos))));
    #[cfg(feature = "eats")]
    all.push(Arc::new(eats::Eats(cfg.eats.clone())));
    #[cfg(feature = "outfits")]
    all.push(Arc::new(outfits::Outfits));
    #[cfg(feature = "prometheus")]
    all.push(Arc::new(dashboards::Prometheus));
    #[cfg(feature = "pulse")]
    all.push(Arc::new(dashboards::Pulse));
    #[cfg(household)]
    all.extend(crate::household::plugins(cfg));
    all
}
