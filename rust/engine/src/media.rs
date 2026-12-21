//! Finding ffmpeg, reading sound out of files, and temp files that clean up after themselves.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use crate::{Error, Result};

/// A command that doesn't flash a console window on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// ffmpeg: $NOTEFALL_FFMPEG, then the copy next to the app, then PATH.
pub fn ffmpeg() -> Result<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
            let named = std::env::var_os("NOTEFALL_FFMPEG").map(PathBuf::from);
            let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(exe)));
            let path = std::env::var_os("PATH").unwrap_or_default();
            named.into_iter().chain(beside).chain(std::env::split_paths(&path).map(|d| d.join(exe))).find(|p| p.is_file())
        })
        .as_deref()
        .ok_or_else(|| Error::user("couldn't find ffmpeg, which NoteFall comes with. Reinstalling NoteFall fixes it."))
}

/// What a media file holds.
#[derive(Debug, Clone, Copy, Default)]
pub struct Probe {
    pub seconds: f64,
    pub has_audio: bool,
}

pub fn probe(path: &Path) -> Result<Probe> {
    let out = command(ffmpeg()?).arg("-hide_banner").arg("-i").arg(path).stdin(Stdio::null()).output()?;
    Ok(parse_probe(&String::from_utf8_lossy(&out.stderr)))
}

fn parse_probe(text: &str) -> Probe {
    let seconds = text
        .split_once("Duration: ")
        .and_then(|(_, r)| r.split([',', ' ', '\n']).next())
        .and_then(|d| d.trim().split(':').try_fold(0.0, |acc, p| p.parse::<f64>().ok().map(|v| acc * 60.0 + v)))
        .unwrap_or(0.0);
    let has_audio = text.lines().any(|l| l.contains("Stream #") && l.contains(": Audio:"));
    Probe { seconds, has_audio }
}

/// Decode any audio or video file to mono samples at `rate` Hz.
pub fn load_audio(path: &Path, rate: u32) -> Result<Vec<f32>> {
    let out = command(ffmpeg()?)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", &rate.to_string(), "-f", "f32le", "-"])
        .stdin(Stdio::null())
        .output()?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !out.status.success() {
        return Err(Error::user(format!("couldn't read the sound in {name}\n{}", tail(&out.stderr))));
    }
    if out.stdout.len() < 4 {
        return Err(Error::user(format!("{name} has no sound to listen to")));
    }
    Ok(out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

/// The end of a program's complaint, short enough to show someone.
pub fn tail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    let from = text.char_indices().rev().nth(799).map_or(0, |(i, _)| i);
    text[from..].to_string()
}

/// A temp file path that's deleted when it goes out of scope.
#[derive(Debug)]
pub struct TempPath(PathBuf);

impl TempPath {
    pub fn new(suffix: &str) -> TempPath {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        TempPath(std::env::temp_dir().join(format!("notefall-{}-{n}{suffix}", std::process::id())))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_length_and_audio_from_ffmpeg() {
        let p = parse_probe("  Duration: 00:01:02.50, start: 0.0\n  Stream #0:1(und): Audio: aac (LC)\n");
        assert_eq!(p.seconds, 62.5);
        assert!(p.has_audio);
        assert!(!parse_probe("Duration: N/A, bitrate: N/A\nStream #0:0: Video: h264").has_audio);
    }
}
