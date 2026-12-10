//! Phase 0 spike: Kokoro load time, latency, real-time factor and
//! out-of-vocabulary handling. Run: cargo run --release --example tts_spike -- <lexicon>
use sherpa_onnx::*;
use std::time::Instant;

fn main() {
    let base = std::env::var("LOCALAPPDATA").unwrap() + "/hearsay/models";
    let dir = format!("{base}/kokoro-multi-lang-v1_0");
    let lexicon = std::env::args().nth(1).unwrap_or(format!("{dir}/lexicon-us-en.txt"));
    let threads: i32 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(8);
    let debug = std::env::args().nth(3).is_some();
    let config = OfflineTtsConfig {
        model: OfflineTtsModelConfig {
            kokoro: OfflineTtsKokoroModelConfig {
                model: Some(format!("{dir}/model.onnx")),
                voices: Some(format!("{dir}/voices.bin")),
                tokens: Some(format!("{dir}/tokens.txt")),
                lexicon: Some(lexicon.clone()),
                ..Default::default()
            },
            num_threads: threads,
            debug,
            ..Default::default()
        },
        ..Default::default()
    };
    let t = Instant::now();
    let tts = OfflineTts::create(&config).expect("create");
    println!("lexicon={lexicon} threads={threads}");
    println!("load: {:.2}s  rate={} speakers={} lang={:?}", t.elapsed().as_secs_f32(), tts.sample_rate(), tts.num_speakers(), tts.lang());

    let cases = [
        ("warmup", "Hi."),
        ("short", "Highlight any text and press the hotkey."),
        ("plain", "Hello world, this is a test."),
        ("oov", "Hello zyxwvut world, this is a test."),
        ("names", "Anthropic's Claude reviewed the GitHub pull request with kubectl and Kubernetes."),
        ("numbers", "On Dec. 10th, 2026, it cost $5.99, about 1,234 times less than 3.5 million dollars."),
        ("long", "Today as always, men fall into two groups: slaves and free men. Whoever does not have two-thirds of his day for himself, is a slave, whatever he may be: a statesman, a businessman, an official, or a scholar."),
    ];
    for (sid, vname) in [(3, "af_heart"), (16, "am_michael")] {
        for (name, text) in cases {
            let g = GenerationConfig { sid, speed: 1.0, ..Default::default() };
            let t = Instant::now();
            let audio = tts.generate_with_config(text, &g, None::<fn(&[f32], f32) -> bool>).expect("gen");
            let el = t.elapsed().as_secs_f32();
            let dur = audio.samples().len() as f32 / audio.sample_rate() as f32;
            println!("{vname:10} {name:8} synth={el:.3}s audio={dur:.2}s rtf={:.3}", el / dur);
            let _ = std::fs::create_dir_all("target/spike");
            audio.save(&format!("target/spike/{vname}-{name}.wav"));
        }
    }
}
