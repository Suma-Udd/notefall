//! From a file to a finished video, the way both the app and the command line do it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::media::{self, TempPath};
use crate::midi::Song;
use crate::render::Look;
use crate::video::{self, VideoOptions};
use crate::{synth, Error, Result};

/// What you hear under the video.
#[derive(Debug, Clone, PartialEq)]
pub enum Sound {
    /// the recording itself, or a piano playing the MIDI
    Auto,
    /// always the built-in piano
    Piano,
    File(PathBuf),
    None,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub input: PathBuf,
    pub out: PathBuf,
    pub sound: Sound,
    pub keep_midi: Option<PathBuf>,
    pub look: Look,
    pub video: VideoOptions,
}

pub fn is_midi(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    matches!(ext.as_deref(), Some("mid" | "midi" | "kar" | "smf"))
}

/// song.mid -> song-notefall.mp4, right next to it.
pub fn default_output(input: &Path) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    input.with_file_name(format!("{stem}-notefall.mp4"))
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

impl Job {
    /// `status` gets a line whenever something new starts, `progress` 0..1 for the current step.
    pub fn run(
        &self,
        status: &mut dyn FnMut(&str),
        progress: &mut dyn FnMut(f64),
        cancel: &AtomicBool,
    ) -> Result<()> {
        if !self.input.is_file() {
            return Err(Error::user(format!("can't find the file {}", self.input.display())));
        }
        if same_file(&self.input, &self.out) {
            return Err(Error::user("the video would overwrite your file, pick another name"));
        }
        if !is_midi(&self.input) {
            return Err(Error::user("listening to recordings isn't built yet"));
        }
        let song = Song::open(&self.input)?;
        let mut opt = self.video.clone();
        let mut wav = None;
        opt.audio = match &self.sound {
            Sound::None => None,
            Sound::File(p) if !p.is_file() => {
                return Err(Error::user(format!("can't find the sound file {}", p.display())));
            }
            Sound::File(p) => Some(p.clone()),
            Sound::Auto | Sound::Piano => {
                status("Making a piano sound...");
                let t = wav.insert(TempPath::new(".wav"));
                synth::synth(&song, t.path())?;
                Some(t.path().to_path_buf())
            }
        };
        status(&format!("Drawing the video ({}x{}, {} fps)...", opt.width, opt.height, opt.fps));
        video::render(&song, &self.look, &opt, &self.out, |f| progress(f), cancel)
    }
}

/// Whether there's sound in a file, with a message that fits when there isn't.
pub fn check_recording(path: &Path) -> Result<()> {
    if media::probe(path)?.has_audio {
        return Ok(());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Err(Error::user(format!("{name} doesn't look like a MIDI file or a recording with sound in it")))
}
