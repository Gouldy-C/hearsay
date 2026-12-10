//! Time-to-first-audio benchmark: synthesis time of a short first chunk for
//! different thread counts and chunk lengths.
use hearsay::model::ModelFiles;
use hearsay::speech::Engine;
use std::time::Instant;

fn main() {
    let files = ModelFiles::locate();
    let texts = [
        ("4 words", "Testing the screen reader,"),
        ("8 words", "Testing the screen reader, which reads selected text"),
        ("12 words", "Testing the screen reader, which reads any text you select in an app"),
    ];
    for threads in [4, 8, 12, 16, 24] {
        let engine = Engine::load(&files, threads).unwrap();
        let _ = engine.synthesize("Warm up.", 3, 1.0, || true);
        let mut line = format!("{threads:>2} threads:");
        for (name, t) in texts {
            let mut best = f32::MAX;
            for _ in 0..3 {
                let s = Instant::now();
                let _ = engine.synthesize(t, 3, 1.0, || true);
                best = best.min(s.elapsed().as_secs_f32() * 1000.0);
            }
            line += &format!("  {name}: {best:>4.0} ms");
        }
        println!("{line}");
    }
}
