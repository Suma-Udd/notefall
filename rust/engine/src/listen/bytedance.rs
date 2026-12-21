//! ByteDance's "High-resolution Piano Transcription with Pedals by Regressing
//! Onset and Offset Times" (Kong, Li, Song, Wan and Wang, 2021).
//!
//! The post-processing is a port of piano_transcription_inference (MIT
//! licence, Qiuqiang Kong).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ort::session::Session;
use ort::value::Tensor;

use super::{models, Heard, Listener, Progress, Take};
use crate::{Error, Result};

const RATE: usize = 16000;
const FPS: usize = 100;
const SEGMENT: usize = RATE * 10;
const LOWEST: usize = 21;

const ONSET: usize = 0;
const OFFSET: usize = 1;
const FRAME: usize = 2;
const VELOCITY: usize = 3;
const PEDAL_OFFSET: usize = 5;
const PEDAL_FRAME: usize = 6;

/// One output over time: `n` columns (88 keys, or 1 for the pedal).
#[derive(Default, Clone)]
struct Roll {
    n: usize,
    v: Vec<f32>,
}

impl Roll {
    fn frames(&self) -> usize {
        self.v.len() / self.n.max(1)
    }
    fn column(&self, k: usize) -> Vec<f64> {
        self.v.iter().skip(k).step_by(self.n).map(|v| *v as f64).collect()
    }
}

pub struct ByteDance {
    session: Session,
}

impl ByteDance {
    pub fn open(path: &Path) -> Result<ByteDance> {
        Ok(ByteDance { session: models::session(path)? })
    }

    /// Like the original: 10 s windows that overlap by half, and each one keeps
    /// its middle half when they're stitched back together.
    fn run(&mut self, audio: &[f32], progress: &mut dyn FnMut(Progress), cancel: &AtomicBool) -> Result<Vec<Roll>> {
        let say = |e: ort::Error| Error::user(format!("listening stopped unexpectedly ({e})"));
        let mut padded = audio.to_vec();
        padded.resize(audio.len().div_ceil(SEGMENT).max(1) * SEGMENT, 0.0);
        let starts: Vec<usize> = (0..=padded.len() - SEGMENT).step_by(SEGMENT / 2).collect();
        let mut rolls = vec![Roll::default(); 7];
        let frames = audio.len() * FPS / RATE + 1;
        let mut shown = 0;
        for (i, &s) in starts.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let x = Tensor::from_array(([1usize, SEGMENT], padded[s..s + SEGMENT].to_vec())).map_err(say)?;
            let out = self.session.run(ort::inputs!["audio" => x]).map_err(say)?;
            for (k, roll) in rolls.iter_mut().enumerate() {
                let (shape, v) = out[k].try_extract_tensor::<f32>().map_err(say)?;
                let n = shape[shape.len() - 1] as usize;
                // there's one extra frame at the end of every window
                let quarter = (v.len() / n - 1) / 4;
                let from = if i == 0 { 0 } else { quarter };
                let to = match (starts.len(), i + 1 == starts.len()) {
                    (1, _) => v.len() / n,
                    (_, true) => quarter * 4,
                    _ => quarter * 3,
                };
                roll.n = n;
                roll.v.extend(&v[from * n..to * n]);
            }
            let seen = rolls[FRAME].frames();
            progress(Progress { done: (i + 1) as f64 / starts.len() as f64, fresh: sketch(&rolls[FRAME], shown, frames) });
            shown = seen;
        }
        for r in &mut rolls {
            r.v.truncate(frames * r.n);
        }
        Ok(rolls)
    }
}

impl Listener for ByteDance {
    fn rate(&self) -> u32 {
        RATE as u32
    }

    fn listen(&mut self, audio: &[f32], progress: &mut dyn FnMut(Progress), cancel: &AtomicBool) -> Result<Take> {
        let out = self.run(audio, progress, cancel)?;
        let (notes, pedal) = decode(&out);
        let clarity = clarity(&out[ONSET], &notes);
        Ok(Take { notes: key_lengths(notes, &pedal), pedal, clarity, hard_below: 0.855 })
    }
}

/// Roughly which keys sounded from frame `from` on, to show while listening.
fn sketch(frame: &Roll, from: usize, total: usize) -> Vec<(f32, f32, u8)> {
    let at = |i: usize| (i as f32 / total as f32).min(1.0);
    let end = frame.frames().min(total);
    let mut out = vec![];
    for k in 0..frame.n {
        let mut since = None;
        for i in from..=end {
            let on = i < end && frame.v[i * frame.n + k] > 0.3;
            match (on, since) {
                (true, None) => since = Some(i),
                (false, Some(s)) => {
                    out.push((at(s), at(i), (k + LOWEST) as u8));
                    since = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// Peaks of an onset or offset curve: Some(sub-frame shift) where there is one.
fn peaks(v: &[f64], threshold: f64, neighbour: usize) -> Vec<Option<f64>> {
    let mut out = vec![None; v.len()];
    for i in neighbour..v.len().saturating_sub(neighbour) {
        let hill = v[i] > threshold && (0..neighbour).all(|k| v[i - k] >= v[i - k - 1] && v[i + k] >= v[i + k + 1]);
        if hill {
            let (a, b, c) = (v[i - 1], v[i], v[i + 1]);
            out[i] = Some(if a > c { (c - a) / (b - c) / 2.0 } else { (c - a) / (b - a) / 2.0 });
        }
    }
    out
}

fn decode(out: &[Roll]) -> (Vec<Heard>, Vec<(f64, f64)>) {
    let at = |i: usize, shift: f64| (i as f64 + shift) / FPS as f64;
    let mut notes = vec![];
    for k in 0..out[FRAME].n {
        let onset = peaks(&out[ONSET].column(k), 0.4, 2);
        if onset.iter().all(Option::is_none) {
            continue;
        }
        let offset = peaks(&out[OFFSET].column(k), 0.3, 4);
        let velocity = out[VELOCITY].column(k);
        for (b, e, e_shift) in key_notes(&out[FRAME].column(k), &onset, &offset) {
            notes.push(Heard {
                start: at(b, onset[b].unwrap_or(0.0)),
                end: at(e, e_shift),
                pitch: (k + LOWEST) as u8,
                velocity: ((velocity[b] * 128.0) as i32).clamp(1, 127) as u8,
            });
        }
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));

    let offset = peaks(&out[PEDAL_OFFSET].column(0), 0.2, 4);
    let pedal = pedal_spans(&out[PEDAL_FRAME].column(0), &offset);
    (notes, pedal.into_iter().map(|(b, e)| (at(b, 0.0), at(e, offset[e].unwrap_or(0.0)))).collect())
}

/// Notes of one key as (first frame, last frame, shift of the last one).
fn key_notes(frame: &[f64], onset: &[Option<f64>], offset: &[Option<f64>]) -> Vec<(usize, usize, f64)> {
    let mut out = vec![];
    let mut begin: Option<usize> = None;
    let mut faded: Option<usize> = None;
    let mut lifted: Option<usize> = None;
    let last = frame.len() - 1;
    for i in 0..frame.len() {
        if onset[i].is_some() {
            // struck again before it ended
            if let Some(b) = begin {
                out.push((b, i - 1, 0.0));
            }
            (begin, faded, lifted) = (Some(i), None, None);
            continue;
        }
        let Some(b) = begin else { continue };
        if frame[i] <= 0.1 && faded.is_none() {
            faded = Some(i);
        }
        if offset[i].is_some() && lifted.is_none() {
            lifted = Some(i);
        }
        let end = match (faded, lifted) {
            (Some(f), Some(l)) if l - b > f.saturating_sub(l) => Some(l),
            (Some(f), _) => Some(f),
            _ if i - b >= 600 || i == last => Some(i),
            _ => None,
        };
        if let Some(e) = end {
            out.push((b, e, offset[e].unwrap_or(0.0)));
            begin = None;
        }
    }
    out
}

fn pedal_spans(frame: &[f64], offset: &[Option<f64>]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut begin: Option<usize> = None;
    let mut faded: Option<usize> = None;
    for i in 1..frame.len() {
        let Some(b) = begin else {
            if frame[i] >= 0.5 && frame[i] > frame[i - 1] {
                begin = Some(i);
            }
            continue;
        };
        if frame[i] <= 0.5 && faded.is_none() {
            faded = Some(i);
        }
        let end = match faded {
            _ if offset[i].is_some() => Some(i),
            Some(f) if i - f >= 10 => Some(f),
            _ => None,
        };
        if let Some(e) = end {
            out.push((b, e));
            (begin, faded) = (None, None);
        }
    }
    out
}

/// How sure the network was, 0..1 (the mean onset peak). Clean piano sits around
/// 0.87 to 0.89. Echo, noise or other instruments pull it down.
fn clarity(onset: &Roll, notes: &[Heard]) -> f64 {
    if notes.is_empty() {
        return 0.0;
    }
    let peak = |n: &Heard| {
        let i = (n.start * FPS as f64).round() as usize;
        let k = n.pitch as usize - LOWEST;
        (i.saturating_sub(2)..(i + 3).min(onset.frames())).map(|f| onset.v[f * onset.n + k] as f64).fold(0.0, f64::max)
    };
    notes.iter().map(peak).sum::<f64>() / notes.len() as f64
}

/// Cut pedalled notes back to about how long the key itself was held.
///
/// This network was trained on notes stretched to where the pedal lifts, so
/// with the pedal down every note comes out as long as it rings, 3 to 4 times
/// too long. The next best clue is that a hand lets go when it plays its next
/// note, so a note ends at the next onset within an octave. Notes struck
/// together count as one chord, and notes without pedal keep their length.
fn key_lengths(mut notes: Vec<Heard>, pedal: &[(f64, f64)]) -> Vec<Heard> {
    const REACH: i32 = 12;
    const SHORTEST: f64 = 0.08;
    const CHORD: f64 = 0.04;
    let struck: Vec<(f64, i32)> = notes.iter().map(|n| (n.start, n.pitch as i32)).collect();
    for n in &mut notes {
        if pedal.iter().any(|&(d, u)| d - 0.05 <= n.end && n.end <= u + 0.15 && d < n.end) {
            let from = struck.partition_point(|s| s.0 <= n.start + CHORD);
            let next = struck[from..]
                .iter()
                .take_while(|s| s.0 < n.end)
                .find(|s| (s.1 - n.pitch as i32).abs() <= REACH);
            if let Some(s) = next {
                n.end = n.end.min(s.0.max(n.start + SHORTEST));
            }
        }
    }
    notes
}
