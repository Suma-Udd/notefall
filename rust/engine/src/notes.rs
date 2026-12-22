//! The notes to draw.

use crate::keyboard;
use crate::midi::Song;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub right: bool,
}

/// How long the blocks are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sustain {
    /// As long as each key was held, which is what you copy when learning a piece.
    #[default]
    Keys,
    /// Until the sustain pedal lifts, which is how long the note rings.
    Pedal,
}

/// Every piano note in the song, sorted by start.
///
/// The hand comes from the tracks when the MIDI has a left and a right hand
/// track, otherwise it follows the hands as they move. `split` forces a plain
/// pitch split at that MIDI note.
pub fn collect(song: &Song, split: Option<i32>, sustain: Sustain) -> Vec<Note> {
    let hands = if split.is_some() { None } else { keyboard::split_by_instrument(&song.instruments) };
    let mut notes: Vec<Note> = song
        .instruments
        .iter()
        .enumerate()
        .filter(|(_, ins)| !ins.is_drum)
        .flat_map(|(i, ins)| {
            let right = hands.as_ref().and_then(|h| h[i]).unwrap_or(false);
            ins.notes.iter().map(move |n| Note {
                start: n.start,
                end: n.end,
                pitch: n.pitch,
                velocity: n.velocity,
                right,
            })
        })
        .filter(|n| n.end - n.start >= 0.01 && (keyboard::A0..=keyboard::C8).contains(&n.pitch))
        .collect();
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));

    if sustain == Sustain::Pedal {
        let pedal = keyboard::pedal_intervals(&song.instruments);
        let mut next_start = [f64::INFINITY; 128];
        for n in notes.iter_mut().rev() {
            // a re-struck key cuts the ringing note off
            let ring = keyboard::sustained_end(n.end, &pedal).min(next_start[n.pitch as usize] - 0.01);
            n.end = n.end.max(ring);
            next_start[n.pitch as usize] = n.start;
        }
    }
    if let Some(split) = split {
        for n in &mut notes {
            n.right = n.pitch as i32 >= split;
        }
    } else if hands.is_none() {
        for (n, right) in keyboard::hand_split(&notes).into_iter().enumerate() {
            notes[n].right = right;
        }
    }
    notes
}
