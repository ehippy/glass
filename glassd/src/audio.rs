//! Mic capture, speaker playback, and the live level/band features the swarm reacts to.
//!
//! cpal streams aren't Send, so each one lives on its own parked thread. The
//! callbacks only copy samples into small shared buffers; analysis happens on
//! a separate 60 Hz thread so the audio threads never do real work.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample, StreamConfig};
use realfft::RealFftPlanner;
use serde_json::json;

use crate::hub::Hub;

/// 10 ms of echo-cancelled mic audio for the VAD.
pub struct SpeechChunk {
    pub pcm: Vec<i16>,
    /// Cleaned vs raw energy of this frame, in dB.
    pub kept_db: f32,
}

/// Rate everything speech-related (VAD, STT) runs at.
pub const SPEECH_RATE: u32 = 16_000;
const FFT_LEN: usize = 1024;
/// Per-source payload of the binary feature frame.
const WAVE_LEN: usize = 256;
const SPEC_BINS: usize = 64;
const SPEC_LO: f32 = 50.0;
const SPEC_HI: f32 = 12_000.0;

/// The last ~FFT_LEN samples of a signal, for analysis.
struct Ring(Mutex<VecDeque<f32>>);

impl Ring {
    fn new() -> Self {
        Self(Mutex::new(VecDeque::with_capacity(FFT_LEN * 2)))
    }
    fn push(&self, samples: impl IntoIterator<Item = f32>) {
        let mut b = self.0.lock().unwrap();
        b.extend(samples);
        let excess = b.len().saturating_sub(FFT_LEN);
        b.drain(..excess);
    }
    fn snapshot(&self) -> Vec<f32> {
        self.0.lock().unwrap().iter().copied().collect()
    }
}

/// Streaming linear resampler; good enough for speech in either direction.
pub struct Resampler {
    step: f64,
    pos: f64,
    prev: f32,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self { step: from as f64 / to as f64, pos: 0.0, prev: 0.0 }
    }
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        // `pos` is measured from `prev` (index -1) so output stays continuous across calls.
        while self.pos < input.len() as f64 {
            let i = self.pos.floor() as isize - 1;
            let frac = (self.pos - self.pos.floor()) as f32;
            let a = if i < 0 { self.prev } else { input[i as usize] };
            let b = input[(i + 1) as usize];
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.pos -= input.len() as f64;
        if let Some(&last) = input.last() {
            self.prev = last;
        }
    }
}

pub struct Audio {
    mic: Arc<Ring>,
    voice: Arc<Ring>,
    mic_rate: u32,
    out_rate: u32,
    queue: Arc<Mutex<VecDeque<f32>>>,
    /// Mixed on top of `queue`, so an alert (a timer chime) never waits behind speech.
    alerts: Arc<Mutex<VecDeque<f32>>>,
    /// While set, 16 kHz mic audio is forwarded to the VAD.
    pub listening: Arc<AtomicBool>,
    /// Bumped on every mute, so a stale "resume after playback" can't unmute mid-speech.
    listen_gen: AtomicU64,
    /// Set for the length of one of her replies: the VAD is stricter then, and sustained
    /// speech (through the echo canceller) counts as an interruption.
    pub replying: AtomicBool,
    reply_gen: AtomicU64,
    /// When the current reply's first audio started playing.
    speech_started: Mutex<Option<Instant>>,
}

/// Her voice's own level, 0-100, under the speaker's: what she says (and her chirps) is scaled by
/// it before it reaches the speaker, so she can be quieter than a video without touching it. 100 is
/// as loud as the speaker allows; each step below is 0.6 dB, like the reSpeaker's own level.
pub static VOICE_LEVEL: AtomicU32 = AtomicU32::new(100);

pub fn voice_gain() -> f32 {
    match VOICE_LEVEL.load(Ordering::Relaxed).min(100) {
        0 => 0.0,
        l => 10f32.powf(-((100 - l) as f32) * 0.6 / 20.0),
    }
}

/// Let the room's echo of the last word die down before listening again.
const PLAYBACK_COOLDOWN: Duration = Duration::from_millis(500);

/// An exact ALSA device id (`plughw:CARD=USB`, from `arecord -L`) wins; otherwise the first
/// device whose name contains `want`.
fn pick_device(devices: impl Iterator<Item = cpal::Device>, want: &str) -> Option<cpal::Device> {
    let want = want.to_lowercase();
    let devices: Vec<_> = devices.collect();
    let by_id = devices.iter().position(|d| {
        d.description().ok().and_then(|desc| desc.driver().map(|id| id.eq_ignore_ascii_case(&want))).unwrap_or(false)
    });
    let found = by_id.or_else(|| {
        devices
            .iter()
            .position(|d| d.description().map(|desc| desc.name().to_lowercase().contains(&want)).unwrap_or(false))
    });
    let Some(i) = found else {
        let seen: Vec<String> = devices
            .iter()
            .filter_map(|d| d.description().ok())
            .map(|desc| format!("{} ({})", desc.driver().unwrap_or("?"), desc.name()))
            .collect();
        tracing::warn!("no device matches {want:?}; found: {}", seen.join(", "));
        return None;
    };
    devices.into_iter().nth(i)
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|desc| desc.name().to_string()).unwrap_or_else(|_| "?".into())
}

impl Audio {
    /// No devices: for tests that drive the VAD with recorded audio.
    #[cfg(test)]
    pub fn silent() -> Arc<Self> {
        Arc::new(Self {
            mic: Arc::new(Ring::new()),
            voice: Arc::new(Ring::new()),
            mic_rate: SPEECH_RATE,
            out_rate: SPEECH_RATE,
            queue: Arc::new(Mutex::new(VecDeque::new())),
            alerts: Arc::new(Mutex::new(VecDeque::new())),
            listening: Arc::new(AtomicBool::new(true)),
            listen_gen: AtomicU64::new(0),
            replying: AtomicBool::new(false),
            reply_gen: AtomicU64::new(0),
            speech_started: Mutex::new(None),
        })
    }

    /// Opens the input and output devices. `vad_tx` receives 16 kHz mono
    /// chunks whenever `listening` is set.
    pub fn start(
        input: Option<&str>,
        output: Option<&str>,
        channel: Option<usize>,
        vad_tx: mpsc::Sender<SpeechChunk>,
    ) -> anyhow::Result<Arc<Self>> {
        let host = cpal::default_host();
        let in_dev = match input {
            Some(name) => pick_device(host.input_devices()?, name).or_else(|| {
                tracing::warn!("no input device matches {name:?}; using the default");
                host.default_input_device()
            }),
            None => host.default_input_device(),
        }
        .context("no input device")?;
        let out_dev = match output {
            Some(name) => pick_device(host.output_devices()?, name).or_else(|| {
                tracing::warn!("no output device matches {name:?}; using the default");
                host.default_output_device()
            }),
            None => host.default_output_device(),
        }
        .context("no output device")?;

        let in_cfg = in_dev.default_input_config()?;
        let out_cfg = out_dev.default_output_config()?;
        tracing::info!(
            "mic: {} ({} Hz, {} ch, {:?}); speaker: {} ({} Hz, {} ch)",
            device_name(&in_dev),
            in_cfg.sample_rate(),
            in_cfg.channels(),
            in_cfg.sample_format(),
            device_name(&out_dev),
            out_cfg.sample_rate(),
            out_cfg.channels()
        );

        let audio = Arc::new(Self {
            mic: Arc::new(Ring::new()),
            voice: Arc::new(Ring::new()),
            mic_rate: in_cfg.sample_rate(),
            out_rate: out_cfg.sample_rate(),
            queue: Arc::new(Mutex::new(VecDeque::new())),
            alerts: Arc::new(Mutex::new(VecDeque::new())),
            listening: Arc::new(AtomicBool::new(false)),
            listen_gen: AtomicU64::new(0),
            replying: AtomicBool::new(false),
            reply_gen: AtomicU64::new(0),
            speech_started: Mutex::new(None),
        });

        // The mic and whatever is actually played both go to the echo canceller, which
        // hands the VAD the mic with her own voice taken out.
        let (cap_tx, cap_rx) = mpsc::channel::<Vec<f32>>();
        let (ren_tx, ren_rx) = mpsc::channel::<Vec<f32>>();
        spawn_aec(audio.clone(), cap_rx, ren_rx, vad_tx);
        let (ready_tx, ready_rx) = mpsc::channel::<anyhow::Result<()>>();
        {
            let a = audio.clone();
            let fmt = in_cfg.sample_format();
            let cfg = in_cfg.config();
            let channel = channel.filter(|&c| {
                let ok = c < cfg.channels as usize;
                if !ok {
                    tracing::warn!("input_channel {c}: the mic has only {} channel(s); mixing them", cfg.channels);
                }
                ok
            });
            if let Some(c) = channel {
                tracing::info!("mic: listening to channel {c} only");
            }
            let ready = ready_tx.clone();
            std::thread::spawn(move || {
                let built = match fmt {
                    SampleFormat::F32 => input_stream::<f32>(&in_dev, cfg, channel, a, cap_tx),
                    SampleFormat::I16 => input_stream::<i16>(&in_dev, cfg, channel, a, cap_tx),
                    SampleFormat::I32 => input_stream::<i32>(&in_dev, cfg, channel, a, cap_tx),
                    other => Err(anyhow!("unsupported mic sample format {other:?}")),
                };
                hold(built, ready);
            });
        }
        {
            let a = audio.clone();
            let fmt = out_cfg.sample_format();
            let cfg = out_cfg.config();
            std::thread::spawn(move || {
                let built = match fmt {
                    SampleFormat::F32 => output_stream::<f32>(&out_dev, cfg, a, ren_tx),
                    SampleFormat::I16 => output_stream::<i16>(&out_dev, cfg, a, ren_tx),
                    SampleFormat::I32 => output_stream::<i32>(&out_dev, cfg, a, ren_tx),
                    other => Err(anyhow!("unsupported speaker sample format {other:?}")),
                };
                hold(built, ready_tx);
            });
        }
        for _ in 0..2 {
            ready_rx.recv()??;
        }
        Ok(audio)
    }

    /// Queues mono samples at `rate` for playback, at her voice level.
    pub fn play(&self, samples: &[f32], rate: u32) {
        self.speech_started.lock().unwrap().get_or_insert_with(Instant::now);
        let mut out = Vec::with_capacity(samples.len() * self.out_rate as usize / rate as usize + 1);
        Resampler::new(rate, self.out_rate).process(samples, &mut out);
        let gain = voice_gain();
        if gain < 1.0 {
            out.iter_mut().for_each(|s| *s *= gain);
        }
        self.queue.lock().unwrap().extend(out);
    }

    /// Plays on top of anything already playing.
    pub fn play_alert(&self, samples: &[f32], rate: u32) {
        let mut out = Vec::new();
        Resampler::new(rate, self.out_rate).process(samples, &mut out);
        self.alerts.lock().unwrap().extend(out);
    }

    /// A soft rising blip: she heard her name.
    pub fn blip() -> (Vec<f32>, u32) {
        let rate = 24_000u32;
        let note = |hz: f32, secs: f32| {
            (0..(secs * rate as f32) as usize).map(move |i| {
                let t = i as f32 / rate as f32;
                // a few ms of fade-in so it doesn't click
                (std::f32::consts::TAU * hz * t).sin() * (-t * 22.0).exp() * (t / 0.004).min(1.0) * 0.12
            })
        };
        (note(660.0, 0.09).chain(note(990.0, 0.14)).collect(), rate)
    }

    /// Short two-note chirps for plain actions: up for done, down for didn't work.
    pub fn chirp(ok: bool) -> (Vec<f32>, u32) {
        let rate = 24_000u32;
        let note = |hz: f32, secs: f32| {
            (0..(secs * rate as f32) as usize).map(move |i| {
                let t = i as f32 / rate as f32;
                (std::f32::consts::TAU * hz * t).sin() * (-t * 30.0).exp() * (t / 0.004).min(1.0) * 0.14
            })
        };
        let samples = if ok {
            note(1046.5, 0.06).chain(note(1568.0, 0.11)).collect()
        } else {
            note(392.0, 0.10).chain(note(293.7, 0.18)).collect()
        };
        (samples, rate)
    }

    /// A bright two-note chime, twice.
    pub fn chime() -> (Vec<f32>, u32) {
        let rate = 24_000u32;
        let note = |hz: f32, secs: f32| {
            (0..(secs * rate as f32) as usize).map(move |i| {
                let t = i as f32 / rate as f32;
                (std::f32::consts::TAU * hz * t).sin() * (-t * 9.0).exp() * 0.35
            })
        };
        let gap = |secs: f32| std::iter::repeat_n(0.0, (secs * rate as f32) as usize);
        let once = || note(880.0, 0.22).chain(note(1318.5, 0.32));
        (once().chain(gap(0.15)).chain(once()).collect(), rate)
    }

    pub fn begin_reply(&self) {
        self.reply_gen.fetch_add(1, Ordering::SeqCst);
        *self.speech_started.lock().unwrap() = None;
        self.replying.store(true, Ordering::SeqCst);
    }

    /// How long her current reply has actually been audible.
    pub fn speaking_for(&self) -> Duration {
        self.speech_started.lock().unwrap().map(|t| t.elapsed()).unwrap_or_default()
    }

    /// Ends the reply window once playback (and the room's echo tail) is over,
    /// unless another reply started meanwhile. `now` ends it immediately (interrupted).
    pub fn end_reply(self: &Arc<Self>, now: bool) {
        if now {
            self.replying.store(false, Ordering::SeqCst);
            return;
        }
        let generation = self.reply_gen.load(Ordering::SeqCst);
        let a = self.clone();
        tokio::spawn(async move {
            a.wait_playback().await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            if a.reply_gen.load(Ordering::SeqCst) == generation {
                a.replying.store(false, Ordering::SeqCst);
            }
        });
    }

    /// Drops whatever speech is still queued (an interruption). Alerts keep playing.
    pub fn stop_speech(&self) {
        self.queue.lock().unwrap().clear();
    }

    pub fn is_playing(&self) -> bool {
        !self.queue.lock().unwrap().is_empty() || !self.alerts.lock().unwrap().is_empty()
    }

    /// Stops feeding the VAD (while she talks, so she doesn't hear herself).
    pub fn mute(&self) {
        self.listen_gen.fetch_add(1, Ordering::SeqCst);
        self.listening.store(false, Ordering::SeqCst);
    }

    /// Listens again once playback (and its echo) is over, unless muted again meanwhile.
    pub fn resume_after_playback(self: &Arc<Self>, vad_reset: Arc<AtomicBool>) {
        let generation = self.listen_gen.load(Ordering::SeqCst);
        let a = self.clone();
        tokio::spawn(async move {
            a.wait_playback().await;
            tokio::time::sleep(PLAYBACK_COOLDOWN).await;
            if a.listen_gen.load(Ordering::SeqCst) == generation {
                vad_reset.store(true, Ordering::SeqCst);
                a.listening.store(true, Ordering::SeqCst);
            }
        });
    }

    pub async fn wait_playback(&self) {
        while self.is_playing() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Streams mic and voice features to the page at ~60 Hz.
    pub fn spawn_features(self: &Arc<Self>, hub: Hub) {
        let a = self.clone();
        std::thread::spawn(move || {
            let mut planner = RealFftPlanner::<f32>::new();
            let fft = planner.plan_fft_forward(FFT_LEN);
            let window: Vec<f32> =
                (0..FFT_LEN).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT_LEN as f32).cos()).collect();
            let analyze = move |samples: Vec<f32>, rate: u32, frame: &mut Vec<u8>| -> serde_json::Value {
                if samples.len() < FFT_LEN {
                    frame.extend(std::iter::repeat_n(128u8, WAVE_LEN).chain(std::iter::repeat_n(0u8, SPEC_BINS)));
                    return json!({"lvl": 0.0, "b": [0.0, 0.0, 0.0]});
                }
                push_wave(&samples, frame);
                let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
                let mut input: Vec<f32> = samples.iter().zip(&window).map(|(s, w)| s * w).collect();
                let mut spec = fft.make_output_vec();
                if fft.process(&mut input, &mut spec).is_err() {
                    frame.extend(std::iter::repeat_n(0u8, SPEC_BINS));
                    return json!({"lvl": 0.0, "b": [0.0, 0.0, 0.0]});
                }
                let hz = rate as f32 / FFT_LEN as f32;
                // RMS of just this band (Parseval, corrected for the Hann window's
                // mean power of 3/8), so bands share a scale with `lvl`.
                let band = |lo: f32, hi: f32| {
                    let a = ((lo / hz) as usize).min(spec.len() - 1);
                    let b = (((hi / hz).ceil() as usize).saturating_sub(1)).clamp(a, spec.len() - 1);
                    let energy: f32 = spec[a..=b].iter().map(|c| c.norm_sqr()).sum();
                    norm_db((2.0 * energy).sqrt() / (FFT_LEN as f32 * 0.375f32.sqrt()))
                };
                // log-spaced spectrum, 50 Hz .. 12 kHz, one byte per bin
                for k in 0..SPEC_BINS {
                    let edge = |k: usize| SPEC_LO * (SPEC_HI / SPEC_LO).powf(k as f32 / SPEC_BINS as f32);
                    frame.push((band(edge(k), edge(k + 1)) * 255.0) as u8);
                }
                json!({
                    "lvl": round3(norm_db(rms)),
                    "b": [round3(band(60.0, 250.0)), round3(band(250.0, 2000.0)), round3(band(2000.0, 8000.0))],
                })
            };
            loop {
                std::thread::sleep(Duration::from_millis(16));
                // binary frame for the page: [1, mic wave, mic spectrum, voice wave, voice spectrum]
                let mut frame = Vec::with_capacity(1 + 2 * (WAVE_LEN + SPEC_BINS));
                frame.push(1u8);
                let mic = analyze(a.mic.snapshot(), a.mic_rate, &mut frame);
                let voice = analyze(a.voice.snapshot(), a.out_rate, &mut frame);
                hub.send(json!({"t": "audio", "mic": mic, "voice": voice}));
                hub.send_binary(frame);
            }
        });
    }
}

/// Appends WAVE_LEN bytes of waveform shape (128 = zero), triggered on a
/// rising zero crossing like an oscilloscope so a steady tone holds still,
/// and normalized to its own peak (loudness travels separately as `lvl`).
fn push_wave(samples: &[f32], frame: &mut Vec<u8>) {
    let span = WAVE_LEN * 2; // decimate by 2: ~10 ms at 48 kHz, one or two voice pitch periods
    let latest = samples.len() - span;
    let start = (1..latest).find(|&i| samples[i - 1] < 0.0 && samples[i] >= 0.0).unwrap_or(latest);
    let slice = &samples[start..start + span];
    let peak = slice.iter().fold(1e-4f32, |m, s| m.max(s.abs()));
    frame.extend(slice.chunks(2).map(|c| (128.0 + (c[0] + c[1]) * 0.5 / peak * 127.0).clamp(0.0, 255.0) as u8));
}

/// Maps an amplitude to 0..1 over roughly -60..-10 dBFS.
fn norm_db(amp: f32) -> f32 {
    ((20.0 * amp.max(1e-7).log10() + 60.0) / 50.0).clamp(0.0, 1.0)
}

fn round3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

/// Keeps a built stream alive forever on this thread, reporting whether it started.
fn hold(built: anyhow::Result<cpal::Stream>, ready: mpsc::Sender<anyhow::Result<()>>) {
    match built.and_then(|s| s.play().map(|_| s).map_err(Into::into)) {
        Ok(_stream) => {
            let _ = ready.send(Ok(()));
            loop {
                std::thread::park();
            }
        }
        Err(e) => {
            let _ = ready.send(Err(e));
        }
    }
}

/// Echo cancellation (WebRTC's AEC3 plus noise suppression, via the pure-Rust `sonora`
/// port) at 48 kHz, then down to 16 kHz for the VAD. Running it at the device rate matters:
/// downsampling first folds high frequencies into the speech band differently in the mic
/// and the reference, and no echo canceller can undo that. Capture paces the loop; render
/// frames (everything actually played, silence included) are fed in as they arrive, and
/// AEC3 estimates the delay between them.
fn spawn_aec(
    a: Arc<Audio>,
    cap_rx: mpsc::Receiver<Vec<f32>>,
    ren_rx: mpsc::Receiver<Vec<f32>>,
    vad_tx: mpsc::Sender<SpeechChunk>,
) {
    use sonora::config::{EchoCanceller, NoiseSuppression};
    use sonora::{AudioProcessing, Config, StreamConfig as ApmStream};
    std::thread::spawn(move || {
        const AEC_RATE: u32 = 48_000;
        const F: usize = AEC_RATE as usize / 100; // 10 ms frames
        let sc = ApmStream::new(AEC_RATE, 1);
        let mut apm = AudioProcessing::builder()
            .config(Config {
                echo_canceller: Some(EchoCanceller::default()),
                noise_suppression: Some(NoiseSuppression::default()),
                ..Default::default()
            })
            .capture_config(sc)
            .render_config(sc)
            .build();
        let (mut cap_rs, mut ren_rs) = (Resampler::new(a.mic_rate, AEC_RATE), Resampler::new(a.out_rate, AEC_RATE));
        let mut to_speech = Resampler::new(AEC_RATE, SPEECH_RATE);
        let mut speech = Vec::new();
        let (mut cap, mut ren) = (Vec::new(), Vec::new());
        let (mut out, mut scratch) = (vec![0f32; F], vec![0f32; F]);
        let energy = |x: &[f32]| x.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>() / x.len() as f64;
        // how much of her voice the canceller removes, measured only while she's audible
        let (mut playing, mut raw_e, mut clean_e, mut frames) = (0.0f64, 0.0f64, 0.0f64, 0usize);
        let mut last_report = Instant::now();
        while let Ok(chunk) = cap_rx.recv() {
            while let Ok(r) = ren_rx.try_recv() {
                ren_rs.process(&r, &mut ren);
            }
            while ren.len() >= F {
                let frame: Vec<f32> = ren.drain(..F).collect();
                playing = (playing * 0.9).max(energy(&frame));
                let _ = apm.process_render_f32(&[&frame], &mut [&mut scratch]);
            }
            cap_rs.process(&chunk, &mut cap);
            while cap.len() >= F {
                let frame: Vec<f32> = cap.drain(..F).collect();
                // starting hint for the speaker->mic path (AEC3 refines it); measured ~64 ms on a MacBook
                let _ = apm.set_stream_delay_ms(60);
                if apm.process_capture_f32(&[&frame], &mut [&mut out]).is_err() {
                    out.copy_from_slice(&frame);
                }
                if playing > 1e-5 {
                    raw_e += energy(&frame);
                    clean_e += energy(&out);
                    frames += 1;
                }
                if a.listening.load(Ordering::Relaxed) {
                    let (er, ec) = (energy(&frame), energy(&out));
                    // 3-tap average before decimating to 16 kHz keeps most of the aliasing out
                    let smoothed: Vec<f32> =
                        (0..F).map(|i| (out[i.saturating_sub(1)] + out[i] + out[(i + 1).min(F - 1)]) / 3.0).collect();
                    speech.clear();
                    to_speech.process(&smoothed, &mut speech);
                    let _ = vad_tx.send(SpeechChunk {
                        pcm: speech.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect(),
                        // ~0 dB: nothing removed (not her voice); very negative: mostly her echo
                        kept_db: (10.0 * ((ec + 1e-12) / (er + 1e-12)).log10()) as f32,
                    });
                }
            }
            if frames >= 200 && last_report.elapsed() > Duration::from_secs(3) {
                let db = |e: f64| 10.0 * (e / frames as f64).max(1e-12).log10();
                let st = apm.statistics();
                tracing::info!(
                    "echo cancel while speaking: mic {:.0} dB -> {:.0} dB ({:.0} dB removed incl. room sound), \
                     canceller's own estimate {:.0} dB, delay {:?} ms",
                    db(raw_e),
                    db(clean_e),
                    db(raw_e) - db(clean_e),
                    st.echo_return_loss_enhancement.unwrap_or(f64::NAN),
                    st.delay_median_ms.or(st.delay_ms)
                );
                (raw_e, clean_e, frames, last_report) = (0.0, 0.0, 0, Instant::now());
            }
        }
    });
}

fn input_stream<T>(
    dev: &cpal::Device,
    cfg: StreamConfig,
    channel: Option<usize>,
    a: Arc<Audio>,
    cap_tx: mpsc::Sender<Vec<f32>>,
) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    let ch = cfg.channels as usize;
    let stream = dev.build_input_stream::<T, _, _>(
        cfg,
        move |data: &[T], _| {
            let sample = |s: &T| <f32 as cpal::FromSample<T>>::from_sample_(*s);
            let mono: Vec<f32> = match channel {
                Some(c) => data.chunks(ch).map(|f| sample(&f[c])).collect(),
                None => data.chunks(ch).map(|f| f.iter().map(sample).sum::<f32>() / ch as f32).collect(),
            };
            a.mic.push(mono.iter().copied());
            let _ = cap_tx.send(mono);
        },
        |e| tracing::warn!("mic stream error: {e}"),
        None,
    )?;
    Ok(stream)
}

fn output_stream<T>(
    dev: &cpal::Device,
    cfg: StreamConfig,
    a: Arc<Audio>,
    ren_tx: mpsc::Sender<Vec<f32>>,
) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample + cpal::FromSample<f32>,
{
    let ch = cfg.channels as usize;
    let mut played = Vec::new();
    let stream = dev.build_output_stream::<T, _, _>(
        cfg,
        move |data: &mut [T], _| {
            played.clear();
            let mut q = a.queue.lock().unwrap();
            let mut al = a.alerts.lock().unwrap();
            for frame in data.chunks_mut(ch) {
                let s = (q.pop_front().unwrap_or(0.0) + al.pop_front().unwrap_or(0.0)).clamp(-1.0, 1.0);
                played.push(s);
                for out in frame {
                    *out = T::from_sample_(s);
                }
            }
            drop((q, al));
            a.voice.push(played.iter().copied()); // silence too, so the voice envelope decays
            let _ = ren_tx.send(played.clone()); // the echo canceller's reference
        },
        |e| tracing::warn!("speaker stream error: {e}"),
        None,
    )?;
    Ok(stream)
}

#[cfg(test)]
mod voice_level_tests {
    use std::sync::atomic::Ordering;

    #[test]
    fn voice_level_is_a_gain_under_the_speaker() {
        super::VOICE_LEVEL.store(100, Ordering::Relaxed);
        assert_eq!(super::voice_gain(), 1.0);
        super::VOICE_LEVEL.store(90, Ordering::Relaxed);
        assert!((super::voice_gain() - 0.5).abs() < 0.01, "10 steps is 6 dB");
        super::VOICE_LEVEL.store(0, Ordering::Relaxed);
        assert_eq!(super::voice_gain(), 0.0);
        super::VOICE_LEVEL.store(100, Ordering::Relaxed);
    }
}
