//! The piano networks: where they live, downloading one, and clearing out old ones.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use super::{bytedance::ByteDance, Listener};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    ByteDance,
}

#[derive(Debug, Clone, Copy)]
pub struct Model {
    pub kind: Kind,
    /// what the app calls it
    pub name: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    /// anything smaller than this is a broken download
    pub min_bytes: u64,
}

pub const BYTEDANCE: Model = Model {
    kind: Kind::ByteDance,
    name: "ByteDance piano",
    file: "piano-transcription.onnx",
    url: "https://github.com/Suma-Udd/notefall/releases/download/piano-model/piano-transcription.onnx",
    min_bytes: 50_000_000,
};

/// The one NoteFall listens with.
pub const CURRENT: Model = BYTEDANCE;

/// Every network NoteFall has ever downloaded, so old ones can be found and removed.
const ALL: [Model; 1] = [BYTEDANCE];

/// NoteFall's own folder for networks. The same one the Python app used.
pub fn dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = || var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default();
    if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData").join("Local")).join("NoteFall").join("models")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/NoteFall/models")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")).join("notefall").join("models")
    }
}

fn good(path: &Path, m: &Model) -> bool {
    path.metadata().is_ok_and(|f| f.is_file() && f.len() >= m.min_bytes)
}

/// The network's file, if it's here. $NOTEFALL_PIANO_MODEL points at one somewhere else.
pub fn installed(m: &Model) -> Option<PathBuf> {
    let named = std::env::var_os("NOTEFALL_PIANO_MODEL").map(PathBuf::from).filter(|_| m.kind == CURRENT.kind);
    named.into_iter().chain([dir().join(m.file)]).find(|p| good(p, m))
}

/// Networks from older versions that are still taking up space: (name, file, bytes).
pub fn leftovers() -> Vec<(&'static str, PathBuf, u64)> {
    ALL.iter()
        .filter(|m| m.kind != CURRENT.kind)
        .filter_map(|m| {
            let p = dir().join(m.file);
            Some((m.name, p.clone(), p.metadata().ok()?.len()))
        })
        .collect()
}

/// Delete the networks `leftovers` found. Never touches the current one.
pub fn remove_leftovers() -> Result<()> {
    for (name, path, _) in leftovers() {
        std::fs::remove_file(&path).map_err(|e| Error::user(format!("couldn't delete the {name} model ({e})")))?;
    }
    Ok(())
}

/// Fetch a network once.
pub fn download(m: &Model, progress: &mut dyn FnMut(f64), cancel: &AtomicBool) -> Result<PathBuf> {
    let folder = dir();
    std::fs::create_dir_all(&folder)?;
    let to = folder.join(m.file);
    fetch(m.url, &to, m.min_bytes, progress, cancel).map_err(|e| match e {
        Error::User(why) => Error::user(format!(
            "couldn't download the piano listener ({why}). It's needed once for recordings, \
             so check your internet and try again."
        )),
        e => e,
    })?;
    Ok(to)
}

/// Download `url` to `to`. The file only appears there once it's complete.
pub fn fetch(
    url: &str,
    to: &Path,
    min_bytes: u64,
    progress: &mut dyn FnMut(f64),
    cancel: &AtomicBool,
) -> Result<()> {
    let say = |e: ureq::Error| Error::user(e.to_string());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .timeout_recv_response(Some(std::time::Duration::from_secs(30)))
        .user_agent("NoteFall")
        .build()
        .into();
    let mut resp = agent.get(url).call().map_err(say)?;
    let total = resp.body().content_length().unwrap_or(0);
    let part = to.with_extension(format!("{}.part", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&part)?;
        let mut from = resp.body_mut().with_config().limit(4 << 30).reader();
        let mut buf = vec![0u8; 1 << 18];
        let mut got = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            got += n as u64;
            if total > 0 {
                progress(got as f64 / total as f64);
            }
        }
        file.flush()?;
        drop(file);
        if got < min_bytes || (total > 0 && got != total) {
            return Err(Error::user("the download was cut short"));
        }
        std::fs::rename(&part, to)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// ONNX Runtime, from the library next to the app ($ORT_DYLIB_PATH to use another).
fn runtime() -> Result<&'static ort::environment::Environment> {
    static ENV: OnceLock<std::result::Result<ort::environment::Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| {
        let file = if cfg!(windows) {
            "onnxruntime.dll"
        } else if cfg!(target_os = "macos") {
            "libonnxruntime.dylib"
        } else {
            "libonnxruntime.so"
        };
        let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(file)));
        let path = std::env::var_os("ORT_DYLIB_PATH")
            .map(PathBuf::from)
            .or(beside.filter(|p| p.is_file()))
            .ok_or_else(|| format!("{file} is missing"))?;
        ort::init_from(path).map_err(|e| e.to_string())?.build().map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| Error::user(format!("the piano listener couldn't start ({e}). Reinstalling NoteFall fixes it.")))
}

pub(super) fn session(path: &Path) -> Result<ort::session::Session> {
    let say = |e: String| Error::user(format!("the piano listener couldn't start ({e})"));
    // leave a core for the window, so it stays smooth
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).max(1);
    ort::session::Session::builder(runtime()?)
        .map_err(|e| say(e.to_string()))?
        .with_intra_threads(threads)
        .map_err(|e| say(e.to_string()))?
        .commit_from_file(path)
        .map_err(|e| say(e.to_string()))
}

pub fn open(m: &Model) -> Result<Box<dyn Listener>> {
    let path = installed(m).ok_or_else(|| Error::user("the piano listener isn't downloaded yet"))?;
    match m.kind {
        Kind::ByteDance => Ok(Box::new(ByteDance::open(&path)?)),
    }
}
