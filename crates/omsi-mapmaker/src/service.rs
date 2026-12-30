//! Buses: the stops at the roads, the ways between them over the lanes, and from a line's
//! first and last bus the trips and the tours that run them.

use crate::Issue;
use crate::geom::right;
use crate::network::Network;
use crate::project::{LINES, Project, STOPS, Side, Stop, StopAt};
use glam::DVec2;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// A lane of an edge, end to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LaneId {
    pub edge: usize,
    pub forward: bool,
    pub lane: usize,
}

/// A stop on one side of a road.
#[derive(Debug, Clone)]
pub struct Halt {
    pub name: String,
    pub lane: LaneId,
    /// Along the edge as drawn, and the way the lane runs.
    pub s: f64,
    pub along: f64,
}

/// A part of a way: a lane, from where to where (the way it runs), or a movement of a node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Lane(LaneId, f64, f64),
    Across { node: usize, movement: usize },
}

#[derive(Debug, Clone, Default)]
pub struct Route {
    pub steps: Vec<Step>,
    pub length: f64,
}

#[derive(Debug, Clone)]
pub struct Trip {
    pub name: String,
    pub line: String,
    pub terminus: String,
    pub stops: Vec<usize>,
    pub minutes: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Tour {
    /// Trip and its departure, minutes after midnight.
    pub trips: Vec<(usize, f64)>,
    free: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Service {
    pub halts: Vec<Halt>,
    pub trips: Vec<Trip>,
    /// By line, in the order of the table.
    pub lines: Vec<(String, Vec<Tour>)>,
    pub links: Vec<((usize, usize), Route)>,
}

/// Minutes a bus stands at the end of its line.
const LAYOVER: f64 = 5.0;
/// What a change of lanes costs a way, as metres.
const CHANGE: f64 = 25.0;
/// Room a change of lanes needs.
const CHANGE_ROOM: f64 = 30.0;

/// One way over a node: the edge's lane it leaves, the one it comes to, and its number.
#[derive(Debug, Clone)]
pub struct Link {
    pub from: LaneId,
    pub to: LaneId,
    pub node: usize,
    pub movement: usize,
    pub length: f64,
}

/// How a lane is best come to: from which one, through which link, and whether that one is the
/// stretch the way begins on.
struct Entered<'a> {
    cost: u64,
    from: LaneId,
    begins: bool,
    link: &'a Link,
}

pub struct Router<'a> {
    net: &'a Network,
    out: HashMap<LaneId, Vec<&'a Link>>,
}

impl<'a> Router<'a> {
    pub fn new(net: &'a Network, links: &'a [Link]) -> Router<'a> {
        let mut out: HashMap<LaneId, Vec<&Link>> = HashMap::new();
        for l in links {
            out.entry(l.from).or_default().push(l);
        }
        Router { net, out }
    }

    /// The shortest way from one halt to the next.
    pub fn route(&self, a: &Halt, b: &Halt) -> Option<Route> {
        let same = |l: &LaneId| l.edge == b.lane.edge && l.forward == b.lane.forward;
        if same(&a.lane) && b.along > a.along + 1.0 {
            return Some(Route {
                steps: vec![Step::Lane(a.lane, a.along, b.along)],
                length: b.along - a.along,
            });
        }
        // (states: a lane entered at its start)
        let mut best: HashMap<LaneId, Entered> = HashMap::new();
        let mut heap = BinaryHeap::new();
        let cost = |m: f64| (m * 100.0) as u64;
        let leave = |from: LaneId,
                     begins: bool,
                     base: u64,
                     left: f64,
                     best: &mut HashMap<LaneId, Entered<'a>>,
                     heap: &mut BinaryHeap<_>| {
            for lane in 0..10 {
                let via = LaneId { lane, ..from };
                let changes = lane.abs_diff(from.lane) as f64;
                if changes * CHANGE_ROOM > left {
                    continue;
                }
                for l in self.out.get(&via).into_iter().flatten() {
                    let d = base + cost(left + changes * CHANGE + l.length);
                    if best.get(&l.to).is_none_or(|x| d < x.cost) {
                        best.insert(
                            l.to,
                            Entered {
                                cost: d,
                                from,
                                begins,
                                link: l,
                            },
                        );
                        heap.push(Reverse((d, l.to)));
                    }
                }
            }
        };
        let len = |l: &LaneId| self.net.edges[l.edge].len;
        leave(
            a.lane,
            true,
            0,
            len(&a.lane) - a.along,
            &mut best,
            &mut heap,
        );
        let mut goal: Option<(u64, LaneId)> = None;
        let mut done = std::collections::HashSet::new();
        while let Some(Reverse((d, lane))) = heap.pop() {
            if goal.is_some_and(|g| g.0 <= d) {
                break;
            }
            if !done.insert(lane) {
                continue;
            }
            if same(&lane) {
                let changes = lane.lane.abs_diff(b.lane.lane) as f64;
                if changes * CHANGE_ROOM * 0.7 <= b.along {
                    let d = d + cost(b.along + changes * CHANGE);
                    if goal.is_none_or(|g| d < g.0) {
                        goal = Some((d, lane));
                    }
                }
            }
            leave(lane, false, d, len(&lane), &mut best, &mut heap);
        }
        let (_, mut lane) = goal?;
        // back from the goal
        let mut steps = Vec::new();
        push_lane(&mut steps, lane, b.lane.lane, 0.0, b.along);
        let mut parts = vec![steps];
        loop {
            let e = best.get(&lane)?;
            parts.push(vec![Step::Across {
                node: e.link.node,
                movement: e.link.movement,
            }]);
            let mut p = Vec::new();
            let start = if e.begins { a.along } else { 0.0 };
            push_lane(&mut p, e.from, e.link.from.lane, start, len(&e.from));
            parts.push(p);
            if e.begins {
                break;
            }
            lane = e.from;
        }
        parts.reverse();
        let steps: Vec<Step> = parts.into_iter().flatten().collect();
        let across = |node: usize, movement: usize| {
            self.out
                .values()
                .flatten()
                .find(|l| l.node == node && l.movement == movement)
                .map_or(0.0, |l| l.length)
        };
        let length = steps
            .iter()
            .map(|s| match s {
                Step::Lane(_, a, b) => b - a,
                Step::Across { node, movement } => across(*node, *movement),
            })
            .sum();
        Some(Route { steps, length })
    }
}

/// A stretch along an edge, one lane to the next in equal parts where the way changes lanes.
fn push_lane(out: &mut Vec<Step>, from: LaneId, to: usize, a: f64, b: f64) {
    let n = from.lane.abs_diff(to) + 1;
    for i in 0..n {
        let lane = if to >= from.lane {
            from.lane + i
        } else {
            from.lane - i
        };
        let at = |k: usize| a + (b - a) * k as f64 / n as f64;
        out.push(Step::Lane(LaneId { lane, ..from }, at(i), at(i + 1)));
    }
}

/// How far from a road a stop's place may lie (m).
const FROM_ROAD: f64 = 60.0;

/// The nearest place on a road: the edge, how far along it, how far away, how far to the right.
fn nearest(
    net: &Network,
    project: &Project,
    road: &str,
    p: DVec2,
) -> Option<(usize, f64, f64, f64)> {
    net.edges
        .iter()
        .enumerate()
        .filter(|(_, e)| road.is_empty() || project.roads[e.road].name == road)
        .flat_map(|(i, e)| {
            let n = (e.len / 2.0).ceil().max(1.0) as usize;
            (0..=n).map(move |k| {
                let s = e.len * k as f64 / n as f64;
                let (q, h) = e.at(s);
                (i, s, (p - q).length(), (p - q).dot(right(h)))
            })
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// The edge a stop is on, how far along it, and on which side of the road.
fn find(
    stop: &Stop,
    project: &Project,
    net: &Network,
    issues: &mut Vec<Issue>,
) -> Option<(usize, f64, Side)> {
    let file = STOPS[0];
    let roads: Vec<usize> = (0..project.roads.len())
        .filter(|r| project.roads[*r].name == stop.road)
        .collect();
    if roads.is_empty() && !(stop.road.is_empty() && matches!(stop.at, StopAt::Place(_))) {
        issues.push(Issue::error(
            file,
            stop.line,
            format!("{}: 도로.csv에 없는 도로입니다: {}", stop.name, stop.road),
        ));
        return None;
    }
    let along = match stop.at {
        StopAt::Along(a) => a,
        StopAt::Place(p) => {
            let (e, s, away, to_right) = nearest(net, project, &stop.road, p)?;
            if away > FROM_ROAD {
                issues.push(Issue::error(
                    file,
                    stop.line,
                    format!(
                        "{}: 가장 가까운 도로가 {away:.0}m 떨어져 있어 놓지 못했습니다",
                        stop.name
                    ),
                ));
                return None;
            }
            let own = if to_right >= 0.0 {
                Side::Forward
            } else {
                Side::Backward
            };
            if stop.side.is_none() && to_right.abs() < 1.5 {
                issues.push(Issue::warn(
                    file,
                    stop.line,
                    format!(
                        "{}: 도로 한가운데에 찍혀 있어 어느 쪽인지 분명하지 않습니다. 방향을 적어 주세요",
                        stop.name
                    ),
                ));
            }
            return Some((e, s, stop.side.unwrap_or(own)));
        }
    };
    let road = roads[0];
    let length = net
        .edges
        .iter()
        .filter(|e| e.road == road)
        .map(|e| e.drawn.1)
        .fold(0.0, f64::max);
    let s = along.on(length);
    if s < -1.0 || s > length + 1.0 {
        issues.push(Issue::warn(
            file,
            stop.line,
            format!(
                "{}: 위치 {s:.0}m가 도로 길이 {length:.0}m를 벗어나 끝으로 옮겼습니다",
                stop.name
            ),
        ));
    }
    let e = net.edge_at(road, s)?;
    Some((e, net.edges[e].of_drawn(s), stop.side.unwrap_or(Side::Both)))
}

fn place_stops(project: &Project, net: &Network, issues: &mut Vec<Issue>) -> Vec<Halt> {
    let mut out: Vec<Halt> = Vec::new();
    let file = STOPS[0];
    for stop in &project.stops {
        let Some((e, at, side)) = find(stop, project, net, issues) else {
            continue;
        };
        let edge = &net.edges[e];
        let kind = &project.roads[edge.road].kind;
        for forward in [true, false] {
            let wanted = match side {
                Side::Both => true,
                Side::Forward => forward,
                Side::Backward => !forward,
            };
            let lanes = kind.lanes(forward);
            if !wanted {
                continue;
            }
            if lanes == 0 {
                if side != Side::Both {
                    issues.push(Issue::error(
                        file,
                        stop.line,
                        format!("{}: 이 도로에는 그 방향 차로가 없습니다", stop.name),
                    ));
                }
                continue;
            }
            // (room for the bus: its length before the stop, a little after it)
            let (before, after) = (18.0f64.min(edge.len * 0.6), 8.0f64.min(edge.len * 0.3));
            let along = if forward { at } else { edge.len - at };
            let kept = along.clamp(before, (edge.len - after).max(before));
            if (kept - along).abs() > 5.0 {
                issues.push(Issue::warn(
                    file,
                    stop.line,
                    format!(
                        "{}: 교차로에 너무 가까워 {:.0}m 옮겼습니다",
                        stop.name,
                        (kept - along).abs()
                    ),
                ));
            }
            out.push(Halt {
                name: stop.name.clone(),
                lane: LaneId {
                    edge: e,
                    forward,
                    lane: lanes - 1,
                },
                s: if forward { kept } else { edge.len - kept },
                along: kept,
            });
        }
    }
    out
}

/// Ways between halts, each worked out once.
struct Ways<'a> {
    router: Router<'a>,
    known: HashMap<(usize, usize), Option<Route>>,
}

impl Ways<'_> {
    fn length(&mut self, halts: &[Halt], a: usize, b: usize) -> Option<f64> {
        let router = &self.router;
        self.known
            .entry((a, b))
            .or_insert_with(|| router.route(&halts[a], &halts[b]))
            .as_ref()
            .map(|r| r.length)
    }

    /// The side of the road for each stop of a line that makes its way shortest. Err: between
    /// which two there is no way.
    fn choose(
        &mut self,
        halts: &[Halt],
        names: &[String],
        first: Option<usize>,
        last: Option<usize>,
    ) -> Result<Vec<usize>, usize> {
        let sides = |i: usize| -> Vec<usize> {
            let fixed = if i == 0 {
                first
            } else if i + 1 == names.len() {
                last
            } else {
                None
            };
            match fixed {
                Some(h) => vec![h],
                None => (0..halts.len())
                    .filter(|h| halts[*h].name == names[i])
                    .collect(),
            }
        };
        let mut table: Vec<Vec<(usize, f64, usize)>> =
            vec![sides(0).into_iter().map(|h| (h, 0.0, 0)).collect()];
        for i in 1..names.len() {
            let before = table[i - 1].clone();
            let row: Vec<(usize, f64, usize)> = sides(i)
                .into_iter()
                .filter_map(|h| {
                    before
                        .iter()
                        .enumerate()
                        .filter_map(|(k, (g, d, _))| Some((k, d + self.length(halts, *g, h)?)))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(k, d)| (h, d, k))
                })
                .collect();
            if row.is_empty() {
                return Err(i);
            }
            table.push(row);
        }
        let mut k = (0..table.last().map_or(0, Vec::len))
            .min_by(|a, b| {
                let row = &table[names.len() - 1];
                row[*a].1.total_cmp(&row[*b].1)
            })
            .ok_or(0usize)?;
        let mut out = Vec::new();
        for row in table.iter().rev() {
            out.push(row[k].0);
            k = row[k].2;
        }
        out.reverse();
        Ok(out)
    }
}

impl Service {
    pub fn build(
        project: &Project,
        net: &Network,
        links: &[Link],
        issues: &mut Vec<Issue>,
    ) -> Service {
        let mut s = Service {
            halts: place_stops(project, net, issues),
            ..Default::default()
        };
        let mut ways = Ways {
            router: Router::new(net, links),
            known: HashMap::new(),
        };
        for l in &project.lines {
            s.add_line(l, &mut ways, issues);
        }
        let mut used: Vec<(usize, usize)> = s
            .trips
            .iter()
            .flat_map(|t| t.stops.windows(2).map(|w| (w[0], w[1])))
            .collect();
        used.sort_unstable();
        used.dedup();
        s.links = used
            .into_iter()
            .filter_map(|k| Some((k, ways.known.remove(&k)??)))
            .collect();
        s
    }

    fn add_line(&mut self, l: &crate::project::BusLine, ways: &mut Ways, issues: &mut Vec<Issue>) {
        let file = LINES[0];
        let unknown: Vec<&str> = l
            .stops
            .iter()
            .filter(|n| !self.halts.iter().any(|h| h.name == **n))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            issues.push(Issue::error(
                file,
                l.line,
                format!(
                    "{}번: 정류장.csv에 없는 정류장입니다: {}",
                    l.name,
                    unknown.join(", ")
                ),
            ));
            return;
        }
        let no_way = |names: &[String], i: usize, issues: &mut Vec<Issue>| {
            issues.push(Issue::error(
                file,
                l.line,
                format!(
                    "{}번: {}에서 {}까지 갈 수 있는 길이 없습니다. 도로가 이어져 있는지 봐 주세요",
                    l.name,
                    names[i.max(1) - 1],
                    names[i.min(names.len() - 1)]
                ),
            ));
        };
        let out = match ways.choose(&self.halts, &l.stops, None, None) {
            Ok(v) => v,
            Err(i) => return no_way(&l.stops, i, issues),
        };
        let circular = l.stops.first() == l.stops.last();
        let mut back = None;
        if l.round_trip && !circular {
            let names: Vec<String> = l.stops.iter().rev().cloned().collect();
            // (from where the way out ended to where it began: no bus jumps across the road)
            match ways.choose(&self.halts, &names, out.last().copied(), Some(out[0])) {
                Ok(v) => back = Some(v),
                Err(i) => no_way(&names, i, issues),
            }
        }
        let there = self.add_trip(&l.name, out, ways);
        let back = back.map(|v| self.add_trip(&l.name, v, ways));
        let mut tours: Vec<Tour> = Vec::new();
        let returns = back.is_some() || circular;
        let mut t = l.first;
        while t <= l.last + 0.01 {
            // (the bus that has waited longest)
            let free = (0..tours.len())
                .filter(|k| returns && tours[*k].free <= t)
                .min_by(|a, b| tours[*a].free.total_cmp(&tours[*b].free));
            let k = free.unwrap_or_else(|| {
                tours.push(Tour::default());
                tours.len() - 1
            });
            let tour = &mut tours[k];
            tour.trips.push((there, t));
            tour.free = t + self.trips[there].minutes + LAYOVER;
            if let Some(b) = back {
                tour.trips.push((b, tour.free));
                tour.free += self.trips[b].minutes + LAYOVER;
            }
            t += l.headway;
        }
        match self.lines.iter_mut().find(|x| x.0 == l.name) {
            Some(x) => x.1.extend(tours),
            None => self.lines.push((l.name.clone(), tours)),
        }
    }

    fn add_trip(&mut self, line: &str, stops: Vec<usize>, ways: &mut Ways) -> usize {
        let length: f64 = stops
            .windows(2)
            .filter_map(|w| ways.length(&self.halts, w[0], w[1]))
            .sum();
        // (24 km/h on the way, 25 s at each stop)
        let minutes = (length / 400.0 + (stops.len() - 1) as f64 * 25.0 / 60.0)
            .ceil()
            .max(1.0);
        let terminus = self.halts[*stops.last().expect("two stops at least")]
            .name
            .clone();
        let base = crate::file_name(&format!("{line}_{terminus}"));
        let mut name = base.clone();
        let mut n = 2;
        while self
            .trips
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{base}_{n}");
            n += 1;
        }
        self.trips.push(Trip {
            name,
            line: line.to_string(),
            terminus,
            stops,
            minutes,
        });
        self.trips.len() - 1
    }

    /// How many buses are out at the busiest time.
    pub fn buses(&self) -> usize {
        self.lines.iter().map(|l| l.1.len()).sum()
    }
}
