//! From drawn roads to a network: where roads meet, how far each stops short of the junction,
//! its middle line as straights and arcs, and its height.

use crate::Issue;
use crate::geom::{self, Piece, connect, dir, heading_of, right, wrap};
use crate::project::{Kind, Project, ROADS};
use crate::terrain::Ground;
use glam::DVec2;
use std::f64::consts::{PI, TAU};

/// Roads closer than this to each other meet (m).
const SNAP: f64 = 3.0;
/// Two roads this far apart in height pass over each other.
const CLEARANCE: f64 = 4.0;
/// Radius of a junction's kerbs.
const KERB_RADIUS: f64 = 10.0;
/// What a crossing for people takes of a junction's arm.
pub const CROSSWALK: f64 = 6.0;
/// Radius of a bend that names none, and the least a long bus gets round.
const BEND: f64 = 40.0;
const TIGHT: f64 = 12.0;

#[derive(Debug, Clone)]
pub struct Arm {
    pub edge: usize,
    /// The road is drawn away from the node here.
    pub starts: bool,
    /// Away from the node.
    pub heading: f64,
    pub kind: Kind,
    /// Where the junction ends and the road begins, from the node.
    pub trim: f64,
}

impl Arm {
    /// Lanes away from the node, or towards it.
    pub fn lanes(&self, away: bool) -> usize {
        self.kind.lanes(self.starts == away)
    }

    /// Where a lane crosses the junction's edge.
    pub fn lane_at(&self, node: DVec2, away: bool, lane: usize) -> DVec2 {
        let forward = self.starts == away;
        let off = self.kind.lane_offset(forward, lane);
        let off = if self.starts { off } else { -off };
        self.end(node) + right(self.heading) * off
    }

    pub fn end(&self, node: DVec2) -> DVec2 {
        node + dir(self.heading) * self.trim
    }
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub p: DVec2,
    pub z: f64,
    /// Clockwise.
    pub arms: Vec<Arm>,
    pub signals: bool,
    /// The turning circle at the end of a road.
    pub turn_circle: Option<Circle>,
}

#[derive(Debug, Clone, Copy)]
pub struct Circle {
    pub kerb: f64,
    pub flare: f64,
}

/// One stretch of a road between two nodes.
#[derive(Debug, Clone)]
pub struct Edge {
    pub road: usize,
    pub from: usize,
    pub to: usize,
    pub pieces: Vec<Piece>,
    pub len: f64,
    /// Heights along it: distance, height, slope.
    pub knots: Vec<[f64; 3]>,
    /// Where it lies along the road as drawn.
    pub drawn: (f64, f64),
}

impl Edge {
    pub fn at(&self, s: f64) -> (DVec2, f64) {
        geom::at(&self.pieces, s.clamp(0.0, self.len))
    }

    /// Height and slope at `s`.
    pub fn height(&self, s: f64) -> (f64, f64) {
        let i = self
            .knots
            .iter()
            .rposition(|k| k[0] <= s)
            .unwrap_or(0)
            .min(self.knots.len() - 2);
        let ([a, za, ma], [b, zb, mb]) = (self.knots[i], self.knots[i + 1]);
        let l = b - a;
        let t = ((s - a) / l).clamp(0.0, 1.0);
        let (t2, t3) = (t * t, t * t * t);
        let z = (2.0 * t3 - 3.0 * t2 + 1.0) * za
            + (t3 - 2.0 * t2 + t) * l * ma
            + (3.0 * t2 - 2.0 * t3) * zb
            + (t3 - t2) * l * mb;
        let m = ((6.0 * t2 - 6.0 * t) * (za - zb)) / l
            + (3.0 * t2 - 4.0 * t + 1.0) * ma
            + (3.0 * t2 - 2.0 * t) * mb;
        (z, m)
    }

    /// The distance along this edge of a place along the drawn road.
    pub fn of_drawn(&self, s: f64) -> f64 {
        let (a, b) = self.drawn;
        ((s - a) / (b - a)).clamp(0.0, 1.0) * self.len
    }
}

#[derive(Debug, Clone, Default)]
pub struct Network {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

/// A road as drawn: its points and how far along it each lies.
struct Drawn {
    p: Vec<DVec2>,
    z: Vec<Option<f64>>,
    radius: Vec<Option<f64>>,
    line: Vec<usize>,
    s: Vec<f64>,
}

impl Drawn {
    fn height_at(&self, s: f64) -> Option<f64> {
        let known: Vec<(f64, f64)> = (0..self.p.len())
            .filter_map(|i| Some((self.s[i], self.z[i]?)))
            .collect();
        let (first, last) = (known.first()?, known.last()?);
        if s <= first.0 || s >= last.0 {
            let e = if s <= first.0 { first } else { last };
            return ((e.0 - s).abs() < 1.0).then_some(e.1);
        }
        known.windows(2).find(|w| s <= w[1].0).map(|w| {
            let l = w[1].0 - w[0].0;
            w[0].1 + (w[1].1 - w[0].1) * ((s - w[0].0) / l)
        })
    }

    /// The nearest place on it: distance along and away.
    fn nearest(&self, q: DVec2) -> (f64, f64) {
        (0..self.p.len() - 1)
            .map(|i| {
                let v = self.p[i + 1] - self.p[i];
                let t = ((q - self.p[i]).dot(v) / v.length_squared()).clamp(0.0, 1.0);
                (self.s[i] + t * v.length(), (self.p[i] + v * t - q).length())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0.0, f64::MAX))
    }
}

/// Where two stretches cross, as shares of each.
fn crossing(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<(f64, f64)> {
    let (u, v) = (b - a, d - c);
    let k = u.perp_dot(v);
    if k.abs() < 1e-9 * u.length() * v.length() {
        return None;
    }
    let t = (c - a).perp_dot(v) / k;
    let w = (c - a).perp_dot(u) / k;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&w)).then_some((t, w))
}

/// A drawn point of a stretch: place, radius asked for, distance along the road, its row.
type LinePoint = (DVec2, Option<f64>, f64, usize);

struct Joints {
    nodes: Vec<DVec2>,
    /// Per road: where along it which node is.
    on_road: Vec<Vec<(f64, usize)>>,
}

impl Joints {
    fn add(&mut self, p: DVec2, on: &[(usize, f64)]) {
        let near = self.nodes.iter().position(|n| (*n - p).length() < SNAP);
        let node = near.unwrap_or_else(|| {
            self.nodes.push(p);
            self.nodes.len() - 1
        });
        for &(road, s) in on {
            let list = &mut self.on_road[road];
            if !list
                .iter()
                .any(|(t, n)| *n == node && (t - s).abs() < 2.0 * SNAP)
            {
                list.push((s, node));
            }
        }
    }
}

fn joints(roads: &[Drawn]) -> Joints {
    let mut j = Joints {
        nodes: Vec::new(),
        on_road: vec![Vec::new(); roads.len()],
    };
    let apart = |a: usize, sa: f64, b: usize, sb: f64| match (
        roads[a].height_at(sa),
        roads[b].height_at(sb),
    ) {
        (Some(x), Some(y)) => (x - y).abs() >= CLEARANCE,
        _ => false,
    };
    // (drawn points first: a node lies where the map's author put a point, not beside it)
    for (i, r) in roads.iter().enumerate() {
        for (k, p) in r.p.iter().enumerate() {
            let end = k == 0 || k + 1 == r.p.len();
            let mut on = vec![(i, r.s[k])];
            for (o, other) in roads.iter().enumerate().filter(|(o, _)| *o != i) {
                let (s, d) = other.nearest(*p);
                if d < SNAP && !apart(i, r.s[k], o, s) {
                    // (onto the other road's own point where one is there)
                    let own = other.s.iter().find(|t| (**t - s).abs() < SNAP);
                    on.push((o, own.copied().unwrap_or(s)));
                }
            }
            if end || on.len() > 1 {
                j.add(*p, &on);
            }
        }
    }
    for i in 0..roads.len() {
        for o in i..roads.len() {
            let (a, b) = (&roads[i], &roads[o]);
            for m in 0..a.p.len() - 1 {
                // (a road with itself: not a stretch with the one it goes on into)
                let from = if o == i { m + 2 } else { 0 };
                for n in from..b.p.len() - 1 {
                    let Some((t, w)) = crossing(a.p[m], a.p[m + 1], b.p[n], b.p[n + 1]) else {
                        continue;
                    };
                    let sa = a.s[m] + t * (a.s[m + 1] - a.s[m]);
                    let sb = b.s[n] + w * (b.s[n + 1] - b.s[n]);
                    if !apart(i, sa, o, sb) {
                        j.add(a.p[m].lerp(a.p[m + 1], t), &[(i, sa), (o, sb)]);
                    }
                }
            }
        }
    }
    for list in &mut j.on_road {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    j
}

/// How far from the node two arms' kerbs leave each other: along the first and the second,
/// with a round corner between them. `b` lies clockwise of `a` by `phi`.
fn corner(a: f64, b: f64, phi: f64, radius: f64) -> (f64, f64) {
    if phi > 2.95 {
        return (1.0, 1.0);
    }
    let phi = phi.max(0.35);
    let tangent = radius / (phi / 2.0).tan();
    (
        (b + a * phi.cos()) / phi.sin() + tangent,
        (a + b * phi.cos()) / phi.sin() + tangent,
    )
}

/// The turning circle of a road's end: where its centre lies ahead of the junction's edge.
fn circle_of(kind: &Kind) -> (Circle, f64) {
    let c = Circle {
        kerb: (kind.half() + 9.0).max(15.5),
        flare: 10.0,
    };
    let (sum, side) = (c.kerb + c.flare, kind.half() + c.flare);
    (c, (sum * sum - side * side).sqrt())
}

impl Network {
    pub fn build(project: &Project, ground: &Ground, issues: &mut Vec<Issue>) -> Network {
        let file = ROADS[0];
        let roads: Vec<Drawn> = project
            .roads
            .iter()
            .map(|r| {
                let mut s = vec![0.0];
                for w in r.points.windows(2) {
                    s.push(s.last().unwrap() + (w[1].p - w[0].p).length());
                }
                Drawn {
                    p: r.points.iter().map(|q| q.p).collect(),
                    z: r.points.iter().map(|q| q.z).collect(),
                    radius: r.points.iter().map(|q| q.radius).collect(),
                    line: r.points.iter().map(|q| q.line).collect(),
                    s,
                }
            })
            .collect();
        let j = joints(&roads);
        let mut net = Network {
            nodes: j
                .nodes
                .iter()
                .map(|p| Node {
                    p: *p,
                    ..Default::default()
                })
                .collect(),
            edges: Vec::new(),
        };
        let mut heights: Vec<Vec<f64>> = vec![Vec::new(); net.nodes.len()];
        // the stretches between the nodes, their middle line still the drawn one
        let mut lines: Vec<Vec<LinePoint>> = Vec::new();
        for (road, r) in roads.iter().enumerate() {
            for &(s, node) in &j.on_road[road] {
                heights[node].extend(r.height_at(s));
            }
            for w in j.on_road[road].windows(2) {
                let ((a, from), (b, to)) = (w[0], w[1]);
                let mut line = vec![(net.nodes[from].p, None, a, 0)];
                for k in 0..r.p.len() {
                    if r.s[k] > a + SNAP && r.s[k] < b - SNAP {
                        line.push((r.p[k], r.radius[k], r.s[k], r.line[k]));
                    }
                }
                line.push((net.nodes[to].p, None, b, 0));
                if from == to && line.len() < 4 {
                    continue;
                }
                let edge = net.edges.len();
                let kind = project.roads[road].kind;
                let n = line.len();
                for (node, starts, next) in [(from, true, 1), (to, false, n - 2)] {
                    let v = line[next].0 - net.nodes[node].p;
                    net.nodes[node].arms.push(Arm {
                        edge,
                        starts,
                        heading: heading_of(v),
                        kind,
                        trim: 0.0,
                    });
                }
                net.edges.push(Edge {
                    road,
                    from,
                    to,
                    pieces: Vec::new(),
                    len: 0.0,
                    knots: Vec::new(),
                    drawn: (a, b),
                });
                lines.push(line);
            }
        }
        for (n, h) in net.nodes.iter_mut().zip(&heights) {
            n.arms.sort_by(|a, b| {
                a.heading
                    .rem_euclid(TAU)
                    .total_cmp(&b.heading.rem_euclid(TAU))
            });
            n.z = if h.is_empty() {
                ground.base(n.p)
            } else {
                h.iter().sum::<f64>() / h.len() as f64
            };
        }
        net.choose_signals(project, issues);
        for n in &mut net.nodes {
            trim_arms(n, issues);
        }
        net.fit_trims(project, &lines, issues);
        for (e, line) in lines.iter().enumerate() {
            net.lay(e, line, project, file, issues);
            net.raise(e, &roads, ground, project, issues);
        }
        net
    }

    fn choose_signals(&mut self, project: &Project, issues: &mut Vec<Issue>) {
        for n in &mut self.nodes {
            let big = n
                .arms
                .iter()
                .filter(|a| a.kind.fwd + a.kind.bwd >= 4)
                .count();
            n.signals = project.settings.auto_signals && n.arms.len() >= 3 && big >= 3;
        }
        for j in &project.junctions {
            let near = self
                .nodes
                .iter_mut()
                .filter(|n| n.arms.len() >= 3)
                .min_by(|a, b| (a.p - j.p).length().total_cmp(&(b.p - j.p).length()));
            match near {
                Some(n) if (n.p - j.p).length() < 20.0 => {
                    n.signals = j.signals.unwrap_or(n.signals)
                }
                _ => issues.push(Issue::warn(
                    crate::project::JUNCTIONS[0],
                    j.line,
                    "이 자리에는 교차로가 없습니다. 도로 셋 이상이 만나는 좌표여야 합니다".into(),
                )),
            }
        }
    }

    /// Junctions too close to each other share what there is between them.
    fn fit_trims(&mut self, project: &Project, lines: &[Vec<LinePoint>], issues: &mut Vec<Issue>) {
        for (e, line) in lines.iter().enumerate() {
            let n = line.len();
            let (first, last) = (
                (line[1].0 - line[0].0).length(),
                (line[n - 1].0 - line[n - 2].0).length(),
            );
            let (from, to) = (self.edges[e].from, self.edges[e].to);
            let trim = |net: &Network, node: usize, starts: bool| {
                net.nodes[node]
                    .arms
                    .iter()
                    .find(|a| a.edge == e && a.starts == starts)
                    .map_or(0.0, |a| a.trim)
            };
            let (a, b) = (trim(self, from, true), trim(self, to, false));
            let share = if n == 2 {
                ((first - 2.0).max(1.0) / (a + b)).min(1.0)
            } else {
                ((first * 0.7) / a).min((last * 0.7) / b).min(1.0)
            };
            if share < 1.0 {
                let road = &project.roads[self.edges[e].road];
                issues.push(Issue::warn(
                    ROADS[0],
                    road.line,
                    format!(
                        "{}: 교차로나 도로 끝 사이가 너무 짧아 모양이 어색할 수 있습니다 (약 {:.0}m 필요, 지금 {:.0}m)",
                        road.name,
                        a + b + 2.0,
                        self.edges[e].drawn.1 - self.edges[e].drawn.0
                    ),
                ));
                for node in [from, to] {
                    for arm in &mut self.nodes[node].arms {
                        if arm.edge == e {
                            arm.trim *= share;
                        }
                    }
                }
            }
        }
    }

    /// The middle line of an edge: straights with an arc at each drawn point between.
    fn lay(
        &mut self,
        e: usize,
        line: &[LinePoint],
        project: &Project,
        file: &str,
        issues: &mut Vec<Issue>,
    ) {
        let (from, to) = (self.edges[e].from, self.edges[e].to);
        let n = line.len();
        let mut p: Vec<DVec2> = line.iter().map(|q| q.0).collect();
        for (node, starts, i) in [(from, true, 0), (to, false, n - 1)] {
            if let Some(a) = self.nodes[node]
                .arms
                .iter()
                .find(|a| a.edge == e && a.starts == starts)
            {
                p[i] = a.end(self.nodes[node].p);
            }
        }
        let mut at = p[0];
        let mut pieces: Vec<Piece> = Vec::new();
        for i in 1..n {
            let h = heading_of(p[i] - at);
            if i + 1 == n {
                pieces.push(Piece {
                    p: at,
                    h,
                    len: (p[i] - at).length(),
                    r: 0.0,
                });
                break;
            }
            let h1 = heading_of(p[i + 1] - p[i]);
            let phi = wrap(h1 - h).abs();
            let k = (phi / 2.0).tan().max(1e-9);
            let after = (p[i + 1] - p[i]).length() * if i + 2 == n { 0.95 } else { 0.5 };
            let room = (p[i] - at).length() * 0.98;
            let wanted = line[i].1.unwrap_or(BEND);
            let t = (wanted * k).min(room).min(after);
            let r = t / k;
            if phi > 0.02 && r < TIGHT {
                issues.push(Issue::warn(
                    file,
                    line[i].3,
                    format!(
                        "{}: 이 점의 곡선 반경이 {r:.0}m라 버스가 돌기 어렵습니다. 점 사이를 넓히거나 각도를 완만하게 해 주세요",
                        project.roads[self.edges[e].road].name
                    ),
                ));
            }
            let end = p[i] + dir(h1) * t;
            pieces.extend(connect(at, h, end, h1, r));
            at = end;
        }
        let edge = &mut self.edges[e];
        edge.pieces = pieces.into_iter().filter(|q| q.len > 0.02).collect();
        edge.len = geom::length(&edge.pieces);
    }

    /// The heights of an edge: level at both junctions, through what the drawn points say,
    /// else over the ground.
    fn raise(
        &mut self,
        e: usize,
        roads: &[Drawn],
        ground: &Ground,
        project: &Project,
        issues: &mut Vec<Issue>,
    ) {
        let edge = &self.edges[e];
        let r = &roads[edge.road];
        let (za, zb) = (self.nodes[edge.from].z, self.nodes[edge.to].z);
        let mut k: Vec<[f64; 3]> = vec![[0.0, za, 0.0]];
        let given: Vec<(f64, f64)> = (0..r.p.len())
            .filter(|&i| r.s[i] > edge.drawn.0 + SNAP && r.s[i] < edge.drawn.1 - SNAP)
            .filter_map(|i| Some((edge.of_drawn(r.s[i]), r.z[i]?)))
            .collect();
        if given.is_empty() && !ground.is_flat() && r.z.iter().all(|z| z.is_none()) {
            let n = (edge.len / 80.0).floor() as usize;
            for i in 1..n {
                let s = edge.len * i as f64 / n as f64;
                k.push([s, ground.base(edge.at(s).0), 0.0]);
            }
        }
        k.extend(given.iter().map(|(s, z)| [*s, *z, 0.0]));
        k.push([edge.len, zb, 0.0]);
        k.dedup_by(|b, a| b[0] - a[0] < 5.0 && b[0] < edge.len);
        if k.len() > 2 && edge.len - k[k.len() - 2][0] < 5.0 {
            k.remove(k.len() - 2);
        }
        // (slopes that never overshoot: the harmonic mean of the two sides, none on a crest)
        let rise: Vec<f64> = k
            .windows(2)
            .map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]).max(0.1))
            .collect();
        for i in 1..k.len() - 1 {
            let (a, b) = (rise[i - 1], rise[i]);
            k[i][2] = if a * b > 0.0 {
                2.0 * a * b / (a + b)
            } else {
                0.0
            };
        }
        let steep = rise.iter().map(|m| m.abs()).fold(0.0, f64::max) * 100.0;
        if steep > 12.0 {
            let road = &project.roads[edge.road];
            issues.push(Issue::warn(
                ROADS[0],
                road.line,
                format!("{}: 경사가 {steep:.0}%로 너무 가파릅니다", road.name),
            ));
        }
        self.edges[e].knots = k;
    }

    /// The edge of `road` that a place along it (as drawn) lies on.
    pub fn edge_at(&self, road: usize, s: f64) -> Option<usize> {
        self.edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.road == road)
            .min_by(|(_, a), (_, b)| {
                let off = |e: &Edge| (e.drawn.0 - s).max(s - e.drawn.1).max(0.0);
                off(a).total_cmp(&off(b))
            })
            .map(|(i, _)| i)
    }
}

fn trim_arms(n: &mut Node, issues: &mut Vec<Issue>) {
    let count = n.arms.len();
    if count == 1 {
        let a = &mut n.arms[0];
        if a.kind.fwd == 0 || a.kind.bwd == 0 {
            a.trim = 0.0;
            return;
        }
        let (circle, ahead) = circle_of(&a.kind);
        n.turn_circle = Some(circle);
        a.trim = ahead;
        return;
    }
    let mut trims = vec![2.0f64; count];
    for i in 0..count {
        let o = (i + 1) % count;
        let phi = (n.arms[o].heading - n.arms[i].heading).rem_euclid(TAU);
        if phi < 0.5 {
            issues.push(Issue::warn(
                ROADS[0],
                0,
                format!(
                    "({:.0}, {:.0})에서 두 도로가 너무 좁은 각도({:.0}도)로 만납니다",
                    n.p.x,
                    n.p.y,
                    phi.to_degrees()
                ),
            ));
        }
        if phi >= PI {
            continue;
        }
        let (a, b) = corner(
            n.arms[i].kind.half(),
            n.arms[o].kind.half(),
            phi,
            KERB_RADIUS,
        );
        trims[i] = trims[i].max(a);
        trims[o] = trims[o].max(b);
    }
    for (a, t) in n.arms.iter_mut().zip(trims) {
        a.trim = t.min(60.0) + if n.signals { CROSSWALK } else { 1.0 };
    }
}
