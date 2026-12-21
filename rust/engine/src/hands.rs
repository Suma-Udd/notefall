//! Two hands that play the notes, for any look: where they are and what each finger does.
//!
//! The motion is planned once for the whole song and every frame reads that
//! plan at its own time, because frames are drawn on several threads in any
//! order. Travel uses an ease-in-out curve and settling an ease-out, so
//! nothing starts or stops dead.

use crate::keyboard::Keys;
use crate::notes::Note;

fn c01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

pub fn ease_out(x: f64) -> f64 {
    1.0 - (1.0 - c01(x)).powi(3)
}

pub fn ease_in(x: f64) -> f64 {
    c01(x).powi(3)
}

pub fn ease_in_out(x: f64) -> f64 {
    let x = c01(x);
    if x < 0.5 { 4.0 * x.powi(3) } else { 1.0 - (2.0 - 2.0 * x).powi(3) / 2.0 }
}

pub fn lerp(a: f64, b: f64, f: f64) -> f64 {
    a + (b - a) * f
}

/// Finger 0 is the thumb, 4 the pinky. Offsets are in white keys from the
/// hand's centre, measured towards the pinky.
pub const REST_U: [f64; 5] = [-2.2, -1.05, 0.0, 1.0, 2.0];

/// a finger starts moving to its key this long before the note
const ANTICIPATE: f64 = 0.16;
/// the last bit of the way down
const STRIKE: f64 = 0.05;
const RELEASE: f64 = 0.12;
const RETURN: f64 = 0.28;
/// how far a finger reaches from the centre before the hand moves
const REACH: f64 = 2.2;

#[derive(Debug, Clone, Copy)]
struct Touch {
    start: f64,
    end: f64,
    x: f64,
    black: bool,
    velocity: u8,
}

/// Where a finger is right now.
#[derive(Debug, Clone, Copy)]
pub struct Finger {
    pub x: f64,
    /// -1..1: negative lifted, 1 all the way down
    pub press: f64,
    /// 0..1, how much it's over a black key
    pub black: f64,
}

/// Where one hand is, and which finger plays which note, over the whole song.
#[derive(Debug, Clone)]
pub struct HandPlan {
    pub right: bool,
    ww: f64,
    fingers: [Vec<Touch>; 5],
    /// (time, x) each time the hand has to be somewhere
    stops: Vec<(f64, f64)>,
}

impl HandPlan {
    /// None when this hand has nothing to play.
    pub fn new(notes: &[Note], keys: &Keys, right: bool, x_min: f64, x_max: f64) -> Option<HandPlan> {
        let ww = keys.ww;
        let mut plan = HandPlan { right, ww, fingers: Default::default(), stops: vec![] };
        let mut clusters: Vec<Vec<&Note>> = vec![];
        for n in notes.iter().filter(|n| n.right == right) {
            match clusters.last_mut() {
                Some(c) if n.start - c[0].start < 0.05 => c.push(n),
                _ => clusters.push(vec![n]),
            }
        }
        let mut centre: Option<f64> = None;
        for c in &clusters {
            let xs: Vec<f64> = c.iter().map(|n| keys.get(n.pitch).centre()).collect();
            let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let reach = REACH * ww;
            let x = match centre {
                // a real hand only moves as far as it has to
                Some(x) if hi - lo <= 2.0 * reach => x.max(hi - reach).min(lo + reach),
                _ => (lo + hi) / 2.0,
            };
            let x = x.max(x_min).min(x_max);
            centre = Some(x);
            plan.stops.push((c[0].start, x));
            plan.assign(c, &xs, keys, x);
        }
        for f in &mut plan.fingers {
            f.sort_by(|a, b| a.start.total_cmp(&b.start));
        }
        (!plan.stops.is_empty()).then_some(plan)
    }

    /// 1 when the pinky points right (the right hand), -1 for the left.
    pub fn dir(&self) -> f64 {
        if self.right { 1.0 } else { -1.0 }
    }

    fn assign(&mut self, notes: &[&Note], xs: &[f64], keys: &Keys, centre: f64) {
        let dir = self.dir();
        let mut order: Vec<usize> = (0..notes.len()).collect();
        order.sort_by(|&a, &b| (xs[a] * dir).total_cmp(&(xs[b] * dir)));
        let mut fingers: Vec<i32> = vec![];
        for &k in &order {
            let u = (xs[k] - centre) / self.ww * dir;
            let near = (0..5).fold(0, |b, f| if (REST_U[f] - u).abs() < (REST_U[b] - u).abs() { f } else { b });
            let next = fingers.last().map_or(0, |l| l + 1);
            fingers.push((near as i32).max(next));
        }
        let over = (fingers.last().copied().unwrap_or(0) - 4).max(0);
        for (&k, f) in order.iter().zip(fingers) {
            let n = notes[k];
            self.fingers[(f - over).clamp(0, 4) as usize].push(Touch {
                start: n.start,
                end: n.end,
                x: xs[k],
                black: keys.get(n.pitch).black,
                velocity: n.velocity,
            });
        }
    }

    pub fn shift(&mut self, by: f64) {
        for s in &mut self.stops {
            s.0 += by;
        }
        for t in self.fingers.iter_mut().flatten() {
            t.start += by;
            t.end += by;
        }
    }

    /// (x, lift) of the hand. Lift is 0..1 while it travels.
    pub fn centre(&self, t: f64) -> (f64, f64) {
        let k = self.stops.partition_point(|s| s.0 <= t);
        if k == 0 {
            return (self.stops[0].1, 0.0);
        }
        let (t0, c0) = self.stops[k - 1];
        let Some(&(t1, c1)) = self.stops.get(k) else { return (c0, 0.0) };
        if c0 == c1 {
            return (c0, 0.0);
        }
        let far = (c1 - c0).abs() / self.ww;
        let arrive = t1 - 0.03;
        let go = (t0 + 0.06).max(arrive - (0.1 + 0.05 * far).clamp(0.12, 0.42));
        if t <= go {
            return (c0, 0.0);
        }
        if go >= arrive {
            return (c1, 0.0);
        }
        let f = (t - go) / (arrive - go);
        let lift = (std::f64::consts::PI * c01(f)).sin() * (far / 3.0).min(1.0);
        (lerp(c0, c1, ease_in_out(f)), lift)
    }

    pub fn finger(&self, f: usize, t: f64, rest: f64) -> Finger {
        let notes = &self.fingers[f];
        let Some(j) = notes.partition_point(|n| n.start <= t + ANTICIPATE).checked_sub(1) else {
            return Finger { x: rest, press: 0.0, black: 0.0 };
        };
        let n = notes[j];
        let from_t = n.start - ANTICIPATE;
        // where the finger comes from: the key it just played, or its resting spot
        let mut from = rest;
        if let Some(p) = j.checked_sub(1).map(|i| notes[i]) {
            if p.end + RETURN > from_t {
                from = if from_t > p.end { lerp(p.x, rest, ease_out((from_t - p.end) / RETURN)) } else { p.x };
            }
        }
        let lift = 0.35 + 0.45 * n.velocity as f64 / 127.0;
        let black = if n.black { 1.0 } else { 0.0 };
        let down_from = n.start - STRIKE;
        if t < down_from {
            let f = (t - from_t) / (down_from - from_t);
            let g = ease_in_out(f);
            Finger { x: lerp(from, n.x, g), press: -lift * ease_out(f), black: black * g }
        } else if t < n.start {
            Finger { x: n.x, press: lerp(-lift, 1.0, ease_in((t - down_from) / STRIKE)), black }
        } else if t <= n.end {
            Finger { x: n.x, press: 1.0 - 0.12 * ease_out((t - n.start) / 0.35), black }
        } else {
            let r = ease_in_out((t - n.end) / RETURN);
            Finger {
                x: lerp(n.x, rest, r),
                press: lerp(0.88, 0.0, ease_out((t - n.end) / RELEASE)),
                black: black * (1.0 - r),
            }
        }
    }
}
