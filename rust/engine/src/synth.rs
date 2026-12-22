//! MIDI to sound, so a video made from a MIDI file is never silent.
//!
//! Additive synthesis with the things that make a piano sound like a piano:
//! slightly stretched harmonics, two detuned strings per note, high partials
//! dying faster than low ones, a hammer thump, a soft release and a bit of
//! room. It's not a concert grand, but it's pleasant under a visualiser.

use std::f64::consts::TAU;
use std::path::Path;

use rayon::prelude::*;
use rustfft::{num_complex::Complex, FftPlanner};

use crate::draw::Rng;
use crate::keyboard;
use crate::midi::Song;
use crate::{Error, Result};

pub const RATE: u32 = 44100;
const RELEASE: f64 = 0.35;
const MAX_RING: f64 = 7.0;

/// A sine that costs one complex multiply per sample.
struct Osc {
    z: Complex<f64>,
    step: Complex<f64>,
}

impl Osc {
    fn new(freq: f64, phase: f64, amp: f64, decay: f64) -> Osc {
        let sr = RATE as f64;
        Osc {
            z: Complex::from_polar(amp, phase),
            step: Complex::from_polar((-1.0 / (decay * sr)).exp(), TAU * freq / sr),
        }
    }
    fn next(&mut self) -> f64 {
        let v = self.z.im;
        self.z *= self.step;
        v
    }
}

/// One piano note: `dur` seconds held, plus release. `vel` is 0..1.
fn voice(freq: f64, dur: f64, vel: f64, seed: u64) -> Vec<f32> {
    let sr = RATE as f64;
    let n = (sr * (dur + RELEASE).min(MAX_RING)) as usize;
    let mut rng = Rng::new(seed);
    // low notes ring for ages, high notes are short
    let tau = (4.0 * (261.6 / freq).powf(0.55)).clamp(0.5, 9.0);
    let brightness = 0.25 + 0.6 * vel;
    let stretch = 0.00012 * (freq / 261.6).powf(0.8);
    let mut y = vec![0.0f64; n];
    let partials = ((9000.0 / freq) as usize).clamp(1, 14);
    for k in 1..=partials {
        let k = k as f64;
        let f = freq * k * (1.0 + stretch * k * k).sqrt();
        let amp = k.powf(-1.25) * (-(k - 1.0) * (0.55 - 0.4 * brightness)).exp();
        let decay = tau / (1.0 + 0.45 * (k - 1.0));
        let phase = rng.f() * TAU;
        // two strings, a hair apart, give the slow beating real pianos have.
        // each has a fast start and a long tail
        let mut parts = [
            Osc::new(f, phase, amp * 0.65, decay * 0.22),
            Osc::new(f, phase, amp * 0.35, decay),
            Osc::new(f * 1.0009, phase * 1.3, amp * 0.39, decay * 0.22),
            Osc::new(f * 1.0009, phase * 1.3, amp * 0.21, decay),
        ];
        for v in &mut y {
            *v += parts.iter_mut().map(Osc::next).sum::<f64>();
        }
    }
    // hammer thump: a few ms of filtered noise
    let hn = n.min((sr * 0.012) as usize);
    let noise: Vec<f64> = (0..hn + 6).map(|_| rng.normal()).collect();
    for i in 0..hn {
        let soft = noise[i..i + 6].iter().sum::<f64>() / 6.0;
        y[i] += soft * (1.0 - i as f64 / hn as f64).powi(2) * 0.25 * vel;
    }
    let attack = n.min((sr * 0.002) as usize);
    for (i, v) in y[..attack].iter_mut().enumerate() {
        *v *= i as f64 / attack as f64;
    }
    // key released: the damper comes down
    let held = ((sr * dur) as usize).min(n);
    for (i, v) in y[held..].iter_mut().enumerate() {
        *v *= (-(i as f64) / sr / 0.09).exp();
    }
    let loud = vel.powf(1.5);
    y.into_iter().map(|v| (v * loud) as f32).collect()
}

/// Room sound: convolve with decaying noise, block by block.
fn reverb(x: &[f32], seed: u64) -> Vec<f32> {
    const WET: f32 = 0.16;
    const BLOCK: usize = 1 << 16;
    let sr = RATE as f64;
    let len = (sr * 1.6) as usize;
    let size = (BLOCK + len).next_power_of_two();
    let mut rng = Rng::new(seed);
    let mut ir: Vec<f64> = (0..len).map(|i| rng.normal() * (-(i as f64) / sr * 4.2).exp()).collect();
    ir[..(sr * 0.012) as usize].fill(0.0);
    let power = ir.iter().map(|v| v * v).sum::<f64>().sqrt();
    let mut planner = FftPlanner::<f32>::new();
    let (fwd, inv) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
    let mut room: Vec<Complex<f32>> = ir.iter().map(|v| Complex::new((v / power) as f32, 0.0)).collect();
    room.resize(size, Complex::default());
    fwd.process(&mut room);
    let mut wet = vec![0.0f32; x.len() + size];
    for (b, chunk) in x.chunks(BLOCK).enumerate() {
        let mut buf: Vec<Complex<f32>> = chunk.iter().map(|&v| Complex::new(v, 0.0)).collect();
        buf.resize(size, Complex::default());
        fwd.process(&mut buf);
        buf.iter_mut().zip(&room).for_each(|(a, r)| *a *= r);
        inv.process(&mut buf);
        for (o, v) in wet[b * BLOCK..].iter_mut().zip(&buf) {
            *o += v.re / size as f32;
        }
    }
    x.iter().zip(&wet).map(|(d, w)| (1.0 - WET) * d + WET * w).collect()
}

/// Play the whole song into a stereo wav.
pub fn synth(song: &Song, out: &Path) -> Result<()> {
    let sr = RATE as f64;
    // the sustain pedal keeps the damper off, so a note rings until the pedal lifts
    let pedal = keyboard::pedal_intervals(&song.instruments);
    let end = pedal.iter().map(|p| p.1).fold(song.end_time(), f64::max) + RELEASE + 2.0;
    let n = (sr * end) as usize + 1;
    let notes: Vec<_> = song.instruments.iter().filter(|i| !i.is_drum).flat_map(|i| &i.notes).collect();
    let (mut left, mut right) = (vec![0.0f32; n], vec![0.0f32; n]);
    for (c, chunk) in notes.chunks(64).enumerate() {
        let voices: Vec<_> = chunk
            .par_iter()
            .enumerate()
            .map(|(i, n)| {
                let freq = 440.0 * 2f64.powf((n.pitch as f64 - 69.0) / 12.0);
                let stop = keyboard::sustained_end(n.end, &pedal);
                voice(freq, (stop - n.start).max(0.08), n.velocity as f64 / 127.0, (c * 64 + i) as u64)
            })
            .collect();
        for (note, y) in chunk.iter().zip(voices) {
            let at = ((note.start * sr) as usize).min(n);
            // pan like you're sitting at the keyboard: bass left, treble right
            let pan = ((note.pitch as f64 - 64.0) / 48.0).clamp(-0.6, 0.6);
            let (gl, gr) = ((0.5 * (1.0 - pan)).sqrt() as f32, (0.5 * (1.0 + pan)).sqrt() as f32);
            for ((l, r), v) in left[at..].iter_mut().zip(&mut right[at..]).zip(y) {
                *l += v * gl;
                *r += v * gr;
            }
        }
    }
    let (left, right) = rayon::join(|| reverb(&left, 3), || reverb(&right, 4));
    let peak = left.iter().chain(&right).fold(1e-9f32, |p, v| p.max(v.abs()));
    let shape = |v: f32| (((v / peak * 1.1).tanh() / 1.1f32.tanh() * 0.89) * 32767.0) as i16;

    let bytes = (n * 4) as u32;
    let mut wav = Vec::with_capacity(44 + n * 4);
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 4).to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for (l, r) in left.iter().zip(&right) {
        wav.extend(shape(*l).to_le_bytes());
        wav.extend(shape(*r).to_le_bytes());
    }
    std::fs::write(out, wav).map_err(|e| Error::user(format!("couldn't write the piano sound ({e})")))
}
