//! Finds a newer NoteFall on GitHub and installs it.
//!
//! The installer is downloaded and run quietly. It closes NoteFall, updates it
//! in place and opens it again.

use std::sync::atomic::AtomicBool;

use notefall_engine::listen::models::fetch;
use notefall_engine::media;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::AppHandle;

const LATEST: &str = "https://api.github.com/repos/Suma-Udd/notefall/releases/latest";

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Update {
    version: String,
    url: String,
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut n = version.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    Some([n.next()??, n.next()??, n.next()??])
}

/// The update in a release, if it's newer than `current` and made for this computer.
fn pick(r: &Release, current: &str) -> Option<Update> {
    if r.draft || r.prerelease || parts(&r.tag_name)? <= parts(current)? {
        return None;
    }
    let setup = r.assets.iter().find(|a| a.name.to_lowercase().ends_with("-setup.exe"))?;
    Some(Update { version: r.tag_name.trim_start_matches('v').into(), url: setup.browser_download_url.clone() })
}

fn latest() -> Result<Release, String> {
    let file = media::TempPath::new(".json");
    fetch(LATEST, file.path(), 2, &mut |_| {}, &AtomicBool::new(false)).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(file.path()).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_update() -> Result<Option<Update>, String> {
    tauri::async_runtime::spawn_blocking(|| Ok(pick(&latest()?, env!("CARGO_PKG_VERSION"))))
        .await
        .map_err(|e| e.to_string())?
}

/// Looks the release up again instead of trusting a link from the page.
#[tauri::command]
pub async fn install_update(handle: AppHandle, on: Channel<f64>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let update = pick(&latest()?, env!("CARGO_PKG_VERSION")).ok_or("NoteFall is already up to date")?;
        let to = std::env::temp_dir().join(format!("NoteFall-{}-Setup.exe", update.version));
        let mut tell = |f| {
            let _ = on.send(f);
        };
        fetch(&update.url, &to, 1_000_000, &mut tell, &AtomicBool::new(false))
            .map_err(|e| format!("couldn't download the update ({e})"))?;
        media::command(&to)
            .args(["/SILENT", "/SP-", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"])
            .spawn()
            .map_err(|e| format!("couldn't start the installer ({e})"))?;
        handle.exit(0);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, files: &[&str]) -> Release {
        let assets = files.iter().map(|f| Asset { name: f.to_string(), browser_download_url: format!("x/{f}") });
        Release { tag_name: tag.into(), draft: false, prerelease: false, assets: assets.collect() }
    }

    #[test]
    fn offers_only_newer_windows_releases() {
        let files = ["NoteFall-7.2.0-mac-arm64.dmg", "NoteFall-7.2.0-windows-x64-Setup.exe"];
        assert_eq!(pick(&release("v7.2.0", &files), "7.1.0").unwrap().url, "x/NoteFall-7.2.0-windows-x64-Setup.exe");
        assert_eq!(pick(&release("v7.10.0", &files), "7.9.0").unwrap().version, "7.10.0");
        assert_eq!(pick(&release("v7.1.0", &files), "7.1.0"), None);
        assert_eq!(pick(&release("v0.6.1", &files), "7.1.0"), None);
        assert_eq!(pick(&release("v7.2.0", &files[..1]), "7.1.0"), None);
        assert_eq!(pick(&release("piano-model", &files), "7.1.0"), None);
    }
}
