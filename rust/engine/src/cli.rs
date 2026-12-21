//! The command line: `notefall song.mid` makes song-notefall.mp4 next to it.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use clap::{Parser, ValueEnum};
use crate::job::{self, Job, Sound};
use crate::notes::Sustain;
use crate::render::Look;
use crate::video::{VideoOptions, FORMATS};
use crate::{keyboard, theme, Error, Result};

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Phone,
    Youtube,
    Square,
}

#[derive(Clone, Copy, ValueEnum)]
enum Blocks {
    Keys,
    Pedal,
}

/// Turn a MIDI file or a piano recording into a falling notes video.
#[derive(Parser)]
#[command(name = "notefall", version)]
struct Args {
    /// a MIDI file, or an audio/video recording of a piano
    input: PathBuf,
    /// where to save the video (default: next to the input)
    #[arg(short, long)]
    out: Option<PathBuf>,
    /// sound to put under the video, like your own recording
    #[arg(long)]
    audio: Option<PathBuf>,
    /// text in the top left corner
    #[arg(long)]
    title: Option<String>,
    /// phone = 1080x1920, youtube = 1920x1080, square = 1080x1080
    #[arg(long, value_enum, default_value = "phone")]
    format: Format,
    /// exact WxH in pixels, overrides --format
    #[arg(long)]
    size: Option<String>,
    /// frames per second, 30 renders twice as fast
    #[arg(long, default_value_t = 60)]
    fps: u32,
    /// the look
    #[arg(long, default_value = theme::DEFAULT)]
    theme: String,
    /// seconds of notes visible above the keys
    #[arg(long)]
    lookahead: Option<f64>,
    /// seconds before the first note lands
    #[arg(long)]
    lead_in: Option<f64>,
    /// colour by pitch: notes at or above this one (like C4) are the right hand
    #[arg(long)]
    split: Option<String>,
    /// how long blocks are: as long as the key was held, or until the pedal lifts
    #[arg(long, value_enum, default_value = "keys")]
    sustain: Blocks,
    /// no sound
    #[arg(long)]
    silent: bool,
    #[arg(long)]
    no_sparks: bool,
    #[arg(long)]
    no_hands: bool,
    #[arg(long)]
    no_bar_lines: bool,
    #[arg(long)]
    no_progress: bool,
    /// save the notes heard in a recording to this MIDI file
    #[arg(long)]
    keep_midi: Option<PathBuf>,
}

fn job(a: Args) -> Result<Job> {
    let (mut width, mut height) = (FORMATS[a.format as usize].2, FORMATS[a.format as usize].3);
    if let Some(size) = &a.size {
        let wh = size.to_lowercase();
        let parsed = wh.split_once('x').and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)));
        (width, height) = parsed.ok_or_else(|| Error::user("--size must look like 1080x1920"))?;
        if !(64..=7680).contains(&width) || !(64..=7680).contains(&height) {
            return Err(Error::user("--size must be between 64 and 7680 pixels on each side"));
        }
    }
    let split = match &a.split {
        None => None,
        Some(s) => Some(
            keyboard::parse_note(s)
                .ok_or_else(|| Error::user(format!("--split wants a note like C4 or F#3, got '{s}'")))?,
        ),
    };
    Ok(Job {
        out: a.out.unwrap_or_else(|| job::default_output(&a.input)),
        input: a.input,
        sound: match (a.silent, a.audio) {
            (true, _) => Sound::None,
            (_, Some(path)) => Sound::File(path),
            _ => Sound::Auto,
        },
        keep_midi: a.keep_midi,
        look: Look {
            theme: a.theme,
            title: a.title,
            sustain: match a.sustain {
                Blocks::Keys => Sustain::Keys,
                Blocks::Pedal => Sustain::Pedal,
            },
            split,
            hands: !a.no_hands,
            sparks: !a.no_sparks,
            bar_lines: !a.no_bar_lines,
            progress: !a.no_progress,
            lookahead: a.lookahead,
        },
        video: VideoOptions { width, height, fps: a.fps, lead_in: a.lead_in, ..VideoOptions::default() },
    })
}

/// Read the arguments, make the video, say how it went.
pub fn main() -> ExitCode {
    let tty = std::io::stderr().is_terminal();
    let bar = |f: f64| {
        if tty {
            let n = (f * 30.0) as usize;
            eprint!("\r  [{}{}] {:3.0}%", "#".repeat(n), ".".repeat(30 - n), f * 100.0);
            let _ = std::io::stderr().flush();
        }
    };
    let done = job(Args::parse()).and_then(|j| {
        j.run(&mut |s| println!("{s}"), &mut |f| bar(f), &AtomicBool::new(false))?;
        Ok(j.out)
    });
    if tty {
        eprintln!();
    }
    match done {
        Ok(out) => {
            let mb = std::fs::metadata(&out).map_or(0.0, |m| m.len() as f64 / 1e6);
            println!("Done! Your video is here: {} ({mb:.1} MB)", out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("notefall: {e}");
            ExitCode::FAILURE
        }
    }
}
