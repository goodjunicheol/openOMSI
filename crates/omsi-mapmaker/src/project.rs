//! The tables of a map: what they are called, their columns and what they say.

use crate::Issue;
use crate::csv::{Column, Table, parse_bool, parse_number};
use glam::DVec2;
use std::path::Path;

/// The cross-section of a road.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Kind {
    /// Lanes the way the road is drawn, and back.
    pub fwd: u8,
    pub bwd: u8,
    pub sidewalk: bool,
    /// Without a middle line, narrow lanes.
    pub alley: bool,
}

/// Sidewalk, kerb to outer edge (m).
pub const SIDEWALK: f64 = 3.0;

impl Kind {
    pub fn lane_width(&self) -> f64 {
        if self.alley { 2.8 } else { 3.25 }
    }

    /// The middle of the road to the kerb.
    pub fn half(&self) -> f64 {
        (self.fwd + self.bwd) as f64 * self.lane_width() / 2.0 + 0.3
    }

    /// The middle of the road to the outer edge.
    pub fn outer(&self) -> f64 {
        self.half() + if self.sidewalk { SIDEWALK } else { 0.0 }
    }

    /// How far right of the middle a lane runs (seen the way the road is drawn). Lane 0 is the
    /// one beside the middle.
    pub fn lane_offset(&self, forward: bool, lane: usize) -> f64 {
        let w = self.lane_width();
        let middle = (self.bwd as f64 - self.fwd as f64) * w / 2.0;
        let x = (lane as f64 + 0.5) * w;
        if forward { middle + x } else { middle - x }
    }

    pub fn lanes(&self, forward: bool) -> usize {
        usize::from(if forward { self.fwd } else { self.bwd })
    }

    /// `[path]` index of a lane in the road's `.sli`.
    pub fn path_index(&self, forward: bool, lane: usize) -> usize {
        if forward {
            lane
        } else {
            self.fwd as usize + lane
        }
    }

    /// File name of the road's `.sli` and texture.
    pub fn file_stem(&self) -> String {
        format!(
            "road_{}_{}{}{}",
            self.fwd,
            self.bwd,
            if self.alley { "_alley" } else { "" },
            if self.sidewalk { "" } else { "_plain" }
        )
    }

    /// `4차로`, `왕복 6차로`, `일방통행 2차로`, `골목`, `2차로 인도없음`; a bare number is lanes.
    pub fn parse(s: &str) -> Option<Kind> {
        let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        let t = t.to_lowercase();
        let sidewalk = !["인도없음", "인도없는", "nosidewalk"]
            .iter()
            .any(|w| t.contains(w));
        let one_way = t.contains("일방") || t.contains("oneway");
        let alley = t.contains("골목") || t.contains("alley");
        let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        let n = match digits.parse::<u8>() {
            Ok(n) => n,
            Err(_) if one_way => 1,
            Err(_) if alley || t.is_empty() => 2,
            Err(_) if ["도로", "road", "국도", "인도없음"].contains(&t.as_str()) => 2,
            Err(_) => return None,
        };
        let known = one_way
            || alley
            || t.is_empty()
            || t.contains("차로")
            || t.contains("차선")
            || t.contains("lane")
            || t.contains("도로")
            || t == digits;
        if !known && digits.is_empty() || !(1..=10).contains(&n) {
            return None;
        }
        let (fwd, bwd) = if one_way {
            (n.min(5), 0)
        } else {
            // (an odd number: the lane more goes the way the road is drawn)
            let n = n.max(2);
            (n.div_ceil(2), n / 2)
        };
        Some(Kind {
            fwd,
            bwd,
            sidewalk: sidewalk && !(alley && !t.contains("인도")),
            alley,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Point {
    pub p: DVec2,
    pub z: Option<f64>,
    pub radius: Option<f64>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Road {
    pub name: String,
    pub kind: Kind,
    pub limit: f64,
    pub points: Vec<Point>,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Along {
    Metres(f64),
    Share(f64),
}

impl Along {
    pub fn on(&self, length: f64) -> f64 {
        match self {
            Along::Metres(m) if *m < 0.0 => length + m,
            Along::Metres(m) => *m,
            Along::Share(s) => s * length,
        }
    }

    fn parse(s: &str) -> Option<Along> {
        match s {
            "" | "중간" | "가운데" | "middle" => return Some(Along::Share(0.5)),
            _ => {}
        }
        let v = parse_number(s)?;
        Some(if s.trim_end().ends_with('%') {
            Along::Share(v / 100.0)
        } else {
            Along::Metres(v)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Both,
    Forward,
    Backward,
}

impl Side {
    fn parse(s: &str) -> Option<Side> {
        let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        Some(match t.to_lowercase().as_str() {
            "" | "양쪽" | "양방향" | "both" => Side::Both,
            "정방향" | "오른쪽" | "우측" | "forward" | "right" => Side::Forward,
            "역방향" | "왼쪽" | "좌측" | "backward" | "left" => Side::Backward,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Stop {
    pub name: String,
    /// Empty for one given by its place: the nearest road.
    pub road: String,
    pub at: StopAt,
    /// None: the side its place is on.
    pub side: Option<Side>,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StopAt {
    Along(Along),
    Place(DVec2),
}

#[derive(Debug, Clone)]
pub struct BusLine {
    pub name: String,
    pub stops: Vec<String>,
    /// Minutes after midnight.
    pub first: f64,
    pub last: f64,
    pub headway: f64,
    pub round_trip: bool,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Junction {
    pub p: DVec2,
    pub signals: Option<bool>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Roadside {
    /// Empty: every road.
    pub road: String,
    pub thing: String,
    pub every: f64,
    /// From the kerb (m).
    pub distance: Option<f64>,
    pub side: Side,
    pub from: Option<Along>,
    pub to: Option<Along>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Thing {
    pub thing: String,
    pub p: DVec2,
    pub heading: f64,
    /// Over the ground.
    pub height: f64,
    pub width: Option<f64>,
    pub depth: Option<f64>,
    pub floors: Option<f64>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub name: String,
    pub description: String,
    /// Signals at the junctions of two roads of four lanes or more.
    pub auto_signals: bool,
    pub traffic: f64,
    pub passengers: f64,
    pub speed: f64,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub settings: Settings,
    pub roads: Vec<Road>,
    pub junctions: Vec<Junction>,
    pub stops: Vec<Stop>,
    pub lines: Vec<BusLine>,
    pub roadside: Vec<Roadside>,
    pub things: Vec<Thing>,
    pub terrain: Vec<(DVec2, f64)>,
    /// Vehicle file and how many.
    pub buses: Vec<(String, usize)>,
}

pub const SETTINGS: &[&str] = &["맵설정.csv", "map.csv"];
pub const ROADS: &[&str] = &["도로.csv", "roads.csv"];
pub const JUNCTIONS: &[&str] = &["교차로.csv", "junctions.csv"];
pub const STOPS: &[&str] = &["정류장.csv", "stops.csv"];
pub const LINES: &[&str] = &["노선.csv", "lines.csv"];
pub const ROADSIDE: &[&str] = &["길가.csv", "roadside.csv"];
pub const THINGS: &[&str] = &["물건.csv", "objects.csv"];
pub const TERRAIN: &[&str] = &["지형.csv", "terrain.csv"];
pub const BUSES: &[&str] = &["차량.csv", "buses.csv"];

const X: Column = (
    "x",
    &["x", "동서", "경도", "lon", "lng", "longitude", "x좌표"],
);
const Y: Column = ("y", &["y", "남북", "위도", "lat", "latitude", "y좌표"]);
const ROAD: Column = ("road", &["도로", "도로이름", "road"]);
const HEIGHT: Column = ("height", &["높이", "height", "z"]);
const SIDE: Column = ("side", &["방향", "쪽", "side", "direction"]);

/// How a table's coordinates become the map's metres: the first place read decides.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Frame {
    /// Metres as they stand.
    Plain,
    /// Metres of a national grid (TM), from this point on.
    Grid(DVec2),
    /// Degrees, about this longitude and latitude.
    Earth(DVec2),
}

/// Places in Korea told apart from a small map in metres: 124..132 east, 33..39 north.
fn in_korea(lon: f64, lat: f64) -> bool {
    (124.0..=132.0).contains(&lon) && (33.0..=39.5).contains(&lat)
}

impl Frame {
    fn of(x: f64, y: f64, degrees: bool) -> Frame {
        let round = |v: f64| (v / 300.0).floor() * 300.0;
        if degrees {
            Frame::Earth(DVec2::new(x, y))
        } else if x.abs() > 50_000.0 || y.abs() > 50_000.0 {
            Frame::Grid(DVec2::new(round(x), round(y)))
        } else {
            Frame::Plain
        }
    }

    fn metres(&self, x: f64, y: f64) -> DVec2 {
        match self {
            Frame::Plain => DVec2::new(x, y),
            Frame::Grid(o) => DVec2::new(x, y) - *o,
            Frame::Earth(o) => {
                // (the ellipsoid's radii at the middle's latitude: right to a metre over a town)
                let (a, e2) = (6_378_137.0, 0.006_694_38);
                let lat = o.y.to_radians();
                let w = (1.0 - e2 * lat.sin().powi(2)).sqrt();
                let (n, m) = (a / w, a * (1.0 - e2) / w.powi(3));
                DVec2::new(
                    (x - o.x).to_radians() * n * lat.cos(),
                    (y - o.y).to_radians() * m,
                )
            }
        }
    }
}

/// Reads places; the first one fixes what the map's coordinates are.
#[derive(Default)]
struct Places {
    frame: Option<Frame>,
}

impl Places {
    /// A place given by its x and y; reported when it is not whole.
    fn read(&mut self, t: &Table, r: &crate::csv::Row, issues: &mut Vec<Issue>) -> Option<DVec2> {
        let before = issues.len();
        let (x, y) = (t.number(r, "x", issues), t.number(r, "y", issues));
        let (Some(mut x), Some(mut y)) = (x, y) else {
            if issues.len() == before {
                issues.push(Issue::error(
                    &t.file,
                    r.line,
                    "x와 y(또는 경도와 위도)를 모두 적어야 합니다".into(),
                ));
            }
            return None;
        };
        // (public tables have latitude and longitude either way round)
        if in_korea(y, x) {
            std::mem::swap(&mut x, &mut y);
        }
        let degrees = in_korea(x, y) || t.degrees();
        let frame = *self.frame.get_or_insert_with(|| Frame::of(x, y, degrees));
        let mixed = matches!(frame, Frame::Earth(_)) != degrees;
        let p = frame.metres(x, y);
        if mixed || p.x.abs() > 100_000.0 || p.y.abs() > 100_000.0 {
            issues.push(Issue::error(
                &t.file,
                r.line,
                "첫 도로에서 100km 넘게 떨어져 있거나 좌표 종류가 다릅니다. 모든 표의 좌표를 미터, 위경도, TM 중 한 가지로 맞춰 주세요".into(),
            ));
            return None;
        }
        Some(p)
    }
}

fn side(t: &Table, r: &crate::csv::Row, issues: &mut Vec<Issue>) -> Side {
    let s = t.text(r, "side");
    Side::parse(s).unwrap_or_else(|| {
        issues.push(Issue::warn(
            &t.file,
            r.line,
            format!("방향은 양쪽, 정방향, 역방향 중 하나여야 합니다. 양쪽으로 봤습니다: {s}"),
        ));
        Side::Both
    })
}

fn along(t: &Table, r: &crate::csv::Row, column: &str, issues: &mut Vec<Issue>) -> Option<Along> {
    let s = t.text(r, column);
    let v = Along::parse(s);
    if v.is_none() {
        issues.push(Issue::error(
            &t.file,
            r.line,
            format!("위치는 미터, 퍼센트, 중간 중 하나로 적어 주세요: {s}"),
        ));
    }
    v
}

/// `05:30` as minutes after midnight (up to 47:59: a run after midnight).
fn clock(s: &str) -> Option<f64> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?);
    (h < 48 && m < 60).then_some((h * 60 + m) as f64)
}

impl Project {
    /// Read the tables in `dir`. What is wrong goes to `issues`; a row with a mistake is left
    /// out, the rest stays.
    pub fn load(dir: &Path, issues: &mut Vec<Issue>) -> Project {
        let folder = dir
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut p = Project {
            settings: Settings {
                name: folder,
                description: String::new(),
                auto_signals: true,
                traffic: 100.0,
                passengers: 100.0,
                speed: 50.0,
            },
            roads: Vec::new(),
            junctions: Vec::new(),
            stops: Vec::new(),
            lines: Vec::new(),
            roadside: Vec::new(),
            things: Vec::new(),
            terrain: Vec::new(),
            buses: Vec::new(),
        };
        p.read_settings(dir, issues);
        // (the roads first: their first point is where the map's coordinates begin)
        let mut at = Places::default();
        p.read_roads(dir, &mut at, issues);
        p.read_places(dir, &mut at, issues);
        p.read_service(dir, issues);
        p.read_scenery(dir, &mut at, issues);
        p
    }

    fn read_settings(&mut self, dir: &Path, issues: &mut Vec<Issue>) {
        let columns: &[Column] = &[
            ("key", &["항목", "key", "setting"]),
            ("value", &["값", "value"]),
        ];
        let Some(t) = Table::load(dir, SETTINGS, columns, issues) else {
            return;
        };
        for r in &t.rows {
            let (k, v) = (t.text(r, "key"), t.text(r, "value"));
            let k: String = k.chars().filter(|c| !c.is_whitespace()).collect();
            let s = &mut self.settings;
            let number = |issues: &mut Vec<Issue>, old: f64, lo: f64, hi: f64| {
                t.number(r, "value", issues)
                    .map_or(old, |v| v.clamp(lo, hi))
            };
            match k.to_lowercase().as_str() {
                "이름" | "맵이름" | "name" if !v.is_empty() => s.name = v.to_string(),
                "설명" | "description" => s.description = v.to_string(),
                "자동신호등" | "신호등자동" | "autosignals" => {
                    s.auto_signals = parse_bool(v).unwrap_or(true)
                }
                "교통량" | "traffic" => s.traffic = number(issues, s.traffic, 0.0, 300.0),
                "승객" | "승객수" | "passengers" => {
                    s.passengers = number(issues, s.passengers, 0.0, 300.0)
                }
                "제한속도" | "speed" => s.speed = number(issues, s.speed, 10.0, 130.0),
                "" => {}
                _ => issues.push(Issue::warn(
                    &t.file,
                    r.line,
                    format!("모르는 항목이라 무시했습니다: {k}"),
                )),
            }
        }
    }

    fn read_roads(&mut self, dir: &Path, at: &mut Places, issues: &mut Vec<Issue>) {
        let columns: &[Column] = &[
            ROAD,
            ("kind", &["종류", "차로", "type", "lanes"]),
            X,
            Y,
            HEIGHT,
            ("radius", &["반경", "곡선반경", "radius"]),
            ("limit", &["제한속도", "속도", "speed", "limit"]),
        ];
        let Some(t) = Table::load(dir, ROADS, columns, issues) else {
            issues.push(Issue::error(ROADS[0], 0, "도로.csv 파일이 없습니다".into()));
            return;
        };
        for c in ["x", "y"] {
            if !t.has(c) {
                issues.push(Issue::error(&t.file, 1, format!("{c} 열이 없습니다")));
                return;
            }
        }
        for r in &t.rows {
            let name = t.text(r, "road");
            // (the rows of a road stand together; its name may stand in the first alone)
            let goes_on = self
                .roads
                .last()
                .is_some_and(|l| name.is_empty() || l.name == name);
            if !goes_on {
                if self.roads.iter().any(|x| x.name == name) {
                    issues.push(Issue::warn(
                        &t.file,
                        r.line,
                        format!("같은 이름의 도로가 떨어져 있어 따로 만듭니다: {name}"),
                    ));
                }
                let k = t.text(r, "kind");
                let kind = Kind::parse(k).unwrap_or_else(|| {
                    issues.push(Issue::error(
                        &t.file,
                        r.line,
                        format!("도로 종류를 모르겠습니다. 2차로로 만듭니다: {k}"),
                    ));
                    Kind::parse("2차로").expect("a plain road")
                });
                let limit = t.number(r, "limit", issues).unwrap_or(if kind.alley {
                    30.0
                } else {
                    self.settings.speed
                });
                self.roads.push(Road {
                    name: name.to_string(),
                    kind,
                    limit: limit.clamp(5.0, 130.0),
                    points: Vec::new(),
                    line: r.line,
                });
            }
            let Some(p) = at.read(&t, r, issues) else {
                continue;
            };
            let z = t.number(r, "height", issues);
            let radius = t.number(r, "radius", issues).filter(|v| *v > 0.0);
            let road = self.roads.last_mut().expect("begun above");
            if road.points.last().is_some_and(|q| (q.p - p).length() < 1.0) {
                issues.push(Issue::warn(
                    &t.file,
                    r.line,
                    "바로 앞 점과 같은 자리라 건너뛰었습니다".into(),
                ));
                continue;
            }
            road.points.push(Point {
                p,
                z,
                radius,
                line: r.line,
            });
        }
        self.roads.retain(|r| {
            if r.points.len() < 2 {
                issues.push(Issue::error(
                    &t.file,
                    r.line,
                    format!("도로에는 점이 두 개 이상 있어야 합니다: {}", r.name),
                ));
            }
            r.points.len() >= 2
        });
    }

    fn read_places(&mut self, dir: &Path, at: &mut Places, issues: &mut Vec<Issue>) {
        let columns: &[Column] = &[X, Y, ("signals", &["신호", "신호등", "signals"])];
        if let Some(t) = Table::load(dir, JUNCTIONS, columns, issues) {
            for r in &t.rows {
                if let Some(p) = at.read(&t, r, issues) {
                    self.junctions.push(Junction {
                        p,
                        signals: parse_bool(t.text(r, "signals")),
                        line: r.line,
                    });
                }
            }
        }
        let columns: &[Column] = &[
            (
                "name",
                &[
                    "이름",
                    "정류장",
                    "정류장명",
                    "정류소명",
                    "정류장이름",
                    "name",
                ],
            ),
            ROAD,
            ("along", &["위치", "거리", "along"]),
            SIDE,
            X,
            Y,
        ];
        if let Some(t) = Table::load(dir, STOPS, columns, issues) {
            for r in &t.rows {
                let name = t.text(r, "name");
                if name.is_empty() {
                    issues.push(Issue::error(
                        &t.file,
                        r.line,
                        "정류장 이름이 없습니다".into(),
                    ));
                    continue;
                }
                let given = !t.text(r, "x").is_empty() || !t.text(r, "y").is_empty();
                let place = if given {
                    match at.read(&t, r, issues) {
                        Some(p) => StopAt::Place(p),
                        None => continue,
                    }
                } else {
                    match along(&t, r, "along", issues) {
                        Some(a) => StopAt::Along(a),
                        None => continue,
                    }
                };
                // (a place says itself which side of the road it is on)
                let own_side = given && t.text(r, "side").is_empty();
                self.stops.push(Stop {
                    name: name.to_string(),
                    road: t.text(r, "road").to_string(),
                    at: place,
                    side: (!own_side).then(|| side(&t, r, issues)),
                    line: r.line,
                });
            }
        }
        let columns: &[Column] = &[X, Y, HEIGHT];
        if let Some(t) = Table::load(dir, TERRAIN, columns, issues) {
            for r in &t.rows {
                if let (Some(p), Some(z)) = (at.read(&t, r, issues), t.number(r, "height", issues))
                {
                    self.terrain.push((p, z));
                }
            }
        }
    }

    fn read_service(&mut self, dir: &Path, issues: &mut Vec<Issue>) {
        let columns: &[Column] = &[
            ("name", &["노선", "번호", "line"]),
            ("stops", &["정류장", "정류장들", "경로", "stops"]),
            ("first", &["첫차", "first"]),
            ("last", &["막차", "last"]),
            ("headway", &["배차간격", "배차", "간격", "headway"]),
            ("round", &["왕복", "round"]),
        ];
        if let Some(t) = Table::load(dir, LINES, columns, issues) {
            for r in &t.rows {
                let name = t.text(r, "name");
                let stops: Vec<String> = t
                    .text(r, "stops")
                    .split(['>', '→', '|'])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if name.is_empty() || stops.len() < 2 {
                    issues.push(Issue::error(
                        &t.file,
                        r.line,
                        "노선 번호와 정류장 두 곳 이상이 필요합니다. 예: 차고지>시청>공원".into(),
                    ));
                    continue;
                }
                let mut time = |column: &str, default: f64| {
                    let s = t.text(r, column);
                    if s.is_empty() {
                        return default;
                    }
                    clock(s).unwrap_or_else(|| {
                        issues.push(Issue::error(
                            &t.file,
                            r.line,
                            format!("시각은 05:30처럼 적어 주세요: {s}"),
                        ));
                        default
                    })
                };
                let (first, mut last) = (time("first", 330.0), time("last", 1380.0));
                if last < first {
                    last += 1440.0;
                }
                self.lines.push(BusLine {
                    name: name.to_string(),
                    stops,
                    first,
                    last,
                    headway: t
                        .number(r, "headway", issues)
                        .unwrap_or(20.0)
                        .clamp(2.0, 1440.0),
                    round_trip: parse_bool(t.text(r, "round")).unwrap_or(true),
                    line: r.line,
                });
            }
        }
        let columns: &[Column] = &[
            ("file", &["파일", "차량", "file"]),
            ("count", &["대수", "수", "count"]),
        ];
        if let Some(t) = Table::load(dir, BUSES, columns, issues) {
            for r in &t.rows {
                let file = t.text(r, "file").replace('/', "\\");
                if file.is_empty() {
                    continue;
                }
                let n = t.number(r, "count", issues).unwrap_or(5.0);
                self.buses.push((file, n.clamp(1.0, 200.0) as usize));
            }
        }
    }

    fn read_scenery(&mut self, dir: &Path, at: &mut Places, issues: &mut Vec<Issue>) {
        let thing: Column = ("thing", &["물건", "종류", "object"]);
        let distance: Column = ("distance", &["거리", "떨어진거리", "distance"]);
        let columns: &[Column] = &[
            ROAD,
            thing,
            ("every", &["간격", "every"]),
            distance,
            SIDE,
            ("from", &["시작", "from"]),
            ("to", &["끝", "to"]),
        ];
        if let Some(t) = Table::load(dir, ROADSIDE, columns, issues) {
            for r in &t.rows {
                if t.text(r, "thing").is_empty() {
                    issues.push(Issue::error(&t.file, r.line, "물건을 적어 주세요".into()));
                    continue;
                }
                let end = |column: &str, issues: &mut Vec<Issue>| {
                    let empty = t.text(r, column).is_empty();
                    (!empty).then(|| along(&t, r, column, issues)).flatten()
                };
                let road = t.text(r, "road");
                self.roadside.push(Roadside {
                    road: if ["전체", "모두", "all"].contains(&road) {
                        String::new()
                    } else {
                        road.to_string()
                    },
                    thing: t.text(r, "thing").to_string(),
                    every: t.number(r, "every", issues).unwrap_or(30.0).max(2.0),
                    distance: t.number(r, "distance", issues),
                    side: side(&t, r, issues),
                    from: end("from", issues),
                    to: end("to", issues),
                    line: r.line,
                });
            }
        }
        let columns: &[Column] = &[
            thing,
            X,
            Y,
            ("heading", &["회전", "각도", "heading"]),
            HEIGHT,
            ("width", &["가로", "너비", "width"]),
            ("depth", &["세로", "깊이", "depth"]),
            ("floors", &["층수", "층", "floors"]),
        ];
        if let Some(t) = Table::load(dir, THINGS, columns, issues) {
            for r in &t.rows {
                let Some(p) = at.read(&t, r, issues) else {
                    continue;
                };
                self.things.push(Thing {
                    thing: t.text(r, "thing").to_string(),
                    p,
                    heading: t.number(r, "heading", issues).unwrap_or(0.0),
                    height: t.number(r, "height", issues).unwrap_or(0.0),
                    width: t.number(r, "width", issues),
                    depth: t.number(r, "depth", issues),
                    floors: t.number(r, "floors", issues),
                    line: r.line,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn road_kinds_are_read_as_people_write_them() {
        let k = |s: &str| Kind::parse(s).map(|k| (k.fwd, k.bwd, k.sidewalk, k.alley));
        assert_eq!(k("2차로"), Some((1, 1, true, false)));
        assert_eq!(k("왕복 6차로"), Some((3, 3, true, false)));
        assert_eq!(k("4"), Some((2, 2, true, false)));
        assert_eq!(k("5차로"), Some((3, 2, true, false)));
        assert_eq!(k("일방통행"), Some((1, 0, true, false)));
        assert_eq!(k("일방통행 2차로"), Some((2, 0, true, false)));
        assert_eq!(k("골목"), Some((1, 1, false, true)));
        assert_eq!(k("2차로 인도없음"), Some((1, 1, false, false)));
        assert_eq!(k("바다"), None);
    }

    #[test]
    fn degrees_and_national_grids_become_metres() {
        let read = |rows: &str| {
            let mut issues = Vec::new();
            let t = Table::parse("t.csv", rows, &[X, Y], &mut issues);
            let mut at = Places::default();
            let p: Vec<_> = t.rows.iter().map(|r| at.read(&t, r, &mut issues)).collect();
            (p, issues.len())
        };
        // Seoul's city hall to Gwanghwamun: 1 km to the north
        let (p, _) = read("경도,위도\n126.97797,37.56654\n126.97697,37.57593\n");
        let d = p[1].unwrap() - p[0].unwrap();
        assert!(
            (d.y - 1042.2).abs() < 2.0 && (d.x + 88.3).abs() < 1.0,
            "{d}"
        );
        // the two the wrong way round
        let (q, _) = read("x,y\n37.56654,126.97797\n37.57593,126.97697\n");
        assert_eq!(p, q);
        let (p, _) = read("x,y\n198056.4,551885.0\n198156.4,551985.0\n");
        assert_eq!((p[1].unwrap() - p[0].unwrap()).round(), DVec2::splat(100.0));
        assert!(p[0].unwrap().length() < 500.0);
        let (p, n) = read("x,y\n10,20\n126.97797,37.56654\n");
        assert_eq!((p[0], p[1], n), (Some(DVec2::new(10.0, 20.0)), None, 1));
    }

    #[test]
    fn lanes_keep_right_and_fill_the_carriageway() {
        let k = Kind::parse("4차로").unwrap();
        assert_eq!(k.lane_offset(true, 0), 1.625);
        assert_eq!(k.lane_offset(false, 1), -4.875);
        let one = Kind::parse("일방통행 2차로").unwrap();
        assert_eq!(one.lane_offset(true, 0), -1.625);
        assert_eq!(one.lane_offset(true, 1), 1.625);
    }
}
