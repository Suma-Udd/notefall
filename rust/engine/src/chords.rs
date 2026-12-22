//! Chord names from the notes, for the chord label in the drawn looks.
//!
//! It looks at what is sounding around each new note, scores the common chord
//! shapes against it and keeps a name only once it lasts long enough to read.

use crate::keyboard::NOTE_NAMES;
use crate::notes::Note;

/// suffix, semitones from the root. Simple shapes first so they win ties.
const SHAPES: [(&str, &[usize]); 13] = [
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
    ("sus4", &[0, 5, 7]),
    ("sus2", &[0, 2, 7]),
    ("dim", &[0, 3, 6]),
    ("aug", &[0, 4, 8]),
    ("6", &[0, 4, 7, 9]),
    ("m6", &[0, 3, 7, 9]),
    ("m7b5", &[0, 3, 6, 10]),
    ("dim7", &[0, 3, 6, 9]),
];

const BEHIND: f64 = 0.3;
const AHEAD: f64 = 0.6;
const MIN_HOLD: f64 = 1.0;
const CLUSTER: f64 = 0.05;

/// Best chord name for the weight of each pitch class, or None if it isn't a chord.
fn name(weights: &[f64; 12], bass: Option<usize>) -> Option<String> {
    if weights.iter().filter(|w| **w > 0.0).count() < 3 {
        return None;
    }
    let total: f64 = weights.iter().sum();
    let mut best = None;
    let mut best_score = 0.0;
    for root in (0..12).filter(|&r| weights[r] > 0.0) {
        for (k, (suffix, shape)) in SHAPES.iter().enumerate() {
            // every tone has to be there, except the fifth which is often left out
            if shape.iter().any(|&i| i != 7 && weights[(root + i) % 12] <= 0.0) {
                continue;
            }
            let inside: f64 = shape.iter().map(|i| weights[(root + i) % 12]).sum();
            let mut score = (inside - 1.5 * (total - inside)) / total - 0.02 * k as f64 - 0.03 * shape.len() as f64;
            if bass == Some(root) {
                score += 0.12;
            }
            if score > best_score {
                best = Some(format!("{}{}", NOTE_NAMES[root], suffix));
                best_score = score;
            }
        }
    }
    best
}

/// (time, name) for each chord change. `notes` are sorted by start.
pub fn timeline(notes: &[Note]) -> Vec<(f64, String)> {
    let mut onsets: Vec<f64> = vec![];
    for n in notes {
        if onsets.last().map_or(true, |t| n.start - t > CLUSTER) {
            onsets.push(n.start);
        }
    }
    let mut runs: Vec<(f64, String)> = vec![];
    let mut first = 0;
    for &t in &onsets {
        let (a, b) = (t - BEHIND, t + AHEAD);
        while first < notes.len() && notes[first].end < a - 30.0 {
            first += 1;
        }
        let mut weights = [0.0; 12];
        let mut low: Option<u8> = None;
        for n in notes[first..].iter().take_while(|n| n.start <= b) {
            let mut overlap = n.end.min(b) - n.start.max(a);
            if overlap <= 0.0 {
                continue;
            }
            // notes from before only count if they keep ringing, and for less than fresh ones
            if n.start < a {
                if n.end <= t + 0.05 {
                    continue;
                }
                overlap *= 0.4;
            }
            weights[(n.pitch % 12) as usize] += overlap;
            low = Some(low.map_or(n.pitch, |l| l.min(n.pitch)));
        }
        // glue runs of the same name together, a missing name keeps the last one
        if let Some(label) = name(&weights, low.map(|l| (l % 12) as usize)) {
            if runs.last().map_or(true, |r| r.1 != label) {
                runs.push((t, label));
            }
        }
    }
    // names that flash past are hard to read: fold the shortest away until none are left
    let end = notes.iter().map(|n| n.end).fold(0.0, f64::max);
    while runs.len() > 1 {
        let len = |k: usize| runs.get(k + 1).map_or(end, |r| r.0) - runs[k].0;
        let k = (0..runs.len()).fold(0, |b, k| if len(k) < len(b) { k } else { b });
        if len(k) >= MIN_HOLD {
            break;
        }
        if k == 0 {
            runs[1].0 = runs[0].0;
        }
        runs.remove(k);
        if k > 0 && k < runs.len() && runs[k - 1].1 == runs[k].1 {
            runs.remove(k);
        }
    }
    runs
}

/// Index of the chord sounding at `t`, if one has started.
pub fn at(line: &[(f64, String)], t: f64) -> Option<usize> {
    line.partition_point(|c| c.0 <= t).checked_sub(1)
}
