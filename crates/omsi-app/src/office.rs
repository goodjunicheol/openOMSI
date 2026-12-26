//! The driver job's building (`--job-office`, from the launcher's Driver job page): the drive
//! starts on foot in the bus company's room. At the counter (G) the driver takes one of the
//! day's shifts, walks out to the bus standing in front and drives it; back at the counter
//! the shift is signed off. The rules and the files are `omsi_job`'s.
//!
//! The building stands where the company's place is on the map, turned to the nearest road
//! and clear of it, the bus between the two. It is put down once the ground there is loaded.

use crate::humans::AvatarCmd;
use glam::{DVec2, DVec3};
use omsi_job::{Attendance, Record, Run, Shift};
use omsi_scene::plugin_meshes::{Light, Mesh, MeshKey, Picture};
use omsi_sim::traffic::LaneKind;
use std::path::{Path, PathBuf};

mod building;
use building::Building;

/// The dispatcher's figure (the player's is 0, other players' count from a million).
const DISPATCHER_KEY: u32 = 900_001;
/// How far (m) the building's middle keeps from the middle of the road's nearest lane, and
/// the bus from the building's middle.
const FROM_ROAD: f64 = 11.0;
const BUS_AT: f64 = 7.6;
/// A road further off than this is none of the building's.
const ROAD_REACH: f64 = 120.0;
/// How long (s) the ground is waited for.
const PATIENCE: f32 = 60.0;
/// A shift taken: the clock is put this long (s) before its first departure.
const LEAD: f64 = 720.0;

pub(crate) struct Office {
    dir: PathBuf,
    pub company: String,
    pub bus: DVec2,
    base: DVec2,
    pub day: Attendance,
    building: Option<Building>,
    waited: f32,
    /// The shift taken, and whether it is signed off.
    pub taken: Option<Shift>,
    pub signed_off: bool,
    hinted: bool,
    meshes: Vec<(MeshKey, Option<Mesh>)>,
    meshes_new: bool,
    pictures_new: bool,
}

/// The company's place and the day's offers, when the launcher sent the driver there.
fn day(dir: &Path) -> Option<(String, DVec2, Attendance)> {
    let jobs = omsi_job::load(dir).ok()?;
    let day = jobs.attendance.clone()?;
    let c = jobs.company(&day.offers.first()?.company)?;
    let [x, y] = c.base?;
    Some((c.name.clone(), DVec2::new(x, y), day))
}

/// Before the map is read: the drive starts at the company's place.
pub(crate) fn start_there(args: &mut crate::Args) {
    if !args.job_office || args.spawn.is_some() {
        return;
    }
    if let Some((_, at, _)) = omsi_cfg::folders::user_dir().and_then(|d| day(&d)) {
        args.spawn = Some(format!("{:.2},{:.2},0", at.x, at.y));
    }
}

/// `18:05` of seconds since midnight.
pub(crate) fn clock_text(t: f64) -> String {
    let t = t.rem_euclid(86_400.0) as u32;
    format!("{:02}:{:02}", t / 3600, t / 60 % 60)
}

/// A shift in one line: its line, when it begins and ends, how many trips.
pub(crate) fn offer_text(s: &Shift) -> String {
    let (Some(a), Some(b)) = (s.trips.first(), s.trips.last()) else {
        return s.line.clone();
    };
    format!(
        "{}   {} - {}   {}",
        s.line,
        clock_text(a.dep),
        clock_text(b.arr),
        omsi_ui::i18n::tr_fill("{n} trips", &[("{n}", &s.trips.len().to_string())])
    )
}

/// Where the building's middle goes for the place `base` beside a road whose nearest lane is
/// at `road` with this heading (degrees), and which way its door looks: at the road, and far
/// enough from it for a bus between the two.
fn beside_road(base: DVec2, road: DVec2, lane: f64) -> (DVec2, f64) {
    let (s, c) = lane.to_radians().sin_cos();
    let right = DVec2::new(c, -s);
    let off = (base - road).dot(right);
    // (picked in the middle of the lane: to its right)
    let side = if off < -0.5 { -1.0 } else { 1.0 };
    let along = DVec2::new(s, c) * (base - road).dot(DVec2::new(s, c));
    let center = road + along + right * side * off.abs().max(FROM_ROAD);
    let door = right * -side;
    (center, door.x.atan2(door.y).to_degrees())
}

impl Office {
    pub(crate) fn from_args(args: &crate::Args) -> Option<Office> {
        if !args.job_office {
            return None;
        }
        let dir = omsi_cfg::folders::user_dir()?;
        let Some((company, base, day)) = day(&dir) else {
            log::warn!("driver job: no company building to go to");
            return None;
        };
        log::info!(
            "driver job: to the building of '{company}' at ({:.0}, {:.0}), {} shifts to choose from",
            base.x,
            base.y,
            day.offers.len()
        );
        Some(Office {
            dir,
            company,
            bus: base,
            base,
            day,
            building: None,
            waited: 0.0,
            taken: None,
            signed_off: false,
            hinted: false,
            meshes: Vec::new(),
            meshes_new: false,
            pictures_new: false,
        })
    }

    pub(crate) fn building(&self) -> Option<&Building> {
        self.building.as_ref()
    }

    fn rows(&self) -> Vec<(String, bool)> {
        self.day
            .offers
            .iter()
            .map(|s| {
                let on = self.taken.as_ref().is_some_and(|t| t.id == s.id);
                (offer_text(s), on)
            })
            .collect()
    }

    /// The meshes changed since last asked, or all of them (a new scene).
    pub(crate) fn mesh_changes(&mut self, all: bool) -> Vec<(MeshKey, Option<Mesh>)> {
        if std::mem::take(&mut self.meshes_new) || all {
            self.meshes.clone()
        } else {
            Vec::new()
        }
    }

    pub(crate) fn picture_changes(&mut self, all: bool) -> Vec<(MeshKey, Option<Picture>)> {
        if self.building.is_none() || !(std::mem::take(&mut self.pictures_new) || all) {
            return Vec::new();
        }
        vec![
            building::sign(&self.company),
            building::board(&self.company, &self.day.date, &self.rows()),
        ]
    }

    pub(crate) fn lights(&self) -> Vec<Light> {
        self.building
            .as_ref()
            .map(|b| b.lights())
            .unwrap_or_default()
    }
}

impl crate::App {
    fn office_notice(&mut self, text: String) {
        crate::ui::push_notice(
            &mut self.menus.notices,
            crate::ui::Notice {
                kind: crate::ui::NoticeKind::Info,
                text,
                left: 10.0,
                total: 10.0,
            },
        );
    }

    /// The building's step (once a frame).
    pub(crate) fn frame_office(&mut self, dt: f32) {
        let Some(o) = self.session.office.as_mut() else {
            return;
        };
        if o.building.is_none() {
            if o.waited < PATIENCE {
                o.waited += dt.min(0.1);
                self.put_office();
            }
            return;
        }
        self.show_dispatcher();
        let near = self.at_counter();
        let Some(o) = self.session.office.as_mut() else {
            return;
        };
        if near && !o.hinted {
            self.service_msg = Some((omsi_ui::tr("G: talk to the dispatcher").into_owned(), 4.0));
        }
        o.hinted = near;
    }

    /// The building and the bus put down and the driver in the room, once the ground is there.
    fn put_office(&mut self) {
        let (Some(o), Some(w)) = (self.session.office.as_ref(), self.world.clone()) else {
            return;
        };
        if self.player.is_none() {
            return;
        }
        let base = o.base;
        let given_up = o.waited >= PATIENCE;
        let built = w.walk_height(base.x, base.y).and_then(|z| {
            let p = DVec3::new(base.x, base.y, z);
            let road = [
                self.session.traffic.as_ref().map(|t| &t.net),
                self.menus.navigator.as_ref().and_then(|n| n.map_net()),
            ]
            .into_iter()
            .flatten()
            .find_map(|net| {
                let (l, s, d) = net.nearest_lane(p, LaneKind::Street)?;
                (d <= ROAD_REACH).then(|| net.lanes[l].at(s))
            });
            // (the roads come a moment after the ground: the last look goes without one)
            if road.is_none() && !given_up {
                return None;
            }
            let (center, door, lane) = match road {
                Some((at, lane)) => {
                    let (c, h) = beside_road(base, at.truncate(), lane as f64);
                    (c, h, lane as f64)
                }
                None => (base, 0.0, 90.0),
            };
            Building::put(center, door, |x, y| w.walk_height(x, y)).map(|b| (b, lane))
        });
        let Some((b, lane)) = built else {
            if given_up {
                log::warn!("driver job: no ground for the building at {base}");
                self.office_notice(
                    omsi_ui::tr(
                        "The company building could not be put here. Choose another place for it.",
                    )
                    .into_owned(),
                );
                self.open_dispatch();
            }
            return;
        };
        let bus = b.world(DVec2::new(0.0, BUS_AT));
        let start = b.world(building::ENTRANCE);
        let look = b.world(building::DISPATCHER) - start;
        let floor = b.floor;
        log::info!(
            "driver job: building at ({:.1}, {:.1}, {floor:.2}) heading {:.0}, the bus at ({:.1}, {:.1})",
            b.center.x,
            b.center.y,
            b.heading,
            bus.x,
            bus.y
        );
        if let Some(o) = self.session.office.as_mut() {
            o.meshes = b.meshes();
            (o.meshes_new, o.pictures_new) = (true, true);
            o.bus = bus;
            o.building = Some(b);
        }
        crate::admin::teleport(self, bus.extend(0.0), lane);
        self.start_on_foot(start.extend(floor), look.x.atan2(look.y).to_degrees());
        self.service_msg = Some((
            omsi_ui::tr(
                "You are in the company building. W A S D walk, G at the counter takes a shift",
            )
            .into_owned(),
            10.0,
        ));
    }

    /// The dispatcher stands behind the counter.
    fn show_dispatcher(&mut self) {
        let (Some(o), Some(h), Some(w)) = (
            self.session.office.as_ref(),
            self.session.humans.as_mut(),
            self.world.as_ref(),
        ) else {
            return;
        };
        let Some(b) = o.building() else { return };
        let at = b.world(building::DISPATCHER);
        let near = self
            .camera
            .as_ref()
            .is_some_and(|c| (c.position.truncate() - at).length() < 80.0);
        if !near {
            h.avatar_remove(DISPATCHER_KEY);
            return;
        }
        let kind = o
            .company
            .bytes()
            .fold(7u64, |a, c| a * 31 % 9973 + c as u64);
        h.avatar(
            DISPATCHER_KEY,
            w,
            AvatarCmd {
                pos: at.extend(b.floor),
                heading: b.heading,
                vel: DVec2::ZERO,
                lift: 0.0,
                seat: None,
                floor: Some(b.floor),
                aboard: None,
            },
            kind,
        );
        h.avatar_show(DISPATCHER_KEY, true);
    }

    /// Whether the driver stands at the counter.
    pub(crate) fn at_counter(&self) -> bool {
        let Some(f) = self.session.on_foot.as_ref() else {
            return false;
        };
        f.inside.is_none()
            && f.seat.is_none()
            && self
                .session
                .office
                .as_ref()
                .and_then(|o| o.building())
                .is_some_and(|b| b.at_counter(f.pos))
    }

    pub(crate) fn open_dispatch(&mut self) {
        self.menus.game_panels.dispatch = self.session.office.is_some();
    }

    /// Offer `k` taken at the counter: in the log, on the clock and as the bus's duty.
    pub(crate) fn take_shift(&mut self, k: usize) {
        let Some(o) = self.session.office.as_mut() else {
            return;
        };
        let (Some(s), None) = (o.day.offers.get(k).cloned(), o.taken.as_ref()) else {
            return;
        };
        let r = Record::at_counter(&s, "taken", omsi_job::now_secs());
        if let Err(e) = omsi_job::append(&o.dir, &r) {
            log::error!("driver job: the shift could not be written: {e}");
            self.service_msg = Some((format!("{e}"), 6.0));
            return;
        }
        o.taken = Some(s.clone());
        o.pictures_new = true;
        let run = Run::of(&o.dir, s.clone());
        let career = &mut self.session.career;
        career.job = Some(run.counting_from(career.job_counts()));
        let dep = s.trips[0].dep;
        // (not a long wait in the room, nor a shift that has left already)
        let early = dep - LEAD - self.clock.time;
        if early > 180.0 || early < 120.0 - LEAD {
            self.shift_clock(early);
        }
        let trip = crate::duty_book::timetable(self).and_then(|sch| {
            let gap = |i: &usize| {
                sch.tour_trip_stops(&s.line, &s.tour, *i)
                    .first()
                    .map_or(f64::MAX, |x| (x.3 - dep).abs())
            };
            (0..sch.tour_trip_count(&s.line, &s.tour)).min_by(|a, b| gap(a).total_cmp(&gap(b)))
        });
        crate::game_lists::start_duty_at(self, &s.line, &s.tour, trip.unwrap_or(0), 0);
        log::info!("driver job: shift {} taken: {}", s.id, offer_text(&s));
        self.office_notice(omsi_ui::i18n::tr_fill(
            "Your bus stands in front of the building. First departure {time}, {stop}",
            &[("{time}", &clock_text(dep)), ("{stop}", &s.trips[0].from)],
        ));
    }

    /// The shift signed off at the counter, all its trips driven.
    pub(crate) fn sign_off(&mut self) {
        let done = self
            .session
            .career
            .job
            .as_ref()
            .is_some_and(|j| j.progress().0 == j.progress().1);
        let Some(o) = self.session.office.as_mut() else {
            return;
        };
        let (Some(s), true, false) = (o.taken.as_ref(), done, o.signed_off) else {
            return;
        };
        let r = Record::at_counter(s, "signed_off", omsi_job::now_secs());
        match omsi_job::append(&o.dir, &r) {
            Ok(()) => o.signed_off = true,
            Err(e) => {
                log::error!("driver job: signing off could not be written: {e}");
                self.service_msg = Some((format!("{e}"), 6.0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_building_keeps_clear_of_the_road_and_looks_at_it() {
        // a road going north along x = 0; the place 4 m to its right, then its left
        for (x, door) in [(4.0, -90.0), (-4.0, 90.0), (30.0, -90.0)] {
            let (c, h) = beside_road(DVec2::new(x, 50.0), DVec2::new(0.0, 48.0), 0.0);
            assert!(
                (c.x - f64::max(x.abs(), FROM_ROAD) * x.signum()).abs() < 1e-9,
                "{c}"
            );
            assert!((c.y - 50.0).abs() < 1e-9);
            assert!((h - door).abs() < 1e-9, "{h}");
            // the bus between them, off the lane's middle by at least a bus's half and more
            let b = Building::put(c, h, |_, _| Some(0.0)).unwrap();
            let bus = b.world(DVec2::new(0.0, BUS_AT));
            assert!(
                bus.x.abs() >= FROM_ROAD - BUS_AT - 1e-9 && bus.x * x > 0.0,
                "{bus}"
            );
        }
        assert!(
            BUS_AT - 1.3 > building::HALF_D + 1.0,
            "room to walk round the bus"
        );
    }

    #[test]
    fn a_shift_reads_as_one_line() {
        let s: Shift = serde_json::from_value(serde_json::json!({
            "line": "136", "trips": [
                { "dep": 31860.0, "arr": 33000.0 }, { "dep": 33300.0, "arr": 36000.0 }]
        }))
        .unwrap();
        assert!(offer_text(&s).starts_with("136   08:51 - 10:00   2"));
        assert_eq!(clock_text(-60.0), "23:59");
    }
}
