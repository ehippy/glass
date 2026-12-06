//! A private, on-demand snapshot from the camera process that already owns the device.
use std::time::Duration;

use anyhow::{Context, bail};
use tokio::io::AsyncReadExt;
use tokio::net::UnixStream;

#[derive(Clone, Copy, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    Brief,
    #[default]
    Standard,
    Detailed,
}

#[derive(serde::Deserialize, serde::Serialize)]
pub struct Hand {
    pub x: f64,
    pub y: f64,
    pub pinched: bool,
    /// An open palm, which is what turns gestures on in the page.
    #[serde(default)]
    pub open: bool,
    /// A closed fist, which turns them off.
    #[serde(default)]
    pub fist: bool,
    /// Thumb-to-index distance over the palm's size, for the debug view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinch: Option<f64>,
    /// MediaPipe's 21 landmarks as the camera saw them, for the debug view's skeleton.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f64; 2]>,
    /// The camera's frames per second, the look's milliseconds, and what ran it ("hailo" or
    /// "cpu"): the debug widget's frame rates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl Hand {
    pub fn valid(&self) -> bool {
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        unit(self.x)
            && unit(self.y)
            && [self.pinch, self.fps, self.ms].iter().flatten().all(|v| v.is_finite() && *v >= 0.0)
            && self.source.as_ref().is_none_or(|s| s.len() <= 16)
            && self.points.len() <= 21
            && self.points.iter().all(|[x, y]| unit(*x) && unit(*y))
    }
}

const MAX_JPEG: u64 = 2 * 1024 * 1024;

pub async fn snapshot() -> anyhow::Result<Vec<u8>> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is unset")?;
    let path = std::path::PathBuf::from(runtime).join("glass-vision.sock");
    tokio::time::timeout(Duration::from_secs(4), async {
        let mut frame = Vec::new();
        UnixStream::connect(path).await?.take(MAX_JPEG + 1).read_to_end(&mut frame).await?;
        if frame.len() as u64 > MAX_JPEG || !frame.starts_with(&[0xff, 0xd8]) || !frame.ends_with(&[0xff, 0xd9]) {
            bail!("camera did not send a complete JPEG");
        }
        Ok(frame)
    })
    .await
    .context("camera snapshot timed out")?
}
