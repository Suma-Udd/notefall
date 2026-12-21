//! The piano networks: where they live, downloading one, and clearing out old ones.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::{Error, Result};

const FILE: &str = "piano-transkun.zip";
const URL: &str = "https://github.com/Suma-Udd/notefall/releases/download/piano-model-2/piano-transkun.zip";
const BYTES: u64 = 57_953_143;
const SHA256: &str = "d1bb760e73c4e809f8f8533f33494a046d432f41899b37f0ed288f39a9d1e78e";

/// The network NoteFall listened with before this one.
const OLD: &str = "piano-transcription.onnx";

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

/// The network's file, if it's here. $NOTEFALL_PIANO_MODEL points at one somewhere else.
pub fn installed() -> Option<PathBuf> {
    let named = std::env::var_os("NOTEFALL_PIANO_MODEL").map(PathBuf::from).filter(|p| p.is_file());
    // it only gets this name once it was checked, so the size is enough here
    named.or_else(|| Some(dir().join(FILE)).filter(|p| p.metadata().is_ok_and(|f| f.len() == BYTES)))
}

/// How many bytes the network from an older NoteFall still takes up, if it's there.
pub fn old() -> Option<u64> {
    dir().join(OLD).metadata().ok().filter(|f| f.is_file()).map(|f| f.len())
}

/// Get the new network, then delete the old one. Nothing is deleted if the new one can't be had.
pub fn replace_old(progress: &mut dyn FnMut(f64), cancel: &AtomicBool) -> Result<()> {
    if !dir().join(FILE).metadata().is_ok_and(|f| f.len() == BYTES) {
        download(progress, cancel)?;
    }
    std::fs::remove_file(dir().join(OLD))
        .map_err(|e| Error::user(format!("the new piano listener is ready, but the old one couldn't be deleted ({e})")))
}

/// Fetch the network, once.
pub fn download(progress: &mut dyn FnMut(f64), cancel: &AtomicBool) -> Result<PathBuf> {
    let folder = dir();
    std::fs::create_dir_all(&folder)?;
    let (to, part) = (folder.join(FILE), folder.join(format!("{FILE}.new")));
    let got = fetch(URL, &part, BYTES, progress, cancel).and_then(|()| {
        if sha256(&part)? != SHA256 {
            return Err(Error::user("the file arrived damaged"));
        }
        Ok(std::fs::rename(&part, &to)?)
    });
    if got.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    got.map_err(|e| match e {
        Error::Cancelled => e,
        why => Error::user(format!(
            "couldn't download the piano listener ({why}). It's needed once for recordings, \
             so check your internet and try again."
        )),
    })?;
    Ok(to)
}

fn sha256(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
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
    // trust what the computer trusts, schools and virus scanners often put their own certificate in between
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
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

pub(super) fn session(network: &[u8]) -> Result<ort::session::Session> {
    let say = |e: String| Error::user(format!("the piano listener couldn't start ({e})"));
    // leave a core for the window, so it stays smooth
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).max(1);
    ort::session::Session::builder(runtime()?)
        .map_err(|e| say(e.to_string()))?
        .with_intra_threads(threads)
        .map_err(|e| say(e.to_string()))?
        .commit_from_memory(network)
        .map_err(|e| say(e.to_string()))
}
