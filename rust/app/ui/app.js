'use strict';

const { invoke, Channel } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const all = (q, from = document) => [...from.querySelectorAll(q)];
const body = document.body;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// What the user picked. Kept between starts, except the title and the sound file.
const set = {
  look: 'midnight', format: 'phone', hands: true, sparks: true, smooth: true, ring: false, dark: true,
  title: '', sound: 'piano', soundFile: null,
};
let formats = [], looks = [], song = null, tray = null;

const shape = () => formats.find((f) => f.id === set.format);
const style = (over) => ({ look: set.look, title: set.title.trim(), hands: set.hands, sparks: set.sparks, ring: set.ring, ...over });
const channel = (f) => Object.assign(new Channel(), { onmessage: f });

function save() {
  const { title, sound, soundFile, ...keep } = set;
  invoke('save_settings', { settings: keep });
}

let toastTimer;
function toast(text, ms = 4500) {
  if (!text) return;
  $('toast').textContent = text;
  $('toast').classList.add('on');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('toast').classList.remove('on'), ms);
}

// screens ----------------------------------------------------------------------------

function show(screen) {
  body.dataset.screen = screen;
  if (screen !== 'edit') openTray(null);
  if (screen === 'edit') sizes();
  layout();
}
const on = (...screens) => screens.includes(body.dataset.screen);
const working = () => on('listening', 'creating');

/** Fit the video between the title bar and whatever is open below it. */
function layout() {
  if (!formats.length) return;
  const f = shape();
  const room = { w: innerWidth - 96, h: innerHeight - 48 - 128 - trayHeight() };
  const k = Math.min(room.w / f.w, room.h / f.h);
  body.style.setProperty('--vw', Math.round(f.w * k) + 'px');
  body.style.setProperty('--vh', Math.round(f.h * k) + 'px');
}

// the live preview --------------------------------------------------------------------

const live = { id: 0, w: 0, h: 0, duration: 0, t: 0, playing: true, ready: false };
let front = $('a'), back = $('b'), remake;
const small = document.createElement('canvas');

/** Draw the preview in the size it's shown at without open trays, so opening one costs nothing. */
function sizes() {
  const f = shape();
  const k = Math.min((innerWidth - 96) / f.w, (innerHeight - 176) / f.h, 1) * Math.min(devicePixelRatio, 1.5);
  const even = (v) => Math.max(2, Math.round(v / 2) * 2);
  const w = even(f.w * k), h = even(f.h * k);
  if (live.ready && live.madeFor === key(w, h)) return;
  clearTimeout(remake);
  remake = setTimeout(() => makePreview(w, h), live.ready ? 60 : 0);
}
const key = (w, h) => JSON.stringify([w, h, song?.n, style()]);

async function makePreview(w, h) {
  if (!song) return;
  const id = ++live.id, made = key(w, h), first = !live.ready;
  live.madeFor = made;
  try {
    const p = await invoke('preview', { id, style: style(), w, h });
    if (id !== live.id) return;
    const t = first ? p.at : Math.min(live.t, p.duration - 0.1);
    const pixels = await invoke('frame', { id, t });
    if (id !== live.id || !pixels.byteLength) return;
    // the new picture comes up over the old one
    [front, back] = [back, front];
    front.width = p.w;
    front.height = p.h;
    paint(pixels, p);
    front.style.zIndex = 1;
    back.style.zIndex = 0;
    front.classList.add('on');
    const old = back;
    setTimeout(() => old !== front && old.classList.remove('on'), 500);
    Object.assign(live, { w: p.w, h: p.h, duration: p.duration, t, ready: true, shown: id });
    if (first) light(1);
    swatch();
  } catch (e) {
    if (id === live.id) toast(e);
  }
}

function paint(pixels, p) {
  front.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(pixels), p.w, p.h), 0, 0);
}

/** Asks for one picture after another, so a slow computer drops frames instead of falling behind. */
async function play() {
  let last = performance.now(), washed = 0;
  for (;;) {
    const now = await new Promise(requestAnimationFrame);
    const step = Math.min((now - last) / 1000, 0.1);
    last = now;
    const moving = live.ready && live.playing && live.shown === live.id && on('edit', 'done', 'found') && !document.hidden;
    if (!moving) continue;
    live.t = (live.t + step) % live.duration;
    const id = live.id;
    try {
      const pixels = await invoke('frame', { id, t: live.t });
      if (id !== live.id || !pixels.byteLength) continue;
      paint(pixels, live);
    } catch {
      await wait(500);
    }
    if (now - washed > 120) {
      washed = now;
      light();
    }
  }
}

/** The video's colours fall softly on the room around it. */
function light(strength = 0.25) {
  const wash = $('wash'), c = wash.getContext('2d', { willReadFrequently: true });
  c.globalAlpha = strength;
  c.drawImage(front, 0, 0, wash.width, wash.height);
  const px = c.getImageData(0, 0, wash.width, wash.height).data;
  let sum = 0;
  for (let i = 0; i < px.length; i += 64) sum += px[i] + px[i + 1] + px[i + 2];
  const pale = sum / (px.length / 64) / 765 > 0.5;
  body.style.setProperty('--spill', set.dark ? (pale ? 0.12 : 0.85) : pale ? 0.4 : 0.12);
}

/** The little round picture on the Look button. */
function swatch() {
  const pic = $('look-pic'), side = Math.min(front.width, front.height * 0.5);
  pic.getContext('2d').drawImage(front, (front.width - side) / 2, front.height * 0.35, side, side, 0, 0, pic.width, pic.height);
}

// dots, only while it's working -----------------------------------------------------------

const dots = { cols: 54, rows: 96, sheet: null, notes: [], done: 0, shown: 0 };

function dotsStart() {
  const f = shape(), c = $('dots');
  const across = Math.sqrt(54 * 96 * f.w / f.h);
  dots.cols = Math.round(across);
  dots.rows = Math.round(across * f.h / f.w);
  const cell = Math.ceil(1100 / Math.max(dots.cols, dots.rows));
  c.width = dots.cols * cell;
  c.height = dots.rows * cell;
  Object.assign(dots, { cell, notes: [], done: 0, shown: 0 });
  dots.sheet = sheet();
  c.classList.remove('off');
}

function dotsStop() {
  $('dots').classList.add('off');
}

/** A sheet with a round hole for every dot. Laid over big pixels it turns them into dots, for almost no work. */
function sheet() {
  const { cols, rows, cell } = dots, c = document.createElement('canvas');
  c.width = cols * cell;
  c.height = rows * cell;
  const g = c.getContext('2d');
  g.fillStyle = '#0b0b0b';
  g.fillRect(0, 0, c.width, c.height);
  g.globalCompositeOperation = 'destination-out';
  g.beginPath();
  for (let y = 0; y < rows; y++) {
    for (let x = 0; x < cols; x++) {
      g.moveTo((x + 0.86) * cell, (y + 0.5) * cell);
      g.arc((x + 0.5) * cell, (y + 0.5) * cell, cell * 0.36, 0, 7);
    }
  }
  g.fill();
  return c;
}

/** Colour in what's on the small canvas, one pixel for each dot, and show it. */
function dotsShow() {
  const c = $('dots').getContext('2d');
  c.imageSmoothingEnabled = false;
  c.drawImage(small, 0, 0, c.canvas.width, c.canvas.height);
  c.drawImage(dots.sheet, 0, 0);
}

function smallCanvas() {
  small.width = dots.cols;
  small.height = dots.rows;
  return small.getContext('2d', { willReadFrequently: true });
}

/** Listening: the notes appear along the recording, left to right, as they're heard. */
function drawHeard() {
  const { cols, rows } = dots, c = smallCanvas(), edge = dots.shown * cols;
  c.fillStyle = '#1f1f1f';
  c.fillRect(0, 0, cols, rows);
  if (dots.shown < 1) {
    c.fillStyle = '#6a6a6a';
    c.fillRect(Math.floor(edge), 0, 1, rows);
  }
  c.fillStyle = '#fff';
  for (const [from, to, pitch] of dots.notes) {
    const x = Math.floor(from * cols);
    const end = Math.ceil(Math.min(Math.max(Math.ceil(to * cols), x + 1), edge));
    if (end > x) c.fillRect(x, Math.round((1 - (pitch - 21) / 87) * (rows - 13)) + 6, end - x, 1);
  }
  dotsShow();
}

/** Creating: the picture itself in dots, filling up from the bottom like the video does. */
function drawPicture() {
  const { cols, rows } = dots, c = smallCanvas();
  c.imageSmoothingQuality = 'high';
  c.drawImage(front, 0, 0, cols, rows);
  c.fillStyle = '#262626';
  c.fillRect(0, 0, cols, Math.round(rows * (1 - dots.shown)));
  dotsShow();
}

async function dotsLoop() {
  let last = 0;
  for (;;) {
    const now = await new Promise(requestAnimationFrame);
    if (!working() || now - last < 33) continue;
    last = now;
    // the engine reports in steps, the screen glides between them
    dots.shown += (dots.done - dots.shown) * 0.08;
    if (dots.done - dots.shown < 0.002) dots.shown = dots.done;
    percent(dots.shown);
    on('listening') ? drawHeard() : drawPicture();
  }
}

function percent(f) {
  const p = Math.floor(f * 100);
  $('pct').textContent = p + '%';
  $('pct').setAttribute('aria-valuenow', p);
}

/** Let the last bit of progress be seen before moving on. */
async function finish() {
  dots.done = 1;
  await wait(650);
}

// songs -------------------------------------------------------------------------------------

let job = 0;

async function openSong(path) {
  if (!path || on('creating')) return;
  const mine = ++job, before = body.dataset.screen === 'listening' ? (song ? 'edit' : 'empty') : body.dataset.screen;
  const recording = !/\.(mid|midi|kar|smf)$/i.test(path);
  if (recording) {
    show('listening');
    dotsStart();
    $('doing').textContent = 'Getting ready';
  }
  const news = channel((s) => {
    if (mine !== job) return;
    if (s.text) {
      $('doing').textContent = s.text;
      dots.done = dots.shown = 0;
    } else {
      dots.done = s.done;
      dots.notes.push(...s.fresh);
    }
  });
  try {
    const got = await invoke('open_song', { path, on: news });
    if (mine !== job) return;
    song = { ...got, n: mine };
    Object.assign(live, { ready: false, playing: true });
    set.title = '';
    set.sound = got.recording ? 'own' : 'piano';
    set.soundFile = null;
    fill();
    makeStills();
    if (recording) await finish();
    show(recording ? 'found' : 'edit');
    if (recording) sizes();
    await until(() => live.ready || !song);
    dotsStop();
    $('video').classList.remove('is-paused');
  } catch (e) {
    if (mine !== job) return;
    dotsStop();
    show(before);
    toast(e, 7000);
  }
}

async function until(f) {
  for (let i = 0; i < 200 && !f(); i++) await wait(50);
}

function stop() {
  const listening = on('listening');
  job++;
  invoke('cancel');
  dotsStop();
  show(listening && !song ? 'empty' : 'edit');
}

async function createVideo() {
  const mine = ++job;
  live.playing = false;
  dotsStart();
  show('creating');
  $('doing').textContent = 'Creating your video';
  let asked = false;
  const news = channel(async (f) => {
    if (mine !== job) return;
    dots.done = f;
    if (asked) return;
    asked = true;
    // now and then a picture from where it is, without taking power from the video
    const id = live.id, t = f * (live.duration - 0.1);
    const pixels = await invoke('frame', { id, t }).catch(() => null);
    if (mine === job && id === live.id && pixels?.byteLength) {
      paint(pixels, live);
      live.t = t;
    }
    await wait(700);
    asked = false;
  });
  const recipe = {
    style: style(), format: set.format, smooth: set.smooth,
    sound: set.sound, sound_file: set.soundFile,
  };
  try {
    const name = await invoke('create_video', { recipe, on: news });
    if (mine !== job) return;
    await finish();
    show('done');
    live.t = 0;
    toast('Saved as ' + name);
  } catch (e) {
    if (mine !== job) return;
    show('edit');
    toast(e, 7000);
  }
  dotsStop();
  live.playing = true;
  $('video').classList.remove('is-paused');
}

// the bar --------------------------------------------------------------------------------------

const GLYPHS = {
  piano: 'M3 8v2M6 5v8M9 2.500v13M12 6v6M15 8v2',
  own: 'M2 9h2l2-5 3 10 3-7 1.500 2H16',
  none: 'M3 9h12',
};
const WAVES = {
  piano: Array.from({ length: 13 }, (_, i) => `M${6 + i * 10} 18v0`).map((_, i) => {
    const h = 15 * Math.exp(-(i % 5) / 1.8) + 1;
    return `M${6 + i * 10} ${18 - h}v${2 * h}`;
  }).join(''),
  own: 'M2 18c5 0 5-12 10-12s5 24 10 24 5-20 10-20 5 14 10 14 5-22 10-22 5 28 10 28 5-20 10-20 5 13 10 13 5-9 10-9 5 6 10 6 5-3 10-3 8 1 20 1',
  none: 'M2 18h128',
};

const trayHeight = () => (tray ? all(`[data-tray=${tray}]`)[0].offsetHeight : 0);

function openTray(name) {
  tray = tray === name ? null : name;
  for (const p of all('[data-tray]')) p.classList.toggle('open', p.dataset.tray === tray);
  for (const b of all('[data-open]')) b.setAttribute('aria-expanded', b.dataset.open === tray);
  body.style.setProperty('--tray', trayHeight() + 'px');
  layout();
}

const button = (html, act) => {
  const b = document.createElement('button');
  b.innerHTML = html;
  b.addEventListener('click', act);
  return b;
};

function build() {
  const tile = (o, kind) => {
    const b = button('<span><canvas></canvas></span>', () => pick(kind, o.id));
    b.className = 'tile';
    b.dataset.id = o.id;
    b.append(o.name);
    if (kind === 'format') b.append(Object.assign(document.createElement('em'), { textContent: o.note }));
    if (kind === 'format') all('span', b)[0].style.width = Math.round(128 * o.w / o.h) + 'px';
    return b;
  };
  all('[data-tray=look]')[0].append(...looks.map((l) => tile(l, 'look')));
  all('[data-tray=format]')[0].append(...formats.map((f) => tile(f, 'format')));
  all('[data-tray=sound]')[0].append(...['piano', 'own', 'none'].map((id) => {
    const name = { piano: 'Piano', own: 'Recording', none: 'None' }[id];
    const b = button(`<svg viewBox="0 0 132 36"><path d="${WAVES[id]}"/></svg>${name}<small></small>`, () => pickSound(id));
    b.className = 'b';
    b.dataset.id = id;
    return b;
  }));
}

/** Put every choice on the screen. */
function fill() {
  body.className = set.dark ? 'dark' : 'light';
  for (const b of all('[data-tray=look] .tile')) b.setAttribute('aria-pressed', b.dataset.id === set.look);
  for (const b of all('[data-tray=format] .tile')) b.setAttribute('aria-pressed', b.dataset.id === set.format);
  for (const b of all('[data-flip]')) b.setAttribute('aria-checked', set[b.dataset.flip]);
  for (const b of all('[data-mode]')) b.setAttribute('aria-pressed', (b.dataset.mode === 'dark') === set.dark);
  const f = shape(), k = 14 / Math.max(f.w, f.h);
  $('shape').style.cssText = `width:${Math.round(f.w * k)}px;height:${Math.round(f.h * k)}px`;
  $('format-name').textContent = f.name;
  $('look-name').textContent = looks.find((l) => l.id === set.look).name;
  $('sound-name').textContent = { piano: 'Piano', own: 'Recording', none: 'No sound' }[set.sound];
  $('sound-glyph').setAttribute('d', GLYPHS[set.sound]);
  if (!song) return;
  const own = set.soundFile ? set.soundFile.split(/[\\/]/).pop() : song.recording ? 'The sound of your file' : 'Choose a file';
  for (const b of all('[data-tray=sound] .b')) {
    b.setAttribute('aria-pressed', b.dataset.id === set.sound);
    all('small', b)[0].textContent = { piano: 'Played from the notes', own, none: 'A silent video' }[b.dataset.id];
  }
  $('name').textContent = $('file').textContent = song.name;
  $('note').textContent = song.note;
  $('heard').textContent = song.note.split(/[,.]/)[0];
  $('midi').hidden = !song.recording;
  if ($('title') !== document.activeElement) $('title').value = set.title;
}

function pick(kind, id) {
  if (set[kind] === id) return;
  set[kind] = id;
  save();
  fill();
  layout();
  sizes();
  makeStills();
}

async function pickSound(id) {
  // a MIDI has no sound of its own, and pressing it again picks another file
  if (id === 'own' && (!song.recording || set.sound === 'own')) {
    const path = await invoke('pick_sound');
    if (!path) return;
    set.soundFile = path;
  }
  set.sound = id;
  fill();
}

/** The pictures in the pickers are this song, in every look and shape. */
let stills = 0;
async function makeStills() {
  const mine = ++stills;
  await wait(500);
  const jobs = [
    ...all('[data-tray=look] .tile').map((b) => [b, { look: b.dataset.id }, shape()]),
    ...all('[data-tray=format] .tile').map((b) => [b, {}, formats.find((f) => f.id === b.dataset.id)]),
  ];
  for (const [b, over, f] of jobs) {
    const want = JSON.stringify([song.n, style(over), f.id]);
    if (b.dataset.made === want) continue;
    while (working()) await wait(300);
    if (mine !== stills) return;
    const k = 300 / Math.max(f.w, f.h), w = Math.round(f.w * k / 2) * 2, h = Math.round(f.h * k / 2) * 2;
    const pixels = await invoke('still', { style: style(over), w, h }).catch(() => null);
    if (mine !== stills || !pixels) return;
    const c = all('canvas', b)[0];
    c.width = w;
    c.height = h;
    c.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(pixels), w, h), 0, 0);
    c.classList.add('on');
    b.dataset.made = want;
  }
}

// updates and the old piano listener -----------------------------------------------------------

let update = null, updating = false;

async function lookForUpdate(asked) {
  if (updating) return;
  const b = $('update');
  if (update) {
    updating = true;
    try {
      await invoke('install_update', { on: channel((f) => (b.textContent = `Downloading ${Math.floor(f * 100)}%`)) });
      b.textContent = 'Installing';
    } catch (e) {
      updating = false;
      b.textContent = `Update to ${update.version}`;
      toast(e, 7000);
    }
    return;
  }
  if (asked) b.textContent = 'Checking';
  try {
    update = await invoke('check_update');
    b.textContent = update ? `Update to ${update.version}` : asked ? 'Up to date' : 'Check for updates';
    if (update && !asked) toast(`NoteFall ${update.version} is out. You'll find it under the three dots.`, 7000);
  } catch {
    b.textContent = 'Check for updates';
    if (asked) toast("Couldn't check for updates. Are you online?");
  }
}

async function oldModel() {
  const mb = await invoke('old_model');
  $('old').hidden = !mb;
  if (mb) all('span', $('old'))[0].textContent = `There's a better piano listener now. The old one still takes up ${mb} MB.`;
  if (tray === 'more') body.style.setProperty('--tray', trayHeight() + 'px');
}

async function replaceModel(b) {
  if (b.disabled) return;
  b.disabled = true;
  try {
    await invoke('replace_old_model', { on: channel((f) => (b.textContent = `Getting it ${Math.floor(f * 100)}%`)) });
    toast('Done, the new piano listener is in and the old one is gone');
  } catch (e) {
    toast(e, 7000);
  }
  b.disabled = false;
  b.textContent = 'Replace it';
  oldModel().then(layout);
}

// everything you can press --------------------------------------------------------------------

const actions = {
  pick: async () => openSong(await invoke('pick_song')),
  edit: () => show('edit'),
  create: createVideo,
  play: () => invoke('play_video').catch(toast),
  show: () => invoke('show_video').catch(toast),
  midi: async () => {
    try {
      const name = await invoke('save_midi');
      if (name) toast('Saved ' + name);
    } catch (e) {
      toast(e, 7000);
    }
  },
  update: () => lookForUpdate(true),
  clean: replaceModel,
};

function togglePlay() {
  if (!on('edit')) return;
  live.playing = !live.playing;
  $('video').classList.toggle('is-paused', !live.playing);
  $('video').setAttribute('aria-label', live.playing ? 'Pause preview' : 'Play preview');
}

function wire() {
  for (const b of all('[data-do]')) b.addEventListener('click', () => actions[b.dataset.do](b));
  for (const b of all('[data-open]')) b.addEventListener('click', () => openTray(b.dataset.open));
  for (const b of all('[data-flip]')) {
    b.addEventListener('click', () => {
      set[b.dataset.flip] = !set[b.dataset.flip];
      save();
      fill();
      sizes();
    });
  }
  for (const b of all('[data-mode]')) {
    b.addEventListener('click', () => {
      set.dark = b.dataset.mode === 'dark';
      save();
      fill();
    });
  }
  $('title').addEventListener('input', () => {
    set.title = $('title').value;
    clearTimeout(remake);
    remake = setTimeout(sizes, 250);
  });
  $('video').addEventListener('click', togglePlay);
  $('stop').addEventListener('click', stop);
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape') working() ? stop() : openTray(null);
    if (e.key === ' ' && !e.target.closest('input,button')) togglePlay();
  });
  // no browser menu, this is an app
  addEventListener('contextmenu', (e) => e.target.closest('input') || e.preventDefault());

  let resized;
  addEventListener('resize', () => {
    layout();
    clearTimeout(resized);
    resized = setTimeout(() => song && sizes(), 250);
  });

  const win = window.__TAURI__.window.getCurrentWindow();
  $('min').addEventListener('click', () => win.minimize());
  $('max').addEventListener('click', () => win.toggleMaximize());
  $('close').addEventListener('click', () => win.close());

  const drop = all('.drop')[0];
  listen('tauri://drag-enter', () => working() || drop.classList.add('on'));
  listen('tauri://drag-leave', () => drop.classList.remove('on'));
  listen('tauri://drag-drop', (e) => {
    drop.classList.remove('on');
    if (!working()) openSong(e.payload.paths[0]);
  });
  return win;
}

async function start() {
  const [choices, saved] = await Promise.all([invoke('choices'), invoke('load_settings')]);
  ({ looks, formats } = choices);
  for (const k of Object.keys(set)) if (typeof saved?.[k] === typeof set[k]) set[k] = saved[k];
  if (!looks.some((l) => l.id === set.look)) set.look = looks[0].id;
  if (!shape()) set.format = formats[0].id;
  $('version').textContent = 'NoteFall ' + choices.version;
  build();
  fill();
  const win = wire();
  layout();
  play();
  dotsLoop();
  oldModel();
  await document.fonts.ready;
  win.show();
  lookForUpdate(false);
  openSong(await invoke('first_song'));
}

start();
