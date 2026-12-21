//! The glowing looks: neon blocks on a dark stage.
//!
//! Glow is drawn on a quarter size layer, blurred, scaled back up and screen
//! blended on top, which looks expensive but costs a few milliseconds.

use std::collections::HashMap;

use tiny_skia::Pixmap;

use crate::draw::{self, a255, paint, Font, Plane, Rng, Text, Typeface};
use crate::keyboard::Key;
use crate::render::Stage;
use crate::theme::{mix, scale, Rgb};

const GLOW: usize = 4;
const VEL_STEPS: usize = 6;
const SS: usize = 4;

/// A note block: round caps and a one pixel tall middle that stretches.
struct Sprite {
    img: Pixmap,
    cap: i32,
    margin: i32,
    width: f64,
}

pub struct Glow {
    background: Pixmap,
    keys: Pixmap,
    blacks: Pixmap,
    sprites: HashMap<(bool, bool, bool, usize), Sprite>,
    c_labels: Vec<(u8, Text)>,
    f_key: Font,
    title: Option<Text>,
    title_size: f64,
    sustain: Text,
    sustain_size: f64,
    band_top: usize,
    sparks: Sparks,
}

fn white_box(s: &Stage, k: &Key) -> (f64, f64) {
    let gap = (s.ww() * 0.03).round().max(1.0);
    (k.x0.round() + (gap / 2.0).floor() + 1.0, k.x1.round() - (gap - (gap / 2.0).floor()))
}

fn side(s: &Stage, right: bool) -> (Rgb, Rgb) {
    if right { (s.pal.right, s.pal.right_hi) } else { (s.pal.left, s.pal.left_hi) }
}

impl Glow {
    pub fn new(s: &Stage) -> Glow {
        let ww = s.ww();
        let f_key = Font::new(Typeface::Inter, (ww * 0.34).min(s.layout.kb_h * 0.1));
        let f_title = Font::new(Typeface::InterDisplay, s.unit() * 0.042);
        let f_sustain = Font::new(Typeface::Inter, s.unit() * 0.022);
        let c_labels: Vec<_> = s
            .keys
            .whites
            .iter()
            .filter(|k| k.pitch % 12 == 0)
            .map(|k| (k.pitch, f_key.layout(&format!("C{}", k.pitch / 12 - 1))))
            .filter(|(_, t)| t.width <= ww * 0.88)
            .collect();
        let mut g = Glow {
            background: background(s),
            keys: draw::new_pixmap(1, 1),
            blacks: black_keys(s),
            sprites: HashMap::new(),
            c_labels,
            f_key,
            title: s.title.as_ref().map(|t| f_title.layout(t)),
            title_size: f_title.size,
            sustain: f_sustain.layout("Sustain"),
            sustain_size: f_sustain.size,
            band_top: (s.layout.kb_top - ww * 6.5).max(0.0) as usize,
            sparks: Sparks::new(s.notes.len(), ww),
        };
        g.keys = g.white_keys(s);
        for right in [false, true] {
            for black in [false, true] {
                for playing in [false, true] {
                    for v in 0..VEL_STEPS {
                        g.sprites.insert((right, black, playing, v), sprite(s, right, black, playing, v));
                    }
                }
            }
        }
        g
    }

    fn label(&self, s: &Stage, img: &mut Pixmap, k: &Key, colour: Rgb) {
        if let Some((_, t)) = self.c_labels.iter().find(|l| l.0 == k.pitch) {
            let (x0, x1) = white_box(s, k);
            let y = s.layout.key_y + s.layout.white_h - self.f_key.size * 1.45;
            t.draw(img, x0 + (x1 - x0 - t.width) / 2.0, y, &paint(colour, 1.0));
        }
    }

    fn white_keys(&self, s: &Stage) -> Pixmap {
        let (l, pal, w) = (&s.layout, &s.pal, s.wf());
        let mut kb = draw::solid(s.w, l.kb_h as usize, pal.panel);
        let foot = (l.white_h * 0.025).floor().max(2.0);
        for k in &s.keys.whites {
            let (x0, x1) = white_box(s, k);
            let key = draw::vgradient((x1 - x0) as usize, l.white_h as usize, pal.white, pal.white_bottom);
            draw::blit(&mut kb, &key, x0 as i32, l.key_y as i32);
            let y1 = l.key_y + l.white_h;
            draw::rect(&mut kb, x0, y1 - foot, x1, y1 + 1.0, &paint(scale(pal.white_bottom, 0.82), 1.0));
        }
        // shadow under the felt
        let sh = (l.kb_h * 0.05).floor().max(3.0);
        for i in 0..sh as usize {
            let y = l.key_y + i as f64;
            draw::rect(&mut kb, 0.0, y, w, y + 1.0, &paint([0; 3], a255(110.0 * (1.0 - i as f64 / sh).powi(2))));
        }
        for k in &s.keys.whites {
            self.label(s, &mut kb, k, pal.key_label);
        }
        draw::rect(&mut kb, 0.0, 0.0, w, l.key_y + 1.0, &paint(pal.felt, 1.0));
        draw::rect(&mut kb, 0.0, l.key_y - 1.0, w, l.key_y, &paint(scale(pal.felt, 0.6), 1.0));
        kb
    }

    pub fn frame(&self, s: &Stage, t: f64) -> Pixmap {
        let (ww, l, pal) = (s.ww(), &s.layout, &s.pal);
        let (w, top) = (s.wf(), l.kb_top);
        let mut img = self.background.clone();
        let oy = self.band_top as f64;
        let gs = GLOW as f64;
        let mut glow = draw::solid(s.w / GLOW + 1, (s.h - self.band_top) / GLOW + 1, [0; 3]);
        let light = |g: &mut Pixmap, x0: f64, y0: f64, x1: f64, y1: f64, c: Rgb| {
            draw::rect(g, x0 / gs, (y0 - oy) / gs, x1 / gs, (y1 - oy) / gs, &paint(c, 1.0));
        };
        let lamp = |g: &mut Pixmap, x: f64, y: f64, rx: f64, ry: f64, c: Rgb| {
            draw::ellipse(g, x / gs, (y - oy) / gs, rx / gs, ry / gs, &paint(c, 1.0));
        };

        for b in &s.bars {
            let y = (top - (b - t) * s.pps).floor();
            if y >= 0.0 && y < top {
                draw::rect(&mut img, 0.0, y, w, y + 1.0, &paint(pal.lane, a255(14.0)));
            }
        }

        let mut active: Vec<(Key, bool)> = vec![];
        let mut sparking = vec![];
        for i in s.visible(t) {
            let n = s.notes[i];
            let key = s.keys.get(n.pitch);
            let bottom = top - (n.start - t) * s.pps;
            let y0 = (bottom - (ww * 0.25).max((n.end - n.start) * s.pps)).max(-40.0);
            let y1 = bottom.min(top);
            if y1 - y0 < 2.0 {
                continue;
            }
            let playing = n.start <= t && t <= n.end;
            let v = (n.velocity as f64 / 127.0 * (VEL_STEPS - 1) as f64).round() as usize;
            let cx = key.centre();
            self.block(&mut img, cx, y0, y1, &self.sprites[&(n.right, key.black, playing, v)]);
            let (col, hi) = side(s, n.right);
            if playing {
                active.push((key, n.right));
                light(&mut glow, cx - ww * 0.35, y0.max(top - ww * 3.0), cx + ww * 0.35, top, scale(col, 0.55));
                lamp(&mut glow, cx, top, ww, ww * 0.55, hi);
            }
            if s.sparks && t >= n.start && t - n.start < 1.0 {
                sparking.push((i, cx, hi));
            }
        }

        for (i, cx, hi) in sparking {
            let c = mix(hi, [255; 3], 0.4);
            for p in self.sparks.at(i, t, &s.notes[i], cx, top) {
                if p.y > top || p.y < oy {
                    continue;
                }
                draw::ellipse(&mut img, p.x, p.y, p.size, p.size, &paint(c, p.fade));
                lamp(&mut glow, p.x, p.y, p.size * 2.2, p.size * 2.2, scale(hi, p.fade));
            }
        }

        // keyboard
        let kt = top as i32;
        draw::blit(&mut img, &self.keys, 0, kt);
        for (k, right) in active.iter().filter(|a| !a.0.black) {
            let (x0, x1) = white_box(s, k);
            let (col, hi) = side(s, *right);
            let lit = draw::vgradient((x1 - x0) as usize, l.white_h as usize, hi, col);
            draw::blit(&mut img, &lit, x0 as i32, kt + l.key_y as i32);
            let y = top + l.key_y;
            light(&mut glow, x0, y, x1, y + l.white_h * 0.5, scale(col, 0.5));
            if let Some((_, t)) = self.c_labels.iter().find(|c| c.0 == k.pitch) {
                let ty = y + l.white_h - self.f_key.size * 1.45;
                t.draw(&mut img, x0 + (x1 - x0 - t.width) / 2.0, ty, &paint([40, 44, 56], 1.0));
            }
        }
        draw::blit(&mut img, &self.blacks, 0, kt);
        for (k, right) in active.iter().filter(|a| a.0.black) {
            let (x0, x1) = (k.x0.round(), k.x1.round());
            let (col, _) = side(s, *right);
            let lit = draw::vgradient((x1 - x0) as usize, l.black_h as usize, scale(col, 0.95), scale(col, 0.55));
            draw::blit(&mut img, &lit, x0 as i32, kt + l.key_y as i32);
            light(&mut glow, x0, top + l.key_y, x1, top + l.key_y + l.black_h, scale(col, 0.6));
        }

        // the line notes land on
        draw::rect(&mut img, 0.0, top - 1.0, w, top + 1.0, &paint(mix(pal.accent, [255; 3], 0.3), a255(200.0)));
        let lh = (ww * 0.12).max(gs) / 2.0;
        light(&mut glow, 0.0, top - lh, w, top + lh, scale(pal.accent, 0.35));
        self.screen(&mut img, &glow, (ww / gs * 0.45).max(2.0));

        s.draw_hands(&mut img, t);
        if !s.pedal.is_empty() {
            self.draw_sustain(s, &mut img, t);
        }
        if let Some(title) = &self.title {
            let (x, y) = ((s.unit() * 0.055).floor(), (s.unit() * 0.05).floor());
            let off = (self.title_size / 16.0).floor().max(2.0);
            title.draw(&mut img, x + off, y + off, &paint([0; 3], a255(160.0)));
            title.draw(&mut img, x, y, &paint(pal.text, 1.0));
        }
        if l.bar_h > 0.0 {
            draw::rect(&mut img, 0.0, s.hf() - l.bar_h, w, s.hf(), &paint(pal.track, 1.0));
            draw::rect(&mut img, 0.0, s.hf() - l.bar_h, w * s.played(t), s.hf(), &paint(pal.right, 1.0));
        }
        let fade = (s.fade(t) * 256.0) as u32;
        if fade < 256 {
            for px in img.data_mut().chunks_exact_mut(4) {
                px[..3].iter_mut().for_each(|c| *c = (*c as u32 * fade >> 8) as u8);
            }
        }
        img
    }

    fn block(&self, img: &mut Pixmap, cx: f64, y0: f64, y1: f64, s: &Sprite) {
        let x = (cx - s.width / 2.0).round() as i32 - s.margin;
        let y = y0.round() as i32 - s.margin;
        let height = y1.round() as i32 - y0.round() as i32 + 2 * s.margin;
        let full = s.img.height() as i32;
        if height >= full {
            draw::blit_stretch(img, &s.img, x, y, 0, s.cap, s.cap);
            draw::blit_stretch(img, &s.img, x, y + s.cap, s.cap, 1, height - 2 * s.cap);
            draw::blit_stretch(img, &s.img, x, y + height - s.cap, full - s.cap, s.cap, s.cap);
        } else if height > 2 * s.margin {
            draw::blit_stretch(img, &s.img, x, y, 0, full, height);
        }
    }

    /// Blur the light layer and add it to the picture.
    fn screen(&self, img: &mut Pixmap, glow: &Pixmap, sigma: f64) {
        let (gw, gh) = (glow.width() as usize, glow.height() as usize);
        let mut v: Vec<f32> = glow.data().chunks_exact(4).flat_map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
        draw::blur_channels(&mut v, gw, gh, 3, sigma);
        let (w, h) = (img.width() as usize, img.height() as usize);
        let data = img.data_mut();
        // the horizontal half of the upscale, one light row at a time
        let xs: Vec<(usize, f32)> = (0..w)
            .map(|x| {
                let p = ((x as f32 + 0.5) / GLOW as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
                let c = (p as usize).min(gw.max(2) - 2);
                (c * 3, p - c as f32)
            })
            .collect();
        let across = |r: usize| -> Vec<f32> {
            let row = &v[r * gw * 3..(r + 1) * gw * 3];
            xs.iter()
                .flat_map(|&(c, f)| [0, 1, 2].map(|k| row[c + k] + (row[(c + 3 + k).min(gw * 3 - 1)] - row[c + k]) * f))
                .collect()
        };
        let mut have = usize::MAX;
        let (mut a, mut b) = (vec![], vec![]);
        for y in self.band_top..h {
            let p = (((y - self.band_top) as f32 + 0.5) / GLOW as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
            let r = p as usize;
            if r != have {
                a = across(r);
                b = across((r + 1).min(gh - 1));
                have = r;
            }
            let f = p - r as f32;
            let row = &mut data[y * w * 4..(y + 1) * w * 4];
            for ((px, a), b) in row.chunks_exact_mut(4).zip(a.chunks_exact(3)).zip(b.chunks_exact(3)) {
                for k in 0..3 {
                    let g = a[k] + (b[k] - a[k]) * f;
                    let d = px[k] as f32;
                    px[k] = (d + g - d * g / 255.0 + 0.5) as u8;
                }
            }
        }
    }

    /// A small 'Sustain' pill above the right end of the keys, lit while the pedal is down.
    fn draw_sustain(&self, s: &Stage, img: &mut Pixmap, t: f64) {
        let h = self.sustain_size * 1.7;
        let x1 = s.wf() * 0.97;
        let x0 = x1 - self.sustain.width - h;
        let y1 = s.layout.kb_top - h * 0.6;
        let y0 = y1 - h;
        let accent = s.pal.accent;
        let ink = if s.pedal_down(t) {
            draw::rrect(img, x0, y0, x1, y1, h / 2.0, &paint(accent, a255(210.0)));
            paint([16, 18, 26], 1.0)
        } else {
            if let Some(p) = draw::rrect_path(x0, y0, x1, y1, h / 2.0) {
                draw::stroke_path(img, &p, (h / 14.0).max(1.0), false, &paint(accent, a255(90.0)));
            }
            paint(accent, a255(110.0))
        };
        self.sustain.draw(img, x0 + h / 2.0, y0 + (h - self.sustain_size) / 2.0 - self.sustain_size * 0.08, &ink);
    }
}

fn background(s: &Stage) -> Pixmap {
    let (pal, l, w) = (&s.pal, &s.layout, s.w);
    let mut bg = draw::vgradient(w, s.h, pal.bg_top, pal.bg_bottom);
    for k in s.keys.whites.iter().filter(|k| k.pitch % 12 == 0 || k.pitch % 12 == 5) {
        let a = if k.pitch % 12 == 0 { 16.0 } else { 8.0 };
        let x = k.x0.floor();
        draw::rect(&mut bg, x, 0.0, x + 1.0, l.kb_top, &paint(pal.lane, a255(a)));
    }
    // soft light pooling just above the keys, and a whisper of noise that stops
    // the dark gradient from banding after compression
    let pool = (s.hf() * 0.12).floor();
    let mut rng = Rng::new(5);
    for (i, px) in bg.data_mut().chunks_exact_mut(4).enumerate() {
        let y = (i / w) as f64;
        let f = if y < l.kb_top { ((y - (l.kb_top - pool)) / pool).max(0.0) * 0.10 } else { 0.0 };
        let n = (rng.next() % 3) as f64 - 1.0;
        for c in 0..3 {
            px[c] = (px[c] as f64 + pal.accent[c] as f64 * f + n).clamp(0.0, 255.0) as u8;
        }
    }
    draw::rect(&mut bg, 0.0, l.kb_top + l.kb_h, s.wf(), s.hf(), &paint(pal.panel, 1.0));
    bg
}

fn black_keys(s: &Stage) -> Pixmap {
    let (pal, l) = (&s.pal, &s.layout);
    let mut layer = draw::new_pixmap(s.w, l.kb_h as usize);
    for k in &s.keys.blacks {
        let (x0, x1) = (k.x0.round(), k.x1.round());
        let (y0, y1) = (l.key_y, l.key_y + l.black_h);
        draw::rect(&mut layer, x0 - 1.0, y0, x1 + 2.0, y1 + 3.0, &paint([0; 3], a255(140.0)));
        draw::rect(&mut layer, x0, y0, x1 + 1.0, y1 + 1.0, &paint(pal.black, 1.0));
        let inset = ((x1 - x0) * 0.14).floor().max(1.0);
        let face = draw::vgradient(
            (x1 - x0 - 2.0 * inset).max(1.0) as usize,
            (l.black_h * 0.86).max(1.0) as usize,
            pal.black_top,
            pal.black,
        );
        draw::blit(&mut layer, &face, (x0 + inset) as i32, y0 as i32);
    }
    layer
}

fn sprite(s: &Stage, right: bool, black: bool, playing: bool, vel: usize) -> Sprite {
    let ww = s.ww();
    let pad = ww * 0.09;
    let w = if black { ww * 0.6 - 2.0 * pad * 0.6 } else { ww - 2.0 * pad }.round().max(3.0);
    let (mut col, mut hi) = side(s, right);
    if black {
        col = scale(col, 0.78);
        hi = scale(hi, 0.85);
    }
    let strength = 0.8 + 0.2 * vel as f64 / (VEL_STEPS - 1) as f64;
    let body = if playing { mix(scale(col, strength), hi, 0.38) } else { scale(col, strength) };
    let m = (ww * 0.28).floor().max(2.0);
    let r = (ww * 0.16).floor().max(2.0).min((w / 2.0).floor().max(1.0));
    let cap = r + m + 1.0;
    let h = 2.0 * cap + 1.0;
    let k = SS as f64;
    let (cw, ch) = ((w + 2.0 * m) as usize * SS, h as usize * SS);
    let (x0, y0, x1, y1) = (m * k, m * k, (m + w) * k, (h - m) * k);

    let glow = Plane::mask(cw, ch, |i| draw::rrect(i, x0, y0, x1, y1, r * k, &paint([255; 3], 1.0))).blur(m * k * 0.45);
    let power = if playing { 0.55 } else { 0.22 };
    let halo = if playing { hi } else { col };
    let mut big = draw::from_fn(cw, ch, |x, y| {
        [halo[0] as f32, halo[1] as f32, halo[2] as f32, glow.at(x, y) * power * 255.0]
    });
    // rounded, slightly lit from the left, with a crisp lighter rim
    let shape = Plane::mask(cw, ch, |i| draw::rrect(i, x0, y0, x1, y1, r * k, &paint([255; 3], 1.0)));
    let note = draw::from_fn(cw, ch, |x, y| {
        let f = x as f32 / cw as f32;
        let lit = 1.16 - 0.26 * f;
        [body[0] as f32 * lit, body[1] as f32 * lit, body[2] as f32 * lit, shape.at(x, y) * 255.0]
    });
    draw::blit(&mut big, &note, 0, 0);
    let rim = (ww * 0.035).round().max(1.0) * k;
    if let Some(p) = draw::rrect_path(x0 + rim / 2.0, y0 + rim / 2.0, x1 - rim / 2.0, y1 - rim / 2.0, r * k - rim / 2.0) {
        draw::stroke_path(&mut big, &p, rim, false, &paint(hi, a255(if playing { 200.0 } else { 140.0 })));
    }
    Sprite { img: draw::shrink(&big, SS), cap: cap as i32, margin: m as i32, width: w }
}

/// Sparks that depend only on the note and the time, never on the frame before.
struct Sparks {
    ww: f64,
    burst: Vec<[[f64; 5]; 7]>,
    embers: [[f64; 5]; 32],
}

struct Spark {
    x: f64,
    y: f64,
    size: f64,
    fade: f64,
}

impl Sparks {
    const EVERY: f64 = 0.085;

    fn new(notes: usize, ww: f64) -> Sparks {
        let mut rng = Rng::new(7);
        let mut five = || std::array::from_fn(|_| rng.f());
        Sparks {
            ww,
            burst: (0..notes).map(|_| std::array::from_fn(|_| five())).collect(),
            embers: std::array::from_fn(|_| five()),
        }
    }

    fn one(&self, r: &[f64; 5], age: f64, cx: f64, base: f64, power: f64, life: f64) -> Option<Spark> {
        let life = (0.45 + 0.5 * r[2]) * life;
        if age < 0.0 || age >= life {
            return None;
        }
        let ww = self.ww;
        let vy = (0.55 + 0.9 * r[1]) * ww * 6.5 * power;
        let fade = 1.0 - age / life;
        Some(Spark {
            x: cx + (r[0] - 0.5) * ww * 3.2 * age,
            y: base - (vy * age - 0.5 * ww * 11.0 * age * age),
            size: ww * (0.05 + 0.07 * r[3]) * (0.4 + 0.6 * fade),
            fade,
        })
    }

    fn at(&self, i: usize, t: f64, n: &crate::notes::Note, cx: f64, top: f64) -> Vec<Spark> {
        let power = 0.65 + 0.5 * n.velocity as f64 / 127.0;
        let mut out: Vec<Spark> =
            self.burst[i].iter().filter_map(|r| self.one(r, t - n.start, cx, top, power, 1.0)).collect();
        let held = t.min(n.end) - n.start;
        if held > 0.0 {
            let last = (held / Self::EVERY) as usize;
            for k in last.saturating_sub(6)..=last {
                let r = &self.embers[(i * 7 + k) % 32];
                let born = n.start + k as f64 * Self::EVERY;
                out.extend(self.one(r, t - born, cx + (r[4] - 0.5) * self.ww * 0.5, top, 0.45, 0.6));
            }
        }
        out
    }
}
