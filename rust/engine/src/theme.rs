//! Colour palettes. Each look only needs a handful of colours, the rest comes from the base.

use crate::{Error, Result};

pub type Rgb = [u8; 3];

/// How a theme is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Glow,
    Paper,
    Watercolour,
    Washi,
    Riso,
    Moonlit,
}

#[derive(Debug, Clone)]
pub struct Palette {
    pub style: Style,
    pub bg_top: Rgb,
    pub bg_bottom: Rgb,
    pub right: Rgb,
    pub right_hi: Rgb,
    pub left: Rgb,
    pub left_hi: Rgb,
    pub accent: Rgb,
    pub text: Rgb,
    // glow looks
    pub panel: Rgb,
    pub felt: Rgb,
    pub white: Rgb,
    pub white_bottom: Rgb,
    pub black: Rgb,
    pub black_top: Rgb,
    pub key_label: Rgb,
    pub lane: Rgb,
    pub track: Rgb,
    // drawn looks
    pub paper: Rgb,
    pub paper_edge: Rgb,
    pub ink: Rgb,
    pub pencil: Rgb,
    pub key_white: Rgb,
    pub key_black: Rgb,
    /// second pigment, watercolour only
    pub right_2: Rgb,
    pub left_2: Rgb,
    /// washi only
    pub tape: Rgb,
    // hands
    pub skin: Rgb,
    pub skin_shade: Rgb,
    pub skin_line: Rgb,
    pub nail: Rgb,
    pub hand_shadow: Rgb,
}

/// (id, name shown in the app, what it looks like)
pub const THEMES: [(&str, &str, &str); 10] = [
    ("default", "Midnight", "green and blue"),
    ("sunset", "Sunset", "orange and pink"),
    ("ocean", "Ocean", "cyan and violet"),
    ("neon", "Neon", "pink and cyan"),
    ("gold", "Gold", "warm and elegant"),
    ("paper", "Paper", "sketchbook with hands"),
    ("watercolour", "Watercolour", "soft washes on cream"),
    ("washi", "Journal", "washi tape on dot grid"),
    ("riso", "Riso print", "pink and blue ink"),
    ("moonlit", "Moonlit", "night sky, gold ink"),
];

pub const DEFAULT: &str = "default";

const BASE: Palette = Palette {
    style: Style::Glow,
    bg_top: [6, 8, 16],
    bg_bottom: [18, 22, 38],
    right: [72, 222, 160],
    right_hi: [170, 255, 214],
    left: [88, 150, 255],
    left_hi: [170, 206, 255],
    accent: [120, 200, 255],
    text: [236, 240, 248],
    panel: [8, 8, 12],
    felt: [110, 20, 28],
    white: [242, 242, 246],
    white_bottom: [214, 216, 224],
    black: [22, 22, 28],
    black_top: [58, 58, 70],
    key_label: [140, 144, 160],
    lane: [255, 255, 255],
    track: [34, 38, 54],
    paper: [240, 235, 224],
    paper_edge: [222, 214, 199],
    ink: [52, 42, 38],
    pencil: [120, 110, 100],
    key_white: [252, 249, 242],
    key_black: [44, 40, 38],
    right_2: [232, 150, 112],
    left_2: [112, 168, 170],
    tape: [238, 196, 92],
    skin: [244, 208, 180],
    skin_shade: [226, 178, 148],
    skin_line: [150, 96, 72],
    nail: [250, 226, 214],
    hand_shadow: [70, 50, 40],
};

pub fn get(name: &str) -> Result<Palette> {
    Ok(match name {
        "default" => BASE,
        "sunset" => Palette {
            bg_top: [18, 6, 16],
            bg_bottom: [46, 14, 30],
            right: [255, 140, 80],
            right_hi: [255, 214, 168],
            left: [236, 72, 136],
            left_hi: [255, 172, 204],
            accent: [255, 150, 120],
            felt: [90, 24, 40],
            ..BASE
        },
        "ocean" => Palette {
            bg_top: [2, 12, 22],
            bg_bottom: [4, 32, 50],
            right: [70, 228, 255],
            right_hi: [196, 250, 255],
            left: [120, 120, 255],
            left_hi: [190, 190, 255],
            accent: [80, 220, 255],
            felt: [10, 46, 70],
            ..BASE
        },
        "neon" => Palette {
            bg_top: [8, 2, 18],
            bg_bottom: [22, 6, 40],
            right: [255, 64, 200],
            right_hi: [255, 180, 236],
            left: [40, 230, 255],
            left_hi: [180, 246, 255],
            accent: [255, 80, 220],
            felt: [60, 10, 70],
            ..BASE
        },
        "gold" => Palette {
            bg_top: [10, 8, 6],
            bg_bottom: [28, 22, 14],
            right: [255, 200, 90],
            right_hi: [255, 236, 180],
            left: [210, 140, 70],
            left_hi: [246, 200, 150],
            accent: [255, 210, 120],
            felt: [70, 40, 16],
            ..BASE
        },
        "paper" => Palette {
            style: Style::Paper,
            bg_top: [240, 235, 224],
            bg_bottom: [226, 218, 203],
            right: [232, 158, 138],
            right_hi: [238, 118, 92],
            left: [146, 176, 212],
            left_hi: [96, 140, 214],
            ..BASE
        },
        "watercolour" => Palette {
            style: Style::Watercolour,
            bg_top: [248, 244, 236],
            bg_bottom: [241, 235, 224],
            paper: [248, 244, 236],
            paper_edge: [232, 224, 210],
            right: [222, 120, 120],
            right_hi: [214, 82, 92],
            left: [96, 140, 186],
            left_hi: [58, 110, 176],
            ink: [62, 56, 62],
            pencil: [130, 122, 126],
            key_white: [253, 251, 246],
            key_black: [64, 66, 82],
            hand_shadow: [90, 80, 90],
            skin_line: [178, 124, 104],
            ..BASE
        },
        "washi" => Palette {
            style: Style::Washi,
            bg_top: [251, 249, 244],
            bg_bottom: [246, 243, 236],
            paper: [251, 249, 244],
            paper_edge: [236, 232, 222],
            right: [246, 170, 150],
            right_hi: [240, 140, 118],
            left: [150, 196, 172],
            left_hi: [110, 176, 146],
            ink: [56, 50, 52],
            pencil: [150, 142, 140],
            key_white: [255, 254, 250],
            key_black: [58, 56, 62],
            ..BASE
        },
        "riso" => Palette {
            style: Style::Riso,
            bg_top: [245, 239, 226],
            bg_bottom: [240, 232, 216],
            paper: [245, 239, 226],
            paper_edge: [232, 222, 202],
            right: [255, 92, 150],
            right_hi: [255, 92, 150],
            left: [34, 74, 168],
            left_hi: [34, 74, 168],
            ink: [34, 74, 168],
            pencil: [34, 74, 168],
            key_white: [248, 243, 232],
            key_black: [34, 74, 168],
            skin_line: [34, 74, 168],
            ..BASE
        },
        "moonlit" => Palette {
            style: Style::Moonlit,
            bg_top: [22, 26, 48],
            bg_bottom: [34, 36, 62],
            paper: [22, 26, 48],
            paper_edge: [14, 16, 32],
            right: [238, 196, 120],
            right_hi: [255, 218, 140],
            left: [150, 164, 236],
            left_hi: [176, 190, 255],
            ink: [244, 234, 210],
            pencil: [176, 172, 196],
            key_white: [246, 240, 226],
            key_black: [30, 32, 56],
            hand_shadow: [0, 0, 10],
            skin: [238, 208, 190],
            skin_shade: [200, 166, 160],
            skin_line: [120, 86, 84],
            ..BASE
        },
        _ => {
            let all: Vec<_> = THEMES.iter().map(|t| t.0).collect();
            return Err(Error::user(format!("unknown theme '{name}', pick one of: {}", all.join(", "))));
        }
    })
}

pub fn mix(a: Rgb, b: Rgb, f: f64) -> Rgb {
    std::array::from_fn(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * f).round() as u8)
}

pub fn scale(c: Rgb, f: f64) -> Rgb {
    c.map(|v| (v as f64 * f).clamp(0.0, 255.0) as u8)
}
