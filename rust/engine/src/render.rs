//! What a frame needs, for every look, and the way to get one.
//!
//! A `Renderer` is built once per video or preview and never changes while
//! drawing, so frames can be drawn on every CPU core at once in any order.

use tiny_skia::Pixmap;

use crate::draw::{self, a255, Pt};
use crate::drawn::Drawn;
use crate::glow::Glow;
use crate::hands::{ease_out, lerp, HandPlan, REST_U};
use crate::keyboard::{self, Keys};
use crate::midi::Song;
use crate::notes::{self, Note, Sustain};
use crate::theme::{self, Palette, Style};
use crate::{Error, Result};

pub const LEAD_FRACTION: f64 = 0.75;
pub const TAIL: f64 = 1.6;
const MIN_KEY_PX: f64 = 80.0;
pub const FADE_IN: f64 = 0.4;
pub const FADE_OUT: f64 = 1.0;

/// How the video should look.
#[derive(Debug, Clone)]
pub struct Look {
    pub theme: String,
    pub title: Option<String>,
    pub sustain: Sustain,
    pub split: Option<i32>,
    pub hands: bool,
    pub sparks: bool,
    pub bar_lines: bool,
    pub progress: bool,
    /// seconds of notes visible above the keys, None picks it for the size
    pub lookahead: Option<f64>,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            theme: theme::DEFAULT.into(),
            title: None,
            sustain: Sustain::Keys,
            split: None,
            hands: true,
            sparks: true,
            bar_lines: true,
            progress: true,
            lookahead: None,
        }
    }
}

/// Seconds of music visible above the keys, so blocks fall at a comfy speed.
fn default_lookahead(fall_height: f64) -> f64 {
    (fall_height / 380.0).clamp(2.2, 5.0)
}

/// Heights of everything from the keys down, in px.
#[derive(Debug, Clone, Copy, Default)]
pub struct Layout {
    /// y of the line the notes land on
    pub kb_top: f64,
    /// from there to the bottom of the keyboard strip
    pub kb_h: f64,
    pub white_h: f64,
    pub black_h: f64,
    /// how far the keys start below `kb_top`
    pub key_y: f64,
    pub bar_h: f64,
}

/// The song and the measurements every look shares.
pub struct Stage {
    pub w: usize,
    pub h: usize,
    pub notes: Vec<Note>,
    pub pedal: Vec<(f64, f64)>,
    pub bars: Vec<f64>,
    pub keys: Keys,
    pub pal: Palette,
    pub title: Option<String>,
    pub sparks: bool,
    pub hands_on: bool,
    pub layout: Layout,
    pub lookahead: f64,
    pub duration: f64,
    /// px per second
    pub pps: f64,
    longest: f64,
    hands: Vec<HandPlan>,
}

impl Stage {
    pub fn ww(&self) -> f64 {
        self.keys.ww
    }

    pub fn unit(&self) -> f64 {
        self.w.min(self.h) as f64
    }

    pub fn wf(&self) -> f64 {
        self.w as f64
    }

    pub fn hf(&self) -> f64 {
        self.h as f64
    }

    pub fn pedal_down(&self, t: f64) -> bool {
        self.pedal.iter().any(|p| p.0 <= t && t < p.1)
    }

    /// Notes on screen at `t`, white key notes first so black ones end up on top.
    pub fn visible(&self, t: f64) -> Vec<usize> {
        let from = self.notes.partition_point(|n| n.start < t - self.longest - 0.1);
        let mut v: Vec<usize> = self.notes[from..]
            .iter()
            .enumerate()
            .take_while(|(_, n)| n.start <= t + self.lookahead)
            .filter(|(_, n)| n.end >= t - 0.02)
            .map(|(i, _)| i + from)
            .collect();
        v.sort_by_key(|&i| keyboard::is_black(self.notes[i].pitch));
        v
    }

    /// 0..1, how much of the picture is there at the start and the end.
    pub fn fade(&self, t: f64) -> f64 {
        (t / FADE_IN).min((self.duration - t) / FADE_OUT).clamp(0.0, 1.0)
    }

    pub fn played(&self, t: f64) -> f64 {
        (t / self.duration).clamp(0.0, 1.0)
    }
}

enum Skin {
    Glow(Box<Glow>),
    Drawn(Box<Drawn>),
}

pub struct Renderer {
    pub stage: Stage,
    skin: Skin,
}

impl Renderer {
    /// `lead_in` None gives the first note time to fall in from the top.
    /// `audio_len` keeps the video going until a longer recording ends.
    pub fn new(song: &Song, look: &Look, w: usize, h: usize, lead_in: Option<f64>, audio_len: f64) -> Result<Renderer> {
        let notes = notes::collect(song, look.split, look.sustain);
        if notes.is_empty() {
            return Err(Error::user("no piano notes found in that MIDI"));
        }
        let pal = theme::get(&look.theme)?;
        // video needs even dimensions
        let (w, h) = ((w / 2 * 2).max(64), (h / 2 * 2).max(64));
        let (wf, hf) = (w as f64, h as f64);

        let lowest = notes.iter().map(|n| n.pitch).min().unwrap();
        let highest = notes.iter().map(|n| n.pitch).max().unwrap();
        let (lo, hi) = keyboard::snap_range(lowest, highest, ((wf / MIN_KEY_PX) as usize).max(15));
        let margin = (wf * 0.012).floor();
        let keys = Keys::build(margin, wf - margin, lo, hi);
        let ww = keys.ww;

        let portrait = hf > wf * 1.2;
        let bar_h = if look.progress { (hf * 0.0035).floor().max(4.0) } else { 0.0 };
        // with hands, leave room under the keys for the palms
        let palms = (ww * if portrait { 2.6 } else { 1.5 }).floor();
        let layout = if pal.style == Style::Glow {
            let kb_h = (hf * 0.2).min((hf * 0.1).max(ww * 4.4)).floor();
            let felt = (kb_h * 0.045).floor().max(3.0);
            let white_h = kb_h - felt - bar_h - (kb_h * 0.02).floor().max(2.0);
            Layout {
                kb_top: hf - kb_h - if look.hands { palms } else { 0.0 },
                kb_h,
                white_h,
                black_h: (white_h * 0.63).floor(),
                key_y: felt,
                bar_h,
            }
        } else {
            let white_h = (hf * if portrait { 0.2 } else { 0.17 }).min((hf * 0.1).max(ww * 4.2)).floor();
            let below = if look.hands { palms } else { (ww * 0.4).floor() };
            let kb_top = hf - bar_h - below - white_h;
            Layout { kb_top, kb_h: hf - kb_top, white_h, black_h: (white_h * 0.62).floor(), key_y: 0.0, bar_h }
        };
        let lookahead = look.lookahead.filter(|l| *l > 0.0).unwrap_or_else(|| default_lookahead(layout.kb_top));

        let hands = if look.hands {
            [false, true].iter().filter_map(|&r| HandPlan::new(&notes, &keys, r, ww * 2.4, wf - ww * 2.4)).collect()
        } else {
            vec![]
        };
        let note_end = notes.iter().map(|n| n.end).fold(0.0, f64::max);
        let bars = if look.bar_lines {
            song.downbeats().into_iter().filter(|b| *b <= note_end).collect()
        } else {
            vec![]
        };
        let lead = lead_in.unwrap_or(lookahead * LEAD_FRACTION - notes[0].start).max(0.0);
        let mut stage = Stage {
            w,
            h,
            longest: notes.iter().map(|n| n.end - n.start).fold(0.0, f64::max),
            pedal: keyboard::pedal_intervals(&song.instruments),
            notes,
            bars,
            keys,
            pal,
            title: look.title.clone().filter(|t| !t.trim().is_empty()),
            sparks: look.sparks,
            hands_on: look.hands,
            layout,
            lookahead,
            duration: (note_end + lead + TAIL).max(if audio_len > 0.0 { audio_len + lead + 0.3 } else { 0.0 }),
            pps: layout.kb_top / lookahead,
            hands,
        };
        // everything moves later by the lead in
        for n in &mut stage.notes {
            n.start += lead;
            n.end += lead;
        }
        for p in &mut stage.pedal {
            p.0 += lead;
            p.1 += lead;
        }
        stage.bars.iter_mut().for_each(|b| *b += lead);
        stage.hands.iter_mut().for_each(|p| p.shift(lead));

        let skin = match stage.pal.style {
            Style::Glow => Skin::Glow(Box::new(Glow::new(&stage))),
            _ => Skin::Drawn(Box::new(Drawn::new(&stage))),
        };
        Ok(Renderer { stage, skin })
    }

    /// How long the first note waits, which is also how late the sound starts.
    pub fn lead_in(&self, song_first: f64) -> f64 {
        self.stage.notes[0].start - song_first
    }

    /// The picture at `t` seconds.
    pub fn frame(&self, t: f64) -> Pixmap {
        match &self.skin {
            Skin::Glow(g) => g.frame(&self.stage, t),
            Skin::Drawn(d) => d.frame(&self.stage, t),
        }
    }

    /// Forget pre-drawn notes that aren't needed around `t` any more.
    pub fn trim(&self, t: f64) {
        if let Skin::Drawn(d) = &self.skin {
            d.trim(&self.stage, t);
        }
    }

    /// A moment a little into the song where something is playing, for a still.
    pub fn good_moment(&self) -> f64 {
        let n = &self.stage.notes;
        let (first, end) = (n[0].start, n.iter().map(|n| n.end).fold(0.0, f64::max));
        let target = first + ((end - first) * 0.3).min(6.0);
        n.iter().find(|n| n.start >= target).map_or(target, |n| n.start + 0.08).max(FADE_IN)
    }
}

// hands ------------------------------------------------------------------------

const HAND_SCALE: f64 = 1.1;
const KNUCKLE_U: [f64; 5] = [-1.75, -1.05, -0.02, 0.92, 1.72];
/// how far below the knuckle line, in keys
const KNUCKLE_V: [f64; 5] = [1.25, 0.16, 0.0, 0.1, 0.34];
/// finger length relative to the middle finger
const LENGTH: [f64; 5] = [1.05, 0.95, 1.05, 0.98, 0.78];
/// finger width in white keys
const WIDTH: [f64; 5] = [0.70, 0.56, 0.58, 0.55, 0.48];

/// (u, v) in white keys: u towards the pinky, v down from the knuckles
const PALM: [Pt; 14] = [
    (-1.42, 0.30),
    (-0.62, -0.16),
    (0.40, -0.14),
    (1.30, 0.02),
    (2.02, 0.42),
    (2.18, 1.25),
    (2.0, 2.2),
    (1.62, 3.05),
    (1.52, 7.0),
    (-1.30, 7.0),
    (-1.38, 3.05),
    (-1.82, 2.15),
    (-2.05, 1.45),
    (-1.78, 0.78),
];

/// Closed smooth curve through `p`.
fn catmull(p: &[Pt]) -> Vec<Pt> {
    let n = p.len();
    let mut out = Vec::with_capacity(n * 6);
    for i in 0..n {
        let (a, b, c, d) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n], p[(i + 2) % n]);
        for s in 0..6 {
            let t = s as f64 / 6.0;
            let f = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            out.push((f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1)));
        }
    }
    out
}

struct Bone {
    knuckle: Pt,
    joint: Pt,
    tip: Pt,
    base_w: f64,
    tip_w: f64,
    press: f64,
}

/// A finger or palm outline moved, grown and scaled into place.
struct Pose<'a> {
    grow: f64,
    scale: f64,
    origin: Pt,
    /// how far a part held at this height is pushed away, for the shadow
    push: Option<&'a dyn Fn(f64) -> Pt>,
}

impl Stage {
    /// Each hand's (x, lift), nudged apart so the two hands don't sit on top of each other.
    fn hand_centres(&self, t: f64) -> Vec<(f64, f64)> {
        let mut got: Vec<_> = self.hands.iter().map(|p| p.centre(t)).collect();
        if let [l, r] = &mut got[..] {
            let need = 4.4 * self.ww() * HAND_SCALE;
            let gap = r.0 - l.0;
            if gap > 0.0 && gap < need {
                let push = (1.3 * self.ww()).min((need - gap) / 2.0);
                l.0 -= push;
                r.0 += push;
            }
        }
        got
    }

    pub fn draw_hands(&self, img: &mut Pixmap, t: f64) {
        for (plan, (x, lift)) in self.hands.iter().zip(self.hand_centres(t)) {
            self.draw_hand(img, plan, t, x, lift);
        }
    }

    fn draw_hand(&self, img: &mut Pixmap, plan: &HandPlan, t: f64, x: f64, lift: f64) {
        let (ww, l, pal) = (self.ww(), &self.layout, &self.pal);
        let dir = plan.dir();
        let sc = ww * HAND_SCALE * (1.0 + 0.035 * lift);
        let tip_white = l.key_y + l.white_h * 0.72;
        let tip_black = l.key_y + l.black_h * 0.78;
        let knuckle_y = (tip_white + ww * 1.85).min(self.hf() - l.kb_top - l.bar_h - ww * 0.8);
        let finger_len = knuckle_y - tip_white;
        let ky = l.kb_top + knuckle_y;

        let bones: Vec<Bone> = (0..5)
            .map(|f| {
                let sway = 0.035 * ww * (t * 1.9 + f as f64 * 1.3 + if plan.right { 1.0 } else { 0.0 }).sin();
                let g = plan.finger(f, t, x + dir * REST_U[f] * sc + sway);
                let knuckle = (x + dir * KNUCKLE_U[f] * sc, ky + KNUCKLE_V[f] * sc);
                let tip_y = if f == 0 {
                    l.kb_top + lerp(tip_white + ww * 0.55, tip_black + ww * 0.3, g.black)
                } else {
                    lerp(knuckle.1 - finger_len * LENGTH[f], l.kb_top + tip_black, g.black * 0.85)
                };
                let tip = (g.x, tip_y + g.press * 0.1 * finger_len);
                let base_w = WIDTH[f] * sc;
                Bone {
                    knuckle,
                    joint: ((knuckle.0 + tip.0) / 2.0, (knuckle.1 + tip.1) / 2.0),
                    tip,
                    base_w,
                    tip_w: base_w * 0.86 * (1.0 + 0.08 * (-g.press).max(0.0)),
                    press: g.press,
                }
            })
            .collect();
        let palm = catmull(&PALM.map(|(u, v)| (x + dir * u * sc, ky + v * sc)));

        let shape = |img: &mut Pixmap, pose: &Pose, p: &tiny_skia::Paint| {
            let place = |q: Pt, off: Pt| {
                ((q.0 + off.0 - pose.origin.0) * pose.scale, (q.1 + off.1 - pose.origin.1) * pose.scale)
            };
            for b in &bones {
                let off = pose.push.map_or((0.0, 0.0), |f| f(b.press));
                let mid_w = (b.base_w + b.tip_w) / 2.0;
                for (a, c, wa, wc) in [(b.knuckle, b.joint, b.base_w, mid_w), (b.joint, b.tip, mid_w, b.tip_w)] {
                    let (a, c) = (place(a, off), place(c, off));
                    let (ra, rc) = ((wa + pose.grow) / 2.0 * pose.scale, (wc + pose.grow) / 2.0 * pose.scale);
                    let ln = (c.0 - a.0).hypot(c.1 - a.1).max(1e-6);
                    let (nx, ny) = (-(c.1 - a.1) / ln, (c.0 - a.0) / ln);
                    draw::polygon(
                        img,
                        &[
                            (a.0 + nx * ra, a.1 + ny * ra),
                            (c.0 + nx * rc, c.1 + ny * rc),
                            (c.0 - nx * rc, c.1 - ny * rc),
                            (a.0 - nx * ra, a.1 - ny * ra),
                        ],
                        p,
                    );
                    draw::ellipse(img, a.0, a.1, ra, ra, p);
                    draw::ellipse(img, c.0, c.1, rc, rc, p);
                }
            }
            let off = pose.push.map_or((0.0, 0.0), |f| f(-0.2 - lift));
            let pts: Vec<Pt> = palm.iter().map(|&q| place(q, off)).collect();
            draw::polygon(img, &pts, p);
            if pose.grow > 0.0 {
                draw::outline(img, &pts, pose.grow * pose.scale, p);
            }
        };

        // soft shadow on the keys, further away from the parts held higher
        let xs = || palm.iter().map(|p| p.0).chain(bones.iter().map(|b| b.tip.0));
        let left = xs().fold(f64::INFINITY, f64::min) - ww * 1.2;
        let right = xs().fold(f64::NEG_INFINITY, f64::max) + ww * 1.2;
        let top = bones.iter().map(|b| b.tip.1).fold(f64::INFINITY, f64::min) - ww * 0.8;
        if right <= 0.0 || left >= self.wf() {
            return;
        }
        let small = 0.5;
        let (bx, by) = (left.floor(), top.floor());
        let (sw, sh) = (((right - bx) * small) as usize + 2, ((self.hf() - by) * small) as usize + 2);
        let push = |press: f64| {
            let h = 0.5 - 0.5 * press;
            (ww * (0.12 + 0.3 * h), ww * (0.18 + 0.38 * h))
        };
        let shadow = draw::Plane::mask(sw, sh, |m| {
            shape(m, &Pose { grow: 0.0, scale: small, origin: (bx, by), push: Some(&push) }, &draw::paint([255; 3], 1.0))
        })
        .blur(ww * small * 0.22);
        let w = self.w as i32;
        let data = img.data_mut();
        for y in (by as i32).max(0)..self.h as i32 {
            for px in (bx as i32).max(0)..(right as i32).min(w) {
                let a = shadow.sample((px as f32 - bx as f32) * 0.5 - 0.25, (y as f32 - by as f32) * 0.5 - 0.25) * 0.32;
                if a > 0.002 {
                    let o = ((y * w + px) * 4) as usize;
                    for c in 0..3 {
                        let v = data[o + c] as f32;
                        data[o + c] = (v + (pal.hand_shadow[c] as f32 - v) * a + 0.5) as u8;
                    }
                }
            }
        }

        // the outline is the same hand, a bit bigger, underneath
        let here = |grow| Pose { grow, scale: 1.0, origin: (0.0, 0.0), push: None };
        let ol = (ww * 0.055).max(0.75);
        shape(img, &here(ol * 2.0), &draw::paint(pal.skin_line, 1.0));
        shape(img, &here(0.0), &self.skin_paint(x, ky, dir));

        let lw = (ww * 0.03).max(0.6);
        for b in &bones {
            // knuckle crease, a nail, and a flush of colour on a pressed fingertip
            let jw = (b.base_w + b.tip_w) / 2.0 * 0.32;
            let (jx, jy) = b.joint;
            draw::arc(img, jx, jy, jw, jw * 0.6, 200.0, 340.0, lw, &draw::paint(pal.skin_line, a255(150.0)));
            let (nw, nh) = (b.tip_w * 0.30, b.tip_w * 0.36);
            if b.press > 0.2 {
                let r = b.tip_w * 0.45;
                draw::ellipse(img, b.tip.0, b.tip.1, r, r, &draw::paint([236, 150, 140], a255(70.0 * b.press)));
            }
            if let Some(nail) = draw::ellipse_path(b.tip.0, b.tip.1 + nh * 0.15, nw, nh) {
                let id = tiny_skia::Transform::identity();
                img.fill_path(&nail, &draw::paint(pal.nail, a255(230.0)), tiny_skia::FillRule::Winding, id, None);
                draw::stroke_path(img, &nail, lw, false, &draw::paint(pal.skin_line, a255(140.0)));
            }
        }
        for f in 1..5 {
            let k = bones[f].knuckle;
            let r = WIDTH[f] * sc * 0.22;
            draw::arc(img, k.0, k.1 + sc * 0.28, r, r * 0.5, 190.0, 350.0, lw, &draw::paint(pal.skin_line, a255(90.0)));
        }
    }

    /// Skin with soft light from the thumb side, a bit deeper towards the wrist.
    fn skin_paint(&self, x: f64, ky: f64, dir: f64) -> tiny_skia::Paint<'static> {
        use tiny_skia::{Color, GradientStop, LinearGradient, Paint, Point, SpreadMode, Transform};
        // shade = 0.35 + 0.35 * dx / (4.5 keys) + 0.35 * dy / (4 keys), clamped to 0..1
        let key = self.ww() * HAND_SCALE;
        let g = (0.35 / (key * 4.5) * dir, 0.35 / (key * 4.0));
        let len2 = g.0 * g.0 + g.1 * g.1;
        let at = |f: f64| {
            let k = (f - 0.35) / len2;
            Point::from_xy((x + g.0 * k) as f32, (ky + g.1 * k) as f32)
        };
        let c = |c: theme::Rgb| Color::from_rgba8(c[0], c[1], c[2], 255);
        let stops = vec![GradientStop::new(0.0, c(self.pal.skin)), GradientStop::new(1.0, c(self.pal.skin_shade))];
        let shader = LinearGradient::new(at(0.0), at(1.0), stops, SpreadMode::Pad, Transform::identity());
        let mut p = Paint { anti_alias: true, ..Paint::default() };
        if let Some(s) = shader {
            p.shader = s;
        }
        p
    }
}

/// Soft arrival of a label: how much of it is there, `age` seconds after it changed.
pub fn arrive(age: f64) -> f64 {
    ease_out(age / 0.25)
}
