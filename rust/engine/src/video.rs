//! Drawing every frame and piping them into ffmpeg.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;

use rayon::prelude::*;

use crate::media::{self, TempPath};
use crate::midi::Song;
use crate::render::{Look, Renderer, FADE_OUT};
use crate::{Error, Result};

/// (id, name shown in the app, width, height)
pub const FORMATS: [(&str, &str, usize, usize); 3] =
    [("phone", "Phone", 1080, 1920), ("youtube", "YouTube", 1920, 1080), ("square", "Square", 1080, 1080)];

#[derive(Debug, Clone)]
pub struct VideoOptions {
    pub width: usize,
    pub height: usize,
    pub fps: u32,
    /// sound to put under the video
    pub audio: Option<PathBuf>,
    /// stop the sound here, in seconds of the audio file (an app's end jingle follows)
    pub audio_end: Option<f64>,
    pub lead_in: Option<f64>,
    /// x264 quality, lower is better
    pub crf: u32,
}

impl Default for VideoOptions {
    fn default() -> Self {
        VideoOptions { width: 1080, height: 1920, fps: 60, audio: None, audio_end: None, lead_in: None, crf: 17 }
    }
}

/// Render `song` to `out`. `progress` gets 0..1 while frames are written, and
/// setting `cancel` stops it and leaves nothing behind.
pub fn render(
    song: &Song,
    look: &Look,
    opt: &VideoOptions,
    out: &Path,
    mut progress: impl FnMut(f64),
    cancel: &AtomicBool,
) -> Result<()> {
    let fps = opt.fps.clamp(1, 240);
    let mut audio_len = match &opt.audio {
        Some(a) => media::probe(a)?.seconds,
        None => 0.0,
    };
    if let Some(end) = opt.audio_end {
        audio_len = audio_len.min(end);
    }
    let r = Renderer::new(song, look, opt.width, opt.height, opt.lead_in, audio_len)?;
    let first = crate::notes::collect(song, look.split, look.sustain)[0].start;
    let lead = r.lead_in(first);
    let duration = r.stage.duration;
    let total = (duration * fps as f64).ceil() as usize;

    // written next to the target under another name, so a stopped render never looks finished
    let ext = out.extension().map_or("mp4".into(), |e| e.to_string_lossy().into_owned());
    let part = out.with_extension(format!("part.{ext}"));
    let _cleanup = RemoveOnDrop(&part);
    let log = TempPath::new(".log");

    let mut cmd = media::command(media::ffmpeg()?);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb0"])
        .args(["-s", &format!("{}x{}", r.stage.w, r.stage.h), "-r", &fps.to_string(), "-i", "-"]);
    if let Some(audio) = &opt.audio {
        cmd.arg("-i").arg(audio).args(["-map", "0:v:0", "-map", "1:a:0"]);
        let mut f = vec![];
        if opt.audio_end.is_some() {
            f.push(format!("atrim=end={audio_len:.3}"));
            f.push(format!("afade=t=out:st={:.3}:d=0.200", (audio_len - 0.2).max(0.0)));
        }
        if lead > 0.0 {
            f.push(format!("adelay={}:all=1", (lead * 1000.0).round() as i64));
        }
        f.push("apad".into());
        f.push(format!("afade=t=out:st={:.3}:d={FADE_OUT:.3}", (duration - FADE_OUT).max(0.0)));
        cmd.args(["-af", &f.join(","), "-c:a", "aac", "-b:a", "192k"]);
    } else {
        cmd.arg("-an");
    }
    // aq-mode 3 keeps the dark gradients clean, a 2 s GOP keeps seeking snappy
    cmd.args(["-c:v", "libx264", "-preset", "medium", "-crf", &opt.crf.to_string()])
        .args(["-x264-params", &format!("aq-mode=3:keyint={}", fps * 2)])
        .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"])
        .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
        .args(["-movflags", "+faststart", "-t", &format!("{duration:.3}")])
        .arg(&part);
    let mut encoder = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(log.path())?)
        .spawn()
        .map_err(|e| Error::user(format!("couldn't start ffmpeg ({e})")))?;
    let mut pipe = encoder.stdin.take().expect("stdin is piped");

    // One thread hands frames to the encoder while the others draw the next batch.
    let batch = rayon::current_num_threads() * 2;
    let mut stopped = false;
    let fed = std::thread::scope(|scope| {
        let (tx, rx) = sync_channel::<Vec<tiny_skia::Pixmap>>(2);
        let writer = scope.spawn(move || {
            for frames in rx {
                for f in frames {
                    pipe.write_all(f.data())?;
                }
            }
            pipe.flush()
        });
        for from in (0..total).step_by(batch) {
            if cancel.load(Ordering::Relaxed) {
                stopped = true;
                break;
            }
            let to = (from + batch).min(total);
            r.trim(from as f64 / fps as f64);
            let frames: Vec<_> = (from..to).into_par_iter().map(|i| r.frame(i as f64 / fps as f64)).collect();
            if tx.send(frames).is_err() {
                break; // the encoder gave up, its log says why
            }
            progress(to as f64 / total as f64);
        }
        drop(tx);
        writer.join().unwrap_or_else(|_| Err(std::io::Error::other("the writer crashed")))
    });
    if stopped {
        let _ = encoder.kill();
        let _ = encoder.wait();
        return Err(Error::Cancelled);
    }
    let status = encoder.wait()?;
    if !status.success() || fed.is_err() {
        let said = media::tail(&std::fs::read(log.path()).unwrap_or_default());
        return Err(Error::user(format!("something went wrong while saving the video:\n{said}")));
    }
    std::fs::rename(&part, out).map_err(|e| Error::user(format!("couldn't save the video there ({e})")))
}

struct RemoveOnDrop<'a>(&'a Path);

impl Drop for RemoveOnDrop<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0);
    }
}
