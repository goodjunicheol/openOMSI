//! The map's files.

use crate::geom::{dir, right};
use crate::junction::{self, Plan, ROAD_Z, SKIRT_Z, Turn, WALK_Z};
use crate::models::{self, Model};
use crate::network::{Network, Node};
use crate::project::{BUSES, Kind, Project, ROADSIDE, SIDEWALK, Side, THINGS};
use crate::service::{LaneId, Link, Service, Step};
use crate::terrain::{Ground, Shaped, TILE};
use crate::{Error, Issue, Report, preview, texture};
use glam::DVec2;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use std::path::{Path, PathBuf};

type TileAt = (i32, i32);
/// A file beside the folders this map is written to says that they are this program's.
const MARK: &str = "csvmap.txt";
/// The longest spline (m).
const LONGEST: f64 = 50.0;
/// The ground under a road lies this far below its spline.
const OVER_GROUND: f64 = 0.1;

/// The name of the depot's group in `ailists.cfg`.
const DEPOT: &str = "Buses";

/// One spline of an edge.
struct Segment {
    id: usize,
    tile: TileAt,
    s: f64,
    len: f64,
}

#[derive(Default)]
struct TileText {
    splines: String,
    objects: String,
}

struct Placed {
    corners: [DVec2; 4],
}

pub struct Emit<'a> {
    project: &'a Project,
    net: &'a Network,
    shaped: Shaped<'a>,
    installed: &'a dyn Fn(&str) -> bool,
    folder: String,
    next_id: usize,
    tiles: BTreeMap<TileAt, TileText>,
    models: BTreeMap<String, Model>,
    segments: Vec<Vec<Segment>>,
    plans: Vec<Plan>,
    node_ids: Vec<usize>,
    service: Service,
    halt_ids: Vec<usize>,
    entries: Vec<(usize, DVec2, f64, f64, String)>,
    houses: Vec<Placed>,
    objects: usize,
    buses: Vec<(String, usize)>,
}

fn tile_of(p: DVec2) -> TileAt {
    ((p.x / TILE).floor() as i32, (p.y / TILE).floor() as i32)
}

fn local(p: DVec2, t: TileAt) -> DVec2 {
    p - DVec2::new(t.0 as f64, t.1 as f64) * TILE
}

fn degrees(h: f64) -> f64 {
    h.to_degrees().rem_euclid(360.0)
}

/// Lines ending as Windows ends them.
fn crlf(s: &str) -> String {
    s.replace('\n', "\r\n")
}

fn utf16(s: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    out.extend(crlf(s).encode_utf16().flat_map(u16::to_le_bytes));
    out
}

/// Lines of the record, each its own.
macro_rules! record {
    ($out:expr, $head:expr $(, $v:expr)* $(,)?) => {{
        let _ = writeln!($out, "[{}]", $head);
        $( let _ = writeln!($out, "{}", $v); )*
        $out.push('\n');
    }};
}

fn num(v: f64) -> String {
    let s = format!("{v:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

impl<'a> Emit<'a> {
    pub fn new(
        project: &'a Project,
        net: &'a Network,
        ground: &'a Ground,
        installed: &'a dyn Fn(&str) -> bool,
        issues: &mut Vec<Issue>,
    ) -> Emit<'a> {
        let plans: Vec<Plan> = net
            .nodes
            .iter()
            .map(|n| {
                Plan::new(n, &|e| net.edges[e].road, &|e| {
                    project.roads[net.edges[e].road].limit
                })
            })
            .collect();
        let links = links(net, &plans);
        let service = Service::build(project, net, &links, issues);
        let mut e = Emit {
            project,
            net,
            shaped: Shaped::new(ground, net, project),
            installed,
            folder: crate::file_name(&project.settings.name),
            next_id: 1,
            tiles: BTreeMap::new(),
            models: BTreeMap::new(),
            segments: Vec::new(),
            plans,
            node_ids: Vec::new(),
            service,
            halt_ids: Vec::new(),
            entries: Vec::new(),
            houses: Vec::new(),
            objects: 0,
            buses: Vec::new(),
        };
        e.roads();
        e.nodes();
        e.halts();
        e.things(issues);
        e.roadside(issues);
        e.choose_buses(issues);
        e
    }

    fn id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id - 1
    }

    fn own(&self, name: &str) -> String {
        format!("Sceneryobjects\\{}\\{name}.sco", self.folder)
    }

    fn model(&mut self, m: Model) -> String {
        let path = self.own(&m.name);
        self.models.entry(m.name.clone()).or_insert(m);
        path
    }

    /// An object; `z` over the ground, or as it is for one that stands at a height of its own.
    fn object(&mut self, file: &str, p: DVec2, z: f64, heading: f64, labels: &[&str]) -> usize {
        let id = self.id();
        let t = tile_of(p);
        let q = local(p, t);
        self.objects += 1;
        let out = &mut self.tiles.entry(t).or_default().objects;
        let _ = writeln!(out, "[object]\n0\n{file}\n{id}");
        for v in [q.x, q.y, z, degrees(heading), 0.0, 0.0] {
            let _ = writeln!(out, "{}", num(v));
        }
        let _ = writeln!(out, "{}", labels.len());
        for l in labels {
            let _ = writeln!(out, "{l}");
        }
        out.push('\n');
        id
    }

    fn roads(&mut self) {
        for e in &self.net.edges {
            let road = &self.project.roads[e.road];
            // (cut where straights and arcs meet, then where the height's course changes,
            // then what is still too long)
            let mut cuts = vec![0.0];
            let mut at = 0.0;
            for q in &e.pieces {
                at += q.len;
                cuts.push(at);
            }
            let ends = cuts.clone();
            for k in &e.knots {
                if ends.iter().all(|c| (c - k[0]).abs() > 1.0) {
                    cuts.push(k[0]);
                }
            }
            cuts.sort_by(f64::total_cmp);
            let mut all = vec![0.0];
            for w in cuts.windows(2) {
                let n = ((w[1] - w[0]) / LONGEST).ceil().max(1.0) as usize;
                all.extend((1..=n).map(|i| w[0] + (w[1] - w[0]) * i as f64 / n as f64));
            }
            all.dedup_by(|b, a| *b - *a < 0.01);
            let ids: Vec<usize> = (1..all.len()).map(|_| self.id()).collect();
            let mut segments = Vec::new();
            for (i, w) in all.windows(2).enumerate() {
                let (s, len) = (w[0], w[1] - w[0]);
                let (p, h) = e.at(s + 1e-6);
                let r = radius_at(&e.pieces, s + len / 2.0);
                let ((z0, m0), (z1, m1)) = (e.height(s), e.height(w[1]));
                let t = tile_of(p);
                let q = local(p, t);
                let near = |k: Option<usize>| k.and_then(|k| ids.get(k)).copied().unwrap_or(0);
                let out = &mut self.tiles.entry(t).or_default().splines;
                let level = m0.abs() < 1e-6 && m1.abs() < 1e-6 && (z1 - z0).abs() < 1e-6;
                let _ = writeln!(
                    out,
                    "[{}]\n0\nSplines\\{}\\{}.sli\n{}\n{}\n{}",
                    if level { "spline" } else { "spline_h" },
                    self.folder,
                    road.kind.file_stem(),
                    ids[i],
                    near(i.checked_sub(1)),
                    near(Some(i + 1)),
                );
                let mut v = vec![q.x, z0, q.y, degrees(h), len, r, m0 * 100.0, m1 * 100.0];
                if !level {
                    v.push(z1 - z0);
                }
                v.extend([0.0, 0.0, 0.0, 0.0, s]);
                for x in v {
                    let _ = writeln!(out, "{}", num(x));
                }
                out.push('\n');
                for lane in 0..(road.kind.fwd + road.kind.bwd) as usize {
                    record!(out, "rule", lane, "speedlimit", num(road.limit), 0);
                }
                segments.push(Segment {
                    id: ids[i],
                    tile: t,
                    s,
                    len,
                });
            }
            self.segments.push(segments);
        }
    }

    fn nodes(&mut self) {
        for (i, n) in self.net.nodes.iter().enumerate() {
            let name = format!("node_{i}");
            let plan = std::mem::take(&mut self.plans[i]);
            let mesh = junction::mesh(n, &plan);
            if mesh.is_empty() {
                self.plans[i] = plan;
                self.node_ids.push(0);
                continue;
            }
            let sco = node_sco(&name, &self.folder, n, &plan);
            let file = self.model(Model {
                name: name.clone(),
                sco,
                meshes: vec![(format!("{name}.o3d"), mesh)],
            });
            let id = self.object(&file, n.p, n.z, 0.0, &[]);
            self.objects -= 1;
            let out = &mut self.tiles.entry(tile_of(n.p)).or_default().objects;
            for (k, w) in plan.ways.iter().enumerate().filter(|(_, w)| !w.walk) {
                record!(out, "rule", k, "speedlimit", num(w.limit), 0);
                if w.main {
                    record!(out, "rule", k, "priority", 64, 0);
                }
            }
            if n.signals {
                self.signals(n, &plan, id);
            }
            self.plans[i] = plan;
            self.node_ids.push(id);
        }
    }

    fn signals(&mut self, n: &Node, plan: &Plan, crossing: usize) {
        let cars = self.model(models::signal(&self.folder, false));
        let walk = self.model(models::signal(&self.folder, true));
        let people = plan.lights.len() - 1;
        let mut lamp = |file: &str, p: DVec2, heading: f64, light: usize| {
            self.object(
                file,
                p,
                WALK_Z + OVER_GROUND,
                heading,
                &[&light.to_string()],
            );
            let out = &mut self.tiles.entry(tile_of(p)).or_default().objects;
            record!(out, "varparent", crossing);
        };
        for (a, light) in n.arms.iter().zip(&plan.arm_light) {
            let (end, out, side) = (a.end(n.p), dir(a.heading), right(a.heading));
            let kerb = a.kind.half() + 0.6;
            if a.lanes(false) > 0 {
                // on the right of those who come, facing them
                lamp(&cars, end - side * kerb, a.heading, light.unwrap_or(0));
            }
            if a.kind.sidewalk {
                for s in [-1.0, 1.0] {
                    let p = end - out * 5.4 + side * (s * kerb);
                    lamp(
                        &walk,
                        p,
                        a.heading - s * std::f64::consts::FRAC_PI_2,
                        people,
                    );
                }
            }
        }
    }

    /// The pose beside a lane: `off` right of its road's middle, seen the way the lane runs.
    fn beside(&self, lane: LaneId, along: f64, off: f64) -> (DVec2, f64) {
        let e = &self.net.edges[lane.edge];
        let s = if lane.forward { along } else { e.len - along };
        let (p, h) = e.at(s);
        let h = if lane.forward {
            h
        } else {
            h + std::f64::consts::PI
        };
        (p + right(h) * off, h)
    }

    fn halts(&mut self) {
        let g = self.folder.clone();
        let has = |f: &str| (self.installed)(f);
        let (stock_stop, stock_entry, stock_sign) = (
            has(models::STOCK_STOP),
            has(models::STOCK_ENTRY),
            has(models::STOCK_SIGN),
        );
        let stop = if stock_stop {
            models::STOCK_STOP.to_string()
        } else {
            self.model(models::marker("bus_stop", &g, "busstop"))
        };
        let entry = if stock_entry {
            models::STOCK_ENTRY.to_string()
        } else {
            self.model(models::marker("entrypoint", &g, "entrypoint"))
        };
        let sign = if stock_sign {
            models::STOCK_SIGN.to_string()
        } else {
            self.model(models::stop_sign(&g))
        };
        let shelter = self.model(models::shelter(&g));
        let up = WALK_Z + OVER_GROUND;
        for h in self.service.halts.clone() {
            let road = &self.project.roads[self.net.edges[h.lane.edge].road];
            let k = road.kind;
            let (p, a) = self.beside(h.lane, h.along, k.half() + 0.9);
            let id = self.object(&stop, p, 0.0, a, &[&h.name, "10", "2", "10", "", "", ""]);
            self.halt_ids.push(id);
            let (p, a) = self.beside(h.lane, h.along, k.half() + 0.7);
            self.object(&sign, p, up, a, &[&h.name]);
            if k.sidewalk && h.along > 10.0 {
                let (p, a) = self.beside(h.lane, h.along - 6.0, k.outer() - 0.9);
                // (open towards the road, which lies left of the way the lane runs)
                self.object(&shelter, p, up, a - std::f64::consts::FRAC_PI_2, &[]);
            }
            let off = k.lane_offset(h.lane.forward, h.lane.lane).abs();
            self.entry(&entry, h.lane, h.along, off, &h.name);
        }
        if self.service.halts.is_empty()
            && let Some((edge, e)) = self
                .net
                .edges
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.len.total_cmp(&b.1.len))
        {
            let k = self.project.roads[e.road].kind;
            let lane = LaneId {
                edge,
                forward: true,
                lane: k.lanes(true) - 1,
            };
            let off = k.lane_offset(true, lane.lane);
            let name = self.project.roads[e.road].name.clone();
            self.entry(&entry, lane, (e.len / 2.0).min(30.0), off, &name);
        }
    }

    fn entry(&mut self, file: &str, lane: LaneId, along: f64, off: f64, name: &str) {
        let (p, h) = self.beside(lane, along, off);
        let e = &self.net.edges[lane.edge];
        let s = if lane.forward { along } else { e.len - along };
        let z = e.height(s).0 + ROAD_Z;
        let id = self.object(file, p, ROAD_Z + OVER_GROUND, h, &[]);
        self.objects -= 1;
        self.entries.push((id, p, z, h, name.to_string()));
    }

    /// The file, labels and least clearance to the kerb of a thing by its name in a table.
    fn stock(&mut self, name: &str) -> Option<(String, Vec<String>)> {
        let key = name.trim().to_lowercase();
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        match key.as_str() {
            "가로등" | "lamp" => {
                let g = self.folder.clone();
                return Some((self.model(models::lamp(&g)), Vec::new()));
            }
            "나무" | "가로수" | "tree" => {
                if (self.installed)(models::STOCK_TREE.0) {
                    return Some((models::STOCK_TREE.0.to_string(), own(models::STOCK_TREE.1)));
                }
                let g = self.folder.clone();
                return Some((self.model(models::tree("tree", &g, 7.0)), Vec::new()));
            }
            _ => {}
        }
        if key.ends_with(".sco") {
            return (self.installed)(name).then(|| (name.replace('/', "\\"), Vec::new()));
        }
        let (_, file, labels) = models::STOCK.iter().find(|s| s.0.contains(&key.as_str()))?;
        if (self.installed)(file) {
            return Some((file.to_string(), own(labels)));
        }
        // (a tree is still a tree without OMSI's own)
        (key.ends_with("나무") || key.contains("tree") || key == "fir").then(|| {
            let g = self.folder.clone();
            (self.model(models::tree("tree_large", &g, 13.0)), Vec::new())
        })
    }

    fn unknown(name: &str) -> String {
        format!(
            "모르는 물건이거나 설치되어 있지 않습니다: {name}. 가로등, 나무, 건물, 아파트, 상가, 벤치, 쓰레기통 같은 이름이나 .sco 경로를 적어 주세요"
        )
    }

    fn things(&mut self, issues: &mut Vec<Issue>) {
        for t in &self.project.things {
            let h = t.heading.to_radians();
            if let Some(size) = house_size(&t.thing, seed(t.p)) {
                let (w, d, f) = (
                    t.width.unwrap_or(size.0).clamp(3.0, 200.0),
                    t.depth.unwrap_or(size.1).clamp(3.0, 200.0),
                    t.floors.unwrap_or(size.2 as f64).clamp(1.0, 80.0) as usize,
                );
                let corners = corners(t.p, h, w, d);
                if corners.iter().any(|c| self.shaped.road_distance(*c) < 0.0) {
                    issues.push(Issue::warn(
                        THINGS[0],
                        t.line,
                        "건물이 도로와 겹칩니다".into(),
                    ));
                }
                self.house(t.p, h, w, d, f, t.height, seed(t.p));
            } else if let Some((file, labels)) = self.stock(&t.thing) {
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                self.object(&file, t.p, t.height, h, &labels);
            } else {
                issues.push(Issue::error(THINGS[0], t.line, Self::unknown(&t.thing)));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn house(&mut self, p: DVec2, h: f64, w: f64, d: f64, floors: usize, z: f64, seed: u64) {
        let style = (seed / 7) as usize % texture::FACADES;
        let name = format!("house_{w:.0}_{d:.0}_{floors}_{style}");
        let g = self.folder.clone();
        let file = self.model(models::house(
            &name,
            &g,
            w.round(),
            d.round(),
            floors,
            style,
        ));
        // (the lowest corner decides: no house hangs over a slope)
        let ground = self.shaped.height(p);
        let low = corners(p, h, w, d)
            .iter()
            .map(|c| self.shaped.height(*c) - ground)
            .fold(0.0, f64::min);
        self.object(&file, p, z + low.max(-1.0), h, &[]);
        self.houses.push(Placed {
            corners: corners(p, h, w + 1.0, d + 1.0),
        });
    }

    fn roadside(&mut self, issues: &mut Vec<Issue>) {
        let halts: Vec<DVec2> = self
            .service
            .halts
            .iter()
            .map(|h| {
                let k = self.project.roads[self.net.edges[h.lane.edge].road].kind;
                self.beside(h.lane, h.along - 3.0, k.half()).0
            })
            .collect();
        for r in &self.project.roadside {
            let roads: Vec<usize> = (0..self.project.roads.len())
                .filter(|i| r.road.is_empty() || self.project.roads[*i].name == r.road)
                .collect();
            if roads.is_empty() {
                issues.push(Issue::error(
                    ROADSIDE[0],
                    r.line,
                    format!("도로.csv에 없는 도로입니다: {}", r.road),
                ));
                continue;
            }
            let house = house_size(&r.thing, 0).is_some();
            let stock = if house { None } else { self.stock(&r.thing) };
            if !house && stock.is_none() {
                issues.push(Issue::error(ROADSIDE[0], r.line, Self::unknown(&r.thing)));
                continue;
            }
            for (edge, e) in self
                .net
                .edges
                .iter()
                .enumerate()
                .filter(|(_, e)| roads.contains(&e.road))
            {
                let kind = self.project.roads[e.road].kind;
                let whole = self
                    .net
                    .edges
                    .iter()
                    .filter(|x| x.road == e.road)
                    .map(|x| x.drawn.1)
                    .fold(0.0, f64::max);
                let from = r.from.map_or(0.0, |a| e.of_drawn(a.on(whole)));
                let to = r.to.map_or(e.len, |a| e.of_drawn(a.on(whole)));
                for forward in [true, false] {
                    if r.side == Side::Forward && !forward || r.side == Side::Backward && forward {
                        continue;
                    }
                    let lane = LaneId {
                        edge,
                        forward,
                        lane: 0,
                    };
                    // (the two sides of a street stand in step)
                    let mut s = from + r.every.min(to - from) / 2.0;
                    while s < to {
                        let along = if forward { s } else { e.len - s };
                        let step = if house {
                            self.house_beside(lane, along, r, &kind).max(r.every)
                        } else {
                            let (file, labels) = stock.as_ref().expect("checked above");
                            let d = r.distance.unwrap_or(if r.thing.contains("등") {
                                0.5
                            } else {
                                1.1
                            });
                            let (p, h) = self.beside(lane, along, kind.half() + d);
                            let clear = halts.iter().all(|q| (*q - p).length() > 6.0)
                                && self.off_other_roads(p, edge);
                            if clear {
                                let up = if d < kind.outer() - kind.half() {
                                    WALK_Z + OVER_GROUND
                                } else {
                                    0.0
                                };
                                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                                self.object(file, p, up, h - std::f64::consts::FRAC_PI_2, &labels);
                            }
                            r.every
                        };
                        s += step;
                    }
                }
            }
        }
    }

    /// Whether a place beside one edge is off every other's road and every house.
    fn off_other_roads(&self, p: DVec2, own: usize) -> bool {
        let inside = |h: &Placed| {
            (0..4).all(|i| {
                let (a, b) = (h.corners[i], h.corners[(i + 1) % 4]);
                (b - a).perp_dot(p - a) >= 0.0
            })
        };
        !self.houses.iter().any(inside)
            && self.net.edges.iter().enumerate().all(|(i, e)| {
                if i == own {
                    return true;
                }
                let half = self.project.roads[e.road].kind.half() + 0.4;
                e.pieces.iter().all(|q| {
                    let n = (q.len / 3.0).ceil().max(1.0) as usize;
                    (q.p - p).length() > q.len + half
                        || (0..=n)
                            .all(|k| (q.at(q.len * k as f64 / n as f64).0 - p).length() > half)
                })
            })
    }

    /// A house beside a road, where there is room; how much of the road it takes.
    fn house_beside(
        &mut self,
        lane: LaneId,
        along: f64,
        r: &crate::project::Roadside,
        kind: &Kind,
    ) -> f64 {
        let (at, _) = self.beside(lane, along, 0.0);
        let seed = seed(at) ^ if lane.forward { 0 } else { 0x5555 };
        let Some((w, d, floors)) = house_size(&r.thing, seed) else {
            return r.every;
        };
        let gap = r.distance.unwrap_or(kind.outer() - kind.half() + 1.5);
        let (p, h) = self.beside(lane, along, kind.half() + gap + d / 2.0);
        // (its width along the road)
        let h = h + std::f64::consts::FRAC_PI_2;
        let box_ = corners(p, h, w, d);
        let mut edge = box_.to_vec();
        for i in 0..4 {
            edge.push((box_[i] + box_[(i + 1) % 4]) / 2.0);
        }
        let free = edge.iter().all(|c| {
            self.shaped.road_distance(*c) > (gap - kind.outer() + kind.half()).min(0.8) - 0.3
        }) && !self.houses.iter().any(|x| overlap(&x.corners, &box_));
        if free {
            self.house(p, h, w, d, floors, 0.0, seed);
        }
        w + 2.0
    }

    fn choose_buses(&mut self, issues: &mut Vec<Issue>) {
        for (file, n) in &self.project.buses {
            if (self.installed)(file) {
                self.buses.push((file.clone(), *n));
            } else {
                issues.push(Issue::error(
                    BUSES[0],
                    0,
                    format!("설치되어 있지 않은 차량입니다: {file}"),
                ));
            }
        }
        if self.buses.is_empty() {
            let n = self.service.buses().max(2) + 2;
            let stock = [
                r"Vehicles\MAN_NL_NG\MAN_EN92_main.bus",
                r"Vehicles\MAN_SD202\MAN_D92.bus",
            ];
            self.buses = stock
                .iter()
                .filter(|f| (self.installed)(f))
                .map(|f| (f.to_string(), n))
                .collect();
        }
    }

    /// Every tile the map has, in the order `global.cfg` lists them: those with something on
    /// them and those round about, so that the ground does not end beside a road.
    fn all_tiles(&self) -> Vec<TileAt> {
        let all: BTreeSet<TileAt> = self
            .tiles
            .keys()
            .flat_map(|t| (-1..=1).flat_map(move |x| (-1..=1).map(move |y| (t.0 + x, t.1 + y))))
            .collect();
        all.into_iter().collect()
    }

    /// All the files, by their path in the content folder.
    fn files(&self) -> Vec<(String, Vec<u8>)> {
        let tiles = self.all_tiles();
        let map = format!("maps/{}", self.folder);
        let mut out: Vec<(String, Vec<u8>)> = Vec::new();
        out.push((format!("{map}/global.cfg"), utf16(&self.global(&tiles))));
        for t in &tiles {
            let empty = TileText::default();
            let text = self.tiles.get(t).unwrap_or(&empty);
            let name = format!("{map}/tile_{}_{}.map", t.0, t.1);
            let body = format!(
                "[version]\n14\n\n[terrain]\n\n{}{}",
                text.splines, text.objects
            );
            out.push((name.clone(), utf16(&body)));
            out.push((
                format!("{name}.terrain"),
                self.shaped.tile(t.0, t.1).to_bytes(),
            ));
        }
        self.timetable(&map, &tiles, &mut out);
        let mut text = |name: &str, body: String| {
            out.push((format!("{map}/{name}"), crlf(&body).into_bytes()));
        };
        text("ailists.cfg", self.ailists());
        let list = |all: &[&str]| -> String {
            let mut l: Vec<&str> = all
                .iter()
                .copied()
                .filter(|f| (self.installed)(f))
                .collect();
            if l.is_empty() {
                l = all.to_vec();
            }
            l.join("\n") + "\n"
        };
        text("humans.txt", list(HUMANS));
        text("parklist_p.txt", list(PARKED));
        text(
            "timezone.txt",
            "[timezone]\n9\n\n[location]\n37.5\n127\n".into(),
        );
        out.push((
            format!("HOFs/{}.hof", self.folder),
            crlf(&self.hof()).into_bytes(),
        ));
        self.splines(&mut out);
        self.scenery(&mut out);
        out
    }

    fn global(&self, tiles: &[TileAt]) -> String {
        let s = &self.project.settings;
        let mut o = String::from("openOMSI map maker\n\n");
        record!(o, "name", s.name);
        record!(o, "friendlyname", s.name);
        record!(o, "description", s.description, "[end]");
        record!(o, "version", 14);
        record!(o, "NextIDCode", self.next_id);
        let c = self.net.nodes.first().map_or(DVec2::ZERO, |n| n.p);
        let t = tile_of(c);
        let l = local(c, t);
        record!(o, "mapcam", t.0, t.1, num(l.x), 0, num(l.y), 0, -30, 200);
        record!(o, "moneysystem", r"Money\DM\DM.cfg");
        record!(o, "ticketpack", r"TicketPacks\Berlin_1\Berlin_1.otp");
        record!(o, "repair_time_min", 10);
        let (grass, detail) = (r"Texture\gras.bmp", r"Texture\gras_det.bmp");
        if (self.installed)(grass) && (self.installed)(detail) {
            record!(o, "groundtex", grass, detail, 0, 40, 60);
        } else {
            let own = |n: &str| format!("Splines\\{}\\texture\\{n}.png", self.folder);
            record!(o, "groundtex", own("grass"), own("light"), 0, 40, 60);
        }
        for (kind, a, b) in [
            (4, 0, 38),
            (3, 38, 79),
            (1, 79, 172),
            (2, 264, 355),
            (3, 355, 370),
        ] {
            record!(o, "addseason", kind, a, b);
        }
        for (h, v) in [(0, 0.05), (6, 0.3), (8, 0.4), (20, 0.3), (24, 0.05)] {
            record!(o, "trafficdensity_road", h, num(v * s.traffic / 100.0));
        }
        for (h, v) in [(0, 0.2), (6, 1.0), (20, 0.8), (24, 0.2)] {
            record!(
                o,
                "trafficdensity_passenger",
                h,
                num(v * s.passengers / 100.0)
            );
        }
        let _ = writeln!(o, "[entrypoints]\n{}", self.entries.len());
        for (i, (id, p, z, h, name)) in self.entries.iter().enumerate() {
            let t = tile_of(*p);
            let q = local(*p, t);
            let place = tiles.iter().position(|x| *x == t).unwrap_or(0);
            let half = h / 2.0;
            let _ = writeln!(o, "{i}\n{id}\n0\n{}\n{}\n{}", num(q.x), num(*z), num(q.y));
            let _ = writeln!(
                o,
                "0\n{}\n0\n{}\n{place}\n{name}",
                num(half.sin()),
                num(half.cos())
            );
        }
        o.push('\n');
        for (x, y) in tiles {
            record!(o, "map", x, y, format!("tile_{x}_{y}.map"));
        }
        o
    }

    fn timetable(&self, map: &str, tiles: &[TileAt], out: &mut Vec<(String, Vec<u8>)>) {
        let index: HashMap<TileAt, usize> =
            tiles.iter().enumerate().map(|(i, t)| (*t, i)).collect();
        let mut add = |name: String, body: String| {
            out.push((format!("{map}/TTData/{name}"), crlf(&body).into_bytes()));
        };
        let s = &self.service;
        let mut o = String::new();
        for (h, id) in s.halts.iter().zip(&self.halt_ids) {
            let k = self.project.roads[self.net.edges[h.lane.edge].road].kind;
            let t = tile_of(self.beside(h.lane, h.along, k.half() + 0.9).0);
            record!(o, "busstop", h.name, index[&t], id, 10, 0, 0);
        }
        add("Busstops.cfg".into(), o);
        let mut o = String::new();
        for ((a, b), r) in &s.links {
            let mut entries = Vec::new();
            for (i, step) in r.steps.iter().enumerate() {
                // (a change of lanes takes place within one spline: where the two stretches
                // meet at a joint, the later one begins on the spline before it)
                let step = match (step, i.checked_sub(1).map(|k| &r.steps[k])) {
                    (Step::Lane(l, a, b), Some(Step::Lane(..))) => Step::Lane(*l, a - 0.05, *b),
                    _ => *step,
                };
                self.entries_of(&step, &mut entries);
            }
            entries.dedup_by(|x, y| x.0 == y.0 && x.1 == y.1);
            let beside = |h: usize| {
                let h = &s.halts[h];
                let k = self.project.roads[self.net.edges[h.lane.edge].road].kind;
                num(k.half() + 0.9 - k.lane_offset(h.lane.forward, h.lane.lane).abs())
            };
            record!(
                o,
                "StnLink",
                num(r.length),
                self.halt_ids[*a],
                self.halt_ids[*b],
                beside(*a),
                beside(*b),
                num(self.in_segment(*a)),
                num(self.in_segment(*b)),
                0,
                entries.len().saturating_sub(1),
            );
            for (id, path, tile, len) in entries {
                record!(
                    o,
                    "StnLink_entry",
                    id,
                    path,
                    index[&tile],
                    num(len),
                    -1,
                    0,
                    0
                );
            }
        }
        add("StnLinks.cfg".into(), o);
        for t in &s.trips {
            let mut o = String::new();
            record!(o, "trip", "", t.terminus, t.line);
            for h in &t.stops {
                record!(o, "station_typ2", self.halt_ids[*h]);
            }
            record!(o, "profile", "standard", num(t.minutes));
            add(format!("{}.ttp", t.name), o);
        }
        for (name, tours) in &s.lines {
            let mut o = String::from("[userallowed]\n\n");
            record!(o, "priority", 1);
            for (i, tour) in tours.iter().enumerate() {
                record!(o, "newtour", i + 1, DEPOT, 1023);
                for (t, at) in &tour.trips {
                    record!(o, "addtrip", s.trips[*t].name, 0, num(*at));
                }
            }
            add(format!("{}.ttl", crate::file_name(name)), o);
        }
    }

    /// How far into its spline a halt lies.
    fn in_segment(&self, h: usize) -> f64 {
        let h = &self.service.halts[h];
        self.segments[h.lane.edge]
            .iter()
            .rfind(|x| x.s <= h.s)
            .map_or(0.0, |x| h.s - x.s)
    }

    /// A step of a way as the splines and `[path]`s it runs over: id, path, tile, length.
    fn entries_of(&self, step: &Step, out: &mut Vec<(usize, usize, TileAt, f64)>) {
        match step {
            Step::Lane(l, a, b) => {
                let e = &self.net.edges[l.edge];
                let path = self.project.roads[e.road]
                    .kind
                    .path_index(l.forward, l.lane);
                let (lo, hi) = if l.forward {
                    (*a, *b)
                } else {
                    (e.len - b, e.len - a)
                };
                let mut on: Vec<_> = self.segments[l.edge]
                    .iter()
                    .filter(|x| x.s < hi - 1e-6 && x.s + x.len > lo + 1e-6)
                    .map(|x| (x.id, path, x.tile, x.len))
                    .collect();
                if !l.forward {
                    on.reverse();
                }
                out.extend(on);
            }
            Step::Across { node, movement } => {
                let plan = &self.plans[*node];
                let tile = tile_of(self.net.nodes[*node].p);
                out.extend(
                    plan.movements[*movement]
                        .ways
                        .clone()
                        .map(|w| (self.node_ids[*node], w, tile, plan.ways[w].piece.len)),
                );
            }
        }
    }

    fn ailists(&self) -> String {
        let mut o = String::from("[aigroup_2]\nNormalCars\n\n");
        let cars: Vec<_> = CARS.iter().filter(|c| (self.installed)(c.0)).collect();
        let cars = if cars.is_empty() {
            CARS.iter().collect()
        } else {
            cars
        };
        for (f, w) in cars {
            let _ = writeln!(o, "{f}\t{w}");
        }
        let _ = writeln!(o, "[end]\n\n[aigroup_depot]\n{DEPOT}\n{}\n", self.folder);
        let mut number = 1001;
        for (file, n) in &self.buses {
            let _ = writeln!(o, "[aigroup_depot_typgroup_2]\n{file}");
            for _ in 0..*n {
                let _ = writeln!(o, "{number}\t70 {number}\t");
                number += 1;
            }
            let _ = writeln!(o, "[end]\n");
        }
        o
    }

    /// The depot file: the destinations and stops the bus's own displays know.
    fn hof(&self) -> String {
        let s = &self.service;
        let mut o = String::new();
        record!(o, "name", self.project.settings.name);
        record!(o, "servicetrip", "회송");
        record!(o, "global_strings", 4, "", "", "", "");
        o.push_str("stringcount_terminus\n8\n\nstringcount_busstop\n4\n\n");
        let mut names: Vec<&str> = Vec::new();
        for t in &s.trips {
            if !names.contains(&t.terminus.as_str()) {
                names.push(&t.terminus);
            }
        }
        for (code, (k, n)) in [("addterminus_allexit", ""), ("addterminus_allexit", "회송")]
            .into_iter()
            .chain(names.iter().map(|n| ("addterminus", *n)))
            .enumerate()
        {
            record!(o, k, code, n, n, "", n, n, "", n, "", "", "");
        }
        let mut stops: Vec<&str> = Vec::new();
        for h in &s.halts {
            if !stops.contains(&h.name.as_str()) {
                stops.push(&h.name);
            }
        }
        for n in stops {
            record!(o, "addbusstop", n, n, n, "", n);
        }
        let mut route = HashMap::new();
        for t in &s.trips {
            let digits: String = t.line.chars().filter(|c| c.is_ascii_digit()).collect();
            let line: usize = digits.parse().unwrap_or(0) % 1000;
            let r = route.entry(line).or_insert(0);
            *r += 1;
            let terminus = names.iter().position(|n| *n == t.terminus).unwrap_or(0) + 2;
            let first = &s.halts[t.stops[0]].name;
            let _ = writeln!(
                o,
                "[infosystem_trip]\n{}\n{first}-{}\n{terminus}\n{}\n",
                line * 100 + *r,
                t.terminus,
                t.line
            );
            let _ = writeln!(o, "[infosystem_busstop_list]\n{}", t.stops.len());
            for h in &t.stops {
                let _ = writeln!(o, "{}", s.halts[*h].name);
            }
            o.push('\n');
        }
        o
    }

    fn splines(&self, out: &mut Vec<(String, Vec<u8>)>) {
        let base = format!("Splines/{}", self.folder);
        let kinds: BTreeMap<String, Kind> = self
            .project
            .roads
            .iter()
            .map(|r| (r.kind.file_stem(), r.kind))
            .collect();
        for (name, k) in &kinds {
            out.push((
                format!("{base}/{name}.sli"),
                crlf(&road_sli(name, k)).into_bytes(),
            ));
            out.push((
                format!("{base}/texture/{name}.png"),
                png(image::DynamicImage::ImageRgb8(texture::road(k))),
            ));
        }
        for (name, t) in [
            ("kerb", texture::kerb()),
            ("pavement", texture::pavement()),
            ("grass", texture::grass()),
            ("light", texture::plain([246, 246, 246])),
        ] {
            out.push((
                format!("{base}/texture/{name}.png"),
                png(image::DynamicImage::ImageRgb8(t)),
            ));
        }
        out.push((format!("{base}/{MARK}"), Vec::new()));
    }

    fn scenery(&self, out: &mut Vec<(String, Vec<u8>)>) {
        let base = format!("Sceneryobjects/{}", self.folder);
        for (name, m) in &self.models {
            out.push((format!("{base}/{name}.sco"), crlf(&m.sco).into_bytes()));
            for (file, mesh) in &m.meshes {
                if let Some(bytes) = mesh.to_o3d() {
                    out.push((format!("{base}/model/{file}"), bytes));
                }
            }
        }
        let mut picture = |name: &str, t: image::DynamicImage| {
            out.push((format!("{base}/texture/{name}.png"), png(t)));
        };
        let rgb = image::DynamicImage::ImageRgb8;
        picture("asphalt", rgb(texture::asphalt()));
        picture("kerb", rgb(texture::kerb()));
        picture("pavement", rgb(texture::pavement()));
        picture("leaves", image::DynamicImage::ImageRgba8(texture::leaves()));
        for (name, c) in [
            ("white", [212, 212, 206]),
            ("steel", [128, 132, 134]),
            ("dark", [34, 36, 38]),
            ("bark", [92, 74, 56]),
            ("roof", [116, 114, 110]),
            ("stop", [38, 92, 168]),
            ("lamp", [206, 204, 196]),
            ("lamp_night", [255, 226, 170]),
            ("red", [255, 44, 30]),
            ("yellow", [255, 178, 24]),
            ("green", [40, 232, 130]),
        ] {
            picture(name, rgb(texture::plain(c)));
        }
        for i in 0..texture::FACADES {
            picture(&format!("front_{i}"), rgb(texture::facade(i, false)));
            picture(&format!("front_{i}_night"), rgb(texture::facade(i, true)));
        }
        out.push((format!("{base}/{MARK}"), Vec::new()));
    }

    /// Put the map into the content folder.
    pub fn write(&self, root: &Path) -> Result<(), Error> {
        let mut files = self.files();
        files.push((format!("maps/{}/{MARK}", self.folder), Vec::new()));
        let old: Vec<PathBuf> = ["maps", "Splines", "Sceneryobjects"]
            .iter()
            .map(|d| root.join(d).join(&self.folder))
            .filter(|p| p.exists())
            .collect();
        if let Some(p) = old.iter().find(|p| !p.join(MARK).is_file()) {
            return Err(Error::Taken(p.clone()));
        }
        for p in old {
            std::fs::remove_dir_all(&p).map_err(|e| Error::Io(p, e))?;
        }
        for (name, bytes) in files {
            let p = root.join(name);
            let made = p
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&p, bytes));
            made.map_err(|e| Error::Io(p, e))?;
        }
        Ok(())
    }

    pub fn describe(&self, r: &mut Report) {
        r.map = Some(format!("maps/{}/global.cfg", self.folder));
        r.preview = preview::svg(self.project, self.net, &self.service, |h| {
            self.beside(h.lane, h.along, 0.0).0
        });
        r.road_km = self.net.edges.iter().map(|e| e.len).sum::<f64>() / 1000.0;
        r.junctions = self.net.nodes.iter().filter(|n| n.arms.len() > 2).count();
        r.signals = self.net.nodes.iter().filter(|n| n.signals).count();
        r.stops = self.service.halts.len();
        r.lines = self.service.lines.len();
        r.trips = self
            .service
            .lines
            .iter()
            .flat_map(|l| &l.1)
            .map(|t| t.trips.len())
            .sum();
        r.buses = self.service.buses();
        r.objects = self.objects;
        r.tiles = self.all_tiles().len();
    }
}

const HUMANS: &[&str] = &[
    r"humans\Other\man01.hum",
    r"humans\Other\man02.hum",
    r"humans\Other\man03.hum",
    r"humans\Other\man04.hum",
    r"humans\Other\man05.hum",
    r"humans\Other\woman02.hum",
    r"humans\Other\woman03.hum",
    r"humans\Other\woman04.hum",
    r"humans\axyz\man01.hum",
    r"humans\axyz\man02.hum",
    r"humans\axyz\woman01.hum",
    r"humans\axyz\woman02.hum",
    r"humans\axyz\woman03.hum",
];
const PARKED: &[&str] = &[
    r"Vehicles\VW_Golf_2\parked_vw_golf_2.sco",
    r"Vehicles\MB_W123_230E\parked_mb_w123_230e.sco",
    r"Vehicles\Opel_Manta_B\parked_opel_manta_b.sco",
    r"Vehicles\Citr_BX\BX_Parked.sco",
];
const CARS: &[(&str, u32)] = &[
    (r"vehicles\VW_Golf_2\AI_VW_Golf_2.bus", 50),
    (r"vehicles\MB_W123_230E\AI_mb_w123_230e.bus", 40),
    (r"vehicles\Citr_BX\BX.ovh", 30),
    (r"vehicles\Opel_Manta_B\ai_opel_manta_b.ovh", 10),
    (r"vehicles\VW_T3\VW_T3_Van.ovh", 10),
    (r"vehicles\VW_T3\VW_T3_Transporter.ovh", 10),
    (r"vehicles\MB_T1\ai_mb_t1_kasten.ovh", 10),
];

fn png(t: image::DynamicImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    // (into memory, a size the format takes: nothing can go wrong)
    let _ = t.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

fn radius_at(pieces: &[crate::geom::Piece], s: f64) -> f64 {
    let mut left = s;
    for p in pieces {
        if left <= p.len {
            return p.r;
        }
        left -= p.len;
    }
    0.0
}

/// The same place gives the same house each time the map is made.
fn seed(p: DVec2) -> u64 {
    let (x, y) = ((p.x * 4.0).round() as i64, (p.y * 4.0).round() as i64);
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    (h ^ (h >> 32)) & 0xFFFF_FFFF
}

/// Width, depth and floors of a kind of house; none for what is no house.
fn house_size(thing: &str, seed: u64) -> Option<(f64, f64, usize)> {
    let pick = |v: &[f64], shift: u32| v[(seed >> shift) as usize % v.len()];
    Some(match thing.trim().to_lowercase().as_str() {
        "건물" | "building" => (
            pick(&[10.0, 13.0, 16.0, 19.0], 3),
            pick(&[10.0, 12.0, 14.0], 9),
            pick(&[3.0, 4.0, 5.0, 6.0, 8.0], 14) as usize,
        ),
        "주택" | "house" => (
            pick(&[8.0, 10.0, 12.0], 3),
            pick(&[8.0, 10.0], 9),
            pick(&[1.0, 2.0, 2.0, 3.0], 14) as usize,
        ),
        "상가" | "shops" => (
            pick(&[13.0, 16.0, 22.0], 3),
            pick(&[12.0, 15.0], 9),
            pick(&[2.0, 3.0, 4.0], 14) as usize,
        ),
        "아파트" | "apartment" => (
            pick(&[32.0, 42.0], 3),
            12.0,
            pick(&[12.0, 15.0, 18.0, 22.0], 14) as usize,
        ),
        _ => return None,
    })
}

/// The corners of a rectangle, counter-clockwise; width across its heading.
fn corners(p: DVec2, h: f64, w: f64, d: f64) -> [DVec2; 4] {
    let (x, y) = (right(h) * w / 2.0, dir(h) * d / 2.0);
    [p - x - y, p + x - y, p + x + y, p - x + y]
}

/// Whether two rectangles touch: no line along a side parts them.
fn overlap(a: &[DVec2; 4], b: &[DVec2; 4]) -> bool {
    ![a, b].iter().any(|r| {
        (0..2).any(|i| {
            let axis = r[i + 1] - r[i];
            let span = |q: &[DVec2; 4]| {
                q.iter()
                    .map(|c| c.dot(axis))
                    .fold((f64::MAX, f64::MIN), |s, v| (s.0.min(v), s.1.max(v)))
            };
            let (p, q) = (span(a), span(b));
            p.1 < q.0 || q.1 < p.0
        })
    })
}

/// Every way over a node, between the lanes of the edges.
fn links(net: &Network, plans: &[Plan]) -> Vec<Link> {
    let mut out = Vec::new();
    for (node, (n, p)) in net.nodes.iter().zip(plans).enumerate() {
        for (movement, m) in p.movements.iter().enumerate() {
            let lane = |(arm, lane): (usize, usize), away: bool| LaneId {
                edge: n.arms[arm].edge,
                forward: n.arms[arm].starts == away,
                lane,
            };
            out.push(Link {
                from: lane(m.from, false),
                to: lane(m.to, true),
                node,
                movement,
                length: p.ways[m.ways.clone()].iter().map(|w| w.piece.len).sum(),
            });
        }
    }
    out
}

fn node_sco(name: &str, group: &str, n: &Node, plan: &Plan) -> String {
    let mut o = format!("[friendlyname]\n{name}\n\n[groups]\n1\n{group}\n\n");
    let _ = write!(o, "[absheight]\n\n[surface]\n\n[mesh]\n{name}.o3d\n\n");
    if !plan.lights.is_empty() {
        record!(
            o,
            "traffic_lights_group",
            num(junction::cycle(&plan.lights))
        );
        for l in &plan.lights {
            record!(o, "traffic_light", l.name);
            for (state, secs) in &l.phases {
                record!(o, "phase", state, num(*secs));
            }
        }
    }
    for w in &plan.ways {
        let p = w.piece.p - n.p;
        record!(
            o,
            "path",
            num(p.x),
            num(p.y),
            if w.walk { WALK_Z } else { ROAD_Z },
            num(degrees(w.piece.h)),
            num(w.piece.r),
            num(w.piece.len),
            0,
            0,
            u8::from(w.walk),
            num(w.width),
            if w.walk { 2 } else { 0 },
            match w.turn {
                Turn::Ahead => 0,
                Turn::Left => 2,
                Turn::Right => 3,
            },
        );
        if let Some(l) = w.light {
            record!(o, "use_traffic_light", l);
        }
    }
    o
}

/// A road's cross-section.
fn road_sli(name: &str, k: &Kind) -> String {
    let mut o = format!("[friendlyname]\n{name}\n\n");
    let (half, outer) = (k.half(), k.outer());
    if k.sidewalk {
        record!(o, "heightprofile", num(-outer), num(-half), WALK_Z, WALK_Z);
    }
    record!(o, "heightprofile", num(-half), num(half), ROAD_Z, ROAD_Z);
    if k.sidewalk {
        record!(o, "heightprofile", num(half), num(outer), WALK_Z, WALK_Z);
    }
    record!(o, "texture", format!("{name}.png"));
    record!(o, "texture", "kerb.png");
    record!(o, "texture", "pavement.png");
    // (left to right: a strip is seen from above, or from the road)
    let mut strip = |texture: usize, a: [f64; 3], b: [f64; 3], v: f64| {
        record!(o, "profile", texture);
        for [x, z, u] in [a, b] {
            record!(o, "profilepnt", num(x), num(z), num(u), num(v));
        }
    };
    let walk = SIDEWALK / 2.0;
    if k.sidewalk {
        strip(1, [-outer, SKIRT_Z, 1.0], [-outer, WALK_Z, 0.0], 0.5);
        strip(2, [-outer, WALK_Z, 0.0], [-half, WALK_Z, walk], 0.5);
        strip(1, [-half, WALK_Z, 0.0], [-half, ROAD_Z, 1.0], 0.5);
    } else {
        strip(1, [-half, SKIRT_Z, 1.0], [-half, ROAD_Z, 0.0], 0.5);
    }
    let length = 1.0 / texture::ROAD_LENGTH;
    strip(0, [-half, ROAD_Z, 0.0], [half, ROAD_Z, 1.0], length);
    if k.sidewalk {
        strip(1, [half, ROAD_Z, 1.0], [half, WALK_Z, 0.0], 0.5);
        strip(2, [half, WALK_Z, 0.0], [outer, WALK_Z, walk], 0.5);
        strip(1, [outer, WALK_Z, 0.0], [outer, SKIRT_Z, 1.0], 0.5);
    } else {
        strip(1, [half, ROAD_Z, 0.0], [half, SKIRT_Z, 1.0], 0.5);
    }
    for forward in [true, false] {
        for lane in 0..k.lanes(forward) {
            let x = k.lane_offset(forward, lane);
            record!(
                o,
                "path",
                0,
                num(x),
                ROAD_Z,
                num(k.lane_width()),
                u8::from(!forward),
            );
        }
    }
    if k.sidewalk {
        for side in [-1.0, 1.0] {
            record!(o, "path", 1, num(side * (half + walk)), WALK_Z, 1.6, 2);
        }
    }
    o
}
