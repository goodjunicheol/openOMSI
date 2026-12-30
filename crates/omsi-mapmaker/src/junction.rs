//! What lies between the ends of the roads at a node: the ways across it, its lights and its
//! mesh. A road's end with nothing to go on into gets a turning circle.

use crate::geom::{Piece, connect, dir, right, sample, triangulate, wrap};
use crate::mesh::{Material, Mesh};
use crate::network::{Arm, Circle, Node};
use crate::project::SIDEWALK;
use glam::{DVec2, DVec3};
use std::f64::consts::PI;

/// The road over its spline's height, and the sidewalk (m).
pub const ROAD_Z: f64 = 0.1;
pub const WALK_Z: f64 = 0.25;
/// How far a road's outer edge reaches down into the ground.
pub const SKIRT_Z: f64 = -0.6;
const PAINT_Z: f64 = ROAD_Z + 0.015;
/// Where the crossing for people lies, from the junction's edge inwards.
const CROSS_FROM: f64 = 1.2;
const CROSS_TO: f64 = 5.0;
const CROSS_MIDDLE: f64 = 3.1;
const KERB_RADIUS: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Turn {
    Ahead,
    Left,
    Right,
}

/// One `[path]`.
#[derive(Debug, Clone)]
pub struct Way {
    pub piece: Piece,
    pub walk: bool,
    pub width: f64,
    pub turn: Turn,
    pub light: Option<usize>,
    /// The road that goes first here.
    pub main: bool,
    pub limit: f64,
}

/// A way for vehicles across the node: from a lane of one arm to a lane of another.
#[derive(Debug, Clone)]
pub struct Movement {
    pub from: (usize, usize),
    pub to: (usize, usize),
    /// Its `[path]`s, by index, in order.
    pub ways: std::ops::Range<usize>,
}

/// An arm and one of its lanes.
type ArmLane = (usize, usize);
type Crossing = (ArmLane, ArmLane, Turn, Vec<Piece>);

/// A traffic light: its phases as OMSI's state codes and seconds.
#[derive(Debug, Clone)]
pub struct Light {
    pub name: String,
    pub phases: Vec<(u8, f64)>,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub ways: Vec<Way>,
    pub movements: Vec<Movement>,
    pub lights: Vec<Light>,
    /// The light each arm's traffic obeys.
    pub arm_light: Vec<Option<usize>>,
    pub main: Vec<bool>,
}

/// The edge of the plate between two arms: from the first's edge to the second's.
struct Edge {
    line: Vec<Piece>,
    /// Sidewalk widths at its two ends; it lies left of the line (-1) or right of it (1).
    walk: (f64, f64),
    side: f64,
    /// Cut for the crossings at its ends.
    crossings: (bool, bool),
}

fn walk_of(a: &Arm) -> f64 {
    if a.kind.sidewalk { SIDEWALK } else { 0.0 }
}

/// A line beside another, `d` to its right.
fn beside(q: &Piece, d: f64) -> Option<Piece> {
    let p = q.p + right(q.h) * d;
    if q.r == 0.0 {
        return Some(Piece { p, ..*q });
    }
    let r = q.r - d;
    (r * q.r > 0.0 && r.abs() > 0.3).then(|| Piece {
        p,
        h: q.h,
        len: q.len * r / q.r,
        r,
    })
}

/// In, round the circle to the left and out again, `off` right of the road's middle.
fn round_the_circle(end: DVec2, inbound: f64, off: f64, ahead: f64, r: f64) -> Vec<Piece> {
    // (the flare that touches both the lane and the circle)
    let flare = ((off * off + ahead * ahead - r * r) / (2.0 * (r - off))).max(1.0);
    let a = (ahead / (flare + r)).clamp(-1.0, 1.0).asin();
    let first = Piece {
        p: end + right(inbound) * off,
        h: inbound,
        len: flare * a,
        r: flare,
    };
    let (p, h) = first.end();
    let round = Piece {
        p,
        h,
        len: r * (PI + 2.0 * a),
        r: -r,
    };
    let (p, h) = round.end();
    vec![
        first,
        round,
        Piece {
            p,
            h,
            len: flare * a,
            r: flare,
        },
    ]
}

fn turn_of(from: &Arm, to: &Arm) -> Option<(Turn, f64)> {
    let d = wrap(to.heading - from.heading - PI).to_degrees();
    if d.abs() > 165.0 {
        return None;
    }
    Some((
        if d.abs() < 35.0 {
            Turn::Ahead
        } else if d > 0.0 {
            Turn::Right
        } else {
            Turn::Left
        },
        d,
    ))
}

/// Which lane may go where: (lane in, arm out, lane out, turn).
fn choices(node: &Node, i: usize) -> Vec<(usize, usize, usize, Turn)> {
    let from = &node.arms[i];
    let n = from.lanes(false);
    let exits: Vec<(usize, Turn, usize)> = (0..node.arms.len())
        .filter(|o| *o != i)
        .filter_map(|o| {
            let m = node.arms[o].lanes(true);
            let (turn, _) = turn_of(from, &node.arms[o])?;
            (m > 0).then_some((o, turn, m))
        })
        .collect();
    let mut out: Vec<(usize, usize, usize, Turn)> = Vec::new();
    for &(o, turn, m) in &exits {
        match turn {
            Turn::Ahead => out.extend((0..n.min(m)).map(|l| (l, o, l, turn))),
            Turn::Left if n > 0 => out.push((0, o, 0, turn)),
            Turn::Right if n > 0 => out.push((n - 1, o, m - 1, turn)),
            _ => {}
        }
    }
    // (a lane that leads nowhere yet goes the way of its side of the road)
    for lane in 0..n {
        if out.iter().any(|c| c.0 == lane) {
            continue;
        }
        let order = if lane * 2 < n {
            [Turn::Left, Turn::Ahead, Turn::Right]
        } else {
            [Turn::Right, Turn::Ahead, Turn::Left]
        };
        let exit = order.iter().find_map(|t| exits.iter().find(|e| e.1 == *t));
        if let Some(&(o, turn, m)) = exit {
            let to = if turn == Turn::Right {
                (m - 1).saturating_sub(n - 1 - lane)
            } else {
                lane.min(m - 1)
            };
            out.push((lane, o, to, turn));
        }
    }
    out
}

/// The road that goes first: the one that runs through, the wider, the one drawn first.
fn main_road(node: &Node, road_of: &dyn Fn(usize) -> usize) -> Vec<bool> {
    let rank = |a: &Arm| {
        let road = road_of(a.edge);
        let through = node.arms.iter().filter(|b| road_of(b.edge) == road).count() > 1;
        (
            a.kind.fwd + a.kind.bwd + if through { 2 } else { 0 },
            std::cmp::Reverse(road),
        )
    };
    let best = node.arms.iter().map(rank).max();
    let main: Vec<bool> = node.arms.iter().map(|a| Some(rank(a)) == best).collect();
    // (one road alone going first says nothing about those that meet beside it)
    if main.iter().filter(|m| **m).count() == node.arms.len() {
        vec![false; node.arms.len()]
    } else {
        main
    }
}

/// Which arms have green together: those of about one direction.
fn light_groups(node: &Node) -> Vec<usize> {
    let mut axes: Vec<f64> = Vec::new();
    node.arms
        .iter()
        .map(|a| {
            let near = axes.iter().position(|x| {
                let d = (a.heading - x).rem_euclid(PI);
                d.min(PI - d) < 0.7
            });
            near.unwrap_or_else(|| {
                axes.push(a.heading);
                axes.len() - 1
            })
        })
        .collect()
}

fn programme(groups: usize) -> Vec<Light> {
    let (green, yellow, clear, walk, cleared) = (25.0, 3.0, 2.0, 16.0, 4.0);
    let slot = green + yellow + clear;
    let cycle = slot * groups as f64 + walk + cleared;
    let mut out: Vec<Light> = (0..groups)
        .map(|g| {
            let before = slot * g as f64;
            let mut phases = Vec::new();
            if before > 0.0 {
                phases.push((0, before));
            }
            phases.extend([(6, green), (8, yellow)]);
            phases.push((0, cycle - before - green - yellow));
            Light {
                name: format!("Cars {}", g + 1),
                phases,
            }
        })
        .collect();
    out.push(Light {
        name: "Walk".into(),
        phases: vec![(0, slot * groups as f64), (6, walk), (0, cleared)],
    });
    out
}

/// Seconds of a whole round of the lights.
pub fn cycle(lights: &[Light]) -> f64 {
    lights
        .first()
        .map_or(0.0, |l| l.phases.iter().map(|p| p.1).sum())
}

fn kerbs(node: &Node) -> Vec<Edge> {
    if let (Some(c), [a]) = (node.turn_circle, &node.arms[..]) {
        let w = walk_of(a);
        return vec![Edge {
            line: circle_kerb(node, a, c),
            walk: (w, w),
            side: 1.0,
            crossings: (false, false),
        }];
    }
    let n = node.arms.len();
    (0..n)
        .map(|i| {
            let (a, b) = (&node.arms[i], &node.arms[(i + 1) % n]);
            let pa = a.end(node.p) + right(a.heading) * a.kind.half();
            let pb = b.end(node.p) - right(b.heading) * b.kind.half();
            Edge {
                line: connect(pa, a.heading + PI, pb, b.heading, KERB_RADIUS),
                walk: (walk_of(a), walk_of(b)),
                side: -1.0,
                crossings: (node.signals, node.signals),
            }
        })
        .collect()
}

fn circle_kerb(node: &Node, a: &Arm, c: Circle) -> Vec<Piece> {
    round_the_circle(a.end(node.p), a.heading + PI, a.kind.half(), a.trim, c.kerb)
}

/// Pieces cut at `s` from the start.
fn cut(line: &[Piece], s: f64) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut at = 0.0;
    for q in line {
        let k = s - at;
        if k > 0.3 && k < q.len - 0.3 {
            out.extend([q.part(0.0, k), q.part(k, q.len)]);
        } else {
            out.push(*q);
        }
        at += q.len;
    }
    out
}

impl Plan {
    pub fn new(
        node: &Node,
        road_of: &dyn Fn(usize) -> usize,
        limit_of: &dyn Fn(usize) -> f64,
    ) -> Plan {
        let mut p = Plan {
            arm_light: vec![None; node.arms.len()],
            main: vec![false; node.arms.len()],
            ..Default::default()
        };
        if node.signals {
            let groups = light_groups(node);
            let n = groups.iter().max().map_or(0, |g| g + 1);
            p.lights = programme(n);
            p.arm_light = groups.into_iter().map(Some).collect();
        } else if node.arms.len() > 2 {
            p.main = main_road(node, road_of);
        }
        for i in 0..node.arms.len() {
            p.cross(node, i, limit_of);
        }
        p.walks(node);
        p
    }

    fn cross(&mut self, node: &Node, i: usize, limit_of: &dyn Fn(usize) -> f64) {
        let a = &node.arms[i];
        let n = a.lanes(false);
        let mut ways: Vec<Crossing> = Vec::new();
        if let Some(c) = node.turn_circle {
            let m = a.lanes(true);
            for lane in 0..n.min(m) {
                let off = a.kind.lane_offset(true, lane).abs();
                let inner = (n.min(m) - 1 - lane) as f64 * a.kind.lane_width();
                let r = (c.kerb - 4.5 - inner).max(off + 2.0);
                ways.push((
                    (i, lane),
                    (i, lane),
                    Turn::Ahead,
                    round_the_circle(a.end(node.p), a.heading + PI, off, a.trim, r),
                ));
            }
        }
        for (lane, o, to, turn) in choices(node, i) {
            let b = &node.arms[o];
            ways.push((
                (i, lane),
                (o, to),
                turn,
                connect(
                    a.lane_at(node.p, false, lane),
                    a.heading + PI,
                    b.lane_at(node.p, true, to),
                    b.heading,
                    1e6,
                ),
            ));
        }
        for (from, to, turn, pieces) in ways {
            let first = self.ways.len();
            let straight = limit_of(a.edge);
            for q in pieces.into_iter().filter(|q| q.len > 0.05) {
                let limit = if q.r == 0.0 {
                    straight
                } else {
                    // (what a bus takes a bend with: 1.6 m/s2 to the side)
                    ((q.r.abs() * 1.6).sqrt() * 3.6 / 5.0).floor().max(3.0) * 5.0
                };
                self.ways.push(Way {
                    piece: q,
                    walk: false,
                    width: a.kind.lane_width(),
                    turn,
                    light: self.arm_light[i],
                    main: self.main[i],
                    limit: limit.min(straight),
                });
            }
            self.movements.push(Movement {
                from,
                to,
                ways: first..self.ways.len(),
            });
        }
    }

    /// The ways of people: along the sidewalks and, where there are lights, across the arms.
    fn walks(&mut self, node: &Node) {
        let mut walk = |piece: Piece, light: Option<usize>| {
            self.ways.push(Way {
                piece,
                walk: true,
                width: 1.6,
                turn: Turn::Ahead,
                light,
                main: false,
                limit: 0.0,
            })
        };
        for e in kerbs(node) {
            if e.walk.0 == 0.0 || e.walk.1 == 0.0 {
                continue;
            }
            let mut line: Vec<Piece> = e
                .line
                .iter()
                .filter_map(|q| beside(q, e.side * SIDEWALK / 2.0))
                .collect();
            let len = crate::geom::length(&line);
            if e.crossings.0 && len > 2.5 * CROSS_MIDDLE {
                line = cut(&line, CROSS_MIDDLE);
                line = cut(&line, len - CROSS_MIDDLE);
            }
            for q in line.into_iter().filter(|q| q.len > 0.1) {
                walk(q, None);
            }
        }
        if node.signals {
            let light = self.lights.len() - 1;
            for a in node.arms.iter().filter(|a| a.kind.sidewalk) {
                let reach = a.kind.half() + SIDEWALK / 2.0;
                let middle = node.p + dir(a.heading) * (a.trim - CROSS_MIDDLE);
                walk(
                    Piece {
                        p: middle - right(a.heading) * reach,
                        h: a.heading + PI / 2.0,
                        len: reach * 2.0,
                        r: 0.0,
                    },
                    Some(light),
                );
            }
        }
    }
}

/// The plate's mesh, about the node.
pub fn mesh(node: &Node, plan: &Plan) -> Mesh {
    let mut m = Mesh::default();
    let road = m.material(Material::textured("asphalt.png"));
    let edges = kerbs(node);
    let mut outline: Vec<DVec2> = Vec::new();
    for e in &edges {
        for (p, _) in sample(&e.line, 1.2) {
            let p = p - node.p;
            if outline.last().is_none_or(|q| (*q - p).length() > 0.02) {
                outline.push(p);
            }
        }
    }
    while outline.len() > 3 && (outline[0] - outline[outline.len() - 1]).length() < 0.02 {
        outline.pop();
    }
    m.flat(road, &outline, ROAD_Z, &triangulate(&outline), 1.0 / 6.0);
    let kerb = m.material(Material::textured("kerb.png"));
    let paving = m.material(Material::textured("pavement.png"));
    for e in &edges {
        rim(&mut m, node.p, e, kerb, paving);
    }
    paint(&mut m, node, plan);
    m
}

/// The kerb, the sidewalk and the edge down into the ground along the plate's outline.
fn rim(m: &mut Mesh, origin: DVec2, e: &Edge, kerb: u16, paving: u16) {
    let points = sample(&e.line, 1.2);
    let len = crate::geom::length(&e.line).max(0.01);
    let mut at = 0.0;
    for w in points.windows(2) {
        let step = (w[1].0 - w[0].0).length();
        let (s0, s1) = (at / len, ((at + step) / len).min(1.0));
        let width = |s: f64| e.walk.0 + (e.walk.1 - e.walk.0) * s;
        let out = |q: (DVec2, f64), d: f64| q.0 - origin + right(q.1) * (e.side * d);
        let (a, b) = (out(w[0], 0.0), out(w[1], 0.0));
        let (oa, ob) = (out(w[0], width(s0)), out(w[1], width(s1)));
        let outward = (right(w[0].1) + right(w[1].1)).extend(0.0) * e.side;
        let (u0, u1) = (at / 2.0, (at + step) / 2.0);
        if width(s0) + width(s1) > 0.05 {
            let up = |p: DVec2, z: f64| p.extend(z);
            m.polygon(
                kerb,
                &[
                    (up(a, ROAD_Z), [u0, 1.0]),
                    (up(b, ROAD_Z), [u1, 1.0]),
                    (up(b, WALK_Z), [u1, 0.0]),
                    (up(a, WALK_Z), [u0, 0.0]),
                ],
                -outward,
            );
            let uv = |p: DVec2| {
                let p = p + origin;
                [p.x / 2.0, p.y / 2.0]
            };
            m.polygon(
                paving,
                &[
                    (up(a, WALK_Z), uv(a)),
                    (up(b, WALK_Z), uv(b)),
                    (up(ob, WALK_Z), uv(ob)),
                    (up(oa, WALK_Z), uv(oa)),
                ],
                DVec3::Z,
            );
        }
        let top = |w: f64| if w > 0.0 { WALK_Z } else { ROAD_Z };
        m.polygon(
            kerb,
            &[
                (oa.extend(top(width(s0))), [u0, 0.0]),
                (ob.extend(top(width(s1))), [u1, 0.0]),
                (ob.extend(SKIRT_Z), [u1, 1.0]),
                (oa.extend(SKIRT_Z), [u0, 1.0]),
            ],
            outward,
        );
        at += step;
    }
}

/// Stop lines, and the crossings where there are lights.
fn paint(m: &mut Mesh, node: &Node, plan: &Plan) {
    if node.arms.len() < 3 {
        return;
    }
    let white = m.material(Material::textured("white.png"));
    for (i, a) in node.arms.iter().enumerate() {
        let (along, across) = (dir(a.heading), right(a.heading));
        let end = a.end(DVec2::ZERO);
        // from `x0` to `x1` right of the arm's middle, `y0` to `y1` in from its end
        let mut bar = |x0: f64, x1: f64, y0: f64, y1: f64| {
            let p = |x: f64, y: f64| (end + across * x - along * y).extend(PAINT_Z);
            m.polygon(
                white,
                &[
                    (p(x0, y0), [0.0, 0.0]),
                    (p(x1, y0), [1.0, 0.0]),
                    (p(x1, y1), [1.0, 1.0]),
                    (p(x0, y1), [0.0, 1.0]),
                ],
                DVec3::Z,
            );
        };
        let n = a.lanes(false);
        if n > 0 && (node.signals || (plan.main.contains(&true) && !plan.main[i])) {
            let w = a.kind.lane_width();
            // (traffic towards the node is on the left of the arm seen from it)
            let forward = !a.starts;
            let x = |lane: usize| {
                let off = a.kind.lane_offset(forward, lane);
                if a.starts { off } else { -off }
            };
            let (x0, x1) = (x(0).min(x(n - 1)) - w / 2.0, x(0).max(x(n - 1)) + w / 2.0);
            bar(x0 + 0.15, x1 - 0.15, 0.15, 0.6);
        }
        if node.signals {
            let half = a.kind.half() - 0.4;
            let bars = (half * 2.0 / 0.9).floor();
            for k in 0..bars as usize {
                let x = -bars * 0.45 + 0.225 + k as f64 * 0.9;
                bar(x, x + 0.45, CROSS_FROM, CROSS_TO);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Kind;

    fn node(kinds: &[(&str, f64)], signals: bool) -> Node {
        Node {
            arms: kinds
                .iter()
                .enumerate()
                .map(|(edge, (k, h))| Arm {
                    edge,
                    starts: true,
                    heading: h.to_radians(),
                    kind: Kind::parse(k).unwrap(),
                    trim: 25.0,
                })
                .collect(),
            signals,
            ..Default::default()
        }
    }

    fn plan(n: &Node) -> Plan {
        Plan::new(n, &|e| e % 2, &|_| 50.0)
    }

    #[test]
    fn every_lane_leads_on_and_every_way_arrives_at_its_lane() {
        let cases = [
            vec![
                ("4차로", 0.0),
                ("2차로", 90.0),
                ("4차로", 180.0),
                ("2차로", 270.0),
            ],
            vec![("6차로", 0.0), ("6차로", 110.0), ("골목", 200.0)],
            vec![("일방통행 2차로", 0.0), ("2차로", 100.0), ("2차로", 250.0)],
            vec![("2차로", 0.0), ("4차로", 200.0)],
        ];
        for arms in &cases {
            let n = node(arms, arms.len() == 4);
            let p = plan(&n);
            for (i, a) in n.arms.iter().enumerate() {
                for lane in 0..a.lanes(false) {
                    let mut out = p
                        .movements
                        .iter()
                        .filter(|m| m.from == (i, lane))
                        .peekable();
                    assert!(out.peek().is_some(), "{arms:?}: arm {i} lane {lane}");
                    for m in out {
                        let mut at = a.lane_at(n.p, false, lane);
                        for w in &p.ways[m.ways.clone()] {
                            assert!((w.piece.p - at).length() < 0.05, "{arms:?} {m:?}");
                            at = w.piece.end().0;
                        }
                        let goal = n.arms[m.to.0].lane_at(n.p, true, m.to.1);
                        assert!((at - goal).length() < 0.05, "{arms:?} {m:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_turning_circle_brings_a_bus_back_on_its_own_side() {
        for kind in ["2차로", "4차로", "6차로"] {
            let mut n = node(&[(kind, 180.0)], false);
            let half = n.arms[0].kind.half();
            let c = Circle {
                kerb: (half + 9.0).max(15.5),
                flare: 10.0,
            };
            n.arms[0].trim = ((c.kerb + c.flare).powi(2) - (half + c.flare).powi(2)).sqrt();
            n.turn_circle = Some(c);
            let p = plan(&n);
            assert_eq!(p.movements.len(), n.arms[0].lanes(false));
            for m in &p.movements {
                let last = p.ways[m.ways.end - 1].piece.end();
                let goal = n.arms[0].lane_at(n.p, true, m.to.1);
                assert!((last.0 - goal).length() < 0.05, "{kind}: {last:?} {goal}");
                assert!(wrap(last.1 - PI).abs() < 0.01);
                for w in &p.ways[m.ways.clone()] {
                    let r = w.piece.r.abs();
                    assert!(r >= 10.0 || m.from.1 + 1 < n.arms[0].lanes(false), "{r}");
                    let far = sample(&[w.piece], 1.0)
                        .iter()
                        .map(|q| q.0.length())
                        .fold(0.0, f64::max);
                    assert!(far < n.arms[0].trim + 8.0, "{far}");
                }
            }
        }
    }

    #[test]
    fn no_two_lights_of_different_roads_are_green_together() {
        let n = node(
            &[
                ("4차로", 0.0),
                ("4차로", 90.0),
                ("4차로", 180.0),
                ("4차로", 270.0),
            ],
            true,
        );
        let p = plan(&n);
        assert_eq!(p.lights.len(), 3);
        assert_eq!(p.arm_light, [Some(0), Some(1), Some(0), Some(1)]);
        let c = cycle(&p.lights);
        let go = |l: &Light, t: f64| {
            let mut at = 0.0;
            l.phases.iter().any(|(s, d)| {
                at += d;
                t < at && t >= at - d && matches!(s, 6 | 8)
            })
        };
        for l in &p.lights {
            assert_eq!(l.phases.iter().map(|x| x.1).sum::<f64>(), c);
        }
        for t in 0..c as usize {
            assert!(p.lights.iter().filter(|l| go(l, t as f64)).count() <= 1);
        }
    }
}
