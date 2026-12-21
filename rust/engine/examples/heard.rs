//! Compare what the piano listener hears with a list of notes that is known to be right.
//!
//!     cargo run --release --example heard -- test-audio.mp3 test-notes.json
//!
//! Both files are on the `piano-model-2` release.

use notefall_engine::listen;
use std::sync::atomic::AtomicBool;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [audio, right] = args.as_slice() else { panic!("heard AUDIO NOTES.json") };
    let right: serde_json::Value = serde_json::from_slice(&std::fs::read(right).unwrap()).unwrap();
    let began = std::time::Instant::now();
    let got = listen::transcribe(audio.as_ref(), &mut |s| eprintln!("{s}"), &mut |_| {}, &AtomicBool::new(false)).unwrap();
    let took = began.elapsed().as_secs_f64();
    let want = right["notes"].as_array().unwrap();
    let (mut same, mut furthest) = (0, 0.0f64);
    for (n, w) in got.notes.iter().zip(want) {
        let v = |i: usize| w[i].as_f64().unwrap();
        let off = (n.start - v(0)).abs().max((n.end - v(1)).abs());
        if n.pitch as f64 == v(2) && n.velocity as f64 == v(3) && off < 0.001 {
            same += 1;
            furthest = furthest.max(off);
        } else {
            println!("different: {n:?} should be {w}");
        }
    }
    println!(
        "{same} of {} notes the same (heard {}), at most {:.4} ms off. {} pedals, should be {}. {} {took:.1} s",
        want.len(),
        got.notes.len(),
        furthest * 1000.0,
        got.pedal.len(),
        right["pedals"].as_array().unwrap().len(),
        got.summary(),
    );
}
