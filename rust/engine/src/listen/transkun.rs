//! Transkun, "Scoring Intervals using Non-Hierarchical Transformer for
//! Automatic Piano Transcription" (Yujia Yan and Zhiyao Duan, ISMIR 2024, MIT
//! licence).
//!
//! Instead of guessing frame by frame it scores whole notes, every possible
//! start with every possible end, and picks the best set of them. This is a
//! port of `scripts/models/transkun/reference.py`, which has the steps in
//! words next to it, and it has to find the same notes.

use std::io::{Read, Seek};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ort::session::Session;
use ort::value::Tensor;
use rayon::prelude::*;
use rustfft::{num_complex::Complex, FftPlanner};
use serde::Deserialize;

use super::{models, Heard, Progress, Take};
use crate::{Error, Result};

/// The sample rate it wants.
pub const RATE: u32 = 44100;
const HOP: usize = 1024;
const WINDOW: usize = 4096;
const BINS: usize = WINDOW / 2 + 1;
/// one 16 s segment
const FRAMES: usize = 691;
const SEGMENT: usize = 16 * RATE as usize;
/// frames from one segment to the next, so they overlap by about 4 s
const STEP: usize = 517;
/// silence put in front, so the start gets an overlap too
const LEAD: usize = 4 * RATE as usize;
/// numbers that describe one key at one moment
const WIDTH: usize = 256;
/// what the network calls the sustain pedal
const PEDAL: i32 = -64;
/// under this the notes get unreliable
const HARD_BELOW: f32 = 2.8;

#[derive(Deserialize)]
struct Info {
    pitches: Vec<i32>,
    center: Vec<f64>,
    width: Vec<f64>,
}

pub struct Transkun {
    listen: Session,
    touch: Session,
    info: Info,
    windows: Vec<Vec<f32>>,
}

/// A note while it's being put together, in seconds.
#[derive(Debug, Clone, Copy)]
struct Event {
    start: f64,
    end: f64,
    velocity: u8,
    /// false when a segment's edge cut that side off
    has_start: bool,
    has_end: bool,
    score: f32,
}

/// A picked note: first frame, last frame, score.
type Span = (usize, usize, f32);

fn say(e: ort::Error) -> Error {
    Error::user(format!("listening stopped unexpectedly ({e})"))
}

impl Transkun {
    /// Open the zip both networks are in.
    pub fn open(path: &Path) -> Result<Transkun> {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?).map_err(broken)?;
        let info: Info = serde_json::from_slice(&unpack(&mut zip, "info.json")?).map_err(broken)?;
        let listen = models::session(&unpack(&mut zip, "listen.onnx")?)?;
        let touch = models::session(&unpack(&mut zip, "touch.onnx")?)?;
        let windows = windows(&info);
        Ok(Transkun { listen, touch, info, windows })
    }

    /// Write down what's played in `audio`, mono at [`RATE`].
    pub fn listen(&mut self, audio: &[f32], progress: &mut dyn FnMut(Progress), cancel: &AtomicBool) -> Result<Take> {
        let mut padded = vec![0.0; LEAD];
        padded.extend_from_slice(audio);
        let length = audio.len().max(1) as f64 / RATE as f64;
        let rows = self.info.pitches.len();
        let mut events: Vec<Vec<Event>> = vec![vec![]; rows];
        let mut first = vec![LEAD / HOP; rows];
        let starts: Vec<usize> = (0..padded.len()).step_by(STEP * HOP).collect();
        for (i, &s) in starts.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let segment = &padded[s..(s + SEGMENT).min(padded.len())];
            let silent = segment.iter().all(|v| *v == 0.0);
            let (found, last) =
                if silent { (vec![vec![]; rows], vec![0; rows]) } else { self.segment(segment, &first)? };
            first = last.iter().map(|l| l.saturating_sub(STEP)).collect();
            let mut fresh = vec![];
            for ((row, new), pitch) in events.iter_mut().zip(found).zip(&self.info.pitches) {
                for mut n in new {
                    let seconds = |frame: f64| (frame * HOP as f64 + s as f64 - LEAD as f64) / RATE as f64;
                    n.start = seconds(n.start).max(0.0);
                    n.end = seconds(n.end).max(n.start);
                    if *pitch > 0 {
                        let at = |t: f64| (t / length).min(1.0) as f32;
                        fresh.push((at(n.start), at(n.end), *pitch as u8));
                    }
                    join(row, n);
                }
            }
            progress(Progress { done: (i + 1) as f64 / starts.len() as f64, fresh });
        }
        Ok(finish(events, &self.info.pitches))
    }

    /// The notes of one segment for each key, with times in frames, and the
    /// frame where each key's last note ended.
    fn segment(&mut self, audio: &[f32], first: &[usize]) -> Result<(Vec<Vec<Event>>, Vec<usize>)> {
        let power = power_spectra(audio, &self.windows);
        let power = Tensor::from_array(([FRAMES, self.windows.len(), BINS], power)).map_err(say)?;
        let out = self.listen.run(ort::inputs!["power" => power]).map_err(say)?;
        let get = |name: &str| out[name].try_extract_tensor::<f32>().map(|t| t.1).map_err(say);
        let (ctx, q, k, diag) = (get("ctx")?, get("q")?, get("k")?, get("diag")?);
        let row = FRAMES * WIDTH;
        let found: Vec<Vec<Span>> = first
            .par_iter()
            .enumerate()
            .map(|(i, f)| {
                let part = i * row..(i + 1) * row;
                best_intervals(&q[part.clone()], &k[part], &diag[i * FRAMES..(i + 1) * FRAMES], *f)
            })
            .collect();

        let count: usize = found.iter().map(Vec::len).sum();
        if count == 0 {
            return Ok((vec![vec![]; found.len()], vec![0; found.len()]));
        }
        let (mut start, mut end) = (Vec::with_capacity(count * WIDTH), Vec::with_capacity(count * WIDTH));
        for (i, spans) in found.iter().enumerate() {
            for (b, e, _) in spans {
                let at = |frame: usize| (i * FRAMES + frame) * WIDTH;
                start.extend_from_slice(&ctx[at(*b)..at(*b) + WIDTH]);
                end.extend_from_slice(&ctx[at(*e)..at(*e) + WIDTH]);
            }
        }
        let start = Tensor::from_array(([count, WIDTH], start)).map_err(say)?;
        let end = Tensor::from_array(([count, WIDTH], end)).map_err(say)?;
        let out = self.touch.run(ort::inputs!["start" => start, "end" => end]).map_err(say)?;
        let velocity = out["velocity"].try_extract_tensor::<f32>().map_err(say)?.1;
        let refine = out["refine"].try_extract_tensor::<f32>().map_err(say)?.1;
        let mut touches = velocity.chunks_exact(128).zip(refine.chunks_exact(4));

        let (mut notes, mut last) = (vec![], vec![]);
        for spans in found {
            let (mut mine, mut prev, mut settled) = (vec![], 0.0f64, 0);
            for (b, e, score) in spans {
                let (velocity, refine) = touches.next().ok_or_else(|| broken("notes without a touch"))?;
                let start = (b as f64 + shift(refine[0])).max(prev);
                let end = (e as f64 + shift(refine[1])).max(start + 1e-6);
                prev = end;
                let has_end = e < SEGMENT / HOP || refine[3] > 0.0;
                if has_end {
                    settled = e;
                }
                let has_start = b > 0 || refine[2] > 0.0;
                mine.push(Event { start, end, velocity: loudest(velocity), has_start, has_end, score });
            }
            notes.push(mine);
            last.push(settled);
        }
        Ok((notes, last))
    }
}

fn broken(e: impl std::fmt::Display) -> Error {
    Error::user(format!("the piano listener is damaged ({e})"))
}

fn unpack<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<Vec<u8>> {
    let mut out = vec![];
    zip.by_name(name).map_err(broken)?.read_to_end(&mut out)?;
    Ok(out)
}

/// The six windows each frame is looked at through: a Hann window and five
/// Gaussian ones whose place and width the network learned.
fn windows(info: &Info) -> Vec<Vec<f32>> {
    let n = WINDOW as f64;
    let hann = (0..WINDOW).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos()) as f32).collect();
    let gauss = info.center.iter().zip(&info.width).map(|(c, w)| {
        (0..WINDOW).map(|i| (-0.5 * ((i as f64 - n * c) / (w * n / 2.0)).powi(2)).exp() as f32).collect()
    });
    std::iter::once(hann).chain(gauss).collect()
}

/// One segment of audio to frames x windows x bins, evened out in loudness.
fn power_spectra(segment: &[f32], windows: &[Vec<f32>]) -> Vec<f32> {
    let mut x = vec![0.0f32; (FRAMES - 1) * HOP + WINDOW];
    x[WINDOW / 2..WINDOW / 2 + segment.len()].copy_from_slice(segment);
    // over all frame values, so samples in more than one frame count more than once
    let all = || (0..FRAMES).flat_map(|f| &x[f * HOP..f * HOP + WINDOW]).map(|v| *v as f64);
    let count = (FRAMES * WINDOW) as f64;
    let mean = all().sum::<f64>() / count;
    let std = (all().map(|v| (v - mean).powi(2)).sum::<f64>() / (count - 1.0)).sqrt() + 1e-8;
    for v in &mut x {
        *v = ((*v as f64 - mean) / std) as f32;
    }

    let fft = FftPlanner::<f32>::new().plan_fft_forward(WINDOW);
    let mut out = vec![0.0; FRAMES * windows.len() * BINS];
    out.par_chunks_mut(windows.len() * BINS).enumerate().for_each(|(f, out)| {
        let frame = &x[f * HOP..f * HOP + WINDOW];
        let mut buf = vec![Complex::default(); WINDOW];
        for (window, out) in windows.iter().zip(out.chunks_mut(BINS)) {
            for (b, (a, w)) in buf.iter_mut().zip(frame.iter().zip(window)) {
                *b = Complex::new(a * w, 0.0);
            }
            fft.process(&mut buf);
            for (o, c) in out.iter_mut().zip(&buf) {
                *o = c.norm_sqr() / WINDOW as f32;
            }
        }
    });
    out
}

/// Added up in lanes, so the compiler can do eight at a time.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; 8];
    for (a, b) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
        for ((l, a), b) in lanes.iter_mut().zip(a).zip(b) {
            *l += a * b;
        }
    }
    lanes.iter().sum()
}

/// The best set of notes for one key.
///
/// A note from frame b to frame e scores q[e] . k[b] * (e - b), a note inside
/// a single frame scores diag. Notes can't overlap, but one may start on the
/// frame where the last one ended. Working from the end backwards, the best
/// total from each frame on is either the best from the next frame, or a note
/// starting here plus the best from where it ends. `first` is where to start
/// reading, because the segment before already settled what came earlier.
fn best_intervals(q: &[f32], k: &[f32], diag: &[f32], first: usize) -> Vec<Span> {
    let n = diag.len();
    let one: Vec<f32> = diag.iter().map(|d| d.max(0.0)).collect();
    let mut best = vec![0.0f32; n];
    best[n - 1] = one[n - 1];
    let mut jump: Vec<Option<(usize, f32)>> = vec![None; n];
    for b in (0..n - 1).rev() {
        let from = &k[b * WIDTH..(b + 1) * WIDTH];
        let (mut top, mut pick) = (f32::NEG_INFINITY, (0, 0.0));
        for e in b + 1..n {
            let score = dot(from, &q[e * WIDTH..(e + 1) * WIDTH]) * (e - b) as f32;
            if best[e] + score > top {
                top = best[e] + score;
                pick = (e, score);
            }
        }
        best[b] = best[b + 1].max(top) + one[b];
        if top > best[b + 1] {
            jump[b] = Some(pick);
        }
    }

    let mut out = vec![];
    let mut b = first;
    while b < n {
        if one[b] > 0.0 {
            out.push((b, b, one[b]));
        }
        match jump[b] {
            None => b += 1,
            Some((e, score)) => {
                out.push((b, e, score));
                b = e;
            }
        }
    }
    out
}

/// How far the real start or end is from the middle of its frame, in frames.
/// The network says it as a continuous Bernoulli distribution, this takes the mean.
fn shift(logit: f32) -> f64 {
    let x = logit as f64;
    let mean = if x.abs() < 1e-2 { 0.5 + x / 12.0 } else { 1.0 / (1.0 - (-x).exp()) - 1.0 / x };
    ((mean - 0.5) / 0.99).clamp(-0.5, 0.5)
}

fn loudest(velocity: &[f32]) -> u8 {
    let top = (0..velocity.len()).rev().max_by(|a, b| velocity[*a].total_cmp(&velocity[*b]));
    top.unwrap_or(0).clamp(1, 127) as u8
}

/// Add a note to its key, putting it together with the one before when the
/// last segment heard it too.
fn join(row: &mut Vec<Event>, n: Event) {
    match row.last_mut() {
        Some(last) if n.start < last.end => {
            if n.has_start {
                *last = n;
            } else {
                // the rest of a note that was cut
                last.has_end = n.has_end;
                last.end = last.end.max(n.end);
            }
        }
        _ if n.has_start => row.push(n),
        _ => {}
    }
}

fn finish(events: Vec<Vec<Event>>, pitches: &[i32]) -> Take {
    let mut take = Take::default();
    let mut scores = vec![];
    for (mut row, &pitch) in events.into_iter().zip(pitches) {
        if let Some(last) = row.last_mut() {
            last.has_end = true;
        }
        row.retain(|n| n.has_end);
        for i in 1..row.len() {
            row[i - 1].end = row[i - 1].end.min(row[i].start);
        }
        for n in row.iter().filter(|n| n.end > n.start) {
            if pitch > 0 {
                take.notes.push(Heard { start: n.start, end: n.end, pitch: pitch as u8, velocity: n.velocity });
                scores.push(n.score);
            } else if pitch == PEDAL {
                take.pedal.push((n.start, n.end));
            }
        }
    }
    take.notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    scores.sort_by(f32::total_cmp);
    take.hard_to_hear = scores.get(scores.len() / 2).is_some_and(|m| *m < HARD_BELOW);
    take
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_notes_that_score_best_together() {
        // only the first number is used, so q[e] * k[b] is the score of b..e per frame
        let n = 6;
        let (mut q, mut k) = (vec![0.0; n * WIDTH], vec![-1.0; n * WIDTH]);
        for i in 0..n {
            k[i * WIDTH..(i + 1) * WIDTH].fill(0.0);
            k[i * WIDTH] = if i == 1 || i == 3 { 1.0 } else { -1.0 };
            q[i * WIDTH] = if i == 3 || i == 5 { 2.0 } else { 0.1 };
        }
        let mut diag = vec![-1.0; n];
        diag[0] = 0.5;
        // one long note 1..5 would score 8, the same as 1..3 and 3..5 together
        k[WIDTH] = 1.5;
        assert_eq!(best_intervals(&q, &k, &diag, 0), [(0, 0, 0.5), (1, 5, 12.0)]);
        q[5 * WIDTH] = 1.0;
        assert_eq!(best_intervals(&q, &k, &diag, 0), [(0, 0, 0.5), (1, 3, 6.0), (3, 5, 2.0)]);
        assert_eq!(best_intervals(&q, &k, &diag, 2), [(3, 5, 2.0)]);
    }

    #[test]
    fn joins_a_note_that_two_segments_heard() {
        let n = |start, end, has_start, has_end| Event { start, end, velocity: 60, has_start, has_end, score: 5.0 };
        let mut row = vec![];
        join(&mut row, n(0.0, 1.0, false, true));
        assert!(row.is_empty());
        join(&mut row, n(1.0, 2.0, true, false));
        join(&mut row, n(1.5, 3.0, false, true));
        assert_eq!((row.len(), row[0].start, row[0].end, row[0].has_end), (1, 1.0, 3.0, true));
        join(&mut row, n(2.5, 4.0, true, true));
        assert_eq!((row.len(), row[0].start, row[0].end), (1, 2.5, 4.0));
    }
}
