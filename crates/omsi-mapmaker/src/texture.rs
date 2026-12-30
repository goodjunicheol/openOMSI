//! The pictures of the generated roads and buildings, painted here: nothing is taken from
//! OMSI's own.

use crate::project::Kind;
use image::{Rgb, RgbImage, Rgba, RgbaImage};

/// How much of a road one picture shows along it (m).
pub const ROAD_LENGTH: f64 = 12.0;

/// A cheap repeatable noise in 0..1.
fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(y.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE35));
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise that repeats across the picture; `cells` of it lie side by side.
fn noise(x: f32, y: f32, cells: u32, seed: u32) -> f32 {
    let (fx, fy) = (x * cells as f32, y * cells as f32);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (u, v) = (fx - x0, fy - y0);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let at = |dx: u32, dy: u32| {
        hash(
            (x0 as u32 + dx) % cells,
            (y0 as u32 + dy) % cells,
            seed ^ cells,
        )
    };
    let a = at(0, 0) + (at(1, 0) - at(0, 0)) * u;
    let b = at(0, 1) + (at(1, 1) - at(0, 1)) * u;
    a + (b - a) * v
}

fn grey(v: f32) -> Rgb<u8> {
    tint([v, v, v])
}

fn tint(c: [f32; 3]) -> Rgb<u8> {
    Rgb(c.map(|v| v.clamp(0.0, 255.0) as u8))
}

fn asphalt_at(px: u32, py: u32, size: u32) -> f32 {
    let (x, y) = (px as f32 / size as f32, py as f32 / size as f32);
    70.0 + (hash(px, py, 1) - 0.5) * 22.0
        + (noise(x, y, 6, 2) - 0.5) * 12.0
        + (noise(x, y, 40, 3) - 0.5) * 9.0
}

pub fn asphalt() -> RgbImage {
    RgbImage::from_fn(512, 512, |x, y| grey(asphalt_at(x, y, 512)))
}

/// A road's carriageway from its left kerb to its right one, with its paint.
pub fn road(kind: &Kind) -> RgbImage {
    let size = 1024u32;
    let width = kind.half() * 2.0;
    let (white, yellow) = ([214.0f32, 214.0, 208.0], [222.0f32, 172.0, 48.0]);
    // (place across from the middle, half width, colour, dashed)
    let mut lines: Vec<(f64, f64, [f32; 3], bool)> = Vec::new();
    let w = kind.lane_width();
    if kind.fwd > 0 && kind.bwd > 0 && !kind.alley {
        let middle = kind.lane_offset(true, 0) - w / 2.0;
        if kind.fwd + kind.bwd >= 4 {
            lines.push((middle - 0.13, 0.06, yellow, false));
            lines.push((middle + 0.13, 0.06, yellow, false));
        } else {
            lines.push((middle, 0.075, yellow, false));
        }
    }
    for forward in [true, false] {
        for lane in 1..kind.lanes(forward) {
            let side = if forward { -0.5 } else { 0.5 };
            lines.push((
                kind.lane_offset(forward, lane) + side * w,
                0.06,
                white,
                true,
            ));
        }
    }
    if !kind.alley {
        for side in [-1.0, 1.0] {
            lines.push((side * (kind.half() - 0.3), 0.06, white, false));
        }
    }
    RgbImage::from_fn(size, size, |px, py| {
        let x = (px as f64 + 0.5) / size as f64 * width - width / 2.0;
        let along = (py as f64 + 0.5) / size as f64 * ROAD_LENGTH;
        let mut c = asphalt_at(px, py, size);
        // (a little darker where wheels run)
        for forward in [true, false] {
            for lane in 0..kind.lanes(forward) {
                let d = (x - kind.lane_offset(forward, lane)).abs();
                c -= 5.0 * (1.0 - ((d - 0.85).abs() / 0.4).min(1.0)) as f32;
            }
        }
        let paint = lines
            .iter()
            .find(|l| (x - l.0).abs() < l.1 && (!l.3 || along % 6.0 < 3.0));
        match paint {
            Some(l) if hash(px, py, 9) > 0.06 => tint(l.2.map(|v| v - hash(px, py, 5) * 22.0)),
            _ => grey(c),
        }
    })
}

/// Paving blocks, 2 m across the picture.
pub fn pavement() -> RgbImage {
    RgbImage::from_fn(512, 512, |x, y| {
        let row = y / 32;
        let shifted = (x + if row % 2 == 0 { 0 } else { 32 }) % 512;
        let block = hash(shifted / 64, row, 21);
        let joint = shifted % 64 < 2 || y % 32 < 2;
        let v = if joint {
            104.0
        } else {
            142.0 + block * 22.0 + (hash(x, y, 4) - 0.5) * 14.0
        };
        tint([v * 1.02, v, v * 0.95])
    })
}

pub fn kerb() -> RgbImage {
    RgbImage::from_fn(128, 128, |x, y| {
        let v = 164.0 + (hash(x, y, 7) - 0.5) * 20.0 - if y < 2 { 45.0 } else { 0.0 };
        grey(v)
    })
}

pub fn grass() -> RgbImage {
    RgbImage::from_fn(512, 512, |px, py| {
        let (x, y) = (px as f32 / 512.0, py as f32 / 512.0);
        let v = 0.72
            + (noise(x, y, 5, 31) - 0.5) * 0.25
            + (noise(x, y, 60, 32) - 0.5) * 0.3
            + (hash(px, py, 33) - 0.5) * 0.3;
        tint([86.0 * v, 112.0 * v, 52.0 * v])
    })
}

/// Paint or plain material of one colour.
pub fn plain(c: [u8; 3]) -> RgbImage {
    RgbImage::from_fn(32, 32, |x, y| {
        tint(c.map(|v| v as f32 + (hash(x, y, 17) - 0.5) * 10.0))
    })
}

/// How many looks the generated houses have.
pub const FACADES: usize = 5;

/// Four bays by four floors of a front (3 m each): as by day, or its lit windows by night.
pub fn facade(style: usize, night: bool) -> RgbImage {
    let wall = [
        [201.0f32, 190.0, 170.0],
        [160.0, 96.0, 76.0],
        [184.0, 190.0, 192.0],
        [214.0, 208.0, 196.0],
        [120.0, 134.0, 148.0],
    ][style % FACADES];
    // (window: left, right, sill, head within a bay)
    let (l, r, sill, head) = [
        (0.22, 0.78, 0.30, 0.80),
        (0.28, 0.72, 0.26, 0.84),
        (0.08, 0.92, 0.28, 0.82),
        (0.12, 0.88, 0.12, 0.84),
        (0.04, 0.96, 0.10, 0.94),
    ][style % FACADES];
    RgbImage::from_fn(512, 512, |px, py| {
        let (bx, by) = (px / 128, py / 128);
        let (x, y) = ((px % 128) as f32 / 128.0, 1.0 - (py % 128) as f32 / 128.0);
        let window = x > l && x < r && y > sill && y < head;
        let frame = window
            && (x < l + 0.03
                || x > r - 0.03
                || y < sill + 0.03
                || y > head - 0.03
                || (x - (l + r) / 2.0).abs() < 0.012);
        let lit = hash(bx, by, 50 + style as u32) > 0.55;
        if night {
            let on = window && !frame && lit;
            return if on {
                tint([255.0, 214.0 - 30.0 * (1.0 - y), 140.0])
            } else {
                grey(0.0)
            };
        }
        if frame {
            return grey(92.0);
        }
        if window {
            let v = 60.0 + 62.0 * y + hash(bx, by, 60) * 26.0;
            return tint([v * 0.82, v * 0.95, v * 1.06]);
        }
        let v = 1.0 + (hash(px, py, 61) - 0.5) * 0.06
            - if y > 0.97 { 0.18 } else { 0.0 }
            - if window { 0.0 } else { 0.05 * (1.0 - y) };
        tint(wall.map(|c| c * v))
    })
}

/// A leafy crown, cut out of the picture.
pub fn leaves() -> RgbaImage {
    RgbaImage::from_fn(256, 256, |px, py| {
        let (x, y) = (px as f32 / 256.0, py as f32 / 256.0);
        let d = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt() * 2.0;
        let ragged = noise(x, y, 12, 71) * 0.3 + noise(x, y, 40, 72) * 0.3;
        let gap = noise(x, y, 28, 73) > 0.78;
        let v = 0.62 + (1.0 - y) * 0.35 + (hash(px / 2, py / 2, 74) - 0.5) * 0.35;
        let a = if d + ragged < 1.12 && !gap { 255 } else { 0 };
        Rgba([(74.0 * v) as u8, (104.0 * v) as u8, (46.0 * v) as u8, a])
    })
}
