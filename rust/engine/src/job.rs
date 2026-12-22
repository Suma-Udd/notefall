//! From a file to a finished video, the way both the app and the command line do it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::listen;
use crate::media::TempPath;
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
        let mut opt = self.video.clone();
        let mut look = self.look.clone();
        let recording = !is_midi(&self.input);
        let song = if recording {
            let heard = listen::transcribe(&self.input, status, &mut |p| progress(p.done), cancel)?;
            status(&heard.summary());
            let temp = TempPath::new(".mid");
            let midi = self.keep_midi.as_deref().unwrap_or(temp.path());
            heard.save_midi(midi)?;
            if self.sound == Sound::Auto {
                opt.audio_end = heard.music_end;
            }
            // a recording has no real tempo, so bar lines would be made up
            look.bar_lines = false;
            Song::open(midi)?
        } else {
            Song::open(&self.input)?
        };
        let mut wav = None;
        opt.audio = match &self.sound {
            Sound::None => None,
            Sound::File(p) if !p.is_file() => {
                return Err(Error::user(format!("can't find the sound file {}", p.display())));
            }
            Sound::File(p) => Some(p.clone()),
            Sound::Auto if recording => Some(self.input.clone()),
            Sound::Auto | Sound::Piano => {
                status("Making a piano sound");
                let t = wav.insert(TempPath::new(".wav"));
                synth::synth(&song, t.path())?;
                Some(t.path().to_path_buf())
            }
        };
        status(&format!("Drawing the video ({}x{}, {} fps)", opt.width, opt.height, opt.fps));
        video::render(&song, &look, &opt, &self.out, |f| progress(f), cancel)
    }
}
