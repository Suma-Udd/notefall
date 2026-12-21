//! Recordings to notes.
//!
//! The network itself is in [`transkun`]. Around it: getting the sound out of
//! the file, correcting the tuning, and taking off the end jingle.

pub mod models;
mod transkun;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use rustfft::{num_complex::Complex, FftPlanner};

use crate::keyboard;
use crate::media;
use crate::midi::{self, MidiNote, OutTrack};
use crate::notes::Note;
use crate::{Error, Result};
use transkun::Transkun;

/// The tuning and jingle checks were made for this sample rate.
const EAR: u32 = 16000;

/// A note as it was heard, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub velocity: u8,
}

/// Everything a network heard.
#[derive(Debug, Clone, Default)]
pub struct Take {
    pub notes: Vec<Heard>,
    /// (down, up) times of the sustain pedal
    pub pedal: Vec<(f64, f64)>,
    /// it wasn't sure of many notes, so more of them than usual can be wrong
    pub hard_to_hear: bool,
}

/// How far the listening is, and what it just heard.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// 0..1
    pub done: f64,
    /// (start, end, pitch), where 0..1 is the whole recording. Rough, just to look at.
    pub fresh: Vec<(f32, f32, u8)>,
}

/// The notes of a recording and how the listening went.
#[derive(Debug, Clone, Default)]
pub struct Transcript {
    pub notes: Vec<Heard>,
    pub pedal: Vec<(f64, f64)>,
    /// cents the piano was off, 0 if it was fine
    pub tuning: f64,
    /// where the music ends when an app's jingle was cut off, in seconds of the recording
    pub music_end: Option<f64>,
    pub hard_to_hear: bool,
}

/// Listen to a recording. `status` gets a line when something new starts.
pub fn transcribe(
    path: &Path,
    status: &mut dyn FnMut(&str),
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<Transcript> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !media::probe(path)?.has_audio {
        return Err(Error::user(format!("{name} doesn't look like a MIDI file or a recording with sound in it")));
    }
    let model = match models::installed() {
        Some(m) => m,
        None => {
            status("Getting the piano listener ready, only this first time");
            models::download(&mut |done| progress(Progress { done, fresh: vec![] }), cancel)?
        }
    };
    status("Listening");
    let mut ear = media::load_audio(path, EAR)?;
    let (cents, sure) = tuning_cents(&ear, EAR);
    let mut out = Transcript::default();
    let mut stretch = 1.0;
    // the network copes with a piano that's a little off, so those are left as they are
    if sure > 0.25 && cents.abs() > 15.0 {
        // read it again a touch slower or faster, which moves the pitch onto 440
        stretch = 2f64.powf(cents / 1200.0);
        ear = media::load_audio(path, (EAR as f64 * stretch).round() as u32)?;
        out.tuning = cents;
    }
    let audio = media::load_audio(path, (transkun::RATE as f64 * stretch).round() as u32)?;
    let take = Transkun::open(&model)?.listen(&audio, progress, cancel)?;
    let (mut notes, mut pedal) = (take.notes, take.pedal);
    out.hard_to_hear = take.hard_to_hear;
    if let Some(cut) = end_jingle(&ear, EAR, &notes) {
        notes.retain(|n| n.start < cut);
        pedal.retain(|p| p.0 < cut);
        pedal.iter_mut().for_each(|p| p.1 = p.1.min(cut));
        out.music_end = Some(cut / stretch);
    }
    for n in &mut notes {
        n.start /= stretch;
        n.end /= stretch;
    }
    for p in &mut pedal {
        *p = (p.0 / stretch, p.1 / stretch);
    }
    notes.retain(|n| n.end > n.start);
    if notes.is_empty() {
        return Err(Error::user(format!("couldn't hear any piano notes in {name}")));
    }
    out.notes = notes;
    out.pedal = pedal;
    Ok(out)
}

impl Transcript {
    /// One friendly line about how it went.
    pub fn summary(&self) -> String {
        let mut s = format!("Heard {} notes", self.notes.len());
        if self.tuning.abs() >= 1.0 {
            let way = if self.tuning > 0.0 { "sharp" } else { "flat" };
            s += &format!(", piano tuned {:.0} cents {way} (corrected)", self.tuning.abs());
        }
        if self.music_end.is_some() {
            s += ", end jingle removed";
        }
        if self.hard_to_hear {
            s += ". This one is hard to hear clearly, so expect a few more wrong notes than usual";
        }
        s + "."
    }

    /// Save as a piano MIDI with a right hand and a left hand track.
    pub fn save_midi(&self, path: &Path) -> Result<()> {
        let mut notes = self.notes.clone();
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
        let plain: Vec<Note> = notes
            .iter()
            .map(|n| Note { start: n.start, end: n.end, pitch: n.pitch, velocity: n.velocity, right: false })
            .collect();
        let hands = keyboard::hand_split(&plain);
        let tracks: Vec<OutTrack> = [(true, "Right hand"), (false, "Left hand")]
            .into_iter()
            .map(|(right, name)| OutTrack {
                name,
                pedal: &self.pedal,
                notes: notes
                    .iter()
                    .zip(&hands)
                    .filter(|(_, h)| **h == right)
                    .map(|(n, _)| MidiNote { start: n.start, end: n.end, pitch: n.pitch, velocity: n.velocity })
                    .collect(),
            })
            .filter(|t| !t.notes.is_empty())
            .collect();
        midi::write(&tracks, path)
    }
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (n - 1) as f64).cos()) as f32).collect()
}

/// How many cents the recording sits above (+) or below (-) concert pitch, and how sure that is (0..1).
///
/// Plenty of pianos, and plenty of uploads, are a fifth of a semitone off, and
/// at +25 cents the network starts hearing notes that aren't there. This finds
/// the sharp peaks of the spectrum, measures how far each is from the nearest
/// note and takes the circular average, weighted by loudness.
pub fn tuning_cents(audio: &[f32], rate: u32) -> (f64, f64) {
    const N: usize = 8192;
    const HOP: usize = 4096;
    if audio.len() < 2 * N {
        return (0.0, 0.0);
    }
    let mut starts: Vec<usize> = (0..audio.len() - N).step_by(HOP).collect();
    if starts.len() > 400 {
        let last = (starts.len() - 1) as f64;
        starts = (0..400).map(|i| starts[(last * i as f64 / 399.0) as usize]).collect();
    }
    let window = hann(N);
    let fft = FftPlanner::<f32>::new().plan_fft_forward(N);
    let bin = |hz: f64| (hz * N as f64 / rate as f64) as usize;
    let (k0, k1) = (bin(110.0), bin(1100.0));
    let (mut re, mut im, mut total, mut found) = (0.0f64, 0.0f64, 0.0f64, 0usize);
    let mut buf = vec![Complex::default(); N];
    for s in starts {
        for (b, (a, w)) in buf.iter_mut().zip(audio[s..s + N].iter().zip(&window)) {
            *b = Complex::new(a * w, 0.0);
        }
        fft.process(&mut buf);
        let m: Vec<f64> = buf[k0 - 1..=k1].iter().map(|c| c.norm() as f64).collect();
        let loudest = m[1..m.len() - 1].iter().copied().fold(0.0, f64::max);
        for i in 1..m.len() - 1 {
            if !(m[i] > m[i - 1] && m[i] >= m[i + 1] && m[i] > 0.1 * loudest) {
                continue;
            }
            // parabola through the peak
            let (a, b, g) = ((m[i - 1] + 1e-12).ln(), (m[i] + 1e-12).ln(), (m[i + 1] + 1e-12).ln());
            let k = (i + k0 - 1) as f64 + 0.5 * (a - g) / (a - 2.0 * b + g);
            let turn = 12.0 * (k * rate as f64 / N as f64 / 440.0).log2() * std::f64::consts::TAU;
            re += m[i] * turn.cos();
            im += m[i] * turn.sin();
            total += m[i];
            found += 1;
        }
    }
    if found < 50 || total <= 0.0 {
        return (0.0, 0.0);
    }
    (im.atan2(re) / std::f64::consts::TAU * 100.0, re.hypot(im) / total)
}

/// How much louder a note's fundamental is than its octave. A piano string always
/// carries a clear octave above the note, a synth beep often has none.
fn tone_purity(audio: &[f32], rate: u32, start: f64, pitch: u8) -> f64 {
    const N: usize = 2048;
    let i = ((start * rate as f64) as usize).min(audio.len());
    let chunk = &audio[i..(i + N).min(audio.len())];
    if chunk.len() < N / 2 {
        return 0.0;
    }
    let w = hann(chunk.len());
    let mut buf: Vec<Complex<f32>> = chunk.iter().zip(&w).map(|(a, w)| Complex::new(a * w, 0.0)).collect();
    buf.resize(N * 2, Complex::default());
    FftPlanner::new().plan_fft_forward(N * 2).process(&mut buf);
    let f0 = 440.0 * 2f64.powf((pitch as f64 - 69.0) / 12.0);
    let band = |f: f64| {
        let k = |hz: f64| (hz * (N * 2) as f64 / rate as f64).ceil() as usize;
        let (lo, hi) = (k(f * 0.96), (k(f * 1.04) + 1).min(N + 1));
        buf.get(lo..hi).map_or(0.0, |b| b.iter().map(|c| c.norm() as f64).fold(0.0, f64::max))
    };
    band(f0) / (band(2.0 * f0) + 1e-9)
}

/// Where the music ends, when the file finishes on the little synth jingle that video apps stick on.
///
/// A clip saved from TikTok ends with its logo sound, and the network writes
/// those beeps down as notes. They give themselves away: in the last second,
/// very short, and pure tones with no octave above them, which a piano doesn't
/// make in the middle of the keyboard.
fn end_jingle(audio: &[f32], rate: u32, notes: &[Heard]) -> Option<f64> {
    let end = notes.iter().map(|n| n.start).fold(f64::NEG_INFINITY, f64::max);
    let beeps: Vec<f64> = notes
        .iter()
        .filter(|n| n.start > end - 1.0 && n.end - n.start < 0.2 && n.pitch <= 76)
        .filter(|n| tone_purity(audio, rate, n.start, n.pitch) > 40.0)
        .map(|n| n.start)
        .collect();
    (beeps.len() >= 2).then(|| beeps.iter().copied().fold(f64::INFINITY, f64::min) - 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, seconds: f64, rate: u32) -> Vec<f32> {
        (0..(seconds * rate as f64) as usize)
            .map(|i| {
                let t = i as f64 / rate as f64;
                (1..5).map(|k| (std::f64::consts::TAU * hz * k as f64 * t).sin() / k as f64).sum::<f64>() as f32 * 0.2
            })
            .collect()
    }

    #[test]
    fn hears_how_far_off_a_piano_is() {
        for off in [-30.0, 0.0, 22.0] {
            let (cents, sure) = tuning_cents(&tone(440.0 * 2f64.powf(off / 1200.0), 12.0, 16000), 16000);
            assert!((cents - off).abs() < 2.0, "{off} came out as {cents}");
            assert!(sure > 0.8);
        }
    }
}
