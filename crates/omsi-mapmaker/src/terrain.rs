//! The ground: the author's heights spread out, pressed to the roads where they run.

use crate::network::Network;
use crate::project::Project;
use glam::DVec2;
use std::collections::HashMap;

pub const TILE: f64 = 300.0;
const SAMPLES: usize = 61;
/// How far from a road's edge the ground follows it (m).
const REACH: f64 = 28.0;
/// The ground lies this far under a road, so that it never shows through.
const UNDER: f64 = 0.1;
const CELL: f64 = 50.0;

/// The ground without roads.
#[derive(Debug, Clone, Default)]
pub struct Ground {
    points: Vec<(DVec2, f64)>,
}

impl Ground {
    pub fn new(points: &[(DVec2, f64)]) -> Ground {
        Ground {
            points: points.to_vec(),
        }
    }

    pub fn is_flat(&self) -> bool {
        self.points.is_empty()
    }

    /// The nearer a given point, the more it counts.
    pub fn base(&self, p: DVec2) -> f64 {
        let (mut sum, mut weight) = (0.0, 0.0);
        for (q, z) in &self.points {
            let w = 1.0 / ((*q - p).length_squared() + 25.0).powf(1.25);
            sum += z * w;
            weight += w;
        }
        if weight > 0.0 { sum / weight } else { 0.0 }
    }
}

/// A place on a road: where, how high, half the road's width there.
type OnRoad = (DVec2, f64, f64);

/// The ground with the roads in it.
pub struct Shaped<'a> {
    ground: &'a Ground,
    cells: HashMap<(i32, i32), Vec<OnRoad>>,
}

fn cell(p: DVec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

impl<'a> Shaped<'a> {
    pub fn new(ground: &'a Ground, net: &Network, project: &Project) -> Shaped<'a> {
        let mut cells: HashMap<(i32, i32), Vec<OnRoad>> = HashMap::new();
        let mut add = |p: DVec2, z: f64, w: f64| cells.entry(cell(p)).or_default().push((p, z, w));
        for e in &net.edges {
            let w = project.roads[e.road].kind.outer();
            let n = (e.len / 3.0).ceil().max(1.0) as usize;
            for i in 0..=n {
                let s = e.len * i as f64 / n as f64;
                add(e.at(s).0, e.height(s).0, w);
            }
        }
        for n in &net.nodes {
            let circle = n.turn_circle.map_or(0.0, |c| c.kerb + 3.0);
            let w = n.arms.iter().map(|a| a.kind.outer()).fold(circle, f64::max);
            add(n.p, n.z, w);
            for a in &n.arms {
                let steps = (a.trim / 3.0).ceil().max(1.0) as usize;
                for i in 1..=steps {
                    let d = a.trim * i as f64 / steps as f64;
                    // (the corners between two arms belong to the plate as well)
                    let round = (a.trim - d) * 0.6;
                    add(
                        n.p + crate::geom::dir(a.heading) * d,
                        n.z,
                        a.kind.outer() + round.min(8.0),
                    );
                }
            }
        }
        Shaped { ground, cells }
    }

    /// Distance to the nearest road's edge (negative on it), 1000 far from any.
    pub fn road_distance(&self, p: DVec2) -> f64 {
        self.near(p)
            .map(|(q, _, w)| (*q - p).length() - w)
            .fold(1000.0, f64::min)
    }

    fn near(&self, p: DVec2) -> impl Iterator<Item = &OnRoad> {
        let (cx, cy) = cell(p);
        (-1..=1)
            .flat_map(move |x| (-1..=1).map(move |y| (cx + x, cy + y)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
    }

    pub fn height(&self, p: DVec2) -> f64 {
        let base = self.ground.base(p);
        let away = |q: &OnRoad| (q.0 - p).length() - q.2;
        // (under a road that crosses above another the ground keeps to the lower one)
        let low = self
            .near(p)
            .filter(|q| away(q) < 6.0)
            .map(|q| q.1)
            .fold(f64::MAX, f64::min);
        let (mut sum, mut weight, mut nearest) = (0.0, 0.0, f64::MAX);
        for q in self.near(p) {
            let d = away(q);
            if d > REACH || q.1 > low + 3.0 {
                continue;
            }
            // (by the distance from the middle line on the road itself: its own height there)
            let w = 1.0 / ((q.0 - p).length_squared() + 0.25).powi(3);
            sum += q.1 * w;
            weight += w;
            nearest = nearest.min(d);
        }
        if weight == 0.0 {
            return base;
        }
        let t = ((nearest - 4.0) / (REACH - 4.0)).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        (sum / weight - UNDER) * (1.0 - t) + base * t
    }

    /// The heights of a tile, row by row from its south-west corner.
    pub fn tile(&self, tx: i32, ty: i32) -> omsi_map::Terrain {
        let step = TILE / (SAMPLES - 1) as f64;
        let origin = DVec2::new(tx as f64, ty as f64) * TILE;
        let heights = (0..SAMPLES * SAMPLES)
            .map(|i| {
                let at = DVec2::new((i % SAMPLES) as f64, (i / SAMPLES) as f64) * step;
                self.height(origin + at) as f32
            })
            .collect();
        omsi_map::Terrain {
            cells: SAMPLES - 1,
            heights,
        }
    }
}
