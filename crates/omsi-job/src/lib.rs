//! The driver job mode: the player makes bus companies, each with its own lines, joins one
//! and drives its shifts for pay. The ordinary Drive page knows nothing of it: only a game
//! started with `--job <shift>` counts for a shift.
//!
//! Two files in the settings folder: `job.json` (the companies, the employment and the shift
//! under way), written by the launcher alone, and `job-log.jsonl` (a line for each trip
//! driven), which the game adds to. So neither ever writes over the other's.
//!
//! A company with a place on the map (`Company::base`) can be gone to on foot: the launcher
//! then only writes down the day's offers (`Attendance`), the driver takes one of them at the
//! counter in the building, and signs off there. Both are lines of the log (`taken`,
//! `signed_off`) that the launcher carries out when it next looks (`Jobs::settle`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub mod run;
pub use run::{Counts, Run};

const DAY: f64 = 86_400.0;
/// The wait before a trip that is paid, at most (s).
const PAID_WAIT: f64 = 1_800.0;
/// Penalty points at which a company lets a driver go.
pub const PENALTY_LIMIT: i32 = 20;
/// Penalty points for a shift left before its last trip.
const LEFT_EARLY: i32 = 3;

pub fn state_path(dir: &Path) -> PathBuf {
    dir.join("job.json")
}

pub fn log_path(dir: &Path) -> PathBuf {
    dir.join("job-log.jsonl")
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Company {
    pub id: String,
    pub name: String,
    /// The map it runs on (`maps/x/global.cfg`) and its lines there.
    pub map: String,
    pub lines: Vec<String>,
    /// Pay for an hour, and for each trip on top.
    pub wage: u32,
    pub trip_pay: u32,
    /// The career points it asks of an applicant.
    pub need: u32,
    /// The company's bus and its livery (empty: the one picked on the Drive page).
    pub bus: String,
    pub paint: String,
    /// Where its building stands (world metres); none: its shifts are taken in the launcher.
    pub base: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Employment {
    pub company: String,
    pub since: u64,
}

/// An employment that is over.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    pub company: String,
    pub name: String,
    pub since: u64,
    pub until: u64,
    pub dismissed: bool,
}

/// A trip of a shift: its times are the timetable's (s after the service day's midnight).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShiftTrip {
    /// Its place in the tour, from 1.
    pub index: usize,
    pub from: String,
    pub to: String,
    pub dep: f64,
    pub arr: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shift {
    pub id: String,
    pub company: String,
    pub map: String,
    pub line: String,
    pub tour: String,
    pub date: String,
    pub trips: Vec<ShiftTrip>,
    /// The pay agreed as the shift began: a company edited later changes nothing.
    pub wage: u32,
    pub trip_pay: u32,
}

/// The day's shifts to choose from at the company's counter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attendance {
    pub date: String,
    pub offers: Vec<Shift>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Jobs {
    pub companies: Vec<Company>,
    pub employed: Option<Employment>,
    pub shift: Option<Shift>,
    pub attendance: Option<Attendance>,
    pub past: Vec<Past>,
    /// The next working day of each company (`YYYY-MM-DD`).
    pub days: BTreeMap<String, String>,
}

/// One line of the log: a trip driven, or what else became of a shift (`how`: `left` early,
/// `taken` and `signed_off` at the company's counter).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub time: u64,
    pub shift: String,
    pub company: String,
    pub date: String,
    pub line: String,
    pub tour: String,
    pub to: String,
    pub dep: f64,
    pub how: String,
    pub stops: i32,
    pub early: i32,
    pub late: i32,
    pub crashes: i32,
    pub hurt: i32,
    /// Per cent.
    pub score: i32,
    pub pay: i64,
    pub points: i32,
    pub penalty: i32,
}

impl Record {
    pub fn is_trip(&self) -> bool {
        matches!(self.how.as_str(), "arrived" | "skipped" | "given_up")
    }

    /// What the counter in the building writes: `how` is `taken` or `signed_off`.
    pub fn at_counter(s: &Shift, how: &str, now: u64) -> Record {
        Record {
            time: now,
            shift: s.id.clone(),
            company: s.company.clone(),
            date: s.date.clone(),
            line: s.line.clone(),
            tour: s.tour.clone(),
            how: how.into(),
            ..Default::default()
        }
    }
}

/// The ranks: trips driven for the company, the share of its wage, the shifts to choose from.
pub const RANKS: [(&str, usize, f64, usize); 4] = [
    ("Trainee", 0, 0.9, 2),
    ("Regular driver", 15, 1.0, 3),
    ("Senior driver", 50, 1.1, 4),
    ("Master driver", 120, 1.25, 6),
];

pub fn rank_of(trips: usize) -> usize {
    RANKS.iter().rposition(|r| trips >= r.1).unwrap_or(0)
}

/// Where the driver stands, from the log.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Standing {
    /// All that was ever earned, and the career points.
    pub earned: i64,
    pub points: i32,
    /// With the company worked for now.
    pub trips: usize,
    pub company_pay: i64,
    pub penalty: i32,
    pub penalty_limit: i32,
    pub rank: usize,
    pub rank_name: String,
    pub next_rank_trips: Option<usize>,
    pub offers: usize,
    pub score: Option<i32>,
}

impl Standing {
    pub fn of(jobs: &Jobs, log: &[Record]) -> Standing {
        let mut s = Standing {
            penalty_limit: PENALTY_LIMIT,
            ..Default::default()
        };
        let mut scores = 0i64;
        for r in log {
            s.earned += r.pay;
            s.points += r.points;
            let here = jobs
                .employed
                .as_ref()
                .is_some_and(|e| e.company == r.company && r.time >= e.since);
            if !here {
                continue;
            }
            s.company_pay += r.pay;
            s.penalty = (s.penalty + r.penalty).max(0);
            if r.how == "arrived" {
                s.trips += 1;
                scores += r.score as i64;
            }
        }
        s.points = s.points.max(0);
        if s.trips > 0 {
            s.score = Some((scores as f64 / s.trips as f64).round() as i32);
        }
        s.rank = rank_of(s.trips);
        s.rank_name = RANKS[s.rank].0.into();
        s.next_rank_trips = RANKS.get(s.rank + 1).map(|r| r.1 - s.trips);
        s.offers = RANKS[s.rank].3;
        s
    }
}

/// What became of a trip, as the game counted it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub how: String,
    /// Per cent.
    pub driving: f64,
    pub comfort: f64,
    pub counts: Counts,
}

/// Seconds of `from..to` between 22:00 and 6:00.
fn night_secs(from: f64, to: f64) -> f64 {
    (-1..3)
        .map(|d| {
            let start = d as f64 * DAY + 22.0 * 3600.0;
            (to.min(start + 8.0 * 3600.0) - from.max(start)).max(0.0)
        })
        .sum()
}

impl Shift {
    /// The shift's trip leaving at `dep` (a night duty may count its times a day apart).
    pub fn trip_at(&self, dep: f64) -> Option<usize> {
        self.trips.iter().position(|t| {
            let d = (t.dep - dep).rem_euclid(DAY);
            d < 1.0 || d > DAY - 1.0
        })
    }

    /// What trip `k` pays when it is driven to its end: the time from its departure to its
    /// arrival, the wait before it, half as much again at night, and the pay for the trip.
    pub fn pay(&self, k: usize) -> i64 {
        let Some(t) = self.trips.get(k) else { return 0 };
        let from = match k.checked_sub(1).and_then(|p| self.trips.get(p)) {
            Some(p) => p.arr.clamp(t.dep - PAID_WAIT, t.dep),
            None => t.dep,
        };
        let secs = (t.arr - from).max(0.0) + 0.5 * night_secs(from, t.arr);
        let pay = secs / 3600.0 * self.wage as f64 + self.trip_pay as f64;
        (pay / 10.0).round() as i64 * 10
    }

    /// The log's line for trip `k` and its outcome.
    pub fn record(&self, k: usize, o: &Outcome, now: u64) -> Record {
        let c = &o.counts;
        let arrived = o.how == "arrived";
        let on_time = if c.stops > 0 {
            100.0 * (1.0 - (c.early + c.late).min(c.stops) as f64 / c.stops as f64)
        } else {
            100.0
        };
        let score = if arrived {
            (0.4 * o.driving + 0.3 * o.comfort + 0.3 * on_time)
                .clamp(0.0, 100.0)
                .round() as i32
        } else {
            0
        };
        let clean = c.crashes == 0 && c.hurt == 0;
        let light = (c.crashes - c.heavy).max(0);
        let mut penalty = light + 5 * c.heavy + 10 * c.hurt;
        if !arrived {
            penalty += 3;
        } else if score < 40 {
            penalty += 1;
        } else if clean && score >= 85 {
            penalty -= 1;
        }
        Record {
            time: now,
            shift: self.id.clone(),
            company: self.company.clone(),
            date: self.date.clone(),
            line: self.line.clone(),
            tour: self.tour.clone(),
            to: self.trips.get(k).map(|t| t.to.clone()).unwrap_or_default(),
            dep: self.trips.get(k).map_or(0.0, |t| t.dep),
            how: o.how.clone(),
            stops: c.stops,
            early: c.early,
            late: c.late,
            crashes: c.crashes,
            hurt: c.hurt,
            score,
            pay: if arrived { self.pay(k) } else { 0 },
            points: match score {
                _ if !arrived => 0,
                85.. => 5,
                70.. => 3,
                50.. => 1,
                _ => 0,
            },
            penalty,
        }
    }

    /// Which of its trips the log has.
    pub fn driven(&self, log: &[Record]) -> Vec<bool> {
        let mut out = vec![false; self.trips.len()];
        for r in log.iter().filter(|r| r.shift == self.id && r.is_trip()) {
            if let Some(k) = self.trip_at(r.dep) {
                out[k] = true;
            }
        }
        out
    }
}

/// The day after `date` (`YYYY-MM-DD`; anything else is given back).
pub fn next_day(date: &str) -> String {
    let p: Vec<u32> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    let &[y, m, d] = p.as_slice() else {
        return date.to_string();
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let len = match m {
        2 => 28 + leap as u32,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let (y, m, d) = if d < len {
        (y, m, d + 1)
    } else if m < 12 {
        (y, m + 1, 1)
    } else {
        (y + 1, 1, 1)
    };
    format!("{y:04}-{m:02}-{d:02}")
}

impl Jobs {
    pub fn company(&self, id: &str) -> Option<&Company> {
        self.companies.iter().find(|c| c.id == id)
    }

    /// A company made or changed; its id. An error is a sentence of the interface's tables.
    pub fn save_company(&mut self, mut c: Company, now: u64) -> Result<String, &'static str> {
        c.name = c.name.trim().to_string();
        if c.name.is_empty() {
            return Err("The company needs a name.");
        }
        if c.lines.is_empty() {
            return Err("Choose at least one line for the company.");
        }
        c.wage = c.wage.min(10_000_000);
        c.trip_pay = c.trip_pay.min(10_000_000);
        if let Some(old) = self.companies.iter_mut().find(|x| x.id == c.id) {
            let id = c.id.clone();
            c.map = old.map.clone();
            *old = c;
            return Ok(id);
        }
        let mut n = now;
        while self.companies.iter().any(|x| x.id == format!("{n:x}")) {
            n += 1;
        }
        c.id = format!("{n:x}");
        let id = c.id.clone();
        self.companies.push(c);
        Ok(id)
    }

    pub fn remove_company(&mut self, id: &str) -> Result<(), &'static str> {
        if self.employed.as_ref().is_some_and(|e| e.company == id) {
            return Err("Leave the company before you delete it.");
        }
        self.companies.retain(|c| c.id != id);
        self.days.remove(id);
        Ok(())
    }

    pub fn join(&mut self, id: &str, log: &[Record], now: u64) -> Result<(), &'static str> {
        if self.employed.is_some() {
            return Err("You already work for a company.");
        }
        let need = self.company(id).ok_or("There is no such company.")?.need;
        if self.past.iter().any(|p| p.company == id && p.dismissed) {
            return Err("This company dismissed you and does not take you back.");
        }
        if Standing::of(self, log).points < need as i32 {
            return Err("You do not have enough career points for this company.");
        }
        self.employed = Some(Employment {
            company: id.into(),
            since: now,
        });
        Ok(())
    }

    /// The employment ends: given notice, or dismissed.
    pub fn leave(&mut self, dismissed: bool, now: u64) -> Result<(), &'static str> {
        if self.shift.is_some() {
            return Err("Finish the shift first.");
        }
        let Some(e) = self.employed.take() else {
            return Err("You work for no company.");
        };
        self.attendance = None;
        let name = self
            .company(&e.company)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        self.past.insert(
            0,
            Past {
                name,
                company: e.company,
                since: e.since,
                until: now,
                dismissed,
            },
        );
        Ok(())
    }

    /// `s` as the company agrees to it: its own line, at the wage of the driver's rank.
    fn agreed(&self, mut s: Shift, log: &[Record], id: String) -> Result<Shift, &'static str> {
        if self.shift.is_some() {
            return Err("Finish the shift first.");
        }
        let e = self.employed.as_ref().ok_or("You work for no company.")?;
        let c = self
            .company(&e.company)
            .ok_or("There is no such company.")?;
        if !c.lines.contains(&s.line) {
            return Err("The company does not run this line.");
        }
        if s.trips.is_empty() {
            return Err("The shift has no trips.");
        }
        s.id = id;
        s.company = c.id.clone();
        s.map = c.map.clone();
        s.trip_pay = c.trip_pay;
        let rank = Standing::of(self, log).rank;
        s.wage = (c.wage as f64 * RANKS[rank].2).round() as u32;
        Ok(s)
    }

    fn begin(&mut self, s: Shift) {
        self.days.insert(s.company.clone(), s.date.clone());
        self.attendance = None;
        self.shift = Some(s);
    }

    /// A shift taken in the launcher.
    pub fn start_shift(&mut self, s: Shift, log: &[Record], now: u64) -> Result<(), &'static str> {
        let s = self.agreed(s, log, format!("{now:x}"))?;
        self.begin(s);
        Ok(())
    }

    /// Off to the company's building, where one of `offers` can be taken.
    pub fn attend(
        &mut self,
        offers: Vec<Shift>,
        log: &[Record],
        now: u64,
    ) -> Result<(), &'static str> {
        let offers = offers
            .into_iter()
            .enumerate()
            .map(|(i, s)| self.agreed(s, log, format!("{now:x}-{i}")))
            .collect::<Result<Vec<_>, _>>()?;
        let first = offers.first().ok_or("The shift has no trips.")?;
        self.attendance = Some(Attendance {
            date: first.date.clone(),
            offers,
        });
        Ok(())
    }

    /// What was done at the counter since the launcher last looked: a shift taken, a shift
    /// signed off (then whether the company let the driver go).
    pub fn settle(&mut self, log: &[Record], now: u64) -> (bool, Option<bool>) {
        let has = |id: &str, how: &str| log.iter().any(|r| r.shift == id && r.how == how);
        let taken = self
            .attendance
            .as_ref()
            .and_then(|a| a.offers.iter().find(|s| has(&s.id, "taken")))
            .cloned();
        let mut changed = false;
        if let Some(s) = taken.filter(|_| self.shift.is_none()) {
            self.begin(s);
            changed = true;
        }
        let off = self
            .shift
            .as_ref()
            .is_some_and(|s| has(&s.id, "signed_off") && !s.driven(log).contains(&false));
        if !off {
            return (changed, None);
        }
        (true, self.end_shift(log, now).ok().map(|(_, out)| out))
    }

    /// A day off: the working day after `date`.
    pub fn rest(&mut self, date: &str) -> Result<(), &'static str> {
        if self.shift.is_some() {
            return Err("Finish the shift first.");
        }
        let e = self.employed.as_ref().ok_or("You work for no company.")?;
        self.days.insert(e.company.clone(), next_day(date));
        self.attendance = None;
        Ok(())
    }

    /// The shift is over: the line for the log when it was left early, and whether the
    /// company let the driver go.
    pub fn end_shift(
        &mut self,
        log: &[Record],
        now: u64,
    ) -> Result<(Option<Record>, bool), &'static str> {
        let s = self.shift.take().ok_or("There is no shift.")?;
        let left = s.driven(log).contains(&false).then(|| Record {
            time: now,
            shift: s.id.clone(),
            company: s.company.clone(),
            date: s.date.clone(),
            line: s.line.clone(),
            tour: s.tour.clone(),
            how: "left".into(),
            penalty: LEFT_EARLY,
            ..Default::default()
        });
        self.days.insert(s.company.clone(), next_day(&s.date));
        let mut all = log.to_vec();
        all.extend(left.clone());
        let dismissed = Standing::of(self, &all).penalty >= PENALTY_LIMIT;
        if dismissed {
            self.leave(true, now)?;
        }
        Ok((left, dismissed))
    }
}

pub fn load(dir: &Path) -> std::io::Result<Jobs> {
    match std::fs::read(state_path(dir)) {
        Ok(b) => Ok(serde_json::from_slice(&b)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Jobs::default()),
        Err(e) => Err(e),
    }
}

/// Written aside first: a reader never sees half a file.
pub fn save(dir: &Path, jobs: &Jobs) -> std::io::Result<()> {
    let p = state_path(dir);
    let tmp = dir.join(format!("job.json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(jobs)?)?;
    std::fs::rename(&tmp, &p)
}

/// The log, oldest first; a line that cannot be read is left out.
pub fn read_log(dir: &Path) -> Vec<Record> {
    let Ok(text) = std::fs::read_to_string(log_path(dir)) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

pub fn append(dir: &Path, r: &Record) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path(dir))?;
    // (in one write: the launcher may read at the same moment)
    f.write_all(format!("{}\n", serde_json::to_string(r)?).as_bytes())
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests;
