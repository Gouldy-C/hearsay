//! Record what Windows actually plays (WASAPI loopback) while the speech
//! engine reads a sentence, to see whether the start of speech reaches the
//! output device intact. Windows only.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hearsay::model::ModelFiles;
use hearsay::speech::{Speech, SpeechOptions, Status};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn bars(x: &[f32], win: usize, n: usize) -> String {
    x.chunks(win)
        .take(n)
        .map(|w| {
            let rms = (w.iter().map(|v| v * v).sum::<f32>() / w.len() as f32).sqrt();
            ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((rms / 0.12) * 7.0).min(7.0) as usize]
        })
        .collect()
}

fn main() {
    let host = cpal::default_host();
    let dev = host.default_output_device().expect("output device");
    println!("output device: {:?}", dev.description().map(|d| format!("{d:?}")));
    let cfg = dev.default_output_config().unwrap();
    println!("device format: {:?}", cfg);
    let rate = cfg.sample_rate() as usize;
    let ch = cfg.channels() as usize;
    let rec: Arc<Mutex<Vec<(Instant, Vec<f32>)>>> = Arc::default();
    let r = rec.clone();
    let stream = dev
        .build_input_stream::<f32, _, _>(
            cfg.config(),
            move |data, _| {
                let mono: Vec<f32> = data.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect();
                r.lock().unwrap().push((Instant::now(), mono));
            },
            |e| eprintln!("loopback error: {e}"),
            None,
        )
        .expect("loopback stream");
    stream.play().unwrap();

    let lead_in_ms = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(150);
    let speech = Speech::start(
        ModelFiles::locate(),
        SpeechOptions { sid: 3, speed: 1.0, volume: 1.0, threads: 0, first_chunk_words: 6, lead_in_ms, bluetooth_lead_in_ms: 300, keep_awake_secs: 0 },
    );
    while speech.status().0 != Status::Ready {
        std::thread::sleep(Duration::from_millis(20));
    }
    for round in ["fresh device", "warm device"] {
        rec.lock().unwrap().clear();
        let t0 = Instant::now();
        speech.speak("Testing the screen reader, one two three.".into());
        std::thread::sleep(Duration::from_millis(3200));
        let packets = rec.lock().unwrap().clone();
        let first_packet = packets.first().map(|(t, _)| t.duration_since(t0).as_millis());
        let all: Vec<f32> = packets.into_iter().flat_map(|(_, s)| s).collect();
        let onset = all.iter().position(|v| v.abs() > 0.02);
        println!("\n[{round}] lead-in {lead_in_ms} ms; first loopback packet {first_packet:?} ms after speak()");
        if let Some(o) = onset {
            println!("  recorded audio: {} ms of data before speech onset", o * 1000 / rate);
            let start = o.saturating_sub(rate * 60 / 1000);
            println!("  from onset-60ms: {}", bars(&all[start..], rate / 20, 16));
        } else {
            println!("  no speech captured");
        }
        std::thread::sleep(Duration::from_millis(1000));
    }
    println!("\nsynthesized ref:  ▁▁▆▇▃▂▅▆▇▄▃▁▅▇▇▆  (Testing | the screen | reader)");
}
