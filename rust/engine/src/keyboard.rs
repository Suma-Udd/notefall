//! Keyboard geometry and hand assignment.
//!
//! Everything that positions a key or a note block comes from one mapping,
//! `Keys::get(pitch)`. Keys and blocks both read it, so alignment can't drift.

use crate::midi::Instrument;
use crate::notes::Note;

pub const A0: u8 = 21;
pub const C8: u8 = 108;
pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

/// Real pianos don't centre black keys on the gap. C# and F# sit a bit left,
/// D# and A# a bit right. Fractions of the black key width.
fn black_offset(pitch: u8) -> f64 {
    match pitch % 12 {
        1 => -0.12,
        3 => 0.12,
        6 => -0.15,
        10 => 0.15,
        _ => 0.0,
    }
}

pub fn note_label(pitch: u8) -> &'static str {
    NOTE_NAMES[(pitch % 12) as usize]
}

/// 'C4' -> 60, 'F#3' -> 54, 'Bb2' -> 46, '60' -> 60.
pub fn parse_note(text: &str) -> Option<i32> {
    let s = text.trim();
    if let Ok(n) = s.parse::<i32>() {
        return Some(n);
    }
    let mut chars = s.chars();
    let base = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (shift, rest) = match rest.as_bytes().first() {
        Some(b'#') => (1, &rest[1..]),
        Some(b'b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    Some(base + shift + (rest.parse::<i32>().ok()? + 1) * 12)
}

fn count_white(lo: u8, hi: u8) -> usize {
    (lo..=hi).filter(|&p| !is_black(p)).count()
}

/// Crop the drawn keyboard to the pitches actually played, plus a small margin.
///
/// An 88 key board across 1080 px gives 20 px white keys, unreadable on a
/// phone. Both ends snap outwards to a white key, and very narrow songs are
/// widened to `min_white` white keys so three notes don't get keys the size of
/// a door.
pub fn snap_range(lowest: u8, highest: u8, min_white: usize) -> (u8, u8) {
    const PAD: u8 = 2;
    let mut low = lowest.saturating_sub(PAD).max(A0);
    let mut high = highest.saturating_add(PAD).min(C8);
    while count_white(low, high) < min_white && (low > A0 || high < C8) {
        if low > A0 {
            low -= 1;
        }
        if high < C8 && count_white(low, high) < min_white {
            high += 1;
        }
    }
    while low > A0 && is_black(low) {
        low -= 1;
    }
    while high < C8 && is_black(high) {
        high += 1;
    }
    (low, high)
}

#[derive(Debug, Clone, Copy)]
pub struct Key {
    pub pitch: u8,
    pub x0: f64,
    pub x1: f64,
    pub black: bool,
}

impl Key {
    pub fn centre(&self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }
}

#[derive(Debug, Clone)]
pub struct Keys {
    by_pitch: Vec<Option<Key>>,
    /// width of a white key in px
    pub ww: f64,
    pub whites: Vec<Key>,
    pub blacks: Vec<Key>,
}

impl Keys {
    pub fn build(x0: f64, x1: f64, lo: u8, hi: u8) -> Keys {
        let pitches: Vec<u8> = (lo..=hi).filter(|&p| !is_black(p)).collect();
        let ww = (x1 - x0) / pitches.len() as f64;
        let bw = ww * 0.6;
        let mut by_pitch = vec![None; 128];
        let (mut whites, mut blacks) = (vec![], vec![]);
        for (i, &pitch) in pitches.iter().enumerate() {
            let left = x0 + i as f64 * ww;
            whites.push(Key { pitch, x0: left, x1: x0 + (i + 1) as f64 * ww, black: false });
            let b = pitch + 1;
            if is_black(b) && b <= hi && i + 1 < pitches.len() {
                let cx = x0 + (i + 1) as f64 * ww + black_offset(b) * bw;
                blacks.push(Key { pitch: b, x0: cx - bw / 2.0, x1: cx + bw / 2.0, black: true });
            }
        }
        for k in whites.iter().chain(&blacks) {
            by_pitch[k.pitch as usize] = Some(*k);
        }
        Keys { by_pitch, ww, whites, blacks }
    }

    /// The key for a pitch inside the drawn range.
    pub fn get(&self, pitch: u8) -> Key {
        self.by_pitch[pitch as usize].expect("pitch is inside the drawn keyboard")
    }
}

const LEFT_NAMES: [&str; 8] = ["left", "lh", "l.h", "bass", "links", "gauche", "sinistra", "izquierda"];
const RIGHT_NAMES: [&str; 9] =
    ["right", "rh", "r.h", "treble", "melody", "rechts", "droite", "destra", "derecha"];

fn named_hand(name: &str) -> Option<bool> {
    let n = name.trim().to_lowercase();
    let says = |words: &[&str]| {
        words.iter().any(|w| n == *w || n.starts_with(&format!("{w} ")) || n.contains(&format!(" {w}")))
    };
    if says(&LEFT_NAMES) {
        Some(false)
    } else if says(&RIGHT_NAMES) {
        Some(true)
    } else {
        None
    }
}

/// For each instrument, whether it's the right hand, or None if the file doesn't tell.
///
/// Track names win when they say "left"/"right"/"bass"/"treble". Otherwise two
/// tracks is the normal piano MIDI and the higher one is the right hand.
pub fn split_by_instrument(instruments: &[Instrument]) -> Option<Vec<Option<bool>>> {
    let real: Vec<usize> =
        (0..instruments.len()).filter(|&i| !instruments[i].is_drum && !instruments[i].notes.is_empty()).collect();
    let mut out = vec![None; instruments.len()];
    let named: Vec<Option<bool>> = real.iter().map(|&i| named_hand(&instruments[i].name)).collect();
    if named.contains(&Some(true)) && named.contains(&Some(false)) && !named.contains(&None) {
        for (&i, h) in real.iter().zip(named) {
            out[i] = h;
        }
        return Some(out);
    }
    if real.len() != 2 {
        return None;
    }
    let mean = |i: usize| {
        let n = &instruments[i].notes;
        n.iter().map(|x| x.pitch as f64).sum::<f64>() / n.len() as f64
    };
    let second_higher = mean(real[1]) >= mean(real[0]);
    out[real[0]] = Some(!second_higher);
    out[real[1]] = Some(second_higher);
    Some(out)
}

/// Which hand plays each note, for music that doesn't say: true for the right hand.
///
/// `notes` are sorted by start. The split point moves with the music: at every
/// chord it wants to sit in the gap between what the two hands just played, it
/// is pushed away from a place that would make one hand stretch more than an
/// octave or so, and it doesn't like to jump. The best path through the whole
/// piece is found in one pass (Viterbi), which gets about 92% of notes right on
/// 311 classical pieces with the hands written out.
pub fn hand_split(notes: &[Note]) -> Vec<bool> {
    const CHORD: f64 = 0.04;
    const REACH: f64 = 11.0;
    const WINDOW: f64 = 1.0;
    const NEAR: f64 = 0.4;
    const FIRST: usize = 28;
    const CUTS: usize = 97 - FIRST; // the right hand is every pitch >= cut
    if notes.is_empty() {
        return vec![];
    }
    let mut group = Vec::with_capacity(notes.len());
    let mut times = vec![notes[0].start];
    for n in notes {
        if n.start - times.last().unwrap() > CHORD {
            times.push(n.start);
        }
        group.push(times.len() - 1);
    }
    let at = |t: f64| notes.partition_point(|n| n.start < t);

    let mut back: Vec<[u8; CUTS]> = Vec::with_capacity(times.len());
    let mut acc = [0.0f64; CUTS];
    for (k, &t) in times.iter().enumerate() {
        let mut cost = [0.0f64; CUTS];
        // stay out of the notes around this moment
        let mut hist = [0.0f64; 128];
        let mut total = 0.0;
        for n in &notes[at(t - WINDOW)..at(t + WINDOW)] {
            let w = 1.0 - (n.start - t).abs() / WINDOW;
            hist[n.pitch as usize] += w;
            total += w;
        }
        let mut q: Vec<f64> = notes[at(t - NEAR)..at(t + NEAR)].iter().map(|n| n.pitch as f64).collect();
        q.sort_by(f64::total_cmp);
        for (c, slot) in cost.iter_mut().enumerate() {
            let cut = (FIRST + c) as f64;
            *slot = 0.002 * (cut - 60.0).powi(2); // all else equal, near middle C
            let near: f64 = hist
                .iter()
                .enumerate()
                .filter(|(_, h)| **h > 0.0)
                .map(|(p, h)| h * (-(p as f64 - cut + 0.5).abs() / 2.0).exp())
                .sum();
            *slot += 2.0 * near / total.max(1.0);
            if q.len() > 1 {
                let i = q.partition_point(|&p| p < cut);
                let right = if i < q.len() { q[q.len() - 1] - q[i] } else { 0.0 };
                let left = if i > 0 { q[i - 1] - q[0] } else { 0.0 };
                *slot += 1.2 * ((right - REACH).max(0.0) + (left - REACH).max(0.0));
            }
        }
        if k == 0 {
            acc = cost;
            back.push([0; CUTS]);
            continue;
        }
        let slow = 1.0 + 2.0 * (t - times[k - 1]);
        let mut from = [0u8; CUTS];
        let mut next = [0.0f64; CUTS];
        for c in 0..CUTS {
            let mut best = f64::INFINITY;
            for (p, a) in acc.iter().enumerate() {
                let v = a + (c as f64 - p as f64).abs() / slow;
                if v < best {
                    best = v;
                    from[c] = p as u8;
                }
            }
            next[c] = best + cost[c];
        }
        back.push(from);
        acc = next;
    }
    let mut path = vec![0usize; times.len()];
    let mut c = (0..CUTS).fold(0, |b, i| if acc[i] < acc[b] { i } else { b });
    for k in (0..times.len()).rev() {
        path[k] = c;
        c = back[k][c] as usize;
    }
    notes.iter().zip(&group).map(|(n, &g)| n.pitch as usize >= FIRST + path[g]).collect()
}

/// (down, up) times the sustain pedal (CC 64) is held, merged across tracks.
pub fn pedal_intervals(instruments: &[Instrument]) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = vec![];
    for ins in instruments.iter().filter(|i| !i.is_drum) {
        let mut cc: Vec<_> = ins.controls.iter().filter(|c| c.number == 64).collect();
        cc.sort_by(|a, b| a.time.total_cmp(&b.time));
        let mut down = None;
        for c in cc {
            match (c.value >= 64, down) {
                (true, None) => down = Some(c.time),
                (false, Some(d)) => {
                    spans.push((d, c.time));
                    down = None;
                }
                _ => {}
            }
        }
        if let Some(d) = down {
            let end = ins.notes.iter().map(|n| n.end).fold(f64::NEG_INFINITY, f64::max);
            spans.push((d, (if end.is_finite() { end } else { d } + 0.5).max(d)));
        }
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = vec![];
    for (s, e) in spans {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    merged
}

/// When a note actually stops sounding: at key release, or later if the pedal is down.
pub fn sustained_end(end: f64, pedal: &[(f64, f64)]) -> f64 {
    let i = pedal.partition_point(|p| p.0 <= end);
    match i.checked_sub(1).map(|i| pedal[i]) {
        Some((_, up)) if end < up => up,
        _ => end,
    }
}
