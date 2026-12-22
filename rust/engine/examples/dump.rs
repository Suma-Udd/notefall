//! Print what the engine worked out for a MIDI, to compare against another version.
use notefall_engine::{chords, hands, keyboard, midi, notes};

fn main() {
    let path = std::env::args().nth(1).expect("a MIDI file");
    let song = midi::Song::open(path).unwrap();
    let mut out = serde_json::Map::new();
    let list = |n: &[notes::Note]| n.iter().map(|n| (n.start, n.end, n.pitch, n.velocity, n.right)).collect::<Vec<_>>();
    let ns = notes::collect(&song, None, notes::Sustain::Keys);
    out.insert("notes".into(), serde_json::json!(list(&ns)));
    out.insert("ring".into(), serde_json::json!(list(&notes::collect(&song, None, notes::Sustain::Pedal))));
    out.insert("split".into(), serde_json::json!(keyboard::hand_split(&ns)));
    out.insert("pedal".into(), serde_json::json!(keyboard::pedal_intervals(&song.instruments)));
    out.insert("bars".into(), serde_json::json!(song.downbeats()));
    out.insert("chords".into(), serde_json::json!(chords::timeline(&ns)));
    let (lo, hi) = keyboard::snap_range(
        ns.iter().map(|n| n.pitch).min().unwrap(), ns.iter().map(|n| n.pitch).max().unwrap(), 15);
    let keys = keyboard::Keys::build(12.0, 1068.0, lo, hi);
    out.insert("range".into(), serde_json::json!([lo, hi]));
    let end = ns.iter().map(|n| n.end).fold(0.0, f64::max).min(60.0);
    let mut plan = vec![];
    for right in [false, true] {
        let Some(p) = hands::HandPlan::new(&ns, &keys, right, keys.ww * 2.4, 1080.0 - keys.ww * 2.4) else { continue };
        let mut t = 0.0;
        while t < end {
            let (x, lift) = p.centre(t);
            plan.push(x);
            plan.push(lift);
            for f in 0..5 {
                let g = p.finger(f, t, x + p.dir() * hands::REST_U[f] * keys.ww);
                plan.extend([g.x, g.press, g.black]);
            }
            t += 0.05;
        }
    }
    out.insert("hands".into(), serde_json::json!(plan));
    println!("{}", serde_json::Value::Object(out));
}
