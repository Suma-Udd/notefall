/* Ten looks of the same song, side by side. One video holds all ten, so they can't drift apart.
   Each look is a falling note: it drops in, opens up under your finger, and when you pick it
   it grows until it is the page. */

/* nudge a video towards a time without a visible jump */
function follow(v, t) {
  if (v.readyState < 3 || v.seeking) return;
  const len = v.duration;
  let off = t - v.currentTime;
  off -= Math.round(off / len) * len;
  if (Math.abs(off) > .3) { v.currentTime = t % len; v.playbackRate = 1; }
  else v.playbackRate = Math.abs(off) > .04 ? 1 + Math.sign(off) * .06 : 1;
}

function tenLooks({ made, look, calm, tall, time, pick, covered }) {
  const ALL = [
    ['default', 'Midnight', '#070911', '#48dea0', '600 1px "NF Display"'], ['paper', 'Paper', '#f0ebe0', '#342a26', '700 1px "NF Kalam"'],
    ['sunset', 'Sunset', '#140711', '#ff8c50', '600 1px "NF Display"'], ['watercolour', 'Watercolour', '#f6f1e8', '#3e383e', 'italic 400 1px "NF Serif"'],
    ['ocean', 'Ocean', '#020d18', '#46e4ff', '600 1px "NF Display"'], ['moonlit', 'Moonlit', '#161a30', '#f4ead2', 'italic 400 1px "NF Serif"'],
    ['riso', 'Riso print', '#f4eee1', '#224aa8', '600 1px "NF Fredoka"'], ['neon', 'Neon', '#090214', '#ff40c8', '600 1px "NF Display"'],
    ['washi', 'Journal', '#faf8f3', '#383234', '400 1px "NF Patrick"'], ['gold', 'Gold', '#0b0906', '#ffc85a', '600 1px "NF Display"'],
  ];
  const N = ALL.length, LAND = [3, 6, 1, 8, 5, 0, 7, 2, 9, 4]; // who lands when
  const $ = s => document.querySelector(s);
  const canvas = $('#ten'), ctx = canvas.getContext('2d'), pin = $('#pin'), hero = $('.hero'), second = $('#second'), headline = $('.top'), picks = $('#picks');
  const spring = (x, k, c) => ({ x, v: 0, to: x, k, c });
  const step = (s, dt) => { s.v += ((s.to - s.x) * s.k - s.v * s.c) * dt; s.x += s.v * dt; };
  const notes = ALL.map(([id, name, bg, ink, font], i) => ({
    id, name, bg, ink, font: size => font.replace('1px', size + 'px'), i,
    wide: spring(1, 130, 17), fall: spring(-1.15, 120, 15), lift: spring(0, 160, 16), at: 0, rect: null,
  }));
  const grow = spring(0, 90, 19), cover = spring(0, 40, 13); // cover hides the piano behind the ten
  let W = 0, H = 0, dpr = 1, down = false, landed = 0, hover = null, chosen = null, current = look, phase = 'rest', since = 0;
  let film = null, still = null, loop = 0, last = 0, stopAt = 0, shape = '', hidden = false;

  picks.insertAdjacentHTML('beforeend', ALL.map(([id, name]) =>
    `<label><input type="radio" name="look" id="look-${id}" value="${id}"${id === look ? ' checked' : ''}>${name}</label>`).join(''));

  function load() {
    const s = tall.matches ? 'tall' : 'wide';
    if (shape === s) return;
    shape = s;
    if (film) film.pause();
    still = new Image();
    still.src = `img/${made}/all-${s}.jpg`;
    if (!calm) {
      film = document.createElement('video');
      film.muted = film.playsInline = film.loop = true;
      film.setAttribute('muted', ''); film.setAttribute('playsinline', '');
      film.preload = 'auto';
      film.src = `video/${made}/all-${s}.mp4`;
    }
    for (const n of notes) document.fonts.load(n.font(20)).catch(() => {});
  }
  function size() {
    W = pin.clientWidth; H = pin.clientHeight;
    dpr = Math.min(devicePixelRatio || 1, 2);
    canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr);
  }

  /* how wide each look wants to be when the lens sits at c (0..10) */
  const want = (i, c, a) => 1 + a * Math.exp(-((i + .5 - c) ** 2) / 1.05);
  /* the lens position that keeps the point under the finger still */
  function lens(u, a) {
    let lo = 0, hi = N;
    for (let k = 0; k < 18; k++) {
      const c = (lo + hi) / 2, f = Math.min(N - 1, Math.floor(c));
      let sum = 0, upTo = 0;
      for (let i = 0; i < N; i++) { const w = want(i, c, a); sum += w; if (i < f) upTo += w; else if (i === f) upTo += w * (c - f); }
      if (upTo / sum < u) lo = c; else hi = c;
    }
    return (lo + hi) / 2;
  }

  const mix = (a, b, f) => a + (b - a) * f;
  const clear = hex => hex + '00';

  function paint(n, x, y, w, h, r, open) {
    if (w < .5) return;
    const g = ctx, narrow = shape === 'tall';
    const aspect = narrow ? 2 / 3 : 2, stageH = $('#stage').clientHeight;
    const iw = Math.max(W, stageH * aspect), ih = iw / aspect, ix = (W - iw) / 2, drop = n.fall.x * H * (1 - open);
    const iy = H - ih + drop;
    g.save();
    g.beginPath(); g.roundRect(x, y, w, h, r); g.clip();
    g.fillStyle = n.bg; g.fillRect(x, y, w, h);
    const src = film && film.readyState >= 2 ? film : still.complete && still.naturalWidth ? still : null;
    if (src) {
      const sw = src.videoWidth || src.naturalWidth, sh = src.videoHeight || src.naturalHeight;
      const cols = narrow ? 5 : 2, cw = sw / cols, ch = sh / (N / cols);
      const x0 = Math.max(x, ix), x1 = Math.min(x + w, ix + iw), pad = .5;
      const u0 = Math.max((x0 - ix) / iw * cw, pad), u1 = Math.min((x1 - ix) / iw * cw, cw - pad);
      if (u1 > u0) g.drawImage(src, (n.i % cols) * cw + u0, Math.floor(n.i / cols) * ch + pad, u1 - u0, ch - 2 * pad, x0, iy, x1 - x0, ih);
      /* the picture melts into the paper at the top, the same way as the video under it */
      const top = H - stageH + drop, a = mix(0, narrow ? (stageH - H + 440) / stageH : Math.min(.14, (stageH - W * .22 - 60) / stageH), open), b = mix(.3, narrow ? (stageH - H + 530) / stageH : Math.min(.46, (stageH - W * .22) / stageH), open);
      const fade = g.createLinearGradient(0, top + a * stageH, 0, top + b * stageH);
      fade.addColorStop(0, n.bg); fade.addColorStop(1, clear(n.bg));
      g.fillStyle = fade; g.fillRect(x, y, w, h);
    }
    label(n, x, y, w, 1 - open * 2);
    g.restore();
    if (open < .5) {
      g.globalAlpha = 1 - open * 2;
      g.beginPath(); g.roundRect(x + .5, y + .5, w - 1, h - 1, r);
      g.lineWidth = 1; g.strokeStyle = n.ink + '38'; g.stroke();
      if (picks.contains(document.activeElement) && document.activeElement.matches(':focus-visible') && document.activeElement.value === n.id) { g.lineWidth = 3; g.strokeStyle = n.ink; g.beginPath(); g.roundRect(x + 5, y + 5, w - 10, h - 10, Math.max(2, r - 4)); g.stroke(); }
      g.globalAlpha = 1;
    }
  }

  /* names stand on their side while a look is narrow and turn to face you as it opens */
  function label(n, x, y, w, alpha) {
    if (alpha <= 0) return;
    const g = ctx, small = W < 641, from = small ? 84 : 168, to = small ? 104 : 200;
    const f = Math.max(0, Math.min(1, (w - from) / (to - from)));
    g.fillStyle = n.ink; g.textBaseline = 'alphabetic';
    if (f < 1) {
      const s = small ? 18 : Math.min(26, W / 56);
      g.save(); g.globalAlpha = alpha * (1 - f) ** 2;
      g.translate(x + Math.min(w / 2, small ? 20 : 44) + s * .34, y + (small ? 16 : 22)); g.rotate(-Math.PI / 2);
      g.font = n.font(s); g.textAlign = 'right'; g.fillText(n.name, 0, 0); g.restore();
    }
    if (f > 0) {
      g.save(); g.globalAlpha = alpha * f * f;
      g.font = n.font(100); g.textAlign = 'left';
      const s = Math.min(small ? 30 : 46, (w - (small ? 24 : 44)) / g.measureText(n.name).width * 100);
      g.font = n.font(s); g.fillText(n.name, x + (small ? 12 : 22), y + (small ? 12 : 20) + s * .85 + (1 - f) * 14); g.restore();
    }
  }

  function frame(now) {
    loop = requestAnimationFrame(frame);
    const dt = Math.min(.034, (now - last) / 1000 || .016), t = now / 1000;
    last = now;

    /* land when the headline has gone, lift off again on the way back up */
    const should = -hero.getBoundingClientRect().top > headline.offsetHeight - 40;
    if (should !== down) {
      down = should; landed = t;
      second.classList.toggle('in', down);
      LAND.forEach((i, k) => { notes[i].at = t + (down ? .05 + k * .075 : k * .018); });
      if (!down) { hover = null; }
    }

    /* the lens: under your finger, or wandering slowly by itself */
    const small = W < 641;
    const touched = hover !== null && phase === 'rest';
    const a = touched ? (small ? 6.5 : 4.4) : calm ? 0 : 1.5;
    const m = small ? 8 : 20, gap = small ? 4 : 8;
    const c = touched ? lens(Math.max(0, Math.min(1, (hover - m) / (W - 2 * m))), a) : N / 2 + 4.3 * Math.sin((t - landed) * .55 - 1.2);
    let on = null;
    for (const n of notes) {
      const me = n === chosen;
      n.wide.to = phase === 'grow' ? (me ? 14 : .25) : want(n.i, c, a);
      n.fall.to = t > n.at ? (down ? 0 : -1.15) : n.fall.to;
      const big = touched && Math.floor(c) === n.i;
      if (big) on = n;
      n.lift.to = big ? 1 : n.id === current ? .45 : 0;
      n.fall.k = down ? 120 : 200; n.fall.c = down ? 15 : 28;
    }
    grow.to = phase === 'grow' ? 1 : 0;
    cover.to = down ? 1 : 0;
    if (calm) {
      for (const n of notes) for (const s of [n.wide, n.fall, n.lift]) { s.x = s.to; s.v = 0; }
      grow.x = grow.to; grow.v = 0; cover.x = cover.to;
    } else for (let k = 0; k < 4; k++) {
      for (const n of notes) { step(n.wide, dt / 4); step(n.fall, dt / 4); step(n.lift, dt / 4); }
      step(grow, dt / 4); step(cover, dt / 4);
    }

    /* the page changes while the picked look grows over it, then the look lets go */
    if (phase === 'grow' && grow.x > .3 && chosen.id !== current) { current = chosen.id; pick(current); }
    if (phase === 'grow' && grow.x > .985 && !since) since = t;
    if (phase === 'grow' && since && t - since > (calm ? .1 : .95)) { phase = 'rest'; since = 0; hover = null; }
    if (phase === 'rest' && chosen && grow.x < .01) chosen = null;

    const showing = down || notes.some(n => n.fall.x > -1.1);
    canvas.classList.toggle('on', showing);
    canvas.classList.toggle('live', down && t - landed > .5);
    if (!showing) return;

    if (film) {
      if (film.paused && film.readyState >= 2) film.play().catch(() => {});
      /* while the ten hide the big piano it can rest, and this film keeps the time */
      const over = down && cover.x > .995 && !chosen && film.readyState >= 3;
      if (over !== hidden) { hidden = over; covered(over, film.currentTime); }
      const clock = time(hidden);
      if (clock !== null && now - stopAt > 400) { stopAt = now; follow(film, clock); }
    }

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    ctx.globalAlpha = Math.max(0, Math.min(1, cover.x));
    ctx.fillStyle = notes.find(n => n.id === current).bg;
    ctx.fillRect(0, 0, W, H);
    ctx.globalAlpha = 1;
    const head = second.offsetHeight + (small ? 40 : 56);
    const total = notes.reduce((s, n) => s + Math.max(.05, n.wide.x), 0), room = W - 2 * m - gap * (N - 1);
    let x = m;
    for (const n of notes) {
      const w = Math.max(.05, n.wide.x) / total * room, up = n.lift.x * (small ? 18 : 30);
      n.rect = [x, head - up + n.fall.x * H, w, H - m - head + up];
      x += w + gap;
    }
    const r = small ? 10 : 18;
    for (const n of notes) if (n !== chosen) paint(n, ...n.rect, Math.min(r, n.rect[2] / 2), 0);
    if (chosen) {
      const [bx, by, bw, bh] = chosen.rect, e = Math.max(0, Math.min(1, grow.x));
      /* first up, then out: a note stretching, not a box zooming */
      const v = 1 - (1 - e) ** 2.2;
      paint(chosen, mix(bx, 0, e), mix(by, 0, v), mix(bw, W, e), mix(by + bh, H, v) - mix(by, 0, v), r * (1 - e), e);
    }
    canvas.dataset.over = on ? on.id : '';
  }

  function choose(n) {
    if (!n || phase !== 'rest' || !down) return;
    chosen = n; phase = 'grow'; since = 0;
    $('#look-' + n.id).checked = true;
  }
  const under = e => {
    const x = e.clientX - canvas.getBoundingClientRect().left;
    return notes.find(n => n.rect && x >= n.rect[0] - 5 && x <= n.rect[0] + n.rect[2] + 5);
  };
  let start = null;
  canvas.addEventListener('pointermove', e => { if (e.pointerType === 'mouse' || start !== null) hover = e.clientX; });
  canvas.addEventListener('pointerdown', e => { start = e.clientX; hover = e.clientX; });
  canvas.addEventListener('pointerup', e => { if (start !== null) choose(under(e)); start = null; if (e.pointerType !== 'mouse') hover = null; });
  canvas.addEventListener('pointercancel', () => { start = hover = null; });
  canvas.addEventListener('pointerleave', () => { if (start === null) hover = null; });
  picks.addEventListener('change', e => choose(notes.find(n => n.id === e.target.value)));
  picks.addEventListener('focusin', () => {
    if (!down && picks.querySelector(':focus-visible')) scrollTo({ top: hero.offsetTop + H * .9, behavior: calm ? 'instant' : 'smooth' });
  });

  addEventListener('resize', size);
  tall.addEventListener('change', load);
  const run = seen => {
    cancelAnimationFrame(loop); loop = 0;
    if (seen) loop = requestAnimationFrame(n => { last = n; frame(n); }); else if (film) film.pause();
  };
  return {
    now: () => hidden ? film.currentTime : null,
    start() {
      size();
      new ResizeObserver(size).observe(pin);
      /* ten videos in one is a big file, so the page itself goes first */
      still = new Image();
      const soon = () => { removeEventListener('scroll', soon); load(); };
      addEventListener('scroll', soon, { passive: true });
      addEventListener('load', () => setTimeout(soon, 2500));
      new IntersectionObserver(([e]) => run(e.isIntersecting)).observe(pin);
    },
  };
}
