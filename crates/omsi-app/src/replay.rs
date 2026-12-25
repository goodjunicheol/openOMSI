//! The replay (edited build, settings `replay` and `replay_save`): the last minute of the
//! drive played again in the game, as a dashcam would have it - but drawn afresh from what
//! was recorded, so the camera can be anywhere (the cab, outside, round the bus) and a
//! minute takes a megabyte, not a video's hundred.
//!
//! What is recorded, twenty times a second: where the player's bus (and its trailers) stood
//! and how it was turned, its speed and pedals, and the same for the traffic within 250 m.
//! The last 90 seconds are kept in memory; nothing goes to the disk unless a crash happens
//! (a blow of 5 kJ or more, `replay_save` on): then the 30 seconds before it and the 10
//! after are saved in the content folder's `Replays`, the 20 newest kept.
//!
//! Playing it (the game menu's Replay, or Ctrl+Shift+R): the game stands still as in the
//! pause, and the bus and the cars are put where they were at the replay's time, every
//! frame, between the two records either side of it. Space plays and stops, the arrows go
//! 5 s back and on (left, right) and change the speed (up, down), Home goes to the start,
//! 1 / 2 / 3 are the driver's, the outside and the free camera (the mouse turns them),
//! Page Up / Page Down go through the saved crashes of this map, Esc ends it - and the
//! game is as it was, where it was.
//!
//! What is not replayed: the bus's moving parts (wheels, doors, wipers) and the people stand
//! as they were when the replay began; a car that has left since is not there.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use glam::DVec3;

/// Position, heading (degrees), pitch and bank, as `VehicleInstance` has them.
pub(crate) type Pose = (DVec3, f64, f32, f32);

const RATE: f64 = 20.0;
/// Seconds kept in memory, and played from it.
const KEEP: f64 = 90.0;
const LIVE: f64 = 60.0;
/// The traffic recorded: the nearest cars within this many metres, at most so many.
const RADIUS: f64 = 250.0;
const MAX_CARS: usize = 48;
/// A blow this hard (kJ) is a crash, saved with the seconds before and after it.
const CRASH_KJ: f32 = 5.0;
const BEFORE: f64 = 30.0;
const AFTER: f64 = 10.0;
const FILES_KEPT: usize = 20;
const SPEEDS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CarPose {
    pub id: u64,
    pub body: Pose,
    pub trailers: Vec<Pose>,
}

/// One record.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snap {
    /// Seconds on the recorder's clock.
    pub t: f64,
    pub bus: Pose,
    pub bus_trailers: Vec<Pose>,
    pub kmh: f32,
    pub throttle: f32,
    pub brake: f32,
    /// By id.
    pub cars: Vec<CarPose>,
}

/// A stretch of records: the live minute, or a saved crash.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Clip {
    pub map: String,
    pub snaps: Vec<Snap>,
    /// When the crashes in it happened (the recorder's clock).
    pub crashes: Vec<f64>,
}

impl Clip {
    pub(crate) fn start(&self) -> f64 {
        self.snaps.first().map_or(0.0, |s| s.t)
    }

    pub(crate) fn len(&self) -> f64 {
        self.snaps.last().map_or(0.0, |s| s.t) - self.start()
    }

    /// The clip as it was `at` seconds after its start: between the two records either side.
    pub(crate) fn sample(&self, at: f64) -> Option<Snap> {
        let first = self.snaps.first()?;
        let t = first.t + at.clamp(0.0, self.len());
        let k = self.snaps.partition_point(|s| s.t <= t);
        let a = &self.snaps[k.saturating_sub(1)];
        let Some(b) = self.snaps.get(k) else {
            return Some(a.clone());
        };
        let f = if b.t > a.t {
            ((t - a.t) / (b.t - a.t)) as f32
        } else {
            0.0
        };
        let trailers = |x: &[Pose], y: &[Pose]| -> Vec<Pose> {
            x.iter().zip(y).map(|(p, q)| lerp_pose(p, q, f)).collect()
        };
        let cars = a
            .cars
            .iter()
            .map(|c| match b.cars.binary_search_by_key(&c.id, |d| d.id) {
                Ok(j) => CarPose {
                    id: c.id,
                    body: lerp_pose(&c.body, &b.cars[j].body, f),
                    trailers: if c.trailers.len() == b.cars[j].trailers.len() {
                        trailers(&c.trailers, &b.cars[j].trailers)
                    } else {
                        c.trailers.clone()
                    },
                },
                Err(_) => c.clone(),
            })
            .collect();
        Some(Snap {
            t,
            bus: lerp_pose(&a.bus, &b.bus, f),
            bus_trailers: if a.bus_trailers.len() == b.bus_trailers.len() {
                trailers(&a.bus_trailers, &b.bus_trailers)
            } else {
                a.bus_trailers.clone()
            },
            kmh: a.kmh + (b.kmh - a.kmh) * f,
            throttle: a.throttle + (b.throttle - a.throttle) * f,
            brake: a.brake + (b.brake - a.brake) * f,
            cars,
        })
    }
}

/// The shorter way round from heading `a` to `b` (degrees).
fn lerp_heading(a: f64, b: f64, f: f32) -> f64 {
    let d = (b - a + 540.0).rem_euclid(360.0) - 180.0;
    (a + d * f as f64).rem_euclid(360.0)
}

fn lerp_pose(a: &Pose, b: &Pose, f: f32) -> Pose {
    // (a jump - a bus put somewhere else - is not slid across)
    if (a.0 - b.0).length() > 50.0 {
        return if f < 0.5 { *a } else { *b };
    }
    (
        a.0.lerp(b.0, f as f64),
        lerp_heading(a.1, b.1, f),
        a.2 + (b.2 - a.2) * f,
        a.3 + (b.3 - a.3) * f,
    )
}

/// The recorder: the last 90 seconds, and a crash saved once its 10 seconds after are in.
#[derive(Default)]
pub(crate) struct Recorder {
    clock: f64,
    due: f64,
    snaps: VecDeque<Snap>,
    crashes: VecDeque<f64>,
    seen: Option<u32>,
    /// A crash whose clip is to be saved once the time after it is recorded.
    pending: Option<f64>,
}

impl Recorder {
    /// Time passes (the game running); true when a record is due.
    pub(crate) fn tick(&mut self, dt: f64) -> bool {
        if !(dt > 0.0) {
            return false;
        }
        self.clock += dt;
        if self.clock + 1e-9 < self.due {
            return false;
        }
        self.due = self.clock + 1.0 / RATE;
        true
    }

    pub(crate) fn clock(&self) -> f64 {
        self.clock
    }

    /// A record (`snap.t` is set here), and the oldest out.
    pub(crate) fn push(&mut self, mut snap: Snap) {
        snap.t = self.clock;
        if let Some(last) = self.snaps.back() {
            if (last.bus.0 - snap.bus.0).length() > 200.0 {
                // (the bus was put somewhere else: what was before is another drive)
                self.snaps.clear();
                self.crashes.clear();
            }
        }
        self.snaps.push_back(snap);
        while self.snaps.front().is_some_and(|s| s.t < self.clock - KEEP) {
            self.snaps.pop_front();
        }
        while self.crashes.front().is_some_and(|t| *t < self.clock - KEEP) {
            self.crashes.pop_front();
        }
    }

    /// The bus's blow count and the last blow's kJ: true for a new crash.
    pub(crate) fn blows(&mut self, crashes: u32, kj: f32) -> bool {
        let before = self.seen.replace(crashes);
        if !before.is_some_and(|b| crashes > b) || !(kj >= CRASH_KJ) {
            return false;
        }
        if self.crashes.back().is_none_or(|t| self.clock - t > 1.0) {
            self.crashes.push_back(self.clock);
        }
        if self.pending.is_none() {
            self.pending = Some(self.clock);
        }
        true
    }

    /// A clip of the crash to save, once its time after is recorded.
    pub(crate) fn take_due_crash(&mut self, map: &str) -> Option<Clip> {
        let at = self.pending?;
        if self.clock - at < AFTER {
            return None;
        }
        self.pending = None;
        Some(self.clip(map, at - BEFORE, at + AFTER))
    }

    /// The records from `from` to `to` on the clock.
    pub(crate) fn clip(&self, map: &str, from: f64, to: f64) -> Clip {
        Clip {
            map: map.to_string(),
            snaps: self
                .snaps
                .iter()
                .filter(|s| s.t >= from && s.t <= to)
                .cloned()
                .collect(),
            crashes: self
                .crashes
                .iter()
                .copied()
                .filter(|t| *t >= from && *t <= to)
                .collect(),
        }
    }

    /// The last minute.
    pub(crate) fn live(&self, map: &str) -> Clip {
        self.clip(map, self.clock - LIVE, self.clock)
    }

    /// A new bus or a new map: its own count of blows.
    pub(crate) fn new_bus(&mut self) {
        self.seen = None;
    }
}

// --- the file -----------------------------------------------------------------------------

const MAGIC: &[u8; 4] = b"OMRP";

fn put_pose(o: &mut Vec<u8>, p: &Pose) {
    for v in [p.0.x, p.0.y, p.0.z, p.1] {
        o.extend(v.to_le_bytes());
    }
    o.extend(p.2.to_le_bytes());
    o.extend(p.3.to_le_bytes());
}

/// The cars as they are relative to the bus, in f32 (a car 250 m off to the millimetre).
fn put_near(o: &mut Vec<u8>, p: &Pose, at: DVec3) {
    let d = p.0 - at;
    for v in [d.x as f32, d.y as f32, d.z as f32, p.1 as f32, p.2, p.3] {
        o.extend(v.to_le_bytes());
    }
}

pub(crate) fn encode(c: &Clip) -> Vec<u8> {
    let mut o = Vec::with_capacity(64 + c.snaps.len() * 600);
    o.extend(MAGIC);
    o.extend(1u32.to_le_bytes());
    let map = c.map.as_bytes();
    o.extend((map.len().min(u16::MAX as usize) as u16).to_le_bytes());
    o.extend(&map[..map.len().min(u16::MAX as usize)]);
    o.extend((c.crashes.len() as u32).to_le_bytes());
    for t in &c.crashes {
        o.extend(t.to_le_bytes());
    }
    o.extend((c.snaps.len() as u32).to_le_bytes());
    for s in &c.snaps {
        o.extend(s.t.to_le_bytes());
        put_pose(&mut o, &s.bus);
        o.push(s.bus_trailers.len().min(255) as u8);
        for p in s.bus_trailers.iter().take(255) {
            put_pose(&mut o, p);
        }
        for v in [s.kmh, s.throttle, s.brake] {
            o.extend(v.to_le_bytes());
        }
        o.extend((s.cars.len().min(u16::MAX as usize) as u16).to_le_bytes());
        for car in s.cars.iter().take(u16::MAX as usize) {
            o.extend(car.id.to_le_bytes());
            put_near(&mut o, &car.body, s.bus.0);
            o.push(car.trailers.len().min(255) as u8);
            for p in car.trailers.iter().take(255) {
                put_near(&mut o, p, s.bus.0);
            }
        }
    }
    o
}

struct Rd<'a>(&'a [u8], usize);

impl Rd<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let b = self.0.get(self.1..self.1 + N)?.try_into().ok()?;
        self.1 += N;
        Some(b)
    }
    fn f64(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes)
    }
    fn f32(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn pose(&mut self) -> Option<Pose> {
        Some((
            DVec3::new(self.f64()?, self.f64()?, self.f64()?),
            self.f64()?,
            self.f32()?,
            self.f32()?,
        ))
    }
    fn near(&mut self, at: DVec3) -> Option<Pose> {
        let d = DVec3::new(self.f32()? as f64, self.f32()? as f64, self.f32()? as f64);
        Some((at + d, self.f32()? as f64, self.f32()?, self.f32()?))
    }
    fn map(&mut self) -> Option<String> {
        if &self.take::<4>()? != MAGIC || self.u32()? != 1 {
            return None;
        }
        let n = self.u16()? as usize;
        let s = String::from_utf8_lossy(self.0.get(self.1..self.1 + n)?).into_owned();
        self.1 += n;
        Some(s)
    }
}

/// The map a saved replay is of, from its first bytes.
pub(crate) fn map_of(bytes: &[u8]) -> Option<String> {
    Rd(bytes, 0).map()
}

pub(crate) fn decode(bytes: &[u8]) -> Option<Clip> {
    let mut r = Rd(bytes, 0);
    let map = r.map()?;
    let crashes = (0..r.u32()?.min(10_000))
        .map(|_| r.f64())
        .collect::<Option<Vec<_>>>()?;
    let n = r.u32()? as usize;
    let mut snaps = Vec::with_capacity(n.min(10_000));
    for _ in 0..n {
        let t = r.f64()?;
        let bus = r.pose()?;
        let bus_trailers = (0..r.u8()?).map(|_| r.pose()).collect::<Option<Vec<_>>>()?;
        let (kmh, throttle, brake) = (r.f32()?, r.f32()?, r.f32()?);
        let mut cars = Vec::new();
        for _ in 0..r.u16()? {
            let id = r.u64()?;
            let body = r.near(bus.0)?;
            let trailers = (0..r.u8()?)
                .map(|_| r.near(bus.0))
                .collect::<Option<Vec<_>>>()?;
            cars.push(CarPose { id, body, trailers });
        }
        snaps.push(Snap {
            t,
            bus,
            bus_trailers,
            kmh,
            throttle,
            brake,
            cars,
        });
    }
    Some(Clip {
        map,
        snaps,
        crashes,
    })
}

/// Where the replays are saved.
pub(crate) fn folder(root: &Path) -> PathBuf {
    crate::startup::content_dir()
        .unwrap_or_else(|| root.to_path_buf())
        .join("Replays")
}

/// Saves a crash's clip, and keeps only the newest `FILES_KEPT` in the folder.
pub(crate) fn save(dir: &Path, clip: &Clip) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("crash_{secs}.omrp"));
    std::fs::write(&path, encode(clip))?;
    let mut files = saved(dir);
    while files.len() > FILES_KEPT {
        let old = files.remove(0);
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// The saved replays, oldest first.
pub(crate) fn saved(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("omrp"))
        })
        .map(|p| {
            (
                std::fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH),
                p,
            )
        })
        .collect();
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

// --- playing it ---------------------------------------------------------------------------

/// Where everything stood when the replay began, to be put back at its end.
struct Live {
    bus: Pose,
    bus_trailers: Vec<Pose>,
    cars: Vec<(u64, Pose, Vec<Pose>)>,
    /// The cars the traffic drew then (`ai_visuals`: in the camera's view at the time).
    seen: Vec<(u64, bool)>,
}

/// What can be played: the live minute, or a saved crash of this map.
enum Source {
    Live,
    File(PathBuf),
}

pub(crate) struct Viewer {
    clip: Clip,
    at: f64,
    playing: bool,
    speed: usize,
    sources: Vec<Source>,
    source: usize,
    live: Live,
    was_paused: bool,
    view_before: String,
    note: Option<(String, f32)>,
}

/// What the HUD draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReplayHud {
    pub at: f32,
    pub len: f32,
    pub playing: bool,
    pub speed: f32,
    pub kmh: f32,
    pub throttle: f32,
    pub brake: f32,
    /// Where on the bar the crashes are (0..1).
    pub crashes: Vec<f32>,
    pub source: usize,
    pub sources: usize,
    /// "Live" or the saved crash's name.
    pub title: String,
    pub note: Option<String>,
}

fn pose_of(v: &omsi_sim::VehicleInstance) -> Pose {
    (v.position, v.heading, v.pitch, v.bank)
}

fn trailer_pose(t: &omsi_sim::vehicle::TrailerPart) -> Pose {
    (t.position, t.heading, 0.0, 0.0)
}

fn put(v: &mut omsi_sim::VehicleInstance, p: &Pose, trailers: &[Pose]) {
    (v.position, v.heading, v.pitch, v.bank) = *p;
    for (t, q) in v.trailers.iter_mut().zip(trailers) {
        // (a coupled part's lean follows its coupling: only where it is and how it heads)
        (t.position, t.heading) = (q.0, q.1);
    }
}

impl crate::App {
    /// The recorder's step (once a frame, the game running).
    pub(crate) fn frame_replay_record(&mut self, dt: f32) {
        if !self.settings.replay || self.paused || self.session.replay_view.is_some() {
            return;
        }
        let Some(p) = self.player.as_ref() else {
            self.session.replay.new_bus();
            return;
        };
        let v = &p.vehicle;
        let crashed = self.session.replay.blows(v.crashes, v.last_impact / 1000.0);
        if self.session.replay.tick(dt as f64) {
            let at = v.position;
            let pedal = |names: [&str; 2]| names.iter().find_map(|n| v.var(n)).unwrap_or(0.0);
            let mut cars: Vec<(f64, CarPose)> = self
                .session
                .traffic
                .as_ref()
                .map(|t| {
                    t.sim
                        .cars
                        .iter()
                        .map(|c| ((c.vehicle.position - at).length(), c))
                        .filter(|(d, _)| *d < RADIUS)
                        .map(|(d, c)| {
                            (
                                d,
                                CarPose {
                                    id: c.id,
                                    body: pose_of(&c.vehicle),
                                    trailers: c.vehicle.trailers.iter().map(trailer_pose).collect(),
                                },
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            cars.sort_by(|a, b| a.0.total_cmp(&b.0));
            cars.truncate(MAX_CARS);
            let mut cars: Vec<CarPose> = cars.into_iter().map(|x| x.1).collect();
            cars.sort_by_key(|c| c.id);
            self.session.replay.push(Snap {
                t: 0.0,
                bus: pose_of(v),
                bus_trailers: v.trailers.iter().map(trailer_pose).collect(),
                kmh: v.physics.velocity_kmh().abs(),
                throttle: pedal(["Throttle", "throttle_pedal"]),
                brake: pedal(["Brake", "brake_pedal"]),
                cars,
            });
        }
        if crashed {
            log::info!(
                "replay: a crash at {:.1} s on the replay's clock",
                self.session.replay.clock()
            );
        }
        if self.settings.replay_save {
            if let Some(clip) = self.session.replay.take_due_crash(&self.args.map) {
                match save(&folder(&self.args.root), &clip) {
                    Ok(path) => {
                        log::info!("replay: the crash saved in {}", path.display());
                        self.service_msg = Some((
                            omsi_ui::tr("Crash replay saved (game menu: Replay)").into_owned(),
                            4.0,
                        ));
                    }
                    Err(e) => log::warn!("replay: the crash could not be saved ({e})"),
                }
            }
        }
    }

    pub(crate) fn replay_on(&self) -> bool {
        self.session.replay_view.is_some()
    }

    /// Into the replay: the last minute (and the saved crashes of this map behind Page Up).
    pub(crate) fn enter_replay(&mut self) {
        if self.replay_on() || self.player.is_none() {
            return;
        }
        if self.net.lan.is_some() {
            self.service_msg = Some((
                omsi_ui::tr("A LAN session cannot be paused").into_owned(),
                3.0,
            ));
            return;
        }
        let mut sources = Vec::new();
        let live = self.session.replay.live(&self.args.map);
        if live.snaps.len() >= 2 {
            sources.push(Source::Live);
        }
        let map = self.args.map.to_ascii_lowercase();
        for f in saved(&folder(&self.args.root)).into_iter().rev() {
            let head = std::fs::read(&f).ok();
            if head
                .as_deref()
                .and_then(map_of)
                .is_some_and(|m| m.to_ascii_lowercase() == map)
            {
                sources.push(Source::File(f));
            }
        }
        let Some(clip) = sources.first().and_then(|s| match s {
            Source::Live => Some(live.clone()),
            Source::File(f) => std::fs::read(f).ok().and_then(|b| decode(&b)),
        }) else {
            self.service_msg = Some((
                omsi_ui::tr("Nothing recorded yet: drive a little first").into_owned(),
                3.0,
            ));
            return;
        };
        let p = self.player.as_ref().expect("a bus");
        let live_state = Live {
            bus: pose_of(&p.vehicle),
            bus_trailers: p.vehicle.trailers.iter().map(trailer_pose).collect(),
            cars: self
                .session
                .traffic
                .as_ref()
                .map(|t| {
                    t.sim
                        .cars
                        .iter()
                        .map(|c| {
                            (
                                c.id,
                                pose_of(&c.vehicle),
                                c.vehicle.trailers.iter().map(trailer_pose).collect(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            seen: self
                .session
                .traffic
                .as_ref()
                .map(|t| {
                    t.sim
                        .cars
                        .iter()
                        .map(|c| (c.id, c.vehicle.ai_visuals))
                        .collect()
                })
                .unwrap_or_default(),
        };
        {
            let recorded: usize = clip.snaps.iter().map(|s| s.cars.len()).max().unwrap_or(0);
            let ids: std::collections::HashSet<u64> = clip
                .snaps
                .iter()
                .flat_map(|s| s.cars.iter().map(|c| c.id))
                .collect();
            let still = live_state
                .cars
                .iter()
                .filter(|c| ids.contains(&c.0))
                .count();
            log::info!(
                "replay: {:.1} s, {} records, up to {} cars in one, {} of the {} cars there now are in it",
                clip.len(),
                clip.snaps.len(),
                recorded,
                still,
                live_state.cars.len()
            );
        }
        // (a crash: start a few seconds before it)
        let at = clip
            .crashes
            .first()
            .map(|c| (c - clip.start() - 5.0).max(0.0))
            .unwrap_or(0.0);
        self.session.replay_view = Some(Viewer {
            clip,
            at,
            playing: true,
            speed: 2,
            sources,
            source: 0,
            live: live_state,
            was_paused: self.paused,
            view_before: self.view.clone(),
            note: None,
        });
        self.paused = true;
        log::info!("replay: on");
    }

    /// Out of the replay: everything back where it stood.
    pub(crate) fn exit_replay(&mut self) {
        let Some(v) = self.session.replay_view.take() else {
            return;
        };
        if let Some(p) = self.player.as_mut() {
            put(&mut p.vehicle, &v.live.bus, &v.live.bus_trailers);
        }
        if let Some(t) = self.session.traffic.as_mut() {
            for c in t.sim.cars.iter_mut() {
                if let Some((_, pose, trailers)) = v.live.cars.iter().find(|x| x.0 == c.id) {
                    put(&mut c.vehicle, pose, trailers);
                }
                if let Some((_, seen)) = v.live.seen.iter().find(|x| x.0 == c.id) {
                    c.vehicle.ai_visuals = *seen;
                }
            }
        }
        self.paused = v.was_paused;
        if self.view != v.view_before {
            let _ = crate::plugin_io::world::set_view(self, &v.view_before);
        }
        log::info!("replay: off");
    }

    fn replay_load(&mut self, step: isize) {
        let Some(v) = self.session.replay_view.as_mut() else {
            return;
        };
        let n = v.sources.len() as isize;
        if n < 2 {
            v.note = Some((
                omsi_ui::tr("No saved crash replays on this map").into_owned(),
                2.5,
            ));
            return;
        }
        let k = (v.source as isize + step).rem_euclid(n) as usize;
        let clip = match &v.sources[k] {
            Source::Live => Some(self.session.replay.live(&self.args.map)),
            Source::File(f) => std::fs::read(f).ok().and_then(|b| decode(&b)),
        };
        match clip.filter(|c| c.snaps.len() >= 2) {
            Some(c) => {
                v.at = c
                    .crashes
                    .first()
                    .map(|x| (x - c.start() - 5.0).max(0.0))
                    .unwrap_or(0.0);
                v.clip = c;
                v.source = k;
                v.playing = true;
            }
            None => {
                v.note = Some((
                    omsi_ui::tr("This replay could not be read").into_owned(),
                    2.5,
                ))
            }
        }
    }

    /// The replay's step (every frame, `raw_dt` the real time).
    pub(crate) fn frame_replay(&mut self, raw_dt: f32) {
        let Some(v) = self.session.replay_view.as_mut() else {
            return;
        };
        let dt = raw_dt.clamp(0.0, 0.25) as f64;
        if let Some(n) = v.note.as_mut() {
            n.1 -= dt as f32;
            if n.1 <= 0.0 {
                v.note = None;
            }
        }
        if v.playing {
            v.at += dt * SPEEDS[v.speed];
            if v.at >= v.clip.len() {
                v.at = v.clip.len();
                v.playing = false;
            }
        }
        let Some(s) = v.clip.sample(v.at) else {
            return;
        };
        if let Some(p) = self.player.as_mut() {
            put(&mut p.vehicle, &s.bus, &s.bus_trailers);
        }
        if let Some(t) = self.session.traffic.as_mut() {
            // (drawn where they are put: not between the traffic's last two steps)
            t.sim.frame_alpha = 1.0;
            for c in t.sim.cars.iter_mut() {
                match s.cars.binary_search_by_key(&c.id, |d| d.id) {
                    Ok(j) => {
                        put(&mut c.vehicle, &s.cars[j].body, &s.cars[j].trailers);
                        // (the traffic only draws what its camera saw when it last stepped -
                        // the one of the live game, not the replay's: every car of the
                        // replay is drawn)
                        c.vehicle.ai_visuals = true;
                    }
                    // (not there then: out of sight, under the world, till the replay ends)
                    Err(_) => {
                        if let Some((_, pose, trailers)) = v.live.cars.iter().find(|x| x.0 == c.id)
                        {
                            let down = |p: &Pose| (p.0 - DVec3::Z * 2000.0, p.1, p.2, p.3);
                            let tr: Vec<Pose> = trailers.iter().map(down).collect();
                            put(&mut c.vehicle, &down(pose), &tr);
                        }
                        c.vehicle.ai_visuals = false;
                    }
                }
            }
        }
    }

    /// A key while the replay plays: all of them are its own. Ctrl+Shift+R starts it.
    pub(crate) fn replay_key(&mut self, code: winit::keyboard::KeyCode, pressed: bool) -> bool {
        use winit::keyboard::KeyCode as K;
        if !self.replay_on() {
            let held = |a: K, b: K| self.input.keys.contains(&a) || self.input.keys.contains(&b);
            if pressed
                && code == K::KeyR
                && held(K::ControlLeft, K::ControlRight)
                && held(K::ShiftLeft, K::ShiftRight)
                && self.menus.game_menu.is_none()
            {
                self.enter_replay();
                return true;
            }
            return false;
        }
        // (the held keys kept as the game keeps them: a Ctrl let go during the replay was
        // still held after it)
        if pressed {
            self.input.keys.insert(code);
        } else {
            self.input.keys.remove(&code);
            return true;
        }
        match code {
            K::Escape => self.exit_replay(),
            K::KeyR
                if self.input.keys.contains(&K::ControlLeft)
                    || self.input.keys.contains(&K::ControlRight) =>
            {
                self.exit_replay()
            }
            K::PageUp => self.replay_load(1),
            K::PageDown => self.replay_load(-1),
            K::Digit1 => {
                let _ = crate::plugin_io::world::set_view(self, "driver");
            }
            K::Digit2 => {
                let _ = crate::plugin_io::world::set_view(self, "outside");
            }
            K::Digit3 => {
                let _ = crate::plugin_io::world::set_view(self, "free");
            }
            _ => {
                let Some(v) = self.session.replay_view.as_mut() else {
                    return true;
                };
                match code {
                    K::Space => {
                        if !v.playing && v.at >= v.clip.len() {
                            v.at = 0.0;
                        }
                        v.playing = !v.playing;
                    }
                    K::ArrowLeft => v.at = (v.at - 5.0).max(0.0),
                    K::ArrowRight => v.at = (v.at + 5.0).min(v.clip.len()),
                    K::ArrowUp => v.speed = (v.speed + 1).min(SPEEDS.len() - 1),
                    K::ArrowDown => v.speed = v.speed.saturating_sub(1),
                    K::Home => v.at = 0.0,
                    K::End => v.at = v.clip.len(),
                    _ => {}
                }
            }
        }
        true
    }

    pub(crate) fn replay_hud(&self) -> Option<ReplayHud> {
        let v = self.session.replay_view.as_ref()?;
        let s = v.clip.sample(v.at)?;
        let len = v.clip.len().max(1e-3);
        Some(ReplayHud {
            at: v.at as f32,
            len: len as f32,
            playing: v.playing,
            speed: SPEEDS[v.speed] as f32,
            kmh: s.kmh,
            throttle: s.throttle,
            brake: s.brake,
            crashes: v
                .clip
                .crashes
                .iter()
                .map(|c| ((c - v.clip.start()) / len) as f32)
                .collect(),
            source: v.source,
            sources: v.sources.len(),
            title: match &v.sources[v.source] {
                Source::Live => omsi_ui::tr("The last minute").into_owned(),
                Source::File(f) => {
                    let secs = f
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .and_then(|s| s.strip_prefix("crash_"))
                        .and_then(|s| s.parse::<i64>().ok());
                    match secs {
                        Some(s) => {
                            omsi_ui::i18n::tr_fill("Crash of {when}", &[("{when}", &when(s))])
                        }
                        None => omsi_ui::tr("Saved crash").into_owned(),
                    }
                }
            },
            note: v.note.as_ref().map(|n| n.0.clone()),
        })
    }
}

/// A file's time as the player reads it: month-day hour:minute, in UTC+9 when nothing says
/// otherwise (the files are named by the UTC second).
fn when(secs: i64) -> String {
    let local = secs + local_offset();
    let days = local.div_euclid(86_400);
    let (h, m) = (local.rem_euclid(86_400) / 3600, local.rem_euclid(3600) / 60);
    // (the civil date of a day number: Howard Hinnant's)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{mo:02}-{d:02} {h:02}:{m:02}")
}

fn local_offset() -> i64 {
    std::env::var("OPENOMSI_UTC_OFFSET_H")
        .ok()
        .and_then(|h| h.parse::<i64>().ok())
        .map_or(9 * 3600, |h| h * 3600)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(x: f64, heading: f64, cars: &[(u64, f64)]) -> Snap {
        Snap {
            t: 0.0,
            bus: (DVec3::new(x, 0.0, 1.0), heading, 0.0, 0.0),
            bus_trailers: Vec::new(),
            kmh: x as f32,
            throttle: 0.5,
            brake: 0.0,
            cars: cars
                .iter()
                .map(|&(id, cx)| CarPose {
                    id,
                    body: (DVec3::new(cx, 5.0, 0.0), 90.0, 0.0, 0.0),
                    trailers: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn twenty_records_a_second_and_ninety_seconds_kept() {
        let mut r = Recorder::default();
        let mut n = 0;
        for k in 0..(120 * 60) {
            if r.tick(1.0 / 60.0) {
                r.push(snap(k as f64 * 0.01, 0.0, &[]));
                n += 1;
            }
        }
        assert!((n as f64 - 120.0 * 20.0).abs() < 3.0, "{n}");
        let live = r.live("maps/x/global.cfg");
        assert!((live.len() - 60.0).abs() < 0.1, "{}", live.len());
        assert!(r.snaps.len() <= (KEEP * RATE) as usize + 2);
    }

    #[test]
    fn played_between_two_records_and_round_the_short_way() {
        let c = Clip {
            map: String::new(),
            snaps: vec![
                Snap {
                    t: 10.0,
                    ..snap(0.0, 350.0, &[(7, 0.0), (9, 3.0)])
                },
                Snap {
                    t: 11.0,
                    ..snap(10.0, 10.0, &[(7, 4.0)])
                },
            ],
            crashes: Vec::new(),
        };
        let s = c.sample(0.5).unwrap();
        assert!((s.bus.0.x - 5.0).abs() < 1e-9);
        assert!(
            s.bus.1.abs() < 1e-6 || (s.bus.1 - 360.0).abs() < 1e-6,
            "{}",
            s.bus.1
        );
        assert!((s.cars[0].body.0.x - 2.0).abs() < 1e-6);
        // the car gone in the next record stands where it was
        assert_eq!(s.cars[1].body.0.x, 3.0);
        // past the end: the last record
        assert_eq!(c.sample(5.0).unwrap().bus.0.x, 10.0);
    }

    #[test]
    fn a_crash_is_saved_with_the_thirty_seconds_before_and_ten_after() {
        let mut r = Recorder::default();
        r.blows(0, 0.0);
        let mut saved = None;
        for k in 0..(80 * 60) {
            if r.tick(1.0 / 60.0) {
                r.push(snap(k as f64 * 0.001, 0.0, &[]));
            }
            if k == 50 * 60 {
                assert!(r.blows(1, 30.0));
                // (a touch is no crash)
                assert!(!r.blows(2, 1.0));
            }
            if let Some(c) = r.take_due_crash("m") {
                assert!(saved.is_none(), "saved once");
                saved = Some(c);
            }
        }
        let c = saved.expect("saved");
        assert!((c.len() - 40.0).abs() < 0.2, "{}", c.len());
        assert_eq!(c.crashes.len(), 1);
        assert!((c.crashes[0] - c.start() - 30.0).abs() < 0.2);
    }

    #[test]
    fn a_saved_replay_reads_back_as_it_was_to_the_millimetre() {
        let c = Clip {
            map: "maps/Seoul/global.cfg".into(),
            snaps: vec![
                Snap {
                    t: 1.0,
                    bus_trailers: vec![(DVec3::new(-3.0, 1.0, 1.0), 12.0, 0.1, 0.2)],
                    ..snap(1234.5, 45.0, &[(3, 1300.25), (11, 1100.0)])
                },
                Snap {
                    t: 1.05,
                    ..snap(1235.0, 46.0, &[(3, 1301.0)])
                },
            ],
            crashes: vec![1.02],
        };
        let bytes = encode(&c);
        assert_eq!(map_of(&bytes).as_deref(), Some("maps/Seoul/global.cfg"));
        let back = decode(&bytes).unwrap();
        assert_eq!(back.crashes, c.crashes);
        assert_eq!(back.snaps.len(), 2);
        assert_eq!(back.snaps[0].bus, c.snaps[0].bus);
        assert_eq!(back.snaps[0].bus_trailers, c.snaps[0].bus_trailers);
        for (a, b) in back.snaps[0].cars.iter().zip(&c.snaps[0].cars) {
            assert_eq!(a.id, b.id);
            assert!((a.body.0 - b.body.0).length() < 1e-3);
        }
        assert!(decode(&bytes[..bytes.len() - 3]).is_none());
        assert!(decode(b"nope").is_none());
    }

    #[test]
    fn only_the_newest_twenty_are_kept() {
        let dir = std::env::temp_dir().join(format!("omrp_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for k in 0..25 {
            std::fs::write(dir.join(format!("crash_{k}.omrp")), b"x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let c = Clip {
            map: "m".into(),
            snaps: vec![snap(0.0, 0.0, &[])],
            crashes: vec![],
        };
        save(&dir, &c).unwrap();
        assert_eq!(saved(&dir).len(), FILES_KEPT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_files_time_reads_as_a_date() {
        // 2026-12-24 13:56:00 UTC is 22:56 in Seoul
        if std::env::var_os("OPENOMSI_UTC_OFFSET_H").is_none() {
            assert_eq!(when(1_798_120_560), "12-24 22:56");
        }
    }
}
