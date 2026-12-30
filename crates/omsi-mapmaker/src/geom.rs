//! Lines and arcs in the plane. x east, y north, headings in radians clockwise from north, a
//! positive radius turns right: as OMSI's splines and `[path]`s have them.

use glam::DVec2;
use std::f64::consts::{PI, TAU};

pub fn dir(h: f64) -> DVec2 {
    DVec2::new(h.sin(), h.cos())
}

pub fn right(h: f64) -> DVec2 {
    DVec2::new(h.cos(), -h.sin())
}

pub fn heading_of(v: DVec2) -> f64 {
    v.x.atan2(v.y)
}

/// An angle brought into -π..π.
pub fn wrap(a: f64) -> f64 {
    let a = a.rem_euclid(TAU);
    if a > PI { a - TAU } else { a }
}

/// Positive when `b` lies clockwise (to the right) of `a`.
fn turn(a: DVec2, b: DVec2) -> f64 {
    a.y * b.x - a.x * b.y
}

/// A straight (`r` 0) or an arc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub p: DVec2,
    pub h: f64,
    pub len: f64,
    pub r: f64,
}

impl Piece {
    pub fn at(&self, s: f64) -> (DVec2, f64) {
        if self.r == 0.0 {
            return (self.p + dir(self.h) * s, self.h);
        }
        let h = self.h + s / self.r;
        (self.p + (right(self.h) - right(h)) * self.r, h)
    }

    pub fn end(&self) -> (DVec2, f64) {
        self.at(self.len)
    }

    /// The part from `a` to `b` along it.
    pub fn part(&self, a: f64, b: f64) -> Piece {
        let (p, h) = self.at(a);
        Piece {
            p,
            h,
            len: b - a,
            r: self.r,
        }
    }
}

fn straight(p: DVec2, h: f64, len: f64) -> Piece {
    Piece { p, h, len, r: 0.0 }
}

/// The arc that leaves `p` at heading `h` and passes through `q`.
fn arc_to(p: DVec2, h: f64, q: DVec2) -> Piece {
    let v = q - p;
    let a = wrap(heading_of(v) - h);
    if a.abs() < 1e-4 {
        return straight(p, h, v.length());
    }
    let r = v.length() / (2.0 * a.sin());
    Piece {
        p,
        h,
        len: 2.0 * a * r,
        r,
    }
}

/// A smooth way from one pose to another: straight, arc, straight where the two directions
/// meet (the arc as wide as fits, `r_max` at most), else two arcs.
pub fn connect(p0: DVec2, h0: f64, p1: DVec2, h1: f64, r_max: f64) -> Vec<Piece> {
    let (d0, d1, v) = (dir(h0), dir(h1), p1 - p0);
    if v.length() < 1e-6 {
        return Vec::new();
    }
    let c = turn(d0, d1);
    let phi = wrap(h1 - h0);
    let mut out = Vec::new();
    if c.abs() > 0.05 {
        let (t0, t1) = (turn(v, d1) / c, turn(d0, v) / c);
        if t0 > 0.2 && t1 > 0.2 && phi.abs() < 2.9 {
            let k = (phi.abs() / 2.0).tan();
            let t = t0.min(t1).min(r_max * k);
            let r = t / k;
            if t0 - t > 0.01 {
                out.push(straight(p0, h0, t0 - t));
            }
            out.push(Piece {
                p: p0 + d0 * (t0 - t),
                h: h0,
                len: r * phi.abs(),
                r: r * phi.signum(),
            });
            if t1 - t > 0.01 {
                out.push(straight(p1 - d1 * (t1 - t), h1, t1 - t));
            }
            return out;
        }
    }
    if phi.abs() < 0.002 && turn(d0, v).abs() < 0.03 && v.dot(d0) > 0.0 {
        return vec![straight(p0, h0, v.length())];
    }
    // (two arcs meeting where both have gone the same tangent length)
    let k = 2.0 * (1.0 - d0.dot(d1));
    let b = v.dot(d0 + d1);
    let d = if k < 1e-6 {
        let along = 4.0 * v.dot(d1);
        if along.abs() < 1e-6 {
            v.length()
        } else {
            v.length_squared() / along
        }
    } else {
        (-b + (b * b + k * v.length_squared()).sqrt()) / k
    };
    let mid = (p0 + p1 + (d0 - d1) * d) * 0.5;
    let first = arc_to(p0, h0, mid);
    let (_, hm) = first.end();
    for q in [first, arc_to(mid, hm, p1)] {
        if q.len > 0.01 {
            out.push(q);
        }
    }
    out
}

/// Points along pieces, no further apart than `step` on arcs, both ends included.
pub fn sample(pieces: &[Piece], step: f64) -> Vec<(DVec2, f64)> {
    let mut out = Vec::new();
    for (i, q) in pieces.iter().enumerate() {
        let n = if q.r == 0.0 {
            1
        } else {
            (q.len / step).ceil().max(1.0) as usize
        };
        for k in usize::from(i > 0)..=n {
            out.push(q.at(q.len * k as f64 / n as f64));
        }
    }
    out
}

pub fn length(pieces: &[Piece]) -> f64 {
    pieces.iter().map(|p| p.len).sum()
}

/// The pose at `s` along pieces (the ends beyond them).
pub fn at(pieces: &[Piece], s: f64) -> (DVec2, f64) {
    let mut left = s;
    for (i, p) in pieces.iter().enumerate() {
        if left <= p.len || i + 1 == pieces.len() {
            return p.at(left);
        }
        left -= p.len;
    }
    (DVec2::ZERO, 0.0)
}

/// The triangles of a simple polygon, either way round.
pub fn triangulate(poly: &[DVec2]) -> Vec<[usize; 3]> {
    let area: f64 = (0..poly.len())
        .map(|i| poly[i].perp_dot(poly[(i + 1) % poly.len()]))
        .sum();
    let mut ring: Vec<usize> = (0..poly.len()).collect();
    if area < 0.0 {
        ring.reverse();
    }
    let mut out = Vec::new();
    while ring.len() > 3 {
        let n = ring.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]].map(|k| poly[k]);
            (b - a).perp_dot(c - b) > 1e-9
                && !ring.iter().map(|&k| poly[k]).any(|q| {
                    q != a
                        && q != b
                        && q != c
                        && (b - a).perp_dot(q - a) >= 0.0
                        && (c - b).perp_dot(q - b) >= 0.0
                        && (a - c).perp_dot(q - c) >= 0.0
                })
        });
        // (points in one line leave no ear: the flattest corner goes without a triangle)
        let i = ear.unwrap_or_else(|| {
            (0..n)
                .min_by(|&i, &j| {
                    let bend = |i: usize| {
                        let [a, b, c] =
                            [ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]].map(|k| poly[k]);
                        (b - a).perp_dot(c - b).abs()
                    };
                    bend(i).total_cmp(&bend(j))
                })
                .unwrap_or(0)
        });
        if ear.is_some() {
            out.push([ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]]);
        }
        ring.remove(i);
    }
    if let [a, b, c] = ring[..] {
        out.push([a, b, c]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_between_two_poses_is_smooth_and_arrives() {
        let poses = [
            (0.0, 0.0, 0.0),
            (12.0, 15.0, 90.0),
            (-12.0, 9.0, -90.0),
            (3.0, 30.0, 0.0),
            (-9.0, 25.0, 40.0),
            (6.0, 2.0, 180.0),
            (20.0, -4.0, 120.0),
        ];
        for (x, y, h) in poses.into_iter().skip(1) {
            let (p1, h1) = (DVec2::new(x, y), f64::to_radians(h));
            let w = connect(DVec2::ZERO, 0.0, p1, h1, 1e9);
            let (mut p, mut a) = (DVec2::ZERO, 0.0);
            for q in &w {
                assert!(
                    (q.p - p).length() < 0.02 && wrap(q.h - a).abs() < 0.01,
                    "{h}"
                );
                assert!(q.len > 0.0, "{q:?}");
                (p, a) = q.end();
            }
            assert!((p - p1).length() < 0.02, "{x} {y} {h}: {p}");
            assert!(wrap(a - h1).abs() < 0.01, "{x} {y} {h}: {a}");
        }
    }

    #[test]
    fn a_polygon_with_a_notch_is_covered_once() {
        let p: Vec<DVec2> = [(0., 0.), (10., 0.), (10., 10.), (5., 3.), (0., 10.)]
            .map(DVec2::from)
            .to_vec();
        for poly in [p.clone(), p.into_iter().rev().collect()] {
            let a: f64 = triangulate(&poly)
                .iter()
                .map(|t| (poly[t[1]] - poly[t[0]]).perp_dot(poly[t[2]] - poly[t[0]]) / 2.0)
                .sum();
            assert!((a - 65.0).abs() < 1e-9, "{a}");
        }
    }
}
