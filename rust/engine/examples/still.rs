//! Save one frame: still song.mid theme WxH out.png [seconds]
use notefall_engine::{midi::Song, render::{Look, Renderer}};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let song = Song::open(&a[1]).unwrap();
    let (w, h) = a[3].split_once('x').unwrap();
    let t0 = std::time::Instant::now();
    let look = Look { theme: a[2].clone(), title: std::env::var("TITLE").ok(), ..Look::default() };
    let r = Renderer::new(&song, &look, w.parse().unwrap(), h.parse().unwrap(), None, 0.0).unwrap();
    let t1 = std::time::Instant::now();
    let at = a.get(5).map_or(r.good_moment(), |s| s.parse().unwrap());
    r.frame(at);
    let t2 = std::time::Instant::now();
    let f = r.frame(at);
    println!("{} setup {:?} first {:?} again {:?} at {at:.2}", a[2], t1 - t0, t2 - t1, t2.elapsed());
    f.save_png(&a[4]).unwrap();
}
