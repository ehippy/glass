//! Pictures senders upload (`PUT /api/pictures/<source>/<name>`, the `pictures` scope): an agent's
//! screenshot for a note, a photo for a gallery. Pictures that live at a public link come through
//! art.rs instead (a built-in fetches them); these are the ones nobody else can reach.
//!
//! Whatever comes in is decoded and re-encoded as glassd's own JPEG (art.rs's `reencode`), so
//! nothing but pixels reaches the page, and kept on disk so a note or a gallery still has its
//! pictures after a restart. A sender names its pictures (`@name` in a note's or a widget's `art`)
//! and can only ever name its own.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::clock::now_ms;

/// Where the page loads them from: `/uploads/<source>/<name>-<hash>.jpg?a=<width/height>`.
pub const PATH: &str = "/uploads/";
/// The longest side kept: a screenshot full screen still reads on the 1080 x 1920 glass.
const SIDE: u32 = 1600;
/// The most a sent picture may be, before it's re-encoded.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const PER_SOURCE: usize = 24;
const PER_SOURCE_BYTES: usize = 24 * 1024 * 1024;
const DEFAULT_TTL_SECONDS: u64 = 7 * 24 * 3600;
const MAX_TTL_SECONDS: u64 = 30 * 24 * 3600;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Picture {
    pub source: String,
    pub name: String,
    /// Of the re-encoded JPEG: a replaced picture gets a new path, so the page loads it again.
    pub hash: String,
    /// Width / height.
    pub aspect: f32,
    pub bytes: usize,
    pub expires_ms: u64,
}

impl Picture {
    /// The path widgets and notes carry (its shape rides along, so the page can size its box
    /// before the picture loads).
    pub fn path(&self) -> String {
        format!("{PATH}{}/{}?a={:.2}", self.source, self.file(), self.aspect)
    }
    fn file(&self) -> String {
        format!("{}-{}.jpg", self.name, self.hash)
    }
}

#[derive(Clone)]
pub struct Uploads {
    dir: PathBuf,
    index: Arc<Mutex<Vec<Picture>>>,
}

impl Uploads {
    /// The store in `dir` (made on the first upload), with whatever it held before a restart.
    pub fn new(dir: PathBuf) -> Self {
        let mut index: Vec<Picture> = std::fs::read(dir.join("index.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        index.retain(|p| dir.join(&p.source).join(p.file()).is_file());
        let u = Self { dir, index: Arc::new(Mutex::new(index)) };
        u.expire();
        u
    }

    /// Re-encodes and keeps `bytes` as `source`'s picture `name`, replacing one of that name.
    pub fn put(&self, source: &str, name: &str, bytes: &[u8], ttl: Option<u64>) -> Result<Picture, String> {
        if !crate::widgets::valid_key(source) || !crate::widgets::valid_key(name) {
            return Err("source and name must be 1–40 ASCII letters, digits, hyphens or underscores".into());
        }
        if bytes.len() > MAX_BYTES {
            return Err(format!("a picture can be at most {} MB", MAX_BYTES / 1024 / 1024));
        }
        let (jpeg, aspect) =
            crate::art::reencode(bytes, SIDE).map_err(|_| "not a picture (send a JPEG, PNG or WebP)".to_string())?;
        let mut h = DefaultHasher::new();
        jpeg.hash(&mut h);
        let now = now_ms();
        let picture = Picture {
            source: source.into(),
            name: name.into(),
            hash: format!("{:012x}", h.finish() & 0xffff_ffff_ffff),
            aspect,
            bytes: jpeg.len(),
            expires_ms: now + ttl.unwrap_or(DEFAULT_TTL_SECONDS).clamp(60, MAX_TTL_SECONDS) * 1000,
        };
        let mut index = self.index.lock().unwrap();
        index.retain(|p| p.expires_ms > now);
        let others: Vec<&Picture> = index.iter().filter(|p| p.source == source && p.name != name).collect();
        if others.len() >= PER_SOURCE {
            return Err(format!("picture quota reached ({PER_SOURCE} per source); delete one first"));
        }
        if others.iter().map(|p| p.bytes).sum::<usize>() + jpeg.len() > PER_SOURCE_BYTES {
            return Err(format!("picture quota reached ({} MB per source); delete one first", PER_SOURCE_BYTES >> 20));
        }
        let folder = self.dir.join(source);
        std::fs::create_dir_all(&folder).map_err(|e| format!("couldn't save it: {e}"))?;
        std::fs::write(folder.join(picture.file()), &jpeg).map_err(|e| format!("couldn't save it: {e}"))?;
        if let Some(old) = index.iter().position(|p| p.source == source && p.name == name) {
            let old = index.remove(old);
            if old.hash != picture.hash {
                let _ = std::fs::remove_file(folder.join(old.file()));
            }
        }
        index.push(picture.clone());
        self.save(&index);
        Ok(picture)
    }

    pub fn list(&self, source: &str) -> Vec<Picture> {
        let now = now_ms();
        self.index.lock().unwrap().iter().filter(|p| p.source == source && p.expires_ms > now).cloned().collect()
    }

    pub fn delete(&self, source: &str, name: &str) -> bool {
        let mut index = self.index.lock().unwrap();
        let Some(k) = index.iter().position(|p| p.source == source && p.name == name) else { return false };
        let gone = index.remove(k);
        let _ = std::fs::remove_file(self.dir.join(source).join(gone.file()));
        self.save(&index);
        true
    }

    /// The JPEG the page asks for (`/uploads/<source>/<file>`): only a file the index names, so
    /// no path reaches the disk that glassd didn't write.
    pub fn read(&self, source: &str, file: &str) -> Option<Vec<u8>> {
        let now = now_ms();
        let known =
            self.index.lock().unwrap().iter().any(|p| p.source == source && p.file() == file && p.expires_ms > now);
        known.then(|| std::fs::read(self.dir.join(source).join(file)).ok()).flatten()
    }

    /// A note's or a widget's `art` from `source`: `@name` becomes that picture's path, and an
    /// uploads path must be one of `source`'s own. The picture is kept at least until `until_ms`
    /// (the note or the widget it's in). Anything else is left for the caller to judge (None).
    pub fn resolve(&self, source: &str, art: &str, until_ms: u64) -> Option<Result<String, String>> {
        let named = |p: &Picture| {
            if let Some(name) = art.strip_prefix('@') {
                p.name == name
            } else {
                art.split('?').next() == p.path().split('?').next()
            }
        };
        if !art.starts_with('@') && !art.starts_with(PATH) {
            return None;
        }
        let now = now_ms();
        let mut index = self.index.lock().unwrap();
        let Some(p) = index.iter_mut().find(|p| p.source == source && p.expires_ms > now && named(p)) else {
            return Some(Err(format!(
                "no picture {art} from {source}; upload it first (PUT /api/pictures/{source}/<name>) and use \"@<name>\""
            )));
        };
        let path = p.path();
        if until_ms > p.expires_ms {
            p.expires_ms = until_ms;
            self.save(&index);
        }
        Some(Ok(path))
    }

    /// Drops pictures past their time (and past every note or widget that used them).
    pub fn expire(&self) {
        let now = now_ms();
        let mut index = self.index.lock().unwrap();
        let before = index.len();
        index.retain(|p| {
            let keep = p.expires_ms > now;
            if !keep {
                let _ = std::fs::remove_file(self.dir.join(&p.source).join(p.file()));
            }
            keep
        });
        if index.len() != before {
            self.save(&index);
        }
    }

    fn save(&self, index: &[Picture]) {
        if index.is_empty() && !self.dir.exists() {
            return;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(json) = serde_json::to_vec_pretty(index) {
            let tmp = self.dir.join("index.json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(tmp, self.dir.join("index.json"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(w, h, image::Rgb([30, 120, 200]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    fn store(tag: &str) -> (Uploads, PathBuf) {
        let dir = std::env::temp_dir().join(format!("glass-uploads-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (Uploads::new(dir.clone()), dir)
    }

    #[test]
    fn a_picture_is_re_encoded_kept_on_disk_and_survives_a_restart() {
        let (u, dir) = store("restart");
        let p = u.put("claude", "settings-page", &png(2000, 1000), None).unwrap();
        assert!((p.aspect - 2.0).abs() < 0.01);
        let path = p.path();
        assert!(path.starts_with("/uploads/claude/settings-page-") && path.ends_with("?a=2.00"));
        let file = path.trim_start_matches("/uploads/claude/").split('?').next().unwrap().to_string();
        let jpeg = u.read("claude", &file).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (1600, 800));
        let again = Uploads::new(dir.clone());
        assert_eq!(again.resolve("claude", "@settings-page", 0), Some(Ok(path)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn senders_only_reach_their_own_pictures_and_junk_is_refused() {
        let (u, dir) = store("own");
        let p = u.put("hermes", "lake", &png(400, 300), None).unwrap();
        assert!(u.resolve("claude", "@lake", 0).unwrap().is_err());
        assert!(u.resolve("claude", &p.path(), 0).unwrap().is_err());
        assert!(u.resolve("hermes", &p.path(), 0).unwrap().is_ok());
        assert!(u.resolve("hermes", "/art/abc.jpg", 0).is_none());
        assert!(u.read("hermes", "../index.json").is_none());
        assert!(u.read("claude", &p.file()).is_none());
        assert!(u.put("hermes", "x", b"<svg onload=alert(1)>", None).is_err());
        assert!(u.put("hermes", "../x", &png(10, 10), None).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn replacing_a_picture_changes_its_path_and_using_it_keeps_it() {
        let (u, dir) = store("replace");
        let first = u.put("hermes", "door", &png(300, 200), Some(60)).unwrap();
        let second = u.put("hermes", "door", &png(200, 300), Some(60)).unwrap();
        assert_ne!(first.path(), second.path());
        assert!(u.read("hermes", &first.file()).is_none());
        assert_eq!(u.list("hermes").len(), 1);
        let later = now_ms() + 3_600_000;
        u.resolve("hermes", "@door", later).unwrap().unwrap();
        assert_eq!(u.list("hermes")[0].expires_ms, later);
        assert!(u.delete("hermes", "door"));
        assert!(u.list("hermes").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn quota_per_source() {
        let (u, dir) = store("quota");
        for k in 0..PER_SOURCE {
            u.put("hermes", &format!("p{k}"), &png(8, 8), None).unwrap();
        }
        assert!(u.put("hermes", "one-more", &png(8, 8), None).unwrap_err().contains("quota"));
        // replacing one of them is fine, and another source has its own
        u.put("hermes", "p0", &png(9, 9), None).unwrap();
        u.put("claude", "p0", &png(8, 8), None).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
