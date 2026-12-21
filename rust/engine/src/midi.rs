//! Reading and writing MIDI files, in seconds instead of ticks.
//!
//! Notes are grouped into one instrument per (program, channel, track), which
//! is what lets us tell a left hand track from a right hand track.

use std::collections::HashMap;
use std::path::Path;

use midly::{num::*, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct MidiNote {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub velocity: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub time: f64,
    pub number: u8,
    pub value: u8,
}

#[derive(Debug, Clone, Default)]
pub struct Instrument {
    pub program: u8,
    pub is_drum: bool,
    pub name: String,
    pub notes: Vec<MidiNote>,
    pub controls: Vec<Control>,
}

#[derive(Debug, Clone)]
struct TimeSignature {
    numerator: u32,
    denominator: u32,
    time: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Song {
    pub instruments: Vec<Instrument>,
    /// (seconds, quarter notes per minute)
    tempos: Vec<(f64, f64)>,
    signatures: Vec<TimeSignature>,
}

/// Ticks to seconds, following every tempo change.
struct TempoMap {
    /// (tick, seconds at that tick, seconds per tick from there on)
    points: Vec<(u64, f64, f64)>,
}

impl TempoMap {
    fn seconds(&self, tick: u64) -> f64 {
        let i = self.points.partition_point(|p| p.0 <= tick).max(1) - 1;
        let (t0, s0, scale) = self.points[i];
        s0 + (tick - t0) as f64 * scale
    }
}

/// Every event with its absolute tick.
fn absolute<'a, 'b>(track: &'b [TrackEvent<'a>]) -> impl Iterator<Item = (u64, &'b TrackEventKind<'a>)> {
    let mut tick = 0u64;
    track.iter().map(move |e| {
        tick += e.delta.as_int() as u64;
        (tick, &e.kind)
    })
}

impl Song {
    pub fn open(path: impl AsRef<Path>) -> Result<Song> {
        let bytes = std::fs::read(path.as_ref())
            .map_err(|e| Error::user(format!("couldn't read that MIDI file ({e})")))?;
        Song::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Song> {
        let smf = Smf::parse(bytes).map_err(|e| Error::user(format!("couldn't read that MIDI file ({e})")))?;
        let first = smf.tracks.first().ok_or_else(|| Error::user("that MIDI file is empty"))?;

        // seconds per tick for a tempo in microseconds per quarter note. SMPTE
        // files count ticks per second and ignore the tempo.
        let scale_of = |us: f64| match smf.header.timing {
            Timing::Metrical(tpq) => us / 1e6 / tpq.as_int().max(1) as f64,
            Timing::Timecode(fps, sub) => 1.0 / (fps.as_f32() as f64 * sub.max(1) as f64),
        };
        let mut points = vec![(0u64, 0.0f64, scale_of(500_000.0))];
        let mut tempos = vec![(0.0f64, 120.0f64)];
        for (tick, kind) in absolute(first) {
            if let TrackEventKind::Meta(MetaMessage::Tempo(us)) = kind {
                let us = us.as_int().max(1) as f64;
                let scale = scale_of(us);
                let &(t0, s0, last) = points.last().unwrap();
                if tick == 0 {
                    points = vec![(0, 0.0, scale)];
                    tempos = vec![(0.0, 6e7 / us)];
                } else if scale != last {
                    let at = s0 + (tick - t0) as f64 * last;
                    points.push((tick, at, scale));
                    tempos.push((at, 6e7 / us));
                }
            }
        }
        let map = TempoMap { points };

        let mut signatures = Vec::new();
        for (tick, kind) in absolute(first) {
            if let TrackEventKind::Meta(MetaMessage::TimeSignature(n, d, _, _)) = kind {
                if *n > 0 && *d < 16 {
                    signatures.push(TimeSignature {
                        numerator: *n as u32,
                        denominator: 1 << *d,
                        time: map.seconds(tick),
                    });
                }
            }
        }

        let mut instruments: Vec<Instrument> = Vec::new();
        let mut index: HashMap<(u8, u8, usize), usize> = HashMap::new();
        for (ti, track) in smf.tracks.iter().enumerate() {
            let mut name = String::new();
            let mut program = [0u8; 16];
            let mut open: HashMap<(u8, u8), Vec<(u64, u8)>> = HashMap::new();
            // controls that come before the first note of their channel
            let mut early: HashMap<u8, Vec<Control>> = HashMap::new();
            for (tick, kind) in absolute(track) {
                match kind {
                    TrackEventKind::Meta(MetaMessage::TrackName(raw)) => {
                        name = String::from_utf8_lossy(raw).trim().to_string();
                    }
                    TrackEventKind::Midi { channel, message } => {
                        let ch = channel.as_int();
                        let slot = (program[ch as usize], ch, ti);
                        let mut close = |key: u8| {
                            let Some(notes) = open.get_mut(&(ch, key)) else { return };
                            let (keep, done): (Vec<_>, Vec<_>) = notes.iter().partition(|n| n.0 == tick);
                            for (start, velocity) in &done {
                                let i = *index.entry(slot).or_insert_with(|| {
                                    instruments.push(Instrument {
                                        program: slot.0,
                                        is_drum: ch == 9,
                                        name: name.clone(),
                                        notes: vec![],
                                        controls: early.remove(&ch).unwrap_or_default(),
                                    });
                                    instruments.len() - 1
                                });
                                instruments[i].notes.push(MidiNote {
                                    start: map.seconds(*start),
                                    end: map.seconds(tick),
                                    pitch: key,
                                    velocity: *velocity,
                                });
                            }
                            if !done.is_empty() && !keep.is_empty() {
                                *notes = keep;
                            } else {
                                open.remove(&(ch, key));
                            }
                        };
                        match message {
                            MidiMessage::ProgramChange { program: p } => program[ch as usize] = p.as_int(),
                            MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                                open.entry((ch, key.as_int())).or_default().push((tick, vel.as_int()));
                            }
                            MidiMessage::NoteOn { key, .. } | MidiMessage::NoteOff { key, .. } => close(key.as_int()),
                            MidiMessage::Controller { controller, value } => {
                                let c = Control {
                                    time: map.seconds(tick),
                                    number: controller.as_int(),
                                    value: value.as_int(),
                                };
                                match index.get(&slot) {
                                    Some(&i) => instruments[i].controls.push(c),
                                    None => early.entry(ch).or_default().push(c),
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(Song { instruments, tempos, signatures })
    }

    pub fn end_time(&self) -> f64 {
        self.instruments
            .iter()
            .flat_map(|i| i.notes.iter().map(|n| n.end).chain(i.controls.iter().map(|c| c.time)))
            .fold(0.0, f64::max)
    }

    /// Length of a beat in quarter notes under a time signature. 6/8 and
    /// friends are felt in groups of three.
    fn beat_quarters(sig: Option<&TimeSignature>) -> f64 {
        match sig {
            None => 1.0,
            Some(s) => {
                let unit = 4.0 / s.denominator as f64;
                if s.numerator % 3 == 0 && s.numerator != 3 { unit * 3.0 } else { unit }
            }
        }
    }

    /// When a beat of `quarters` quarter notes starting at `t` ends, across tempo changes.
    fn advance(&self, t: f64, mut quarters: f64) -> f64 {
        let mut i = self.tempos.partition_point(|p| p.0 <= t).max(1) - 1;
        let mut now = t;
        loop {
            let per_quarter = 60.0 / self.tempos[i].1;
            let done = now + quarters * per_quarter;
            match self.tempos.get(i + 1) {
                Some(next) if done >= next.0 => {
                    quarters -= (next.0 - now) / per_quarter;
                    now = next.0;
                    i += 1;
                }
                _ => return done,
            }
        }
    }

    /// The first beat of every bar, in seconds.
    pub fn downbeats(&self) -> Vec<f64> {
        let end = self.end_time();
        let mut sigs = self.signatures.clone();
        sigs.sort_by(|a, b| a.time.total_cmp(&b.time));
        if sigs.first().map_or(true, |s| s.time > 0.0) {
            sigs.insert(0, TimeSignature { numerator: 4, denominator: 4, time: 0.0 });
        }
        let mut out = Vec::new();
        for (i, sig) in sigs.iter().enumerate() {
            let stop = sigs.get(i + 1).map_or(end, |n| n.time.min(end));
            let compound = sig.numerator % 3 == 0 && sig.numerator != 3;
            let beats = if compound { sig.numerator / 3 } else { sig.numerator };
            let quarters = Self::beat_quarters(Some(sig)) * beats as f64;
            let mut t = sig.time;
            while t < stop - 1e-6 {
                out.push(t);
                t = self.advance(t, quarters);
            }
        }
        out
    }
}

/// One track to write: name, notes and the pedal as (down, up) times.
pub struct OutTrack<'a> {
    pub name: &'a str,
    pub notes: Vec<MidiNote>,
    pub pedal: &'a [(f64, f64)],
}

/// Write tracks of piano notes as a MIDI file at 120 bpm.
pub fn write(tracks: &[OutTrack], path: impl AsRef<Path>) -> Result<()> {
    const TPQ: u16 = 220;
    let tick = |s: f64| (s.max(0.0) * 2.0 * TPQ as f64).round() as u64;
    let mut smf = Smf::new(Header::new(midly::Format::Parallel, Timing::Metrical(u15::new(TPQ))));
    smf.tracks.push(vec![
        TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(500_000))) },
        TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)) },
        TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::EndOfTrack) },
    ]);
    for (i, t) in tracks.iter().enumerate() {
        let ch = u4::new((i % 9) as u8);
        // (tick, order at the same tick, message): note offs go before note ons
        let mut ev: Vec<(u64, u8, MidiMessage)> = vec![(0, 0, MidiMessage::ProgramChange { program: 0.into() })];
        for n in &t.notes {
            let (a, b) = (tick(n.start), tick(n.end));
            ev.push((a, 3, MidiMessage::NoteOn { key: n.pitch.into(), vel: n.velocity.into() }));
            ev.push((b.max(a + 1), 2, MidiMessage::NoteOff { key: n.pitch.into(), vel: 0.into() }));
        }
        for &(down, up) in t.pedal {
            ev.push((tick(up), 0, MidiMessage::Controller { controller: 64.into(), value: 0.into() }));
            ev.push((tick(down), 1, MidiMessage::Controller { controller: 64.into(), value: 127.into() }));
        }
        ev.sort_by_key(|e| (e.0, e.1));
        let mut track = vec![TrackEvent {
            delta: 0.into(),
            kind: TrackEventKind::Meta(MetaMessage::TrackName(t.name.as_bytes())),
        }];
        let mut last = 0;
        for (at, _, message) in ev {
            track.push(TrackEvent {
                delta: u28::new((at - last) as u32),
                kind: TrackEventKind::Midi { channel: ch, message },
            });
            last = at;
        }
        track.push(TrackEvent { delta: 1.into(), kind: TrackEventKind::Meta(MetaMessage::EndOfTrack) });
        smf.tracks.push(track);
    }
    smf.save(path.as_ref()).map_err(|e| Error::user(format!("couldn't save the MIDI file ({e})")))
}
