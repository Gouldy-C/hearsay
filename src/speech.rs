//! The speech engine: Kokoro (via sherpa-onnx) + audio playback.
//!
//! A worker thread owns the model. Text is split into sentence-sized chunks;
//! the first chunk is short so audio starts quickly, and the next chunks are
//! synthesized while earlier ones play. Stop/pause act on the audio player
//! directly, so they take effect immediately.

use anyhow::{Context, Result, anyhow};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, buffer::SamplesBuffer};
use sherpa_onnx::{GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig, OfflineTtsModelConfig};
use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::model::ModelFiles;
use crate::phonemizer::Phonemizer;
use crate::{normalize, text};

/// Chunks synthesized ahead of playback.
const LOOKAHEAD: usize = 3;

pub fn auto_threads() -> i32 {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    (n / 2).clamp(1, 8) as i32
}

/// The model plus pronunciation; usable without the daemon (CLI, samples).
pub struct Engine {
    tts: OfflineTts,
    phonemizer: Phonemizer,
    pub sample_rate: u32,
}

impl Engine {
    pub fn load(files: &ModelFiles, threads: i32) -> Result<Self> {
        let threads = if threads <= 0 { auto_threads() } else { threads };
        let s = |p: std::path::PathBuf| Some(p.to_string_lossy().into_owned());
        let config = OfflineTtsConfig {
            model: OfflineTtsModelConfig {
                kokoro: OfflineTtsKokoroModelConfig {
                    model: s(files.model()),
                    voices: s(files.voices()),
                    tokens: s(files.tokens()),
                    ..Default::default()
                },
                num_threads: threads,
                ..Default::default()
            },
            ..Default::default()
        };
        let started = Instant::now();
        let tts = OfflineTts::create(&config).ok_or_else(|| anyhow!("failed to load the Kokoro model from {}", files.dir.display()))?;
        let phonemizer = Phonemizer::load(&files.lexicon(), &files.tokens())?;
        let sample_rate = tts.sample_rate() as u32;
        tracing::info!("model loaded in {:.2}s ({threads} threads, {sample_rate} Hz)", started.elapsed().as_secs_f32());
        Ok(Self { tts, phonemizer, sample_rate })
    }

    /// Synthesize one chunk. `keep_going` is polled during synthesis; returning
    /// false aborts early (used when the user presses stop).
    pub fn synthesize(&self, chunk: &str, sid: i32, speed: f32, keep_going: impl Fn() -> bool + Send + 'static) -> Option<Vec<f32>> {
        let normalized = normalize::normalize(chunk);
        let codepoints = self.phonemizer.codepoints(&normalized);
        if codepoints.is_empty() {
            return Some(Vec::new());
        }
        tracing::debug!("synth {:?} -> {}", chunk, self.phonemizer.phonemes(&normalized));
        let gen_config = GenerationConfig {
            sid,
            speed: speed.clamp(0.5, 2.0),
            phoneme_codepoints: Some(vec![codepoints]),
            ..Default::default()
        };
        let audio = self.tts.generate_with_config("", &gen_config, Some(move |_: &[f32], _: f32| keep_going()))?;
        Some(audio.samples().to_vec())
    }

    pub fn phonemes(&self, chunk: &str) -> String {
        self.phonemizer.phonemes(&normalize::normalize(chunk))
    }
}

/// Write mono f32 samples as a 16-bit PCM WAV file.
pub fn write_wav(path: &std::path::Path, samples: &[f32], sample_rate: u32) -> Result<()> {
    use std::io::Write;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let data_len = (samples.len() * 2) as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&1u16.to_le_bytes())?; // mono
    f.write_all(&sample_rate.to_le_bytes())?;
    f.write_all(&(sample_rate * 2).to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for s in samples {
        f.write_all(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
    }
    f.flush()?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Loading,
    Ready,
    Failed,
}

// ----------------------------------------------------------------- playback
//
// Latency budget for a hotkey press (Bluetooth headphones are the worst case):
//
//   capture (~20 ms) → synthesize first chunk (~200–300 ms) → play
//
// Bluetooth headphones mute their amplifier during silence and need a few
// hundred ms of *signal* to unmute, or the first word is lost. So:
//  * a "keeper" plays near-inaudible noise (≈ −66 dBFS) to keep the output awake
//    during reading and for `keep_awake_secs` afterwards, so later readings
//    start with no wake-up delay at all;
//  * when the output has gone to sleep, waking starts the instant the hotkey is
//    pressed (`Speech::wake`), overlapping with capture and synthesis instead of
//    being added after them. The first chunk is only padded by whatever part of
//    the wake-up time is still left.

/// Extra wake-up time right after the audio device is (re)opened.
const FRESH_DEVICE_LEAD_IN_MS: u32 = 200;
/// Fade-in at the very start of speech, so it never begins with a click.
const FADE_IN_MS: u32 = 8;
/// Level of the keep-awake noise: far below speech and effectively inaudible,
/// but not digital silence, which many headphones treat as "off".
const WAKE_NOISE_LEVEL: f32 = 0.0005;

fn ms_since(epoch: Instant) -> u64 {
    epoch.elapsed().as_millis() as u64
}

/// Infinite source: faint noise while `now < deadline`, silence after.
struct KeepAwake {
    epoch: Instant,
    deadline_ms: Arc<AtomicU64>,
    active: bool,
    counter: u32,
    seed: u32,
    rate: rodio::SampleRate,
}

impl Iterator for KeepAwake {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.counter == 0 {
            self.active = ms_since(self.epoch) < self.deadline_ms.load(Ordering::Relaxed);
        }
        self.counter = (self.counter + 1) % 512;
        if !self.active {
            return Some(0.0);
        }
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        Some(((self.seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * WAKE_NOISE_LEVEL)
    }
}

impl rodio::Source for KeepAwake {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(1).unwrap()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// The open output device: main player for speech + the keep-awake noise.
struct Output {
    player: Arc<Player>,
    bluetooth: bool,
    device_name: String,
}

struct Shared {
    generation: AtomicU64,
    paused: AtomicBool,
    working: AtomicBool,
    sid: AtomicI32,
    speed_bits: AtomicU32,
    volume_bits: AtomicU32,
    status: Mutex<(Status, Option<String>)>,
    output: Mutex<Option<Output>>,
    /// Time base for the millisecond counters below.
    epoch: Instant,
    /// The keep-awake noise plays until this time (ms since `epoch`).
    awake_until_ms: Arc<AtomicU64>,
    /// When the current awake period began (ms since `epoch`).
    woke_at_ms: AtomicU64,
    /// Estimated end of queued speech (ms since `epoch`).
    speech_end_ms: AtomicU64,
    /// Set once the device is freshly (re)opened; its first wake takes longer.
    fresh: AtomicBool,
    lead_in_ms: AtomicU32,
    bluetooth_lead_in_ms: AtomicU32,
    keep_awake_ms: AtomicU64,
    first_chunk_words: AtomicUsize,
}

impl Shared {
    fn current(&self, generation: u64) -> bool {
        self.generation.load(Ordering::SeqCst) == generation
    }
    fn player(&self) -> Option<Arc<Player>> {
        self.output.lock().unwrap().as_ref().map(|o| o.player.clone())
    }
    fn keep_awake(&self) -> u64 {
        self.keep_awake_ms.load(Ordering::SeqCst)
    }
    fn now_ms(&self) -> u64 {
        ms_since(self.epoch)
    }
    /// Total wake-up time this output needs after being asleep.
    fn wake_time_ms(&self) -> u64 {
        let bluetooth = self.output.lock().unwrap().as_ref().is_some_and(|o| o.bluetooth);
        (self.lead_in_ms.load(Ordering::SeqCst)
            + if bluetooth { self.bluetooth_lead_in_ms.load(Ordering::SeqCst) } else { 0 }
            + if self.fresh.load(Ordering::SeqCst) { FRESH_DEVICE_LEAD_IN_MS } else { 0 }) as u64
    }
    /// Start (or extend) the keep-awake noise. Returns the ms of wake-up time
    /// still needed before speech can safely start.
    fn ensure_awake(&self, extra_ms: u64) -> u64 {
        let now = self.now_ms();
        let wake = self.wake_time_ms();
        if self.awake_until_ms.load(Ordering::SeqCst) <= now {
            self.woke_at_ms.store(now, Ordering::SeqCst);
        }
        let until = now + extra_ms.max(wake + 1000);
        self.awake_until_ms.fetch_max(until, Ordering::SeqCst);
        let awake_for = now - self.woke_at_ms.load(Ordering::SeqCst);
        wake.saturating_sub(awake_for)
    }
}

enum Job {
    Speak { generation: u64, text: String, sid: Option<i32> },
}

/// Cheap, cloneable handle to the speech worker.
#[derive(Clone)]
pub struct Speech {
    tx: Sender<Job>,
    shared: Arc<Shared>,
}

pub struct SpeechOptions {
    pub sid: i32,
    pub speed: f32,
    pub volume: f32,
    pub threads: i32,
    pub first_chunk_words: usize,
    /// Wake-up time (ms) an output needs after silence.
    pub lead_in_ms: u32,
    /// Added to `lead_in_ms` when the output is Bluetooth.
    pub bluetooth_lead_in_ms: u32,
    /// Keep the output awake this long after reading, so the next reading starts instantly.
    pub keep_awake_secs: u32,
}

impl Speech {
    /// Start the worker. The model loads in the background; requests made
    /// while loading are queued.
    pub fn start(files: ModelFiles, opts: SpeechOptions) -> Speech {
        let shared = Arc::new(Shared {
            generation: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            working: AtomicBool::new(false),
            sid: AtomicI32::new(opts.sid),
            speed_bits: AtomicU32::new(opts.speed.to_bits()),
            volume_bits: AtomicU32::new(opts.volume.to_bits()),
            status: Mutex::new((Status::Loading, None)),
            output: Mutex::new(None),
            epoch: Instant::now(),
            awake_until_ms: Arc::new(AtomicU64::new(0)),
            woke_at_ms: AtomicU64::new(0),
            speech_end_ms: AtomicU64::new(0),
            fresh: AtomicBool::new(true),
            lead_in_ms: AtomicU32::new(opts.lead_in_ms),
            bluetooth_lead_in_ms: AtomicU32::new(opts.bluetooth_lead_in_ms),
            keep_awake_ms: AtomicU64::new(opts.keep_awake_secs as u64 * 1000),
            first_chunk_words: AtomicUsize::new(opts.first_chunk_words),
        });
        let (tx, rx) = channel();
        let worker_shared = shared.clone();
        std::thread::Builder::new()
            .name("speech".into())
            .spawn(move || worker(files, opts, worker_shared, rx))
            .expect("spawn speech thread");
        Speech { tx, shared }
    }

    pub fn status(&self) -> (Status, Option<String>) {
        self.shared.status.lock().unwrap().clone()
    }

    /// Call the moment the user asks for speech (hotkey press): stops what's
    /// playing and starts waking the audio output while the text is captured
    /// and synthesized.
    pub fn wake(&self) {
        self.stop();
        self.shared.ensure_awake(self.shared.keep_awake());
    }

    /// Speak `text`, interrupting anything currently being read.
    pub fn speak(&self, text: String) {
        self.speak_with(text, None);
    }

    /// Speak with a specific voice (used for voice previews).
    pub fn speak_with(&self, text: String, sid: Option<i32>) {
        let generation = self.stop();
        self.shared.paused.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Job::Speak { generation, text, sid });
    }

    /// Stop speaking. Returns the new generation number.
    pub fn stop(&self) -> u64 {
        let g = self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(p) = self.shared.player() {
            p.clear();
        }
        g
    }

    /// Pause or resume. Returns true if now paused.
    pub fn toggle_pause(&self) -> bool {
        let Some(p) = self.shared.player() else { return false };
        if self.shared.paused.load(Ordering::SeqCst) {
            self.shared.paused.store(false, Ordering::SeqCst);
            // Paused for a while? Wake the output before resuming.
            let wait = self.shared.ensure_awake(self.shared.keep_awake());
            std::thread::sleep(Duration::from_millis(wait));
            p.play();
            false
        } else if self.is_speaking() {
            self.shared.paused.store(true, Ordering::SeqCst);
            p.pause();
            true
        } else {
            false
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.shared.working.load(Ordering::SeqCst) || self.shared.player().is_some_and(|p| !p.empty())
    }

    /// Responsiveness and audio wake-up settings; take effect from the next reading.
    pub fn set_timing(&self, first_chunk_words: usize, lead_in_ms: u32, bluetooth_lead_in_ms: u32, keep_awake_secs: u32) {
        let s = &self.shared;
        s.first_chunk_words.store(first_chunk_words.max(3), Ordering::SeqCst);
        s.lead_in_ms.store(lead_in_ms, Ordering::SeqCst);
        s.bluetooth_lead_in_ms.store(bluetooth_lead_in_ms, Ordering::SeqCst);
        s.keep_awake_ms.store(keep_awake_secs as u64 * 1000, Ordering::SeqCst);
        if keep_awake_secs == 0 {
            // Stop the keep-awake noise now rather than after the old grace period.
            let end = s.speech_end_ms.load(Ordering::SeqCst);
            s.awake_until_ms.store(end, Ordering::SeqCst);
        }
    }

    /// Takes effect from the next sentence.
    pub fn set_voice(&self, sid: i32) {
        self.shared.sid.store(sid, Ordering::SeqCst);
    }

    /// Takes effect from the next sentence.
    pub fn set_speed(&self, speed: f32) {
        self.shared.speed_bits.store(speed.clamp(0.5, 2.0).to_bits(), Ordering::SeqCst);
    }

    pub fn speed(&self) -> f32 {
        f32::from_bits(self.shared.speed_bits.load(Ordering::SeqCst))
    }

    pub fn set_volume(&self, volume: f32) {
        let v = volume.clamp(0.0, 1.0);
        self.shared.volume_bits.store(v.to_bits(), Ordering::SeqCst);
        if let Some(p) = self.shared.player() {
            p.set_volume(v);
        }
    }
}

fn default_output_info() -> (String, bool) {
    use cpal::traits::{DeviceTrait, HostTrait};
    match cpal::default_host().default_output_device().and_then(|d| d.description().ok()) {
        Some(d) => (d.name().to_string(), d.interface_type() == cpal::InterfaceType::Bluetooth),
        None => (String::new(), false),
    }
}

/// Open the default output with a speech player and the keep-awake source.
/// The returned sink must stay alive (it owns the audio stream).
fn open_output(shared: &Shared, sample_rate: u32) -> Result<MixerDeviceSink> {
    let mut device = DeviceSinkBuilder::open_default_sink().context("opening the default audio output")?;
    device.log_on_drop(false);
    let player = Arc::new(Player::connect_new(device.mixer()));
    player.set_volume(f32::from_bits(shared.volume_bits.load(Ordering::SeqCst)));
    device.mixer().add(KeepAwake {
        epoch: shared.epoch,
        deadline_ms: shared.awake_until_ms.clone(),
        active: false,
        counter: 0,
        seed: 0x9E37_79B9,
        rate: NonZero::new(sample_rate).unwrap(),
    });
    let (device_name, bluetooth) = default_output_info();
    tracing::info!("audio output: {device_name}{}", if bluetooth { " (Bluetooth)" } else { "" });
    // Whatever was keeping the old device awake doesn't apply to this one.
    shared.awake_until_ms.store(0, Ordering::SeqCst);
    shared.fresh.store(true, Ordering::SeqCst);
    *shared.output.lock().unwrap() = Some(Output { player, bluetooth, device_name });
    Ok(device)
}

fn worker(files: ModelFiles, opts: SpeechOptions, shared: Arc<Shared>, rx: Receiver<Job>) {
    const SAMPLE_RATE: u32 = 24_000; // Kokoro's output rate
    // Open the output first so `wake()` works even while the model loads.
    let mut device = match open_output(&shared, SAMPLE_RATE) {
        Ok(d) => Some(d),
        Err(e) => {
            tracing::error!("{e:#}");
            None
        }
    };
    let engine = match Engine::load(&files, opts.threads) {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("{e:#}");
            *shared.status.lock().unwrap() = (Status::Failed, Some(format!("{e:#}")));
            return;
        }
    };
    // Warm-up so the first real request isn't slowed by lazy initialization.
    let _ = engine.synthesize("Ready.", 0, 1.0, || true);
    *shared.status.lock().unwrap() = (Status::Ready, None);

    while let Ok(job) = rx.recv() {
        let Job::Speak { generation, text, sid } = job;
        if !shared.current(generation) {
            continue;
        }
        // Follow the system's default output (e.g. headphones just connected).
        let current_name = shared.output.lock().unwrap().as_ref().map(|o| o.device_name.clone());
        if device.is_none() || current_name.as_deref() != Some(default_output_info().0.as_str()) {
            *shared.output.lock().unwrap() = None;
            device = None; // close the old stream before opening the new one
            match open_output(&shared, SAMPLE_RATE) {
                Ok(d) => device = Some(d),
                Err(e) => {
                    tracing::error!("{e:#}");
                    continue;
                }
            }
        }
        let Some(player) = shared.player() else { continue };
        shared.working.store(true, Ordering::SeqCst);
        speak_job(&engine, &shared, &player, generation, &text, sid, shared.first_chunk_words.load(Ordering::SeqCst));
        shared.working.store(false, Ordering::SeqCst);
    }
}

fn speak_job(
    engine: &Engine,
    shared: &Arc<Shared>,
    player: &Player,
    generation: u64,
    text: &str,
    sid: Option<i32>,
    first_chunk_words: usize,
) {
    let started = Instant::now();
    // Starts waking the output now if `wake()` wasn't called (CLI, previews).
    shared.ensure_awake(shared.keep_awake());
    let chunks = text::chunks(text, first_chunk_words);
    let channels = NonZero::new(1u16).unwrap();
    let rate = NonZero::new(engine.sample_rate).unwrap();
    for (i, chunk) in chunks.iter().enumerate() {
        while player.len() >= LOOKAHEAD {
            if !shared.current(generation) {
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        if !shared.current(generation) {
            return;
        }
        let voice = sid.unwrap_or_else(|| shared.sid.load(Ordering::SeqCst));
        let speed = f32::from_bits(shared.speed_bits.load(Ordering::SeqCst));
        let s = shared.clone();
        let Some(mut samples) = engine.synthesize(chunk, voice, speed, move || s.current(generation)) else { return };
        if !shared.current(generation) {
            return;
        }
        if samples.is_empty() {
            continue;
        }
        let mut pad_ms = 0;
        if i == 0 {
            // Only wait for whatever wake-up time hasn't already elapsed.
            pad_ms = shared.ensure_awake(shared.keep_awake());
            let pad = (engine.sample_rate as u64 * pad_ms / 1000) as usize;
            let fade = (engine.sample_rate * FADE_IN_MS / 1000) as usize;
            for (j, s) in samples.iter_mut().take(fade).enumerate() {
                *s *= j as f32 / fade as f32;
            }
            samples.splice(0..0, std::iter::repeat_n(0.0, pad));
            shared.fresh.store(false, Ordering::SeqCst);
        }
        // Keep the output awake until this audio has played, plus the grace period.
        let dur_ms = samples.len() as u64 * 1000 / engine.sample_rate as u64;
        let now = shared.now_ms();
        let end = shared.speech_end_ms.load(Ordering::SeqCst).max(now) + dur_ms;
        shared.speech_end_ms.store(end, Ordering::SeqCst);
        shared.awake_until_ms.fetch_max(end + shared.keep_awake(), Ordering::SeqCst);

        player.append(SamplesBuffer::new(channels, rate, samples));
        if i == 0 {
            let synth_ms = started.elapsed().as_millis() as u64;
            tracing::info!(
                "speech starts {} ms after the request (synthesis {synth_ms} ms + remaining wake-up {pad_ms} ms; {} chunks)",
                synth_ms + pad_ms,
                chunks.len()
            );
        }
        if !shared.paused.load(Ordering::SeqCst) {
            player.play();
        }
    }
}
