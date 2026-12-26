{
const $ = s => document.querySelector(s), root = document.documentElement;
const MADE = 'v6'; // folder of the current renders, a new name so nobody sees old ones from their cache
const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
const tall = matchMedia('(max-width: 640px)');
const tune = $('#tune'), stage = $('#stage'), sound = $('#sound');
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
const file = (id, shape) => `video/${MADE}/${id}-${shape}.mp4`;
const moving = () => !calm || !tune.paused;
const start = v => { if (moving()) v.play().catch(() => {}); };

/* the new look fades in at the same beat, then the old one goes */
function show(given) {
  const old = main, shape = tall.matches ? 'tall' : 'wide', v = given || make(file(look, shape));
  if (!given) v.poster = `img/${MADE}/first-${look}-${shape}.jpg`;
  main = v;
  stage.append(v);
  const now = () => !tune.paused ? tune.currentTime : ten.now() ?? (old ? old.currentTime : 0);
  if (given) start(v);
  else v.addEventListener('loadedmetadata', () => { if (now()) v.currentTime = now(); start(v); }, { once: true });
  const ready = () => {
    if (main !== v) return v.remove();
    v.classList.add('on');
    for (const o of [...stage.children]) if (o !== v) setTimeout(() => o.remove(), 700);
  };
  if (old && v.readyState < 3) v.addEventListener('canplay', ready, { once: true }); else ready();
}
tall.addEventListener('change', () => show());

/* ---- looks: looks.js draws the ten of them and says which one was picked ---- */
const ten = tenLooks({
  made: MADE, look, calm, tall, file, make,
  time: hidden => !tune.paused ? tune.currentTime : hidden || !main || main.readyState < 3 || main.paused ? null : main.currentTime,
  covered(yes, t) {
    if (yes) return main.pause();
    if (main.readyState && Math.abs(main.currentTime - t) > .06) main.currentTime = t;
    start(main);
  },
  pick(id, video) {
    look = id;
    root.dataset.look = look;
    $('meta[name=theme-color]').content = getComputedStyle(root).getPropertyValue('--bg').trim();
    show(video);
    if (scanVideo) loadScan();
  },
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
setInterval(() => { if (!tune.paused && main && !main.paused) follow(main, tune.currentTime); }, 400);
document.addEventListener('visibilitychange', () => {
  if (document.hidden) { if (!tune.paused) { tune.pause(); label(false); } }
  else if (main && !ten.hides()) start(main);
});

/* ---- dots and picture ---- */
const scan = $('#scan'), line = $('#line');
let scanVideo = null, seen = false, touched = calm;
function loadScan() {
  const v = make(file(look, 'tall'));
  v.poster = `img/${MADE}/first-${look}-tall.jpg`;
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

/* no point playing the top video while it's out of sight, unless you hear it */
new IntersectionObserver(([e]) => {
  if (!main) return;
  if (e.isIntersecting) { if (!ten.hides()) start(main); } else if (tune.paused) main.pause();
}).observe(stage);

show();
ten.start();
/* the ten looks load once the top video has enough to keep going */
if (calm) addEventListener('load', ten.load, { once: true });
else main.addEventListener('canplaythrough', ten.load, { once: true });

/* ---- the right download ---- */
const get = $('#get'), ua = navigator.userAgent;
const phone = /Android|iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
if (phone) {
  get.textContent = 'Send to my computer';
  get.href = '#download';
  $('#fine').textContent = 'Klavuro is a free app for Windows, Mac and Linux.';
  get.addEventListener('click', async e => {
    e.preventDefault();
    const url = location.href.split('#')[0];
    try {
      if (navigator.share) await navigator.share({ title: 'Klavuro', url });
      else { await navigator.clipboard.writeText(url); $('#fine').textContent = 'Link copied. Open it on your computer.'; }
    } catch (err) {
      if (err.name !== 'AbortError') location.hash = 'download';
    }
  });
} else if (/Windows/.test(ua)) { get.textContent = 'Download for Windows'; get.dataset.file = 'windows-x64-Setup.exe'; }
else if (/Macintosh/.test(ua)) { get.textContent = 'Download for Mac'; get.href = '#download'; }
else if (/Linux/.test(ua)) { get.textContent = 'Download for Linux'; get.dataset.file = 'linux-x64.tar.gz'; }

/* ---- questions: one open at a time, and they slide ---- */
const asks = [...document.querySelectorAll('.ask details')];
const slide = (d, open) => {
  if (open === (d.open && !d.classList.contains('shut'))) return;
  const from = d.offsetHeight;
  d.getAnimations().forEach(a => a.cancel());
  d.classList.toggle('shut', !open);
  if (open) d.open = true;
  const to = open ? d.offsetHeight : d.firstElementChild.offsetHeight + 1;
  const done = () => { if (!open) { d.open = false; d.classList.remove('shut'); } };
  if (calm) return done();
  d.animate({ height: [from + 'px', to + 'px'], overflow: ['clip', 'clip'] }, { duration: 420, easing: 'cubic-bezier(.32,.72,0,1)' }).onfinish = done;
};
for (const d of asks) d.firstElementChild.addEventListener('click', e => {
  e.preventDefault();
  const open = !d.open || d.classList.contains('shut');
  for (const o of asks) slide(o, o === d && open);
});

/* straight to the file when GitHub answers, otherwise the links open the release page */
fetch('https://api.github.com/repos/Suma-Udd/notefall/releases/latest').then(r => r.ok ? r.json() : Promise.reject()).then(rel => {
  for (const a of document.querySelectorAll('[data-file]')) {
    const f = rel.assets.find(x => x.name.endsWith(a.dataset.file));
    if (f) a.href = f.browser_download_url;
  }
  $('#ver').append(` Newest version: ${rel.tag_name.replace(/^v/, '')}.`);
}).catch(() => {});
}
