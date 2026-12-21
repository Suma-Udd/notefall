//! The NoteFall window. The page in `ui/` is what you see, everything it asks for is here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod update;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use notefall_engine::job::{default_output, is_midi};
use notefall_engine::listen::{self, models, Transcript};
use notefall_engine::media::TempPath;
use notefall_engine::midi::Song;
use notefall_engine::notes::Sustain;
use notefall_engine::render::{Look, Renderer};
use notefall_engine::video::{self, VideoOptions, FORMATS};
use notefall_engine::{synth, theme, Error};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// What a failed command tells the page. An empty message means the user stopped it.
type Reply<T> = Result<T, String>;

fn say(e: Error) -> String {
    match e {
        Error::Cancelled => String::new(),
        e => e.to_string(),
    }
}

/// The song that's open.
struct Loaded {
    path: PathBuf,
    song: Song,
    /// only for recordings
    heard: Option<Transcript>,
}

#[derive(Default)]
struct App {
    song: Mutex<Option<Arc<Loaded>>>,
    preview: Mutex<Option<(u32, Arc<Renderer>)>>,
    /// stops the long job that's running
    cancel: Mutex<Arc<AtomicBool>>,
    /// there's a half written video on the disk while this is on
    writing: AtomicBool,
    last_video: Mutex<Option<PathBuf>>,
}

impl App {
    fn song(&self) -> Reply<Arc<Loaded>> {
        self.song.lock().unwrap().clone().ok_or_else(|| "open a song first".into())
    }

    /// A fresh stop switch for a new long job.
    fn start(&self) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        std::mem::replace(&mut *self.cancel.lock().unwrap(), flag.clone()).store(true, Ordering::Relaxed);
        flag
    }
}

/// The choices that change the picture.
#[derive(Debug, Clone, Deserialize)]
struct Style {
    look: String,
    title: String,
    hands: bool,
    sparks: bool,
    ring: bool,
}

impl Style {
    fn look(&self, s: &Loaded) -> Look {
        Look {
            theme: self.look.clone(),
            title: Some(self.title.clone()),
            sustain: if self.ring { Sustain::Pedal } else { Sustain::Keys },
            hands: self.hands,
            sparks: self.sparks,
            // a recording has no real tempo, so bar lines would be made up
            bar_lines: s.heard.is_none(),
            ..Look::default()
        }
    }
}

/// Run slow work away from the window.
async fn work<T: Send + 'static>(f: impl FnOnce() -> Reply<T> + Send + 'static) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| format!("something went wrong ({e})"))?
}

// opening a song ------------------------------------------------------------------

const RECORDINGS: [&str; 16] = [
    "mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma", "aiff", "mp4", "mov", "mkv", "webm", "avi", "m4v", "3gp",
];
const MIDIS: [&str; 4] = ["mid", "midi", "kar", "smf"];

#[tauri::command]
async fn pick_song(app: AppHandle) -> Option<String> {
    let all: Vec<&str> = MIDIS.iter().chain(&RECORDINGS).copied().collect();
    let pick = app
        .dialog()
        .file()
        .set_title("Choose a song")
        .add_filter("MIDI or piano recording", &all)
        .add_filter("All files", &["*"])
        .blocking_pick_file()?;
    Some(pick.into_path().ok()?.to_string_lossy().into_owned())
}

#[tauri::command]
async fn pick_sound(app: AppHandle) -> Option<String> {
    let pick = app
        .dialog()
        .file()
        .set_title("Choose the sound for your video")
        .add_filter("Recording", &RECORDINGS)
        .blocking_pick_file()?;
    Some(pick.into_path().ok()?.to_string_lossy().into_owned())
}

#[derive(Clone, Serialize)]
struct Step {
    done: f64,
    text: Option<String>,
    fresh: Vec<(f32, f32, u8)>,
}

#[derive(Serialize)]
struct Opened {
    name: String,
    file: String,
    recording: bool,
    /// one line about the song
    note: String,
}

#[tauri::command]
async fn open_song(path: String, on: Channel<Step>, app: State<'_, App>) -> Reply<Opened> {
    let stop = app.start();
    let path = PathBuf::from(path);
    let loaded = work(move || {
        if !path.is_file() {
            return Err("that file isn't there any more".into());
        }
        if is_midi(&path) {
            return Ok(Loaded { song: Song::open(&path).map_err(say)?, heard: None, path });
        }
        let line = |t: &str| {
            let _ = on.send(Step { done: 0.0, text: Some(t.into()), fresh: vec![] });
        };
        let heard = listen::transcribe(
            &path,
            &mut |t| line(t),
            &mut |p| {
                let _ = on.send(Step { done: p.done, text: None, fresh: p.fresh });
            },
            &stop,
        )
        .map_err(say)?;
        let midi = TempPath::new(".mid");
        heard.save_midi(midi.path()).map_err(say)?;
        Ok(Loaded { song: Song::open(midi.path()).map_err(say)?, heard: Some(heard), path })
    })
    .await?;
    if loaded.song.instruments.iter().all(|i| i.is_drum || i.notes.is_empty()) {
        return Err("no piano notes found in that MIDI".into());
    }
    let text = |s: Option<&std::ffi::OsStr>| s.unwrap_or_default().to_string_lossy().into_owned();
    let opened = Opened {
        name: text(loaded.path.file_stem()),
        file: text(loaded.path.file_name()),
        recording: loaded.heard.is_some(),
        note: match &loaded.heard {
            Some(h) => h.summary(),
            None => "A MIDI file, so every note is exact".into(),
        },
    };
    *app.preview.lock().unwrap() = None;
    *app.song.lock().unwrap() = Some(Arc::new(loaded));
    Ok(opened)
}

#[tauri::command]
fn cancel(app: State<'_, App>) {
    app.cancel.lock().unwrap().store(true, Ordering::Relaxed);
}

// pictures --------------------------------------------------------------------------

#[derive(Serialize)]
struct Preview {
    id: u32,
    w: usize,
    h: usize,
    duration: f64,
    /// a good moment to start at
    at: f64,
}

/// Set the live preview up for a look and a size.
#[tauri::command]
async fn preview(id: u32, style: Style, w: usize, h: usize, app: State<'_, App>) -> Reply<Preview> {
    let s = app.song()?;
    let (w, h) = (w.min(2160), h.min(2160));
    let r = work(move || Renderer::new(&s.song, &style.look(&s), w, h, None, 0.0).map_err(say)).await?;
    let info = Preview { id, w: r.stage.w, h: r.stage.h, duration: r.stage.duration, at: r.good_moment() };
    let mut slot = app.preview.lock().unwrap();
    // a newer one may have overtaken this one
    if slot.as_ref().is_none_or(|p| p.0 < id) {
        *slot = Some((id, Arc::new(r)));
    }
    Ok(info)
}

/// One picture of the live preview, as raw RGBA. Empty if that preview is gone.
#[tauri::command]
async fn frame(id: u32, t: f64, app: State<'_, App>) -> Reply<Response> {
    let r = app.preview.lock().unwrap().as_ref().filter(|p| p.0 == id).map(|p| p.1.clone());
    let Some(r) = r else { return Ok(Response::new(vec![])) };
    work(move || {
        r.trim(t);
        Ok(Response::new(r.frame(t).take()))
    })
    .await
}

/// A small still of this song in some look, for the pickers.
#[tauri::command]
async fn still(style: Style, w: usize, h: usize, app: State<'_, App>) -> Reply<Response> {
    let s = app.song()?;
    work(move || {
        let r = Renderer::new(&s.song, &style.look(&s), w.min(800), h.min(800), None, 0.0).map_err(say)?;
        Ok(Response::new(r.frame(r.good_moment()).take()))
    })
    .await
}

#[derive(Serialize)]
struct Choice {
    id: &'static str,
    name: &'static str,
    note: String,
    w: usize,
    h: usize,
}

#[derive(Serialize)]
struct Choices {
    looks: Vec<Choice>,
    formats: Vec<Choice>,
    version: &'static str,
}

#[tauri::command]
fn choices() -> Choices {
    Choices {
        looks: theme::THEMES.iter().map(|t| Choice { id: t.0, name: t.1, note: t.2.into(), w: 0, h: 0 }).collect(),
        formats: FORMATS
            .iter()
            .map(|f| Choice { id: f.0, name: f.1, note: format!("{} × {}", f.2, f.3), w: f.2, h: f.3 })
            .collect(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

// making things -----------------------------------------------------------------------

#[derive(Deserialize)]
struct Recipe {
    style: Style,
    format: String,
    smooth: bool,
    /// "piano", "own" or "none"
    sound: String,
    /// a chosen sound file for "own", the song itself when empty
    sound_file: Option<String>,
}

/// song-notefall.mp4, or song-notefall 2.mp4 when that one exists already.
fn free_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = path.extension().unwrap_or_default().to_string_lossy().into_owned();
    std::iter::once(path.to_path_buf())
        .chain((2..).map(|n| path.with_file_name(format!("{stem} {n}.{ext}"))))
        .find(|p| !p.exists())
        .expect("there's always a next number")
}

#[tauri::command]
async fn create_video(recipe: Recipe, on: Channel<f64>, app: State<'_, App>) -> Reply<String> {
    let s = app.song()?;
    let stop = app.start();
    app.writing.store(true, Ordering::Relaxed);
    let made = work(move || {
        let format = FORMATS.iter().find(|f| f.0 == recipe.format).unwrap_or(&FORMATS[0]);
        let mut opt =
            VideoOptions { width: format.2, height: format.3, fps: if recipe.smooth { 60 } else { 30 }, ..Default::default() };
        let wav = TempPath::new(".wav");
        match recipe.sound.as_str() {
            "none" => {}
            "own" if recipe.sound_file.is_some() => opt.audio = recipe.sound_file.map(PathBuf::from),
            "own" if s.heard.is_some() => {
                opt.audio = Some(s.path.clone());
                opt.audio_end = s.heard.as_ref().and_then(|h| h.music_end);
            }
            _ => {
                synth::synth(&s.song, wav.path()).map_err(say)?;
                opt.audio = Some(wav.path().to_path_buf());
            }
        }
        let out = free_name(&default_output(&s.path));
        let tell = |f: f64| {
            let _ = on.send(f);
        };
        video::render(&s.song, &recipe.style.look(&s), &opt, &out, tell, &stop).map_err(say)?;
        Ok(out)
    })
    .await;
    app.writing.store(false, Ordering::Relaxed);
    let out = made?;
    *app.last_video.lock().unwrap() = Some(out.clone());
    Ok(out.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

/// Save the notes. None when the user closed the dialog.
#[tauri::command]
async fn save_midi(handle: AppHandle, app: State<'_, App>) -> Reply<Option<String>> {
    let s = app.song()?;
    let name = format!("{}.mid", s.path.file_stem().unwrap_or_default().to_string_lossy());
    let mut dialog = handle.dialog().file().set_title("Save the notes as MIDI").add_filter("MIDI file", &["mid"]);
    if let Some(folder) = s.path.parent() {
        dialog = dialog.set_directory(folder);
    }
    let Some(to) = dialog.set_file_name(name).blocking_save_file().and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    match &s.heard {
        Some(h) => h.save_midi(&to).map_err(say)?,
        None if to == s.path => {}
        None => {
            std::fs::copy(&s.path, &to).map_err(|e| format!("couldn't save the MIDI there ({e})"))?;
        }
    }
    Ok(Some(to.file_name().unwrap_or_default().to_string_lossy().into_owned()))
}

#[tauri::command]
fn play_video(handle: AppHandle, app: State<'_, App>) -> Reply<()> {
    let path = app.last_video.lock().unwrap().clone().ok_or("there's no video yet")?;
    handle.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| format!("couldn't open it ({e})"))
}

#[tauri::command]
fn show_video(handle: AppHandle, app: State<'_, App>) -> Reply<()> {
    let path = app.last_video.lock().unwrap().clone().ok_or("there's no video yet")?;
    handle.opener().reveal_item_in_dir(path).map_err(|e| format!("couldn't show it ({e})"))
}

// settings and housekeeping --------------------------------------------------------------

fn settings_file(handle: &AppHandle) -> Option<PathBuf> {
    Some(handle.path().app_config_dir().ok()?.join("settings.json"))
}

#[tauri::command]
fn load_settings(handle: AppHandle) -> serde_json::Value {
    settings_file(&handle)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn save_settings(handle: AppHandle, settings: serde_json::Value) {
    // losing a preference is no reason to bother anyone
    if let Some(p) = settings_file(&handle) {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, settings.to_string());
    }
}

/// Megabytes the piano listener of an older NoteFall still takes up.
#[tauri::command]
fn old_model() -> Option<u64> {
    models::old().map(|bytes| (bytes / 1_000_000).max(1))
}

/// Get the new piano listener and delete the old one.
#[tauri::command]
async fn replace_old_model(on: Channel<f64>) -> Reply<()> {
    work(move || {
        let mut tell = |f| {
            let _ = on.send(f);
        };
        models::replace_old(&mut tell, &AtomicBool::new(false)).map_err(say)
    })
    .await
}

/// A song given on the command line, like with "Open with NoteFall".
#[tauri::command]
fn first_song() -> Option<String> {
    let path = std::env::args_os().nth(1)?;
    Path::new(&path).is_file().then(|| path.to_string_lossy().into_owned())
}

fn main() -> ExitCode {
    // with options it works like the command line version, with just a file it opens it
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() > 1 || args.first().is_some_and(|a| a.to_string_lossy().starts_with("--")) {
        return notefall_engine::cli::main();
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            pick_song,
            pick_sound,
            open_song,
            cancel,
            preview,
            frame,
            still,
            choices,
            create_video,
            save_midi,
            play_video,
            show_video,
            load_settings,
            save_settings,
            old_model,
            replace_old_model,
            first_song,
            update::check_update,
            update::install_update,
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => {
            app.run(|handle, event| {
                if let tauri::RunEvent::Exit = event {
                    // closed in the middle of a video: let it clean up what it started
                    let app = handle.state::<App>();
                    app.cancel.lock().unwrap().store(true, Ordering::Relaxed);
                    for _ in 0..60 {
                        if !app.writing.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
            });
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("NoteFall couldn't open its window: {e}");
            ExitCode::FAILURE
        }
    }
}
