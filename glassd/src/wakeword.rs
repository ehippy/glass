//! On-device wake word (openWakeWord models run with tract, pure Rust): the Pi listens for her
//! name itself, so speech that isn't for her never leaves the house for transcription.
//!
//! Same streaming pipeline as openWakeWord's Python: every 80 ms of 16 kHz audio becomes 8 mel
//! frames (melspectrogram.onnx); the last 76 frames become one 96-value embedding
//! (embedding_model.onnx); each wake word model scores the last 16 embeddings (~1.3 s).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use anyhow::Context;
use tract_onnx::prelude::*;

pub const CHUNK: usize = 1280; // 80 ms at 16 kHz
const MEL_CONTEXT: usize = 160 * 3; // extra samples so each chunk yields exactly 8 frames
const MEL_WINDOW: usize = 76;
const MEL_BINS: usize = 32;
const EMB_WINDOW: usize = 16;
const EMB_DIM: usize = 96;
/// Chunks before the buffers hold real audio; scores before then are meaningless.
const WARMUP: usize = EMB_WINDOW + MEL_WINDOW / 8;

type Model = std::sync::Arc<TypedRunnableModel>;

pub struct Detector {
    mel: Model,
    embed: Model,
    words: Vec<(String, Model)>,
    raw: VecDeque<i16>,
    pending: Vec<i16>,
    frames: VecDeque<[f32; MEL_BINS]>,
    embeddings: VecDeque<[f32; EMB_DIM]>,
    chunks: usize,
}

fn load(path: &Path, shape: &[usize]) -> anyhow::Result<Model> {
    let model = tract_onnx::onnx()
        .model_for_path(path)
        .with_context(|| format!("loading {}", path.display()))?
        .with_input_fact(0, f32::fact(shape).into())?
        .into_optimized()?
        .into_runnable()?;
    Ok(model)
}

impl Detector {
    /// `dir` holds melspectrogram.onnx and embedding_model.onnx; `words` are the wake word models.
    pub fn new(dir: &Path, words: &[PathBuf]) -> anyhow::Result<Self> {
        let mel = load(&dir.join("melspectrogram.onnx"), &[1, CHUNK + MEL_CONTEXT])?;
        let embed = load(&dir.join("embedding_model.onnx"), &[1, MEL_WINDOW, MEL_BINS, 1])?;
        let words = words
            .iter()
            .map(|p| {
                let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("wake").to_string();
                Ok((name, load(p, &[1, EMB_WINDOW, EMB_DIM])?))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(Self {
            mel,
            embed,
            words,
            raw: VecDeque::from(vec![0; CHUNK + MEL_CONTEXT]),
            pending: Vec::new(),
            frames: VecDeque::from(vec![[1.0; MEL_BINS]; MEL_WINDOW]),
            embeddings: VecDeque::from(vec![[0.0; EMB_DIM]; EMB_WINDOW]),
            chunks: 0,
        })
    }

    pub fn names(&self) -> Vec<String> {
        self.words.iter().map(|(n, _)| n.clone()).collect()
    }

    /// Feeds 16 kHz audio; returns every model's (word, score) for each 80 ms chunk completed,
    /// so each can be held to its own threshold.
    pub fn push(&mut self, pcm: &[i16]) -> Vec<(usize, f32)> {
        self.pending.extend_from_slice(pcm);
        let mut out = Vec::new();
        while self.pending.len() >= CHUNK {
            let chunk: Vec<i16> = self.pending.drain(..CHUNK).collect();
            match self.step(&chunk) {
                Ok(scores) => out.extend(scores),
                Err(e) => tracing::warn!("wake word: {e:#}"),
            }
        }
        out
    }

    fn step(&mut self, chunk: &[i16]) -> anyhow::Result<Vec<(usize, f32)>> {
        self.raw.extend(chunk.iter().copied());
        while self.raw.len() > CHUNK + MEL_CONTEXT {
            self.raw.pop_front();
        }
        // mel frames, scaled the way the embedding model was trained (x / 10 + 2)
        let audio: Vec<f32> = self.raw.iter().map(|&s| s as f32).collect();
        let input = tract_ndarray::Array2::from_shape_vec((1, audio.len()), audio)?;
        let mel = self.mel.run(tvec!(Tensor::from(input).into()))?;
        let mel = mel[0].to_plain_array_view::<f32>()?;
        for frame in mel.as_slice().context("mel output")?.as_chunks::<MEL_BINS>().0 {
            let mut f = [0.0; MEL_BINS];
            for (d, s) in f.iter_mut().zip(frame) {
                *d = s / 10.0 + 2.0;
            }
            self.frames.push_back(f);
        }
        while self.frames.len() > MEL_WINDOW {
            self.frames.pop_front();
        }
        let flat: Vec<f32> = self.frames.iter().flatten().copied().collect();
        let input = tract_ndarray::Array4::from_shape_vec((1, MEL_WINDOW, MEL_BINS, 1), flat)?;
        let emb = self.embed.run(tvec!(Tensor::from(input).into()))?;
        let emb = emb[0].to_plain_array_view::<f32>()?;
        let mut e = [0.0; EMB_DIM];
        e.copy_from_slice(emb.as_slice().context("embedding output")?);
        self.embeddings.push_back(e);
        while self.embeddings.len() > EMB_WINDOW {
            self.embeddings.pop_front();
        }
        self.chunks += 1;
        if self.chunks < WARMUP {
            return Ok(Vec::new());
        }
        let flat: Vec<f32> = self.embeddings.iter().flatten().copied().collect();
        let mut scores = Vec::with_capacity(self.words.len());
        for (i, (_, model)) in self.words.iter().enumerate() {
            let input = tract_ndarray::Array3::from_shape_vec((1, EMB_WINDOW, EMB_DIM), flat.clone())?;
            let score = model.run(tvec!(Tensor::from(input).into()))?;
            scores.push((i, *score[0].to_plain_array_view::<f32>()?.iter().next().context("score")?));
        }
        Ok(scores)
    }
}

/// Near misses and wakes, kept to tune by: follows each model's score, and when a peak above
/// `FLOOR` ends, logs it and saves the last few seconds of mic audio as a WAV (`[wake]
/// save_clips`), named for the word, its peak and whether it woke her. Real clips of the
/// household saying her name are what a retrained model needs most.
pub struct Tap {
    dir: PathBuf,
    ring: VecDeque<i16>,
    peaks: Vec<Option<f32>>,
}

const FLOOR: f32 = 0.2;
const RING: usize = 16000 * 3;
const MAX_WAKES: usize = 400;
const MAX_MISSES: usize = 400;

impl Tap {
    pub fn new(dir: PathBuf, models: usize) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self { dir, ring: VecDeque::with_capacity(RING), peaks: vec![None; models] }
    }

    pub fn audio(&mut self, pcm: &[i16]) {
        self.ring.extend(pcm.iter().copied());
        while self.ring.len() > RING {
            self.ring.pop_front();
        }
    }

    /// One model's score for the latest 80 ms; `quiet` (she's talking) records nothing.
    pub fn score(&mut self, word: usize, name: &str, score: f32, threshold: f32, quiet: bool) {
        let Some(peak) = self.peaks.get_mut(word) else { return };
        if score >= FLOOR && !quiet {
            *peak = Some(peak.map_or(score, |p| p.max(score)));
            return;
        }
        let Some(top) = peak.take() else { return };
        let woke = top >= threshold;
        if !woke {
            tracing::info!("wake word near miss: {name} ({top:.2}, needs {threshold:.2})");
        }
        let pcm: Vec<i16> = self.ring.iter().copied().collect();
        save_clip(&self.dir, &format!("{name}_{top:.2}_{}", if woke { "wake" } else { "miss" }), &pcm);
    }
}

/// One clip into `dir` as `<unix time>_<label>.wav` (16 kHz mono), making room first by dropping the
/// oldest. Wakes and misses have room of their own: wakes come several times as often, and the misses
/// are what a better model or threshold is made from. (A full directory used to stop the saving for
/// good, and did on 2026-12-04.)
pub fn save_clip(dir: &Path, label: &str, pcm: &[i16]) {
    let (kind, most) = if label.ends_with("_wake") { ("_wake.wav", MAX_WAKES) } else { ("_miss.wav", MAX_MISSES) };
    make_room(dir, kind, most);
    let _ = std::fs::create_dir_all(dir);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    if let Ok(mut w) = hound::WavWriter::create(dir.join(format!("{stamp}_{label}.wav")), spec) {
        for &s in pcm {
            let _ = w.write_sample(s);
        }
        let _ = w.finalize();
    }
}

/// Deletes the oldest clips ending in `kind` until one more fits under `most`. Only files named the way
/// save_clip names them, by their time: anything else kept in there is left alone.
fn make_room(dir: &Path, kind: &str, most: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut clips: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stamp = name.strip_suffix(kind)?.split('_').next()?.parse().ok()?;
            Some((stamp, e.path()))
        })
        .collect();
    clips.sort();
    let extra = (clips.len() + 1).saturating_sub(most);
    for (_, path) in clips.into_iter().take(extra) {
        let _ = std::fs::remove_file(path);
    }
}

/// `wake-score model.onnx clip.wav...`: each clip's peak score (16 kHz mono 16-bit WAV), for
/// trying a model on recordings or tuning `[wake] threshold`.
pub fn score_command(dir: &Path, args: &[String]) -> anyhow::Result<()> {
    let (model, clips) = args.split_first().context("usage: wake-score model.onnx clip.wav...")?;
    for clip in clips {
        let mut d = Detector::new(dir, &[PathBuf::from(model)])?;
        let mut r = hound::WavReader::open(clip).with_context(|| clip.clone())?;
        let spec = r.spec();
        anyhow::ensure!(
            spec.sample_rate == 16000 && spec.channels == 1 && spec.bits_per_sample == 16,
            "{clip}: needs 16 kHz mono 16-bit"
        );
        let pcm: Vec<i16> = r.samples::<i16>().collect::<Result<_, _>>()?;
        // silence first, past the detector's warm-up (a clip often starts on the name), and a
        // second after, so a name at the very end still gets scored
        let mut padded = vec![0i16; 16000 * 3];
        padded.extend(pcm);
        padded.extend(std::iter::repeat_n(0, 16000));
        let peak = d.push(&padded).into_iter().map(|(_, s)| s).fold(0.0f32, f32::max);
        println!("{peak:.3}\t{clip}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the stock "hey jarvis" model over silence: loads, warms up, scores low.
    /// Needs the model files (wake/ in this crate); skipped when they aren't there.
    #[test]
    fn silence_scores_low() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("wake");
        let jarvis = dir.join("test/hey_jarvis_v0.1.onnx");
        if !jarvis.exists() {
            return;
        }
        let mut d = Detector::new(&dir, &[jarvis]).unwrap();
        let scores = d.push(&vec![0i16; 16000 * 3]);
        assert!(!scores.is_empty());
        assert!(scores.iter().all(|(_, s)| *s < 0.1), "{scores:?}");
    }

    /// The oldest clip of a kind makes way for a new one; the other kind and other files stay.
    #[test]
    fn the_oldest_clip_makes_room() {
        let dir = std::env::temp_dir().join(format!("glassd-wake-clips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["99_albedo_0.90_wake.wav", "100_albedo_0.80_wake.wav", "101_albedo_0.70_wake.wav",
            "5_albedo_0.30_miss.wav", "6_albedo_heard_miss.wav", "labels.json", "mine_wake.wav"];
        for f in files {
            std::fs::write(dir.join(f), "").unwrap();
        }
        make_room(&dir, "_wake.wav", 3);
        let left: Vec<&str> = files.into_iter().filter(|f| dir.join(f).exists()).collect();
        assert_eq!(left, files[1..], "only the oldest wake goes, by time and not by spelling");
        make_room(&dir, "_miss.wav", 3);
        assert!(dir.join(files[3]).exists(), "there was room for another miss");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn peak(d: &mut Detector, wav: &Path) -> f32 {
        let pcm: Vec<i16> = hound::WavReader::open(wav).unwrap().samples::<i16>().map(Result::unwrap).collect();
        d.push(&pcm).into_iter().map(|(_, s)| s).fold(0.0, f32::max)
    }

    /// Kokoro saying "Hey Jarvis, ..." fires the stock model; "Hey Travis, ..." doesn't.
    #[test]
    fn spoken_wake_word_fires() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("wake");
        let jarvis = dir.join("test/hey_jarvis_v0.1.onnx");
        if !jarvis.exists() || !dir.join("test/jarvis.wav").exists() {
            return;
        }
        let yes = peak(&mut Detector::new(&dir, std::slice::from_ref(&jarvis)).unwrap(), &dir.join("test/jarvis.wav"));
        let no = peak(&mut Detector::new(&dir, &[jarvis]).unwrap(), &dir.join("test/travis.wav"));
        eprintln!("hey jarvis {yes:.3}, hey travis {no:.3}");
        assert!(yes > 0.5 && no < 0.5);
    }
}
