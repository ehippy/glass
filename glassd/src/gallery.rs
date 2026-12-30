//! Art gallery mode: an endless slideshow of public-domain paintings, the Art Institute of
//! Chicago's open collection. Each painting is sent as a persistent full-screen view rather than
//! a timed overlay, so the glass stays on art until the gallery is stopped — nothing here falls
//! back to the ambient screen on its own, and a page that reconnects gets the last painting back
//! from the hub's kept stage. Stopping runs through `Gallery::stop` (the tool) or through the
//! plugin's `display_sent` hook: any `dismiss_screen` — a spoken dismiss, the button, the API —
//! ends the run, so no path can leave it painting over a screen Patrick has just cleared.

use std::collections::{HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use serde_json::json;

use crate::art::Art;
use crate::hub::Hub;
use crate::picture::{self, Found};

/// How long a painting rests on the glass before the next one arrives.
const SLIDE_SECS: u64 = 45;
/// How long to wait when the museum can't be reached: the current painting stays up meanwhile,
/// because the gallery never gives itself up to ambient.
const RETRY_SECS: u64 = 20;
/// The collection listing spans about twenty-seven hundred pages of fifty; drawing from the first
/// twelve hundred still wanders through sixty thousand works and never asks past the last one.
const MAX_PAGES: u32 = 1200;
/// Works remembered across pages, so one long evening of paintings doesn't repeat itself.
const REMEMBERED: usize = 900;
/// Draws to attempt on one slide before calling it (a dead image link still counts a cache try).
const DRAW_TRIES: usize = 6;

/// Whether the gallery is running, shared between the tool call that started it, the hook that
/// watches for dismissal, and the loop itself.
#[derive(Clone, Default)]
pub struct Gallery {
    running: Arc<AtomicBool>,
}

impl Gallery {
    pub fn is_on(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Start the gallery: pull and show the first painting before answering (the truth of
    /// "it's on the glass" rides on this call), then hand the loop the queue already fetched.
    pub async fn start(&self, art: &Art, hub: &Hub) -> anyhow::Result<String> {
        anyhow::ensure!(!self.is_on(), "the gallery is already running");
        let mut drawer = Drawer::default();
        let painting = drawer
            .draw(art)
            .await
            .context("the museum didn't answer, so the gallery can't open yet")?;
        self.running.store(true, Ordering::SeqCst);
        show(hub, &painting);
        let running = self.running.clone();
        let (art, hub) = (art.clone(), hub.clone());
        tokio::spawn(async move { run(art, hub, running, drawer).await });
        Ok(format!(
            "The gallery is on: {caption} ({credit}). A new painting about every {SLIDE_SECS} seconds, until you say stop.",
            caption = painting.caption,
            credit = painting.credit
        ))
    }

    /// End it and hand the glass back.
    pub fn stop(&self, hub: &Hub) -> &'static str {
        if self.running.swap(false, Ordering::SeqCst) {
            hub.send(json!({"t": "dismiss_screen"}));
            "The gallery is closed."
        } else {
            "No gallery was running."
        }
    }

    /// A dismiss was seen on the display feed: the gallery stops itself rather than repaint a
    /// screen he just cleared. No dismiss to send — the screen is already going.
    pub fn dismissed(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

async fn run(art: Art, hub: Hub, running: Arc<AtomicBool>, mut drawer: Drawer) {
    // the first painting is up by the time start() answered; the wait comes before the second
    while !await_stopped(&running, SLIDE_SECS).await {
        match drawer.draw(&art).await {
            Some(painting) => {
                show(&hub, &painting);
                tracing::debug!("gallery: {}", painting.caption);
            }
            None => {
                tracing::warn!("gallery: nothing to show right now; keeping this painting up");
                if await_stopped(&running, RETRY_SECS).await {
                    break;
                }
            }
        }
    }
    tracing::info!("gallery: closed");
}

/// Sleep out a slide, answering true if the gallery was stopped while waiting.
async fn await_stopped(running: &AtomicBool, secs: u64) -> bool {
    let until = tokio::time::Instant::now() + Duration::from_secs(secs);
    while running.load(Ordering::SeqCst) && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    !running.load(Ordering::SeqCst)
}

fn show(hub: &Hub, painting: &Found) {
    hub.send(json!({"t": "show", "scene": "picture",
        "picture": {"image": painting.url, "caption": painting.caption,
                     "credit": painting.credit, "source": painting.source}}));
}

/// The works in play: a shuffled drawer from random pages of the collection, and the works this
/// session has already hung (a dead page or a dead image costs a redraw, not a repeat).
#[derive(Default)]
struct Drawer {
    queue: VecDeque<Found>,
    seen: HashSet<String>,
    order: VecDeque<String>,
}

impl Drawer {
    /// One painting ready for the glass (re-encoded and served by glassd), or none to show — the
    /// museum unreachable, or every link on three pages dead.
    async fn draw(&mut self, art: &Art) -> Option<Found> {
        for _ in 0..DRAW_TRIES {
            while self.queue.is_empty() {
                if !self.refill().await {
                    return None;
                }
            }
            let Some(work) = self.queue.pop_front() else { continue };
            if let Some(image) = art.cache_picture(&work.url).await {
                return Some(Found { url: image, ..work });
            }
            tracing::debug!("gallery: no picture at {}, drawing again", work.source);
        }
        None
    }

    /// Fetch one random page of public-domain works and shuffle the new ones into the drawer.
    /// False only when three pages in a row brought nothing fetchable.
    async fn refill(&mut self) -> bool {
        for _ in 0..3 {
            match picture::public_domain_art(random_page()).await {
                Ok((mut works, _pages)) => {
                    shuffle(&mut works, seed());
                    let mut fresh = 0;
                    for work in works {
                        if self.hang(&work.source) {
                            fresh += 1;
                            self.queue.push_back(work);
                        }
                    }
                    if fresh > 0 {
                        return true;
                    }
                }
                Err(why) => tracing::warn!("gallery: page fetch failed: {why:#}"),
            }
        }
        false
    }

    /// True for a source not seen yet; remembers it, oldest falling out past the cap so a
    /// gallery longer than the collection still finds room rather than stalling.
    fn hang(&mut self, source: &str) -> bool {
        if !self.seen.insert(source.to_string()) {
            return false;
        }
        self.order.push_back(source.to_string());
        if self.order.len() > REMEMBERED {
            if let Some(oldest) = self.order.pop_front() {
                self.seen.remove(&oldest);
            }
        }
        true
    }
}

/// A page number to read next, moving with the clock and a counter so two calls a second apart
/// can't land on the same page.
fn random_page() -> u32 {
    1 + (seed() % MAX_PAGES as u64) as u32
}

fn seed() -> u64 {
    static TICK: AtomicU64 = AtomicU64::new(0x9E3779B97F4A7C15);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (nanos.rotate_left(32) ^ TICK.fetch_add(0xD1B54A32D192ED03, Ordering::SeqCst)).hash(&mut hasher);
    hasher.finish()
}

/// Fisher–Yates over a seeded splitmix: the queue is shuffled per page so a gallery walks the
/// collection rather than strolling through the museum's ranking.
fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut state = seed | 1;
    let mut next = move || {
        state = state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    };
    for i in (1..items.len()).rev() {
        let j = (next() % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_shuffles_without_losing_works_and_replays_the_same_page() {
        let mut works: Vec<u32> = (0..50).collect();
        shuffle(&mut works, 7);
        let mut sorted = works.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>(), "shuffle lost or invented a work");
        assert_ne!(works, (0..50).collect::<Vec<_>>(), "the museum's order would win by not shuffling");
        let mut again: Vec<u32> = (0..50).collect();
        shuffle(&mut again, 7);
        assert_eq!(works, again, "the same seed must replay the same order");
    }

    #[test]
    fn pages_repeat_no_work_until_the_remembrance_falls_over() {
        let mut drawer = Drawer::default();
        assert!(drawer.hang("a"), "a first work hangs");
        assert!(!drawer.hang("a"), "a remembered work falls out of the drawer");
        for i in 0..REMEMBERED {
            assert!(drawer.hang(&format!("w{i}")), "unique works all hang");
        }
        // The one evicted to make room is showable again: a longer evening never stalls the drawer.
        assert!(drawer.hang("a"), "the oldest memory falls out so the drawer can keep working");
        // Re-hanging "a" pushed past the cap itself and evicted w0 with it: w1 is still recent.
        assert!(!drawer.hang("w1"), "the recent memory still holds");
    }

    #[test]
    fn a_page_number_stays_on_the_collection() {
        for _ in 0..200 {
            let page = random_page();
            assert!((1..=MAX_PAGES).contains(&page), "page {page} is outside the search");
        }
    }

    #[tokio::test]
    async fn stopping_reopens_the_glass_and_only_once() {
        let hub = Hub::new();
        let gallery = Gallery::default();
        assert_eq!(gallery.stop(&hub), "No gallery was running.", "a stop with nothing running must not claim a close");

        gallery.running.store(true, Ordering::SeqCst);
        let mut feed = hub.subscribe();
        assert_eq!(gallery.stop(&hub), "The gallery is closed.");
        let crate::hub::Frame::Text(text) = feed.try_recv().unwrap() else { panic!("expected a dismiss") };
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["t"], "dismiss_screen");
        assert_eq!(gallery.stop(&hub), "No gallery was running.", "the close is spent");
    }

    #[tokio::test]
    async fn a_dismiss_seen_on_the_feed_stops_the_run_without_a_second_dismiss() {
        let hub = Hub::new();
        let gallery = Gallery::default();
        gallery.running.store(true, Ordering::SeqCst);
        let mut feed = hub.subscribe();
        gallery.dismissed(); // what the pictures plugin's display_sent hook calls
        assert!(!gallery.is_on());
        assert!(feed.try_recv().is_err(), "the screen is already going: the gallery sends nothing back");
    }

    #[tokio::test]
    async fn a_second_start_is_refused_before_any_fetch() {
        let hub = Hub::new();
        let art = Art::new(&crate::config::Config::default().art);
        let gallery = Gallery::default();
        gallery.running.store(true, Ordering::SeqCst);
        let why = gallery.start(&art, &hub).await.unwrap_err();
        assert!(format!("{why:#}").contains("already running"), "{why:#}");
    }
}
