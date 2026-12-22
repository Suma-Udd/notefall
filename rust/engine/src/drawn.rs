//! The hand made looks: paper, watercolour, journal, riso print and moonlit.
//!
//! They share the page, the keyboard, the chord name and the hands. Each one
//! has its own page texture, note blocks and little marks where notes land.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tiny_skia::Pixmap;

use crate::chords;
use crate::draw::{self, a255, paint, value_noise, Font, Plane, Pt, Rng, Text, Typeface};
use crate::hands::{ease_out, lerp};
use crate::keyboard::{note_label, Key};
use crate::render::{arrive, Stage};
use crate::theme::{scale, Rgb, Style};

/// Blocks and keys are drawn this much bigger and shrunk, for soft edges and grain.
const SS: usize = 3;
const S: f64 = SS as f64;

/// What changes from look to look, apart from the drawing itself.
struct Kit {
    title: Typeface,
    chord: Typeface,
    label: Typeface,
    key: Typeface,
    line: Rgb,
    line_a: f64,
    line_w: f64,
    tremble: f64,
    black_line: Rgb,
    /// a sketched highlight on the black keys
    black_hi: Option<(Rgb, f64)>,
    hit_line: (Rgb, f64),
    label_ink: Rgb,
    label_size: f64,
    /// room around a block for splashes and shadows, in block widths
    pad: f64,
}

fn kit(style: Style) -> Kit {
    use Typeface::*;
    let paper = Kit {
        title: Kalam,
        chord: Kalam,
        label: Kalam,
        key: Kalam,
        line: [52, 42, 38],
        line_a: 230.0,
        line_w: 0.045,
        tremble: 0.5,
        black_line: [52, 42, 38],
        black_hi: Some(([150, 144, 138], 200.0)),
        hit_line: ([52, 42, 38], 255.0),
        label_ink: [52, 42, 38],
        label_size: 0.62,
        pad: 0.12,
    };
    match style {
        Style::Watercolour => Kit {
            title: DmSerif,
            chord: DmSerif,
            label: Caveat,
            key: Caveat,
            line: [96, 92, 96],
            line_a: 170.0,
            line_w: 0.03,
            tremble: 0.35,
            black_line: [70, 72, 86],
            black_hi: Some(([150, 156, 176], 120.0)),
            hit_line: ([96, 92, 96], 150.0),
            label_ink: [70, 62, 66],
            label_size: 0.6,
            pad: 0.25,
        },
        Style::Washi => Kit {
            title: Caveat,
            chord: Caveat,
            label: PatrickHand,
            key: PatrickHand,
            line: [70, 66, 70],
            line_a: 210.0,
            line_w: 0.035,
            tremble: 0.25,
            black_line: [70, 66, 70],
            black_hi: Some(([120, 118, 124], 160.0)),
            label_ink: [60, 54, 56],
            label_size: 0.6,
            pad: 0.22,
            ..paper
        },
        Style::Riso => Kit {
            title: Fredoka,
            chord: Fredoka,
            label: NunitoBlack,
            key: NunitoExtraBold,
            line: [34, 74, 168],
            line_a: 255.0,
            tremble: 0.0,
            black_line: [34, 74, 168],
            black_hi: None,
            hit_line: ([255, 92, 150], 255.0),
            label_ink: [247, 240, 228],
            label_size: 0.6,
            pad: 0.18,
            ..paper
        },
        Style::Moonlit => Kit {
            title: DmSerif,
            chord: DmSerif,
            label: Caveat,
            key: Caveat,
            line: [40, 44, 72],
            line_a: 220.0,
            line_w: 0.035,
            tremble: 0.35,
            black_line: [40, 44, 72],
            black_hi: Some(([120, 128, 170], 160.0)),
            hit_line: ([240, 214, 150], 255.0),
            label_ink: [32, 34, 58],
            label_size: 0.6,
            pad: 0.3,
        },
        Style::Paper | Style::Glow => paper,
    }
}

struct Sprite {
    img: Pixmap,
    pad: i32,
}

pub struct Drawn {
    kit: Kit,
    page: Pixmap,
    whites: Pixmap,
    blacks: Pixmap,
    note_w: f64,
    note_w_black: f64,
    /// note names, for blocks on white and on black keys
    labels: [Vec<Text>; 2],
    label_fonts: [Font; 2],
    chords: Vec<(f64, Text, Text)>,
    f_chord: Font,
    f_next: Font,
    f_title: Font,
    title: Option<Text>,
    f_sustain: Font,
    sustain: Text,
    sprites: Mutex<HashMap<(usize, bool), Arc<Sprite>>>,
}

/// One landing note: x, block width, seconds since it landed, how hard.
struct Mark {
    x: f64,
    w: f64,
    age: f64,
    vel: f64,
}

impl Drawn {
    pub fn new(s: &Stage) -> Drawn {
        let kit = kit(s.pal.style);
        let (ww, unit) = (s.ww(), s.unit());
        let note_w = (ww * 0.78).round().max(3.0);
        let note_w_black = (ww * 0.52).round().max(3.0);
        let small = if s.pal.style == Style::Paper { 0.6 } else { 0.58 };
        let label_fonts =
            [Font::new(kit.label, note_w * kit.label_size * S), Font::new(kit.label, note_w_black * small * S)];
        let f_chord = Font::new(kit.chord, unit * 0.085);
        let f_next = Font::new(kit.chord, unit * 0.05);
        let f_title = Font::new(kit.title, unit * 0.05);
        let f_sustain = Font::new(kit.title, unit * 0.03);
        let then = if s.pal.style == Style::Riso { "then " } else { "" };
        let page = page(s);
        let (whites, blacks) = keyboard(s, &kit, &page);
        Drawn {
            labels: label_fonts.map(|f| (0..12).map(|p| f.layout(note_label(p))).collect()),
            chords: chords::timeline(&s.notes)
                .into_iter()
                .map(|(t, c)| (t, f_chord.layout(&c), f_next.layout(&format!("{then}{c}"))))
                .collect(),
            title: s.title.as_ref().map(|t| f_title.layout(t)),
            sustain: f_sustain.layout("Sustain"),
            sprites: Mutex::default(),
            kit,
            page,
            whites,
            blacks,
            note_w,
            note_w_black,
            label_fonts,
            f_chord,
            f_next,
            f_title,
            f_sustain,
        }
    }

    pub fn trim(&self, s: &Stage, t: f64) {
        self.sprites.lock().unwrap().retain(|&(i, _), _| {
            let n = &s.notes[i];
            n.end >= t - 1.0 && n.start <= t + s.lookahead + 2.0
        });
    }

    fn sprite(&self, s: &Stage, i: usize, playing: bool) -> Arc<Sprite> {
        if let Some(got) = self.sprites.lock().unwrap().get(&(i, playing)) {
            return got.clone();
        }
        let n = &s.notes[i];
        let black = s.keys.get(n.pitch).black;
        let w = if black { self.note_w_black } else { self.note_w };
        let h = ((n.end - n.start) * s.pps).round().max((s.ww() * 0.35).floor()).max(1.0);
        let pad = (w * self.kit.pad).floor().max(if self.kit.pad < 0.15 { 3.0 } else { 4.0 });
        let b = Block::new(s, w, h, pad, n.right, playing, black, i as u64 * 7919 + 17);
        let mut img = b.draw();
        let font = &self.label_fonts[black as usize];
        let label = &self.labels[black as usize][(n.pitch % 12) as usize];
        if h * S > font.size * 1.25 && label.width < w * S * 1.05 {
            let x = (b.cw as f64 - label.width) / 2.0;
            let y = b.y1 - font.size * 1.22;
            if s.pal.style == Style::Washi {
                // a tiny white sticker with the note name
                let p = font.size * 0.12;
                let (sx0, sx1) = (x - p * 1.4, x + label.width + p * 1.4);
                let sticker = paint([255, 253, 248], a255(235.0));
                draw::rrect(&mut img, sx0, y + p, sx1, y + font.size * 1.1, font.size * 0.22, &sticker);
                label.draw(&mut img, x, y - font.size * 0.05, &paint(self.kit.label_ink, a255(240.0)));
            } else {
                label.draw(&mut img, x, y, &paint(self.kit.label_ink, a255(235.0)));
            }
        }
        let got = Arc::new(Sprite { img: draw::shrink(&img, SS), pad: pad as i32 });
        self.sprites.lock().unwrap().insert((i, playing), got.clone());
        got
    }

    pub fn frame(&self, s: &Stage, t: f64) -> Pixmap {
        let (l, pal, w) = (&s.layout, &s.pal, s.wf());
        let top = l.kb_top;
        let mut img = self.page.clone();

        for b in &s.bars {
            let y = (top - (b - t) * s.pps).floor();
            if y >= 0.0 && y < top {
                let p = paint(pal.pencil, a255(70.0));
                for x in (0..s.w).step_by(18) {
                    draw::rect(&mut img, x as f64, y, x as f64 + 9.0, y + 1.0, &p);
                }
            }
        }

        let mut active: Vec<(Key, bool)> = vec![];
        let mut marks = vec![];
        for i in s.visible(t) {
            let n = &s.notes[i];
            let key = s.keys.get(n.pitch);
            let playing = n.start <= t && t <= n.end;
            let sp = self.sprite(s, i, playing);
            let (sw, sh) = (sp.img.width() as i32 - 2 * sp.pad, sp.img.height() as i32 - 2 * sp.pad);
            let bottom = top - (n.start - t) * s.pps;
            let x = (key.centre() - sw as f64 / 2.0).round() as i32 - sp.pad;
            draw::blit(&mut img, &sp.img, x, (bottom - sh as f64).round() as i32 - sp.pad);
            if playing {
                active.push((key, n.right));
            }
            if s.sparks && t >= n.start && t - n.start < 0.3 {
                marks.push(Mark { x: key.centre(), w: sw as f64, age: t - n.start, vel: n.velocity as f64 / 127.0 });
            }
        }
        for m in &marks {
            draw_mark(s, &mut img, m);
        }

        // keyboard
        let kt = top as i32;
        draw::blit(&mut img, &self.whites, 0, kt);
        for (k, right) in active.iter().filter(|a| !a.0.black) {
            let c = if *right { pal.right_hi } else { pal.left_hi };
            let (x0, x1) = (k.x0.round() + 1.0, k.x1.round() - 1.0);
            draw::rect(&mut img, x0, top + 1.0, x1, top + l.white_h - 1.0, &paint(c, a255(150.0)));
        }
        draw::blit(&mut img, &self.blacks, 0, kt);
        for (k, right) in active.iter().filter(|a| a.0.black) {
            let c = if *right { pal.right_hi } else { pal.left_hi };
            let inset = ((k.x1 - k.x0) * 0.12).floor().max(1.0);
            let y1 = top + l.black_h - inset;
            draw::rrect(&mut img, k.x0 + inset, top + 2.0, k.x1 - inset, y1, inset, &paint(c, a255(215.0)));
        }

        s.draw_hands(&mut img, t);
        self.draw_chord(s, &mut img, t);
        if !s.pedal.is_empty() {
            self.draw_sustain(s, &mut img, t);
        }
        if let Some(title) = &self.title {
            self.draw_title(s, &mut img, title);
        }
        if l.bar_h > 0.0 {
            let y = s.hf() - l.bar_h;
            draw::rect(&mut img, 0.0, y, w, s.hf(), &paint(pal.paper_edge, 1.0));
            draw::rect(&mut img, 0.0, y, w * s.played(t), s.hf(), &paint(pal.ink, 1.0));
        }
        // starts and ends on the empty page
        let fade = (s.fade(t) * 256.0) as i32;
        if fade < 256 {
            for (o, p) in img.data_mut().iter_mut().zip(self.page.data()) {
                *o = (*p as i32 + ((*o as i32 - *p as i32) * fade >> 8)) as u8;
            }
        }
        img
    }

    fn draw_title(&self, s: &Stage, img: &mut Pixmap, title: &Text) {
        let (x, y) = ((s.unit() * 0.055).floor(), (s.unit() * 0.045).floor());
        let pal = &s.pal;
        match pal.style {
            Style::Riso => {
                // two inks that don't quite line up
                let o = (self.f_title.size * 0.05).floor().max(2.0);
                title.draw(img, x + o, y + o, &paint(pal.left, a255(230.0)));
                title.draw(img, x, y, &paint(pal.right, a255(235.0)));
            }
            _ => title.draw(img, x, y, &paint(pal.ink, 1.0)),
        }
        if pal.style == Style::Watercolour {
            let uy = y + self.f_title.size * 1.25;
            let lw = (s.ww() * 0.03).max(1.0);
            draw::line(img, &[(x, uy), (x + title.width * 0.6, uy)], lw, &paint(pal.pencil, a255(150.0)));
        }
    }

    fn draw_chord(&self, s: &Stage, img: &mut Pixmap, t: f64) {
        let Some(k) = self.chords.partition_point(|c| c.0 <= t).checked_sub(1) else { return };
        let (pal, size, next) = (&s.pal, self.f_chord.size, self.f_next.size);
        let riso = pal.style == Style::Riso;
        let x = (s.unit() * 0.055).floor();
        let y = (s.unit() * 0.045 + if self.title.is_some() { self.f_title.size * 1.6 } else { 0.0 }).floor();
        let (since, name, _) = &self.chords[k];
        let g = arrive(t - since);
        let ny = y + (1.0 - g) * size * 0.35;
        if riso {
            let o = (size * 0.045).floor().max(2.0);
            name.draw_border(img, x + o, ny + o, (size / 16.0).max(2.0), &paint(pal.paper, a255(200.0 * g)));
            name.draw(img, x + o, ny + o, &paint(pal.right, a255(220.0 * g)));
            name.draw(img, x, ny, &paint(pal.left, a255(240.0 * g)));
        } else {
            name.draw_border(img, x, ny, (size / 14.0).max(2.0), &paint(pal.paper, a255(220.0 * g)));
            name.draw(img, x, ny, &paint(pal.ink, g));
        }
        let Some((at, _, text)) = self.chords.get(k + 1) else { return };
        let soon = at - t;
        if soon >= s.lookahead * 0.7 {
            return;
        }
        let a = 170.0 * ease_out((s.lookahead * 0.7 - soon) / 0.3);
        if riso {
            let (nx, ny) = (x + name.width + size * 0.35, y + size * 0.32);
            text.draw_border(img, nx, ny, (next / 10.0).max(2.0), &paint(pal.paper, a255(a)));
            text.draw(img, nx, ny, &paint(pal.right, a255(a)));
            return;
        }
        let ax = x + name.width + size * 0.3;
        let ay = y + size * 0.62;
        let lw = (next / 12.0).max(1.5);
        let p = paint(pal.pencil, a255(a));
        draw::line(img, &[(ax, ay), (ax + next, ay)], lw, &p);
        let tip = [(ax + next * 0.62, ay - next * 0.3), (ax + next, ay), (ax + next * 0.62, ay + next * 0.3)];
        draw::line(img, &tip, lw, &p);
        text.draw(img, ax + next * 1.35, ay - next * 0.72, &paint(pal.pencil, a255(a * 1.35)));
    }

    fn draw_sustain(&self, s: &Stage, img: &mut Pixmap, t: f64) {
        let down = s.pedal_down(t);
        let w = self.sustain.width;
        let (x, y) = (s.wf() - s.unit() * 0.055 - w, s.unit() * 0.05);
        self.sustain.draw(img, x, y, &paint(s.pal.ink, a255(if down { 235.0 } else { 90.0 })));
        if down {
            let uy = y + self.f_sustain.size * 1.25;
            let lw = (self.f_sustain.size / 12.0).max(1.5);
            let pts = [(x, uy), (x + w * 0.5, uy + 2.0), (x + w, uy - 1.0)];
            draw::line(img, &pts, lw, &paint(s.pal.ink, a255(200.0)));
        }
    }
}

// marks where a note lands ---------------------------------------------------------

fn draw_mark(s: &Stage, img: &mut Pixmap, m: &Mark) {
    let (ww, top, pal) = (s.ww(), s.layout.kb_top, &s.pal);
    let f = m.age / 0.3;
    let e = ease_out(f);
    let strokes = |img: &mut Pixmap, angles: [f64; 4], ln: f64, width: f64, c: Rgb, a: f64| {
        for deg in angles {
            let (sin, cos) = deg.to_radians().sin_cos();
            let r = m.w * 0.55 + ww * 0.15 * e;
            let (x, y) = (m.x + cos * r, top + sin * r * 0.7);
            draw::line(img, &[(x, y), (x + cos * ln * 0.5, y + sin * ln * 0.5)], width, &paint(c, a255(a * (1.0 - f))));
        }
    };
    match pal.style {
        Style::Watercolour => {
            // a few soft drops of colour splash up
            let mut rng = Rng::new((m.x * 7.0) as u64);
            for _ in 0..5 {
                let (sin, cos) = (-160.0 + rng.f() * 140.0f64).to_radians().sin_cos();
                let d = m.w * 0.5 + ww * (0.3 + 0.7 * rng.f()) * e;
                let r = ww * (0.05 + 0.07 * rng.f()) * (1.0 - 0.4 * f);
                let p = paint([120, 110, 130], a255(150.0 * (1.0 - f)));
                draw::ellipse(img, m.x + cos * d, top + sin * d * 0.7, r, r, &p);
            }
        }
        Style::Washi => {
            // little doodled sparkles
            let p = paint(pal.ink, a255(230.0 * (1.0 - f)));
            for side in [-1.0, 1.0] {
                let x = m.x + side * (m.w * 0.6 + ww * 0.35 * e);
                let y = top - ww * (0.5 + 0.4 * e);
                let r = ww * 0.24 * (1.0 - 0.3 * f);
                let lw = (ww * 0.05).max(1.0);
                draw::line(img, &[(x - r, y), (x + r, y)], lw, &p);
                draw::line(img, &[(x, y - r), (x, y + r)], lw, &p);
            }
        }
        Style::Riso => {
            // a halftone burst
            let p = paint([255, 196, 70], a255(220.0 * (1.0 - f)));
            for k in 0..9 {
                let (sin, cos) = (-170.0 + k as f64 * 20.0f64).to_radians().sin_cos();
                for j in 0..3 {
                    let d = m.w * 0.5 + ww * (0.25 + 0.3 * j as f64) * (0.4 + 0.6 * e);
                    let r = ww * 0.07 * (1.0 - j as f64 * 0.25);
                    draw::ellipse(img, m.x + cos * d, top + sin * d * 0.75, r, r, &p);
                }
            }
        }
        Style::Moonlit => {
            let ln = ww * (0.25 + 0.35 * e);
            strokes(img, [-150.0, -115.0, -65.0, -30.0], ln, (ww * 0.045).max(1.0), [244, 222, 160], 230.0);
        }
        Style::Paper | Style::Glow => {
            // little pencil strokes
            let ln = ww * (0.25 + 0.35 * e) * (0.7 + 0.5 * m.vel);
            strokes(img, [-150.0, -125.0, -55.0, -30.0], ln, (ww * 0.04).max(1.0), pal.ink, 200.0);
        }
    }
}

// the page ---------------------------------------------------------------------------

struct Grain {
    top: Rgb,
    bottom: Rgb,
    edge: Rgb,
    fine: f64,
    coarse: f64,
    vignette: f64,
}

/// Paper with grain at two scales and light falling off towards the edges.
fn grain_page(w: usize, h: usize, g: Grain, rng: &mut Rng) -> Vec<[f32; 3]> {
    let fine = rng.normals(w, h);
    let coarse = value_noise(w, h, 10.0, rng, 2);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let ramp = y as f32 / (h.max(2) - 1) as f32;
        let dy = (y as f32 / h as f32 - 0.45) * 2.0;
        for x in 0..w {
            let dx = (x as f32 / w as f32 - 0.5) * 2.0;
            let v = (dx * dx * 0.6 + dy * dy * 0.5).clamp(0.0, 1.0) * g.vignette as f32;
            let n = fine.at(x, y) * g.fine as f32 + coarse.at(x, y) * (g.coarse * 128.0) as f32;
            out.push(std::array::from_fn(|c| {
                let base = g.top[c] as f32 * (1.0 - ramp) + g.bottom[c] as f32 * ramp;
                base * (1.0 - v) + g.edge[c] as f32 * v + n
            }));
        }
    }
    out
}

fn to_pixmap(w: usize, h: usize, page: &[[f32; 3]]) -> Pixmap {
    draw::from_fn(w, h, |x, y| {
        let [r, g, b] = page[y * w + x];
        [r, g, b, 255.0]
    })
}

fn blend(px: &mut [f32; 3], c: Rgb, a: f32) {
    for (o, c) in px.iter_mut().zip(c) {
        *o = *o * (1.0 - a) + c as f32 * a;
    }
}

fn page(s: &Stage) -> Pixmap {
    let (w, h, pal, ww) = (s.w, s.h, &s.pal, s.ww());
    let (wf, hf, top) = (s.wf(), s.hf(), s.layout.kb_top);
    let mut rng = Rng::new(11);
    let grain = |fine, coarse, vignette| Grain {
        top: pal.bg_top,
        bottom: pal.bg_bottom,
        edge: pal.paper_edge,
        fine,
        coarse,
        vignette,
    };
    match pal.style {
        Style::Paper | Style::Glow => {
            let g = Grain { bottom: pal.bg_top, ..grain(0.5, 0.05, 0.6) };
            let mut img = to_pixmap(w, h, &grain_page(w, h, g, &mut rng));
            // faint pencil guides at every C and F, dashed like a ruled page
            for k in s.keys.whites.iter().filter(|k| k.pitch % 12 == 0 || k.pitch % 12 == 5) {
                let p = paint(pal.pencil, a255(if k.pitch % 12 == 0 { 46.0 } else { 26.0 }));
                let x = k.x0.floor();
                for y in (0..top as usize).step_by(14) {
                    draw::rect(&mut img, x, y as f64, x + 1.0, (y as f64 + 8.0).min(top), &p);
                }
            }
            img
        }
        Style::Watercolour => {
            let mut px = grain_page(w, h, grain(0.9, 0.05, 0.45), &mut rng);
            // cold press tooth: a soft emboss of blotchy noise
            let tooth = value_noise(w, h, 3.5, &mut rng, 2);
            for y in 1..h {
                for x in 0..w {
                    let e = (tooth.at(x, y - 1) - tooth.at(x, y)) * 22.0;
                    px[y * w + x].iter_mut().for_each(|c| *c += e);
                }
            }
            // two pale washes bleeding in from the top corners
            for (cx, cy, c, r) in [(0.08, -0.05, [236, 196, 196], 0.55), (0.95, -0.08, [190, 208, 226], 0.6)] {
                let blot = value_noise(w, h, 60.0, &mut rng, 3);
                for (i, p) in px.iter_mut().enumerate() {
                    let (x, y) = (i % w, i / w);
                    let d = ((x as f64 / wf - cx) * wf / hf).hypot(y as f64 / hf - cy) / r;
                    let m = (1.0 - d).max(0.0).powf(1.6) as f32 * (0.55 + 0.45 * (blot.at(x, y) + 0.5).clamp(0.0, 1.0));
                    blend(p, c, m * 0.5);
                }
            }
            to_pixmap(w, h, &px)
        }
        Style::Washi => {
            let mut img = to_pixmap(w, h, &grain_page(w, h, grain(0.7, 0.03, 0.3), &mut rng));
            let step = ww * 0.75;
            let r = (ww * 0.045).max(1.0);
            let p = paint([150, 146, 140], a255(110.0));
            let mut y = step * 0.6;
            while y < top - step * 0.3 {
                let mut x = step * 0.5;
                while x < wf {
                    draw::ellipse(&mut img, x, y, r, r, &p);
                    x += step;
                }
                y += step;
            }
            img
        }
        Style::Riso => {
            let mut img = to_pixmap(w, h, &grain_page(w, h, grain(1.6, 0.04, 0.2), &mut rng));
            // specks of stray ink, like a real riso print
            for _ in 0..w * h / 9000 {
                let (x, y, r) = (rng.f() * wf, rng.f() * top, rng.f() * 1.4 + 0.3);
                let c = if rng.f() < 0.5 { pal.right } else { pal.left };
                draw::ellipse(&mut img, x, y, r, r, &paint(c, a255(60.0)));
            }
            // halftone sun in the corner
            let (cx, cy, r0) = (wf * 0.86, top * 0.28, s.unit() * 0.22);
            let step = (ww * 0.42).floor().max(6.0);
            let p = paint([255, 196, 70], a255(120.0));
            let n = (2.0 * r0 / step) as i32 + 1;
            for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
                let (x, y) = (cx - r0 + i as f64 * step, cy - r0 + j as f64 * step);
                let d = (x - cx).hypot(y - cy) / r0;
                if d < 1.0 {
                    let r = step * 0.46 * (1.0 - d).powf(0.6);
                    draw::ellipse(&mut img, x, y, r, r, &p);
                }
            }
            img
        }
        Style::Moonlit => {
            let mut px = grain_page(w, h, grain(1.2, 0.05, 0.4), &mut rng);
            // a soft moon glow up in the corner
            let (cx, cy) = (wf * 0.84, hf * 0.16);
            let sky = px.clone();
            for (i, p) in px.iter_mut().enumerate() {
                let d = ((i % w) as f64 - cx).hypot((i / w) as f64 - cy) / (s.unit() * 0.55);
                blend(p, [120, 120, 170], ((1.0 - d).max(0.0).powf(2.2) * 0.22) as f32);
            }
            let r = s.unit() * 0.045;
            // the crescent: a disc, minus another disc moved up and right
            let moon = Plane::mask(w, (cy + 2.0 * r) as usize + 2, |m| {
                draw::ellipse(m, cx, cy, r, r, &paint([255; 3], a255(235.0)));
                let mut cut = paint([255; 3], 1.0);
                cut.blend_mode = tiny_skia::BlendMode::DestinationOut;
                draw::ellipse(m, cx + r * 0.5, cy - r * 0.175, r * 0.95, r * 0.925, &cut);
            });
            for (p, m) in px.iter_mut().zip(&moon.v) {
                blend(p, [244, 232, 200], *m);
            }
            drop(sky);
            let mut img = to_pixmap(w, h, &px);
            for _ in 0..(wf * top / 5200.0) as usize {
                let (x, y, b) = (rng.f() * wf, rng.f() * top * 0.9, rng.f());
                let r = 0.5 + b * 1.3;
                draw::ellipse(&mut img, x, y, r, r, &paint([240, 230, 210], a255(60.0 + 150.0 * b * b)));
            }
            // a few drawn four point stars, away from the chord name
            let p = paint([240, 222, 170], a255(170.0));
            let lw = (ww * 0.035).max(1.0);
            for _ in 0..7 {
                let (mut x, mut y) = (rng.f() * wf, rng.f() * top * 0.6);
                while x < wf * 0.3 && y < hf * 0.32 {
                    (x, y) = (rng.f() * wf, rng.f() * top * 0.6);
                }
                let r = ww * (0.15 + 0.2 * rng.f());
                draw::line(&mut img, &[(x - r, y), (x + r, y)], lw, &p);
                draw::line(&mut img, &[(x, y - r), (x, y + r)], lw, &p);
            }
            img
        }
    }
}

// the keyboard --------------------------------------------------------------------------

/// A pencil line through `pts` with a little hand tremble.
fn wobbly(img: &mut Pixmap, a: Pt, b: Pt, rng: &mut Rng, width: f64, amp: f64, p: &tiny_skia::Paint) {
    let n = (((b.0 - a.0).hypot(b.1 - a.1) / (12.0 * S)) as usize).max(2);
    let ph = rng.f() * 6.28;
    let pts: Vec<Pt> = (0..=n)
        .map(|i| {
            let (f, i) = (i as f64 / n as f64, i as f64);
            (lerp(a.0, b.0, f) + amp * (i * 0.9 + ph).sin(), lerp(a.1, b.1, f) + amp * (i * 0.7 + ph).cos())
        })
        .collect();
    draw::line(img, &pts, width, p);
}

/// White keys (with the page under them) and black keys (on nothing).
fn keyboard(s: &Stage, kit: &Kit, page: &Pixmap) -> (Pixmap, Pixmap) {
    let (l, pal, ww) = (&s.layout, &s.pal, s.ww());
    let kb_h = l.kb_h as usize;
    let mut rng = Rng::new(3);
    let (wh, bh) = (l.white_h * S, l.black_h * S);
    let lw = (ww * kit.line_w * S).floor().max(2.0);
    let amp = S * kit.tremble;
    let line = paint(kit.line, a255(kit.line_a));
    let (first, last) = (s.keys.whites[0], s.keys.whites[s.keys.whites.len() - 1]);
    let (x0, x1) = (first.x0 * S, last.x1 * S);

    let mut big = draw::new_pixmap(s.w * SS, kb_h * SS);
    draw::rect(&mut big, x0, 0.0, x1, wh, &paint(pal.key_white, 1.0));
    for x in s.keys.whites.iter().map(|k| k.x0 * S).chain([x1]) {
        wobbly(&mut big, (x, 0.0), (x, wh), &mut rng, lw, amp, &line);
    }
    wobbly(&mut big, (x0, wh), (x1, wh), &mut rng, lw, amp * 1.2, &line);
    // a thin shadow line under the keys
    draw::rect(&mut big, x0, wh + lw, x1, wh + lw * 3.0, &paint([0; 3], a255(22.0)));
    let mut whites = draw::rows(page, l.kb_top as usize, s.h);
    draw::blit(&mut whites, &draw::shrink(&big, SS), 0, 0);
    let font = Font::new(kit.key, (ww * 0.42).min(l.white_h * 0.14));
    let ink = paint(kit.line, a255(235.0));
    for k in &s.keys.whites {
        let mut t = font.layout(&match k.pitch % 12 {
            0 => format!("C{}", k.pitch / 12 - 1),
            _ => note_label(k.pitch).to_string(),
        });
        if t.width > ww * 0.95 {
            t = font.layout(note_label(k.pitch));
        }
        t.draw(&mut whites, k.centre() - t.width / 2.0, l.white_h - font.size * 1.35, &ink);
    }

    let mut big = draw::new_pixmap(s.w * SS, kb_h * SS);
    for k in &s.keys.blacks {
        let (x0, x1) = (k.x0 * S, k.x1 * S);
        let r = (x1 - x0) * 0.14;
        draw::rrect(&mut big, x0, -r, x1, bh, r, &paint(kit.black_line, 1.0));
        draw::rrect(&mut big, x0 + lw, -r, x1 - lw, bh - lw, (r - lw).max(0.0), &paint(pal.key_black, 1.0));
        if let Some((c, a)) = kit.black_hi {
            // a sketched highlight stroke down the key
            let x = lerp(x0, x1, 0.28);
            wobbly(&mut big, (x, bh * 0.08), (x, bh * 0.8), &mut rng, (lw / 2.0).max(1.0), S * 0.4, &paint(c, a255(a)));
        }
    }
    let mut blacks = draw::shrink(&big, SS);
    // the line the notes land on
    let w = s.wf();
    if pal.style == Style::Washi {
        // a strip of mustard washi tape
        let h = (ww * 0.32).floor().max(4.0);
        draw::rect(&mut blacks, 0.0, 0.0, w, h, &paint(pal.tape, a255(230.0)));
        let step = (ww * 0.5).floor().max(5.0);
        let stripe = paint(scale(pal.tape, 0.86), a255(200.0));
        let mut strip = draw::new_pixmap(s.w, h as usize);
        for k in 0..((w + h) / step) as usize + 1 {
            let x = k as f64 * step;
            draw::line(&mut strip, &[(x - h, h), (x, 0.0)], (step / 4.0).max(1.0), &stripe);
        }
        draw::blit(&mut blacks, &strip, 0, 0);
        draw::rect(&mut blacks, 0.0, h, w, h + 1.0, &paint([0; 3], a255(30.0)));
    } else {
        let h = (ww * 0.05).max(2.0) / 2.0 + 1.0;
        draw::rect(&mut blacks, 0.0, 0.0, w, h, &paint(kit.hit_line.0, a255(kit.hit_line.1)));
    }
    (whites, blacks)
}

// note blocks ---------------------------------------------------------------------------------

/// One note block on its own big canvas.
struct Block<'a> {
    s: &'a Stage,
    /// size on screen
    w: f64,
    h: f64,
    right: bool,
    playing: bool,
    black: bool,
    seed: u64,
    /// canvas size and the block's box on it
    cw: usize,
    ch: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl<'a> Block<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(s: &'a Stage, w: f64, h: f64, pad: f64, right: bool, playing: bool, black: bool, seed: u64) -> Self {
        Block {
            s,
            w,
            h,
            right,
            playing,
            black,
            seed,
            cw: (w + 2.0 * pad) as usize * SS,
            ch: (h + 2.0 * pad) as usize * SS,
            x0: pad * S,
            y0: pad * S,
            x1: (pad + w) * S,
            y1: (pad + h) * S,
        }
    }

    fn draw(&self) -> Pixmap {
        let mut rng = Rng::new(self.seed);
        match self.s.pal.style {
            Style::Paper | Style::Glow => self.pencil(&mut rng),
            Style::Watercolour => self.watercolour(&mut rng),
            Style::Washi => self.washi(&mut rng),
            Style::Riso => self.riso(&mut rng),
            Style::Moonlit => self.moonlit(&mut rng),
        }
    }

    fn colour(&self) -> Rgb {
        let p = &self.s.pal;
        match (self.right, self.playing) {
            (true, true) => p.right_hi,
            (true, false) => p.right,
            (false, true) => p.left_hi,
            (false, false) => p.left,
        }
    }

    /// The block's width on the big canvas.
    fn bw(&self) -> f64 {
        self.w * S
    }

    fn mask(&self, f: impl FnOnce(&mut Pixmap)) -> Plane {
        Plane::mask(self.cw, self.ch, f)
    }

    fn round_mask(&self, r: f64) -> Plane {
        self.mask(|m| draw::rrect(m, self.x0, self.y0, self.x1, self.y1, r, &paint([255; 3], 1.0)))
    }

    /// Diagonal stripes across the canvas.
    fn stripes(&self, img: &mut Pixmap, step: f64, width: f64, p: &tiny_skia::Paint) {
        let (w, h) = (self.cw as f64, self.ch as f64);
        let mut k = -h;
        while k < w {
            draw::line(img, &[(k, h), (k + h, 0.0)], width, p);
            k += step;
        }
    }

    /// Keep only what's inside the mask.
    fn clip(&self, img: &mut Pixmap, mask: &Plane, alpha: impl Fn(usize) -> f32) {
        for (i, px) in img.data_mut().chunks_exact_mut(4).enumerate() {
            let a = (mask.v[i] * alpha(i)).clamp(0.0, 1.0);
            px.iter_mut().for_each(|c| *c = (*c as f32 * a + 0.5) as u8);
        }
    }

    fn pencil(&self, rng: &mut Rng) -> Pixmap {
        let mut col = self.colour();
        if self.black {
            col = scale(col, 0.86);
        }
        let ink = self.s.pal.ink;
        let r = (self.w * 0.24).min(self.h * 0.45) * S;
        let pts = draw::round_rect_pts(self.x0, self.y0, self.x1, self.y1, r, 10.0 * S);
        let ph: [f64; 4] = std::array::from_fn(|_| rng.f() * 6.28);
        let shape = draw::wobble(&pts, S * 0.45, ph[0], ph[1]);
        let mask = self.mask(|m| draw::polygon(m, &shape, &paint([255; 3], 1.0)));
        let mut img = draw::solid(self.cw, self.ch, col);
        // pencil hatching in a darker shade of the block's colour
        let step = (self.w * 0.22).floor().max(4.0) * S;
        self.stripes(&mut img, step, S * 0.7, &paint(scale(col, 0.78), a255(110.0)));
        // a lighter streak down the left, the paper showing through
        let x = self.x0 + self.bw() * 0.22;
        draw::line(&mut img, &[(x, self.y0 + r), (x, self.y1 - r)], self.bw() * 0.1, &paint([255; 3], a255(70.0)));
        self.clip(&mut img, &mask, |_| 1.0);
        let lw = (self.w * 0.075 * S).max(2.0);
        draw::outline(&mut img, &shape, lw, &paint(ink, 1.0));
        // a second, lighter pass, the way a pencil never quite lands on the same line
        draw::outline(&mut img, &draw::wobble(&pts, S * 0.45, ph[2], ph[3]), lw / 2.0, &paint(ink, a255(90.0)));
        img
    }

    fn watercolour(&self, rng: &mut Rng) -> Pixmap {
        let (w, h, bw) = (self.cw, self.ch, self.bw());
        let r = (self.w * 0.3).min(self.h * 0.45) * S;
        let soft = self.round_mask(r).blur((bw * 0.08).max(2.0));
        let edge = value_noise(w, h, bw * 0.35, rng, 3);
        let mut mask = soft;
        for (m, e) in mask.v.iter_mut().zip(&edge.v) {
            *m = ((*m - 0.5 + e * 0.22) * 9.0 + 0.5).clamp(0.0, 1.0);
        }
        // edge darkening, where the pigment dried
        let inner = mask.clone().blur(bw * 0.07);
        let pool = value_noise(w, h, bw * 0.5, rng, 4);
        let mixing = value_noise(w, h, bw * 1.6, rng, 2);
        let grain: Vec<f32> = (0..4096).map(|_| rng.normal() as f32).collect();
        let (base, pools, mixes) = if self.playing { (0.8, 0.08, 0.5) } else { (0.6, 0.16, 0.9) };
        let c1 = self.colour();
        let c2 = if self.right { self.s.pal.right_2 } else { self.s.pal.left_2 };
        let deep = if self.black { 0.86 } else { 1.0 };
        draw::from_fn(w, h, |x, y| {
            let i = y * w + x;
            let m = mask.v[i];
            if m <= 0.0 {
                return [0.0; 4];
            }
            let rim = (m - inner.v[i]).clamp(0.0, 1.0) * 2.2;
            let g = grain[(x.wrapping_mul(31) ^ y.wrapping_mul(1031)) % 4096] * 0.035;
            let a = (m * (base + pool.v[i] * pools + g) + rim * 0.38 * m).clamp(0.0, 1.0);
            let f = (0.5 + mixing.v[i] * mixes).clamp(0.0, 1.0);
            let k = (1.0 - rim * 0.25) * deep;
            let c = |n: usize| (c1[n] as f32 * (1.0 - f) + c2[n] as f32 * f) * k;
            [c(0), c(1), c(2), a * 255.0]
        })
    }

    fn washi(&self, rng: &mut Rng) -> Pixmap {
        let (w, h, bw) = (self.cw, self.ch, self.bw());
        let (x0, y0, x1, y1) = (self.x0, self.y0, self.x1, self.y1);
        let mut col = self.colour();
        if self.black {
            col = scale(col, 0.9);
        }
        // torn ends: little irregular teeth across the top and bottom
        let tooth = (bw * 0.11).max(2.0);
        let n = ((bw / tooth) as usize).max(3);
        let mut pts = vec![(x0, y0)];
        let mut bite = |k: usize| (rng.f() * 0.9 + 0.1) * tooth * (k % 2) as f64;
        for k in 1..n {
            pts.push((lerp(x0, x1, k as f64 / n as f64), y0 + bite(k)));
        }
        pts.extend([(x1, y0), (x1, y1)]);
        for k in (1..n).rev() {
            pts.push((lerp(x0, x1, k as f64 / n as f64), y1 - bite(k)));
        }
        pts.push((x0, y1));
        let mask = self.mask(|m| draw::polygon(m, &pts, &paint([255; 3], 1.0)));

        let mut tape = draw::solid(w, h, col);
        if self.right {
            let step = (bw * 0.32).max(6.0);
            self.stripes(&mut tape, step, step / 3.0, &paint(scale(col, 0.8), a255(180.0)));
        } else {
            // polka dots
            let step = bw * 0.36;
            let p = paint([255; 3], a255(170.0));
            let (mut y, mut row) = (step * 0.5, 0);
            while y < h as f64 {
                let mut x = step * (0.25 + 0.5 * (row % 2) as f64);
                while x < w as f64 {
                    draw::ellipse(&mut tape, x, y, step * 0.2, step * 0.2, &p);
                    x += step;
                }
                y += step * 0.6;
                row += 1;
            }
        }
        // paper fibre: the tape is a little see-through and uneven
        let fibre = value_noise(w, h, bw * 0.2, rng, 3);
        let base = if self.playing { 0.86 } else { 0.78 };
        self.clip(&mut tape, &mask, |i| base + fibre.v[i] * 0.08);

        // a soft shadow so it sits on the page
        let shadow = mask.blur(bw * 0.06);
        let (dx, dy) = (S as i32, (S * 1.5) as i32);
        let mut out = draw::from_fn(w, h, |x, y| [60.0, 50.0, 40.0, shadow.moved(x, y, dx, dy) * 0.16 * 255.0]);
        draw::blit(&mut out, &tape, 0, 0);
        if self.playing {
            // a sheen across the tape
            let x = x0 + bw * 0.2;
            draw::line(&mut out, &[(x, y0 + tooth), (x, y1 - tooth)], bw * 0.1, &paint([255; 3], a255(110.0)));
        }
        out
    }

    fn riso(&self, rng: &mut Rng) -> Pixmap {
        let (w, h, bw) = (self.cw, self.ch, self.bw());
        let pal = &self.s.pal;
        let (main, other) = if self.right { (pal.right, pal.left) } else { (pal.left, pal.right) };
        let mask = self.round_mask((self.w * 0.5).min(self.h * 0.5) * S);
        // uneven ink with the odd missed speck
        let mut ink = |c: Rgb, density: f32, m: &dyn Fn(usize, usize) -> f32| {
            let blot = value_noise(w, h, 18.0, rng, 2);
            let seed = rng.next() | 1;
            draw::from_fn(w, h, |x, y| {
                let m = m(x, y);
                if m <= 0.0 {
                    return [0.0; 4];
                }
                let i = y * w + x;
                let miss = Rng::new(seed.wrapping_add(i as u64)).next() % 1000 >= 985;
                let a = m * (density + blot.v[i] * 0.12 - if miss { 0.6 } else { 0.0 }).clamp(0.0, 1.0);
                [c[0] as f32, c[1] as f32, c[2] as f32, a * 255.0]
            })
        };
        if self.playing {
            // second ink, knocked out of register, overprinting
            let off = (bw * 0.1) as i32;
            let mut out = ink(other, 0.85, &|x, y| mask.moved(x, y, off, -off));
            let top = ink(main, 0.9, &|x, y| mask.at(x, y) * 0.92);
            draw::blit(&mut out, &top, 0, 0);
            return out;
        }
        if self.h < self.w * 2.5 {
            return ink(main, 0.92, &|x, y| mask.at(x, y));
        }
        // halftone fade towards the top of the block
        let fade = (self.h * S * 0.5).min(bw * 1.6).max(1.0);
        let step = (bw * 0.16).max(4.0);
        ink(main, 0.92, &|x, y| {
            let f = ((y as f64 - self.y0) / fade).clamp(0.0, 1.0);
            if f >= 1.0 {
                return mask.at(x, y);
            }
            let (x_, y_) = (x as f64, y as f64);
            let gx = (x_ % step) / step - 0.5;
            let gy = ((y_ + ((x_ / step).floor() % 2.0) * step / 2.0) % step) / step - 0.5;
            if gx.hypot(gy) < 0.2 + 0.5 * f { mask.at(x, y) } else { 0.0 }
        })
    }

    fn moonlit(&self, rng: &mut Rng) -> Pixmap {
        let (w, h, bw) = (self.cw, self.ch, self.bw());
        let dim = if self.black { 0.9f32 } else { 1.0 };
        let col = self.colour().map(|c| c as f32 * dim);
        let r = (self.w * 0.3).min(self.h * 0.45) * S;
        let ph = rng.f() * 6.0;
        let box_ = draw::round_rect_pts(self.x0, self.y0, self.x1, self.y1, r, 10.0 * S);
        let shape = draw::wobble(&box_, S * 0.45, ph, ph * 2.3);
        let mask = self.mask(|m| draw::polygon(m, &shape, &paint([255; 3], 1.0)));
        let chalk: Vec<f32> = (0..4096).map(|_| rng.normal() as f32).collect();
        // lighter at the bottom where it meets the keys
        let body = draw::from_fn(w, h, |x, y| {
            let f = ((y as f64 - self.y0) / (self.y1 - self.y0).max(1.0)).clamp(0.0, 1.0) as f32;
            let k = 0.82 + 0.18 * f;
            let g = chalk[(x.wrapping_mul(31) ^ y.wrapping_mul(1031)) % 4096];
            [col[0] * k, col[1] * k, col[2] * k, mask.at(x, y) * (0.92 + g * 0.05).clamp(0.0, 1.0) * 255.0]
        });
        let mut out = if self.playing {
            let glow = mask.blur(bw * 0.18);
            let mut g = draw::from_fn(w, h, |x, y| [col[0], col[1], col[2], glow.at(x, y) * 0.8 * 255.0]);
            draw::blit(&mut g, &body, 0, 0);
            g
        } else {
            body
        };
        if self.h > self.w * 0.9 {
            let x = self.x0 + bw * 0.24;
            draw::line(&mut out, &[(x, self.y0 + r), (x, self.y1 - r)], bw * 0.08, &paint([255; 3], a255(70.0)));
        }
        draw::outline(&mut out, &shape, (self.w * 0.06 * S).max(2.0), &paint([250, 240, 214], a255(230.0)));
        out
    }
}
