//! The driver job for the launcher's page: every change answers with the whole state anew
//! (see `omsi_job` for the rules and the files).

use anyhow::{Result, anyhow};
use omsi_job::{Company, Jobs, Record, Shift, Standing, now_secs};
use serde_json::{Value, json};
use std::path::Path;

/// One change at a time: the launcher's commands run in parallel.
static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The last trips the page lists.
const RECENT: usize = 40;

fn shown(jobs: &Jobs, log: &[Record]) -> Value {
    json!({
        "companies": jobs.companies,
        "employed": jobs.employed,
        "shift": jobs.shift,
        "attendance": jobs.attendance.is_some(),
        "driven": jobs.shift.as_ref().map(|s| s.driven(log)),
        "past": jobs.past,
        "days": jobs.days,
        "standing": Standing::of(jobs, log),
        "recent": log
            .iter()
            .rev()
            .filter(|r| r.is_trip() || r.how == "left")
            .take(RECENT).collect::<Vec<_>>(),
    })
}

fn say(e: &'static str) -> anyhow::Error {
    anyhow!(crate::i18n::tr(e))
}

fn change(dir: &Path, f: impl FnOnce(&mut Jobs, &[Record]) -> Result<()>) -> Result<Value> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut jobs = omsi_job::load(dir)?;
    jobs.settle(&omsi_job::read_log(dir), now_secs());
    f(&mut jobs, &omsi_job::read_log(dir))?;
    omsi_job::save(dir, &jobs)?;
    Ok(shown(&jobs, &omsi_job::read_log(dir)))
}

/// (`dismissed` in the answer: what was signed off in the building ended the job)
pub fn view() -> Result<Value> {
    view_in(&crate::data_dir())
}

fn view_in(dir: &Path) -> Result<Value> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut jobs = omsi_job::load(dir)?;
    let log = omsi_job::read_log(dir);
    let (changed, out) = jobs.settle(&log, now_secs());
    if changed {
        omsi_job::save(dir, &jobs)?;
    }
    let mut v = shown(&jobs, &log);
    v["dismissed"] = json!(out == Some(true));
    Ok(v)
}

pub fn attend(offers: Vec<Shift>) -> Result<Value> {
    change(&crate::data_dir(), |j, log| {
        j.attend(offers, log, now_secs()).map_err(say)
    })
}

pub fn save_company(c: Company) -> Result<Value> {
    change(&crate::data_dir(), |j, _| {
        j.save_company(c, now_secs()).map(|_| ()).map_err(say)
    })
}

pub fn remove_company(id: &str) -> Result<Value> {
    change(&crate::data_dir(), |j, _| j.remove_company(id).map_err(say))
}

pub fn join(id: &str) -> Result<Value> {
    change(&crate::data_dir(), |j, log| {
        j.join(id, log, now_secs()).map_err(say)
    })
}

pub fn leave() -> Result<Value> {
    change(&crate::data_dir(), |j, _| {
        j.leave(false, now_secs()).map_err(say)
    })
}

pub fn rest(date: &str) -> Result<Value> {
    change(&crate::data_dir(), |j, _| j.rest(date).map_err(say))
}

pub fn start_shift(s: Shift) -> Result<Value> {
    change(&crate::data_dir(), |j, log| {
        j.start_shift(s, log, now_secs()).map_err(say)
    })
}

pub fn end_shift() -> Result<Value> {
    end_shift_in(&crate::data_dir())
}

/// (`dismissed` in the answer: the shift was the last one with the company)
fn end_shift_in(dir: &Path) -> Result<Value> {
    let mut dismissed = false;
    let mut v = change(dir, |j, log| {
        let (left, out) = j.end_shift(log, now_secs()).map_err(say)?;
        dismissed = out;
        if let Some(r) = left {
            omsi_job::append(dir, &r)?;
        }
        Ok(())
    })?;
    v["dismissed"] = json!(dismissed);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shift_goes_through_the_files() {
        let dir = std::env::temp_dir().join(format!("omsi-job-core-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // (as the page sends them)
        let c: Company = serde_json::from_value(json!({
            "name": "A", "map": "maps/a/global.cfg", "lines": ["1"], "wage": 12000, "trip_pay": 500
        }))
        .unwrap();
        let v = change(&dir, |j, _| j.save_company(c, 5).map(|_| ()).map_err(say)).unwrap();
        let id = v["companies"][0]["id"].as_str().unwrap().to_string();
        change(&dir, |j, log| j.join(&id, log, 6).map_err(say)).unwrap();
        let s: Shift = serde_json::from_value(json!({
            "line": "1", "tour": "3", "date": "2024-05-01",
            "trips": [{ "index": 1, "from": "X", "to": "Y", "dep": 32400.0, "arr": 36000.0 }]
        }))
        .unwrap();
        let v = change(&dir, |j, log| j.start_shift(s, log, 7).map_err(say)).unwrap();
        assert_eq!(v["driven"], json!([false]));
        assert_eq!(v["standing"]["offers"], 2);
        let v = end_shift_in(&dir).unwrap();
        assert_eq!(v["dismissed"], false);
        assert_eq!(v["standing"]["penalty"], 3);
        assert_eq!(v["recent"][0]["how"], "left");
        assert_eq!(v["days"][&id], "2024-05-02");
        assert!(end_shift_in(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
