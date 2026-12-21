//! Small drawing toolkit on top of tiny-skia: shapes, text, blur, noise and fast blits.
//!
//! Every image is a `Pixmap`, which is premultiplied RGBA.

use std::sync::{Arc, OnceLock};

use rustybuzz::{ttf_parser, Face, UnicodeBuffer, Variation};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Shader, Stroke, Transform,
};

use crate::theme::Rgb;

pub fn paint(c: Rgb, alpha: f64) -> Paint<'static> {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Paint { shader: Shader::SolidColor(Color::from_rgba8(c[0], c[1], c[2], a)), anti_alias: true, ..Paint::default() }
}

/// An alpha written the way the palettes think of it, 0..255.
pub fn a255(a: f64) -> f64 {
    a / 255.0
}

pub fn new_pixmap(w: usize, h: usize) -> Pixmap {
    Pixmap::new(w.max(1) as u32, h.max(1) as u32).expect("image size is sane")
}

pub fn solid(w: usize, h: usize, c: Rgb) -> Pixmap {
    let mut p = new_pixmap(w, h);
    p.fill(Color::from_rgba8(c[0], c[1], c[2], 255));
    p
}

/// A pixmap from straight (not premultiplied) colour and alpha, both 0..255.
pub fn from_fn(w: usize, h: usize, f: impl Fn(usize, usize) -> [f32; 4]) -> Pixmap {
    let mut p = new_pixmap(w, h);
    for (i, px) in p.data_mut().chunks_exact_mut(4).enumerate() {
        let [r, g, b, a] = f(i % w, i / w);
        let a = a.clamp(0.0, 255.0);
        for (o, c) in px.iter_mut().zip([r, g, b]) {
            *o = (c.clamp(0.0, 255.0) * a / 255.0 + 0.5) as u8;
        }
        px[3] = (a + 0.5) as u8;
        let top = px[3];
        px[..3].iter_mut().for_each(|c| *c = (*c).min(top));
    }
    p
}

pub fn vgradient(w: usize, h: usize, top: Rgb, bottom: Rgb) -> Pixmap {
    let last = (h.max(2) - 1) as f32;
    from_fn(w, h, |_, y| {
        let f = y as f32 / last;
        let c = |i: usize| top[i] as f32 + (bottom[i] as f32 - top[i] as f32) * f;
        [c(0), c(1), c(2), 255.0]
    })
}

// shapes --------------------------------------------------------------------

pub fn rect(img: &mut Pixmap, x0: f64, y0: f64, x1: f64, y1: f64, p: &Paint) {
    if let Some(r) = Rect::from_ltrb(x0 as f32, y0 as f32, x1 as f32, y1 as f32) {
        img.fill_rect(r, p, Transform::identity(), None);
    }
}

pub fn ellipse_path(cx: f64, cy: f64, rx: f64, ry: f64) -> Option<Path> {
    Rect::from_ltrb((cx - rx) as f32, (cy - ry) as f32, (cx + rx) as f32, (cy + ry) as f32)
        .and_then(PathBuilder::from_oval)
}

pub fn ellipse(img: &mut Pixmap, cx: f64, cy: f64, rx: f64, ry: f64, p: &Paint) {
    if let Some(path) = ellipse_path(cx, cy, rx, ry) {
        img.fill_path(&path, p, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn rrect_path(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> Option<Path> {
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0) as f32;
    let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
    let k = r * 0.447_715; // 1 - 0.5523, the usual circle from cubics
    let mut b = PathBuilder::new();
    b.move_to(x0 + r, y0);
    b.line_to(x1 - r, y0);
    b.cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + r);
    b.line_to(x1, y1 - r);
    b.cubic_to(x1, y1 - k, x1 - k, y1, x1 - r, y1);
    b.line_to(x0 + r, y1);
    b.cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - r);
    b.line_to(x0, y0 + r);
    b.cubic_to(x0, y0 + k, x0 + k, y0, x0 + r, y0);
    b.close();
    b.finish()
}

pub fn rrect(img: &mut Pixmap, x0: f64, y0: f64, x1: f64, y1: f64, r: f64, p: &Paint) {
    if let Some(path) = rrect_path(x0, y0, x1, y1, r) {
        img.fill_path(&path, p, FillRule::Winding, Transform::identity(), None);
    }
}

pub type Pt = (f64, f64);

pub fn poly_path(pts: &[Pt], close: bool) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            b.move_to(p.0 as f32, p.1 as f32)
        } else {
            b.line_to(p.0 as f32, p.1 as f32)
        }
    }
    if close {
        b.close();
    }
    b.finish()
}

pub fn polygon(img: &mut Pixmap, pts: &[Pt], p: &Paint) {
    if let Some(path) = poly_path(pts, true) {
        img.fill_path(&path, p, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn stroke_path(img: &mut Pixmap, path: &Path, width: f64, round: bool, p: &Paint) {
    let s = Stroke {
        width: width as f32,
        line_cap: if round { LineCap::Round } else { LineCap::Butt },
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    img.stroke_path(path, p, &s, Transform::identity(), None);
}

pub fn line(img: &mut Pixmap, pts: &[Pt], width: f64, p: &Paint) {
    if let Some(path) = poly_path(pts, false) {
        stroke_path(img, &path, width, false, p);
    }
}

pub fn outline(img: &mut Pixmap, pts: &[Pt], width: f64, p: &Paint) {
    if let Some(path) = poly_path(pts, true) {
        stroke_path(img, &path, width, false, p);
    }
}

/// Part of an ellipse, angles in degrees, clockwise from three o'clock.
pub fn arc(img: &mut Pixmap, cx: f64, cy: f64, rx: f64, ry: f64, from: f64, to: f64, width: f64, p: &Paint) {
    let pts: Vec<Pt> = (0..=12)
        .map(|k| {
            let a = (from + (to - from) * k as f64 / 12.0).to_radians();
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect();
    line(img, &pts, width, p);
}

/// Outline points of a rounded box, with extra points along the edges every `step` px.
pub fn round_rect_pts(x0: f64, y0: f64, x1: f64, y1: f64, r: f64, step: f64) -> Vec<Pt> {
    let mut pts = vec![];
    let corner = |pts: &mut Vec<Pt>, cx: f64, cy: f64, a0: f64| {
        for k in 0..7 {
            let a = (a0 + 90.0 * k as f64 / 6.0).to_radians();
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    let edge = |pts: &mut Vec<Pt>, a: Pt, b: Pt| {
        let n = (((b.0 - a.0).hypot(b.1 - a.1) / step) as usize).max(1);
        for k in 1..n {
            let f = k as f64 / n as f64;
            pts.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
        }
    };
    corner(&mut pts, x1 - r, y0 + r, -90.0);
    edge(&mut pts, (x1, y0 + r), (x1, y1 - r));
    corner(&mut pts, x1 - r, y1 - r, 0.0);
    edge(&mut pts, (x1 - r, y1), (x0 + r, y1));
    corner(&mut pts, x0 + r, y1 - r, 90.0);
    edge(&mut pts, (x0, y1 - r), (x0, y0 + r));
    corner(&mut pts, x0 + r, y0 + r, 180.0);
    edge(&mut pts, (x0 + r, y0), (x1 - r, y0));
    pts
}

/// Push a closed shape in and out a little, like a hand drew it.
pub fn wobble(pts: &[Pt], amp: f64, ph0: f64, ph1: f64) -> Vec<Pt> {
    let n = pts.len() as f64;
    let cx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let cy = pts.iter().map(|p| p.1).sum::<f64>() / n;
    pts.iter()
        .enumerate()
        .map(|(j, &(x, y))| {
            let (dx, dy) = (x - cx, y - cy);
            let ln = dx.hypot(dy).max(1e-6);
            let j = j as f64;
            let o = amp * ((j * 0.55 + ph0).sin() + 0.5 * (j * 1.7 + ph1).sin());
            (x + dx / ln * o, y + dy / ln * o)
        })
        .collect()
}

// blits -----------------------------------------------------------------------

/// Draw `src` over `dst` with its top left corner at (x, y).
pub fn blit(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32) {
    blit_stretch(dst, src, x, y, 0, src.height() as i32, src.height() as i32);
}

/// Draw rows `sy..sy+sh` of `src` over `dst`, stretched to `height` rows by repeating them.
/// That's how a note block grows: two caps and a one pixel tall middle.
pub fn blit_stretch(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32, sy: i32, sh: i32, height: i32) {
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let sw = src.width() as i32;
    let (cx0, cx1) = ((-x).max(0), sw.min(dw - x));
    if cx1 <= cx0 || sh <= 0 {
        return;
    }
    let from = src.data();
    let to = dst.data_mut();
    for r in (-y).max(0)..height.min(dh - y) {
        let s = if height == sh { r } else { (r as i64 * sh as i64 / height as i64) as i32 } + sy;
        let so = ((s * sw + cx0) * 4) as usize;
        let d = (((y + r) * dw + x + cx0) * 4) as usize;
        let n = ((cx1 - cx0) * 4) as usize;
        over(&mut to[d..d + n], &from[so..so + n]);
    }
}

fn over(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        match s[3] {
            0 => {}
            255 => d.copy_from_slice(s),
            a => {
                let k = 255 - a as u32;
                for i in 0..4 {
                    let v = d[i] as u32 * k + 128;
                    d[i] = (s[i] as u32 + ((v + (v >> 8)) >> 8)).min(255) as u8;
                }
            }
        }
    }
}

/// Copy a full width strip out of an image.
pub fn rows(src: &Pixmap, y0: usize, y1: usize) -> Pixmap {
    let w = src.width() as usize;
    let mut out = new_pixmap(w, y1 - y0);
    out.data_mut().copy_from_slice(&src.data()[y0 * w * 4..y1 * w * 4]);
    out
}

/// Shrink by a whole number, averaging the pixels.
pub fn shrink(src: &Pixmap, by: usize) -> Pixmap {
    let (sw, w, h) = (src.width() as usize, src.width() as usize / by, src.height() as usize / by);
    let mut out = new_pixmap(w, h);
    let data = src.data();
    let half = (by * by / 2) as u32;
    for (i, px) in out.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % w, i / w);
        let mut sum = [half; 4];
        for yy in y * by..(y + 1) * by {
            let o = (yy * sw + x * by) * 4;
            for p in data[o..o + by * 4].chunks_exact(4) {
                for c in 0..4 {
                    sum[c] += p[c] as u32;
                }
            }
        }
        for c in 0..4 {
            px[c] = (sum[c] / (by * by) as u32) as u8;
        }
    }
    out
}

// single channel planes ---------------------------------------------------------

/// One float per pixel: masks, noise and light.
#[derive(Clone)]
pub struct Plane {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

impl Plane {
    pub fn new(w: usize, h: usize) -> Plane {
        Plane { w, h, v: vec![0.0; w * h] }
    }

    /// The alpha of an image, 0..1.
    pub fn alpha(img: &Pixmap) -> Plane {
        Plane {
            w: img.width() as usize,
            h: img.height() as usize,
            v: img.data().chunks_exact(4).map(|p| p[3] as f32 / 255.0).collect(),
        }
    }

    /// Whatever `f` paints on an empty image, as a 0..1 mask.
    pub fn mask(w: usize, h: usize, f: impl FnOnce(&mut Pixmap)) -> Plane {
        let mut p = new_pixmap(w, h);
        f(&mut p);
        Plane::alpha(&p)
    }

    #[inline]
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.v[y * self.w + x]
    }

    /// The value (dx, dy) px up and left of here, 0 outside.
    #[inline]
    pub fn moved(&self, x: usize, y: usize, dx: i32, dy: i32) -> f32 {
        let (x, y) = (x as i32 - dx, y as i32 - dy);
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            0.0
        } else {
            self.at(x as usize, y as usize)
        }
    }

    pub fn blur(mut self, sigma: f64) -> Plane {
        blur_channels(&mut self.v, self.w, self.h, 1, sigma);
        self
    }

    /// Smooth value at a fractional spot, clamped at the edges.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0.0, (self.w - 1) as f32);
        let y = y.clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let a = self.at(x0, y0) * (1.0 - fx) + self.at(x1, y0) * fx;
        let b = self.at(x0, y1) * (1.0 - fx) + self.at(x1, y1) * fx;
        a * (1.0 - fy) + b * fy
    }
}

/// Gaussian blur by three box blurs, in place. `n` interleaved channels.
pub fn blur_channels(v: &mut [f32], w: usize, h: usize, n: usize, sigma: f64) {
    if sigma <= 0.0 || w == 0 || h == 0 {
        return;
    }
    // box widths that add up to the wanted sigma
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let mut lo = ideal.floor() as i64;
    if lo % 2 == 0 {
        lo -= 1;
    }
    let lo = lo.max(1);
    let lf = lo as f64;
    let m = ((12.0 * sigma * sigma - 3.0 * lf * lf - 12.0 * lf - 9.0) / (-4.0 * lf - 4.0)).round() as i64;
    let mut tmp = vec![0.0f32; v.len()];
    for pass in 0..3 {
        let r = ((if pass < m { lo } else { lo + 2 } - 1) / 2) as usize;
        if r == 0 {
            continue;
        }
        let k = 1.0 / (2 * r + 1) as f32;
        // along rows
        for y in 0..h {
            let src = &v[y * w * n..(y + 1) * w * n];
            let dst = &mut tmp[y * w * n..(y + 1) * w * n];
            for c in 0..n {
                let mut sum: f32 = (0..r.min(w)).map(|x| src[x * n + c]).sum();
                for x in 0..w {
                    if x + r < w {
                        sum += src[(x + r) * n + c];
                    }
                    if x > r {
                        sum -= src[(x - r - 1) * n + c];
                    }
                    dst[x * n + c] = sum * k;
                }
            }
        }
        // down columns, a whole row at a time so it stays in cache
        let row = w * n;
        let mut sum = vec![0.0f32; row];
        for y in 0..r.min(h) {
            sum.iter_mut().zip(&tmp[y * row..]).for_each(|(s, t)| *s += t);
        }
        for y in 0..h {
            if y + r < h {
                sum.iter_mut().zip(&tmp[(y + r) * row..]).for_each(|(s, t)| *s += t);
            }
            if y > r {
                sum.iter_mut().zip(&tmp[(y - r - 1) * row..]).for_each(|(s, t)| *s -= t);
            }
            v[y * row..(y + 1) * row].iter_mut().zip(&sum).for_each(|(o, s)| *o = s * k);
        }
    }
}

// noise ---------------------------------------------------------------------------

/// Small seeded generator (xoshiro style), so the same song always renders the same video.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }

    pub fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0..1
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Normal with mean 0 and spread 1.
    pub fn normal(&mut self) -> f64 {
        let u = 1.0 - self.f();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * self.f()).cos()
    }

    pub fn normals(&mut self, w: usize, h: usize) -> Plane {
        Plane { w, h, v: (0..w * h).map(|_| self.normal() as f32).collect() }
    }
}

/// Smooth blotchy noise in about -1..1, `cell` px per blob at the coarsest octave.
pub fn value_noise(w: usize, h: usize, mut cell: f64, rng: &mut Rng, octaves: usize) -> Plane {
    let mut out = Plane::new(w, h);
    let (mut amp, mut total) = (1.0f32, 0.0f32);
    for _ in 0..octaves {
        let (gw, gh) = ((w as f64 / cell) as usize + 2, (h as f64 / cell) as usize + 2);
        let grid = Plane { w: gw, h: gh, v: (0..gw * gh).map(|_| rng.f() as f32 * 2.0 - 1.0).collect() };
        // smoothstep between grid points, with the horizontal half worked out once per row pair
        let ease = |f: f32| f * f * (3.0 - 2.0 * f);
        let step = |n: usize, g: usize| -> Vec<(usize, f32)> {
            (0..n)
                .map(|i| {
                    let p = i as f32 * (g - 1) as f32 / n.max(1) as f32;
                    let c = (p as usize).min(g - 2);
                    (c, ease(p - c as f32))
                })
                .collect()
        };
        let (xs, ys) = (step(w, gw), step(h, gh));
        let across = |r: usize| -> Vec<f32> {
            let g = &grid.v[r * gw..(r + 1) * gw];
            xs.iter().map(|&(c, f)| g[c] + (g[c + 1] - g[c]) * f).collect()
        };
        let mut have = usize::MAX;
        let (mut a, mut b) = (vec![], vec![]);
        for (y, &(r, f)) in ys.iter().enumerate() {
            if r != have {
                a = across(r);
                b = across(r + 1);
                have = r;
            }
            for ((o, a), b) in out.v[y * w..(y + 1) * w].iter_mut().zip(&a).zip(&b) {
                *o += (a + (b - a) * f) * amp;
            }
        }
        total += amp;
        amp *= 0.5;
        cell = (cell / 2.2).max(1.0);
    }
    out.v.iter_mut().for_each(|v| *v /= total);
    out
}

// text ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typeface {
    InterDisplay,
    Inter,
    Kalam,
    Caveat,
    DmSerif,
    PatrickHand,
    Fredoka,
    NunitoBlack,
    NunitoExtraBold,
}

impl Typeface {
    fn load(self) -> Face<'static> {
        macro_rules! font {
            ($f:literal) => {
                include_bytes!(concat!("../../../notefall/assets/fonts/", $f)) as &'static [u8]
            };
        }
        let (bytes, weight) = match self {
            Typeface::InterDisplay => (font!("InterDisplay-SemiBold.ttf"), None),
            Typeface::Inter => (font!("Inter-SemiBold.ttf"), None),
            Typeface::Kalam => (font!("Kalam-Bold.ttf"), None),
            Typeface::Caveat => (font!("Caveat.ttf"), Some(700.0)),
            Typeface::DmSerif => (font!("DMSerifDisplay-Italic.ttf"), None),
            Typeface::PatrickHand => (font!("PatrickHand-Regular.ttf"), None),
            Typeface::Fredoka => (font!("Fredoka.ttf"), Some(600.0)),
            Typeface::NunitoBlack => (font!("Nunito.ttf"), Some(900.0)),
            Typeface::NunitoExtraBold => (font!("Nunito.ttf"), Some(800.0)),
        };
        let mut face = Face::from_slice(bytes, 0).expect("bundled fonts are fine");
        if let Some(value) = weight {
            face.set_variations(&[Variation { tag: ttf_parser::Tag::from_bytes(b"wght"), value }]);
        }
        face
    }

    fn face(self) -> &'static Face<'static> {
        static FACES: [OnceLock<Face<'static>>; 9] = [const { OnceLock::new() }; 9];
        FACES[self as usize].get_or_init(|| self.load())
    }
}

struct Pen<'a> {
    b: &'a mut PathBuilder,
    x: f32,
    k: f32,
}

impl ttf_parser::OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.b.move_to(self.x + x * self.k, -y * self.k);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.b.line_to(self.x + x * self.k, -y * self.k);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.b.quad_to(self.x + x1 * self.k, -y1 * self.k, self.x + x * self.k, -y * self.k);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (o, k) = (self.x, self.k);
        self.b.cubic_to(o + x1 * k, -y1 * k, o + x2 * k, -y2 * k, o + x * k, -y * k);
    }
    fn close(&mut self) {
        self.b.close();
    }
}

/// A font at a size. Text is placed by its top left corner.
#[derive(Clone, Copy)]
pub struct Font {
    face: Typeface,
    pub size: f64,
}

/// A line of text laid out once, ready to draw anywhere.
#[derive(Clone)]
pub struct Text {
    path: Option<Arc<Path>>,
    pub width: f64,
    ascent: f64,
}

impl Font {
    pub fn new(face: Typeface, size: f64) -> Font {
        Font { face, size: size.max(8.0).floor() }
    }

    pub fn layout(&self, text: &str) -> Text {
        let face = self.face.face();
        let k = self.size as f32 / face.units_per_em() as f32;
        let mut buf = UnicodeBuffer::new();
        buf.push_str(text);
        let shaped = rustybuzz::shape(face, &[], buf);
        let mut b = PathBuilder::new();
        let mut x = 0.0f32;
        for (g, p) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let mut pen = Pen { b: &mut b, x: x + p.x_offset as f32 * k, k };
            face.outline_glyph(ttf_parser::GlyphId(g.glyph_id as u16), &mut pen);
            x += p.x_advance as f32 * k;
        }
        Text { path: b.finish().map(Arc::new), width: x as f64, ascent: face.ascender() as f64 * k as f64 }
    }
}

impl Text {
    pub fn draw(&self, img: &mut Pixmap, x: f64, y: f64, p: &Paint) {
        if let Some(path) = &self.path {
            let t = Transform::from_translate(x as f32, (y + self.ascent) as f32);
            img.fill_path(path, p, FillRule::Winding, t, None);
        }
    }

    /// A border of `width` px around the letters, drawn under them.
    pub fn draw_border(&self, img: &mut Pixmap, x: f64, y: f64, width: f64, p: &Paint) {
        if let Some(path) = &self.path {
            let t = Transform::from_translate(x as f32, (y + self.ascent) as f32);
            let s = Stroke { width: 2.0 * width as f32, line_join: LineJoin::Round, ..Stroke::default() };
            img.stroke_path(path, p, &s, t, None);
        }
    }
}
