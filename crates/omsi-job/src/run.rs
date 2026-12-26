//! The game's side: the shift a game was started for, and its trips written into the log as
//! they end.

use crate::{Outcome, Record, Shift, append, load, now_secs, read_log};
use std::path::{Path, PathBuf};

/// The personnel file's counters of the session, or how far they went during a trip.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Counts {
    pub stops: i32,
    pub early: i32,
    pub late: i32,
    /// All crashes, and the heavy ones among them.
    pub crashes: i32,
    pub heavy: i32,
    pub hurt: i32,
}

impl Counts {
    pub fn since(self, b: Counts) -> Counts {
        Counts {
            stops: self.stops - b.stops,
            early: self.early - b.early,
            late: self.late - b.late,
            crashes: self.crashes - b.crashes,
            heavy: self.heavy - b.heavy,
            hurt: self.hurt - b.hurt,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Run {
    pub(crate) dir: PathBuf,
    pub(crate) shift: Shift,
    pub(crate) driven: Vec<bool>,
    pub(crate) base: Counts,
    /// What its trips paid so far.
    pub(crate) earned: i64,
}

impl Run {
    /// Shift `id`, when it is the one under way.
    pub fn open(dir: &Path, id: &str) -> Option<Run> {
        let shift = load(dir).ok()?.shift.filter(|s| s.id == id)?;
        Some(Run::of(dir, shift))
    }

    /// `shift` as far as the log has it.
    pub fn of(dir: &Path, shift: Shift) -> Run {
        let log = read_log(dir);
        Run {
            dir: dir.to_path_buf(),
            driven: shift.driven(&log),
            earned: log
                .iter()
                .filter(|r| r.shift == shift.id)
                .map(|r| r.pay)
                .sum(),
            shift,
            base: Counts::default(),
        }
    }

    /// Trips count from the counters as they stand now (the shift was taken during a game).
    pub fn counting_from(mut self, now: Counts) -> Run {
        self.base = now;
        self
    }

    /// Its trips driven, and all of them.
    pub fn progress(&self) -> (usize, usize) {
        (
            self.driven.iter().filter(|d| **d).count(),
            self.driven.len(),
        )
    }

    pub fn earned(&self) -> i64 {
        self.earned
    }

    pub fn shift(&self) -> &Shift {
        &self.shift
    }

    /// The counters start again from `now` after having stood at `was` (another personnel
    /// file taken during the game): the trip under way keeps what it had.
    pub fn rebase(&mut self, was: Counts, now: Counts) {
        let had = was.since(self.base);
        self.base = now.since(had);
    }

    /// A trip of line `line` ended with the counters at `now`: its line in the log and
    /// whether it was the shift's last, or None for one the shift does not have (or has
    /// already).
    pub fn trip_ended(
        &mut self,
        line: &str,
        tour: &str,
        dep: f64,
        how: &str,
        rated: [f64; 2],
        now: Counts,
    ) -> Option<std::io::Result<(Record, bool)>> {
        let counts = now.since(self.base);
        self.base = now;
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        if !same(line, &self.shift.line) || !same(tour, &self.shift.tour) {
            return None;
        }
        let k = self.shift.trip_at(dep).filter(|k| !self.driven[*k])?;
        let r = self.shift.record(
            k,
            &Outcome {
                how: how.into(),
                driving: rated[0],
                comfort: rated[1],
                counts,
            },
            now_secs(),
        );
        self.driven[k] = true;
        self.earned += r.pay;
        let last = !self.driven.contains(&false);
        Some(append(&self.dir, &r).map(|()| (r, last)))
    }
}
