//! Diagnose a swallowed first word: synthesize one sentence several ways and
//! report where speech starts and how the energy evolves over the first 600 ms.
use hearsay::model::ModelFiles;
use hearsay::phonemizer::Phonemizer;
use sherpa_onnx::*;

fn envelope(s: &[f32]) -> String {
    // RMS per 50 ms window over the first 800 ms, as a bar chart.
    s.chunks(1200)
        .take(16)
        .map(|w| {
            let rms = (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).sqrt();
            ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((rms / 0.12) * 7.0).min(7.0) as usize]
        })
        .collect()
}

fn main() {
    let f = ModelFiles::locate();
    let s = |p: std::path::PathBuf| Some(p.to_string_lossy().into_owned());
    let mk = |lexicon: Option<String>| {
        OfflineTts::create(&OfflineTtsConfig {
            model: OfflineTtsModelConfig {
                kokoro: OfflineTtsKokoroModelConfig {
                    model: s(f.model()),
                    voices: s(f.voices()),
                    tokens: s(f.tokens()),
                    lexicon,
                    ..Default::default()
                },
                num_threads: 8,
                ..Default::default()
            },
            ..Default::default()
        })
        .unwrap()
    };
    let text_tts = mk(s(f.lexicon()));
    let ph = Phonemizer::load(&f.lexicon(), &f.tokens()).unwrap();
    let sentence = std::env::args().nth(1).unwrap_or("Testing the screen reader, one two three.".into());
    let sid = std::env::args().nth(2).and_then(|x| x.parse().ok()).unwrap_or(3);
    let base = ph.phonemes(&sentence);
    println!("text: {sentence}\nphonemes: {base}\n");
    std::fs::create_dir_all("target/first-word").unwrap();

    let run = |name: &str, audio: GeneratedAudio| {
        let x = audio.samples();
        let onset = x.iter().position(|v| v.abs() > 0.02).unwrap_or(0);
        println!("{name:<28} dur {:>5.2}s onset {:>4} ms  {}", x.len() as f32 / 24000.0, onset / 24, envelope(x));
        audio.save(&format!("target/first-word/{name}.wav"));
    };
    let g = |cps: Option<Vec<Vec<i32>>>| GenerationConfig { sid, phoneme_codepoints: cps, ..Default::default() };
    let none = None::<fn(&[f32], f32) -> bool>;

    run("sherpa-text-mode", text_tts.generate_with_config(&sentence, &g(None), none).unwrap());
    for (name, p) in [
        ("ours", base.clone()),
        ("ours+lead-space", format!(" {base}")),
        ("ours+lead-ellipsis", format!("…{base}")),
        ("ours+lead-comma", format!(", {base}")),
        ("ours+lead-period", format!(". {base}")),
    ] {
        let cps = vec![p.chars().map(|c| c as i32).collect()];
        run(name, text_tts.generate_with_config("", &g(Some(cps)), none).unwrap());
    }
}
