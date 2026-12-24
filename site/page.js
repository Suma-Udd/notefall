{
const $ = s => document.querySelector(s), root = document.documentElement;
const LOOKS = [['moonlit', 'Moonlit'], ['default', 'Midnight'], ['sunset', 'Sunset'], ['ocean', 'Ocean'], ['neon', 'Neon'], ['gold', 'Gold'],
  ['paper', 'Paper'], ['watercolour', 'Watercolour'], ['washi', 'Journal'], ['riso', 'Riso print']];
const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
const tall = matchMedia('(max-width: 640px)');
const tune = $('#tune'), stage = $('#stage'), sound = $('#sound'), tray = $('#tray');
let look = 'moonlit', main = null;

/* ---- the top video ---- */
const make = src => {
  const v = document.createElement('video');
  v.muted = v.playsInline = v.loop = true;
  v.setAttribute('muted', ''); v.setAttribute('playsinline', '');
  v.preload = 'auto';
  v.src = src;
  return v;
};
const file = shape => `video/${look}-${shape}.mp4`;
const moving = () => !calm || !tune.paused;
const start = v => { if (moving()) v.play().catch(() => {}); };

/* the new look fades in at the same beat, then the old one goes */
function show() {
  const old = main, v = make(file(tall.matches ? 'tall' : 'wide'));
  v.poster = `img/first-${look}-${tall.matches ? 'tall' : 'wide'}.jpg`;
  main = v;
  stage.append(v);
  const now = () => tune.paused ? (old ? old.currentTime : 0) : tune.currentTime;
  v.addEventListener('loadedmetadata', () => { if (now()) v.currentTime = now(); start(v); }, { once: true });
  const ready = () => {
    if (main !== v) return v.remove();
    v.classList.add('on');
    for (const o of [...stage.children]) if (o !== v) setTimeout(() => o.remove(), 700);
  };
  if (old) v.addEventListener('canplay', ready, { once: true }); else ready();
}
tall.addEventListener('change', show);

/* ---- looks ---- */
tray.innerHTML = LOOKS.map(([id, name]) =>
  `<button type="button" id="look-${id}" data-id="${id}" aria-pressed="${id === look}" aria-label="${name}"><img src="img/look-${id}.webp" width="176" height="272" alt=""></button>`).join('');
tray.addEventListener('click', e => {
  const b = e.target.closest('button');
  if (!b || b.dataset.id === look) return;
  look = b.dataset.id;
  root.dataset.look = look;
  for (const x of tray.children) x.setAttribute('aria-pressed', x === b);
  $('#look-now').textContent = LOOKS.find(l => l[0] === look)[1];
  $('meta[name=theme-color]').content = getComputedStyle(root).getPropertyValue('--bg').trim();
  show();
  if (scanVideo) loadScan();
});

/* ---- sound: one piano track, the picture follows it ---- */
const label = on => {
  sound.setAttribute('aria-pressed', on);
  sound.lastElementChild.textContent = on ? 'Turn sound off' : 'Play with sound';
};
sound.addEventListener('click', async () => {
  if (!tune.paused) { tune.pause(); if (calm) main.pause(); return label(false); }
  try {
    tune.currentTime = 0;
    await tune.play();
    main.currentTime = tune.currentTime;
    start(main);
    label(true);
  } catch { label(false); }
});
setInterval(() => {
  if (tune.paused || !main || main.readyState < 3) return;
  const len = main.duration;
  let off = tune.currentTime - main.currentTime;
  off -= Math.round(off / len) * len;
  if (Math.abs(off) > .3) { main.currentTime = tune.currentTime % len; main.playbackRate = 1; }
  else main.playbackRate = Math.abs(off) > .04 ? 1 + Math.sign(off) * .06 : 1;
}, 400);
document.addEventListener('visibilitychange', () => {
  if (document.hidden) { if (!tune.paused) { tune.pause(); label(false); } }
  else if (main) start(main);
});

/* ---- dots and picture ---- */
const scan = $('#scan'), line = $('#line');
let scanVideo = null, seen = false, touched = calm;
function loadScan() {
  const v = make(file('tall'));
  v.poster = `img/first-${look}-tall.jpg`;
  $('.scan-pic').replaceChildren(v);
  scanVideo = v;
  if (seen && !calm) v.play().catch(() => {});
}
line.addEventListener('input', () => { touched = true; scan.style.setProperty('--y', line.value + '%'); });
/* a tap anywhere puts the line there, a range input alone only reads sideways */
const drag = e => {
  const r = scan.getBoundingClientRect();
  touched = true;
  line.value = Math.max(0, Math.min(100, (e.clientY - r.top) / r.height * 100));
  scan.style.setProperty('--y', line.value + '%');
};
line.addEventListener('pointerdown', e => {
  const near = Math.abs(e.clientY - $('.scan-line').getBoundingClientRect().top) < 40;
  if (e.pointerType === 'touch' && !near) return;
  e.preventDefault(); line.focus({ preventScroll: true }); line.setPointerCapture(e.pointerId); drag(e);
});
line.addEventListener('pointermove', e => { if (line.hasPointerCapture(e.pointerId)) drag(e); });
line.addEventListener('touchmove', e => { if (Math.abs(e.touches[0].clientY - $('.scan-line').getBoundingClientRect().top) < 60) e.preventDefault(); }, { passive: false });
const drift = t => {
  if (!seen || touched) return;
  const y = 48 + 26 * Math.sin(t / 2600);
  line.value = y;
  scan.style.setProperty('--y', y + '%');
  requestAnimationFrame(drift);
};
new IntersectionObserver(([e]) => {
  seen = e.isIntersecting;
  if (seen && !scanVideo) loadScan();
  if (!scanVideo) return;
  if (seen && !calm) { scanVideo.play().catch(() => {}); requestAnimationFrame(drift); }
  else scanVideo.pause();
}, { rootMargin: '200px' }).observe(scan);

/* no point drawing the top video while it's out of sight, unless you hear it */
new IntersectionObserver(([e]) => {
  if (!main) return;
  if (e.isIntersecting) start(main); else if (tune.paused) main.pause();
}).observe(stage);

show();

/* ---- the right download ---- */
const get = $('#get'), ua = navigator.userAgent;
const phone = /Android|iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
if (phone) {
  get.textContent = 'Send to my computer';
  get.href = '#download';
  $('#fine').textContent = 'NoteFall is a free app for Windows, Mac and Linux.';
  get.addEventListener('click', async e => {
    e.preventDefault();
    const url = location.href.split('#')[0];
    try {
      if (navigator.share) await navigator.share({ title: 'NoteFall', url });
      else { await navigator.clipboard.writeText(url); $('#fine').textContent = 'Link copied. Open it on your computer.'; }
    } catch (err) {
      if (err.name !== 'AbortError') location.hash = 'download';
    }
  });
} else if (/Windows/.test(ua)) { get.textContent = 'Download for Windows'; get.dataset.file = 'windows-x64-Setup.exe'; }
else if (/Macintosh/.test(ua)) { get.textContent = 'Download for Mac'; get.href = '#download'; }
else if (/Linux/.test(ua)) { get.textContent = 'Download for Linux'; get.dataset.file = 'linux-x64.tar.gz'; }

/* straight to the file when GitHub answers, otherwise the links open the release page */
fetch('https://api.github.com/repos/Suma-Udd/notefall/releases/latest').then(r => r.ok ? r.json() : Promise.reject()).then(rel => {
  for (const a of document.querySelectorAll('[data-file]')) {
    const f = rel.assets.find(x => x.name.endsWith(a.dataset.file));
    if (f) a.href = f.browser_download_url;
  }
  $('#ver').append(` Newest version: ${rel.tag_name.replace(/^v/, '')}.`);
}).catch(() => {});
}
