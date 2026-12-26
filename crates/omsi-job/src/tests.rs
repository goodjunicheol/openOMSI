use super::*;

fn company(name: &str, lines: &[&str], need: u32) -> Company {
    Company {
        name: name.into(),
        map: "maps/a/global.cfg".into(),
        lines: lines.iter().map(|s| s.to_string()).collect(),
        wage: 12_000,
        trip_pay: 1_000,
        need,
        ..Default::default()
    }
}

fn shift(line: &str, trips: &[(f64, f64)]) -> Shift {
    Shift {
        line: line.into(),
        tour: "1".into(),
        date: "2024-02-28".into(),
        trips: trips
            .iter()
            .enumerate()
            .map(|(i, &(d, a))| ShiftTrip {
                index: i + 1,
                dep: d * 3600.0,
                arr: a * 3600.0,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("omsi-job-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_company_only_gives_its_own_lines_and_asks_for_its_points() {
    let mut j = Jobs::default();
    let a = j.save_company(company("A", &["1", "2"], 0), 10).unwrap();
    let b = j.save_company(company("B", &["9"], 50), 10).unwrap();
    assert_ne!(a, b);
    assert!(j.save_company(company(" ", &["1"], 0), 1).is_err());
    assert!(j.save_company(company("C", &[], 0), 1).is_err());
    assert!(j.start_shift(shift("1", &[(9.0, 10.0)]), &[], 1).is_err());
    assert!(j.join(&b, &[], 20).is_err(), "fifty points are asked for");
    j.join(&a, &[], 20).unwrap();
    assert!(j.join(&a, &[], 20).is_err(), "one employment at a time");
    assert!(j.start_shift(shift("9", &[(9.0, 10.0)]), &[], 30).is_err());
    j.start_shift(shift("2", &[(9.0, 10.0)]), &[], 30).unwrap();
    assert!(j.leave(false, 40).is_err(), "not during a shift");
    assert!(j.remove_company(&a).is_err());
    j.remove_company(&b).unwrap();
}

#[test]
fn pay_counts_the_wait_the_night_and_the_trip() {
    let mut s = shift(
        "1",
        &[(9.0, 10.0), (10.25, 11.0), (14.0, 15.0), (21.5, 22.5)],
    );
    (s.wage, s.trip_pay) = (12_000, 1_000);
    assert_eq!(s.pay(0), 13_000);
    assert_eq!(s.pay(1), 13_000, "a quarter of an hour's wait is paid");
    assert_eq!(
        s.pay(2),
        19_000,
        "of three hours' wait only half an hour is"
    );
    // half an hour's wait, an hour driven, half an hour of it at night at half as much again
    assert_eq!(s.pay(3), 22_000);
    assert_eq!(s.pay(9), 0);
}

#[test]
fn a_shift_is_logged_once_a_trip_and_paid_only_to_its_end() {
    let d = dir("run");
    let mut j = Jobs::default();
    let a = j.save_company(company("A", &["1"], 0), 10).unwrap();
    j.join(&a, &[], 20).unwrap();
    j.start_shift(shift("1", &[(9.0, 10.0), (10.0, 11.0)]), &[], 30)
        .unwrap();
    let id = j.shift.as_ref().unwrap().id.clone();
    assert_eq!(j.shift.as_ref().unwrap().wage, 10_800, "a trainee's share");
    save(&d, &j).unwrap();
    assert!(Run::open(&d, "other").is_none());
    let mut run = Run::open(&d, &id).unwrap();
    let c = |stops, late, crashes| Counts {
        stops,
        late,
        crashes,
        ..Default::default()
    };
    let nine = 9.0 * 3600.0;
    let full = [100.0, 100.0];
    assert!(
        run.trip_ended("5", "1", nine, "arrived", full, c(4, 0, 0))
            .is_none()
    );
    let (r, last) = run
        .trip_ended("1", "1", nine, "arrived", full, c(14, 0, 0))
        .unwrap()
        .unwrap();
    assert_eq!(
        (r.stops, r.score, r.points, r.penalty, last),
        (10, 100, 5, -1, false)
    );
    assert_eq!(r.pay, 11_800);
    assert!(
        run.trip_ended("1", "1", nine, "arrived", full, c(14, 0, 0))
            .is_none()
    );
    // the game started again: the first trip is known, the second is given up
    let mut run = Run::open(&d, &id).unwrap();
    assert!(
        run.trip_ended("1", "1", nine, "arrived", full, c(0, 0, 0))
            .is_none()
    );
    let (r, last) = run
        .trip_ended("1", "1", nine + 3600.0, "given_up", full, c(1, 1, 1))
        .unwrap()
        .unwrap();
    assert_eq!((r.pay, r.points, r.penalty, last), (0, 0, 4, true));
    let log = read_log(&d);
    assert_eq!(log.len(), 2);
    let s = Standing::of(&j, &log);
    assert_eq!((s.earned, s.trips, s.penalty), (11_800, 1, 4));
    let (left, out) = j.end_shift(&log, 99).unwrap();
    assert!(left.is_none() && !out);
    assert_eq!(j.days[&a], "2024-02-29");
}

#[test]
fn too_many_penalty_points_end_the_job_for_good() {
    let mut j = Jobs::default();
    let a = j.save_company(company("A", &["1"], 0), 10).unwrap();
    j.join(&a, &[], 20).unwrap();
    j.start_shift(shift("1", &[(9.0, 10.0)]), &[], 30).unwrap();
    let o = Outcome {
        how: "arrived".into(),
        driving: 90.0,
        comfort: 90.0,
        counts: Counts {
            stops: 5,
            hurt: 2,
            ..Default::default()
        },
    };
    let r = j.shift.as_ref().unwrap().record(0, &o, 40);
    assert_eq!(r.penalty, 20);
    let (_, out) = j.end_shift(&[r.clone()], 50).unwrap();
    assert!(out && j.employed.is_none() && j.past[0].dismissed);
    assert!(j.join(&a, &[r], 60).is_err());
}

#[test]
fn a_shift_left_early_costs_points_and_the_driver_file_may_change() {
    let mut j = Jobs::default();
    let a = j.save_company(company("A", &["1"], 0), 10).unwrap();
    j.join(&a, &[], 20).unwrap();
    j.start_shift(shift("1", &[(9.0, 10.0)]), &[], 30).unwrap();
    assert!(j.rest("2024-02-28").is_err(), "not during a shift");
    let (left, _) = j.end_shift(&[], 50).unwrap();
    assert_eq!(left.unwrap().penalty, 3);
    j.rest("2024-03-01").unwrap();
    assert_eq!(j.days[&a], "2024-03-02");

    let mut run = Run {
        dir: PathBuf::new(),
        shift: shift("1", &[(9.0, 10.0)]),
        driven: vec![false],
        earned: 0,
        base: Counts {
            stops: 10,
            ..Default::default()
        },
    };
    let at = |stops| Counts {
        stops,
        ..Default::default()
    };
    run.rebase(at(14), at(0));
    assert_eq!(at(3).since(run.base).stops, 7);
}

#[test]
fn days_ranks_and_night_trips() {
    assert_eq!(next_day("2024-12-31"), "2025-01-01");
    assert_eq!(next_day("2023-02-28"), "2023-03-01");
    assert_eq!(next_day("x"), "x");
    assert_eq!([0, 14, 15, 50, 500].map(rank_of), [0, 0, 1, 2, 3]);
    let s = shift("1", &[(23.5, 24.5)]);
    assert_eq!(s.trip_at(-0.5 * 3600.0), Some(0));
    assert_eq!(s.trip_at(0.0), None);
}

#[test]
fn a_shift_is_taken_and_signed_off_at_the_counter() {
    let d = dir("counter");
    let mut j = Jobs::default();
    let a = j.save_company(company("A", &["1"], 0), 10).unwrap();
    j.join(&a, &[], 20).unwrap();
    assert!(j.attend(vec![], &[], 30).is_err());
    assert!(j.attend(vec![shift("9", &[(9.0, 10.0)])], &[], 30).is_err());
    j.attend(
        vec![shift("1", &[(9.0, 10.0)]), shift("1", &[(12.0, 13.0)])],
        &[],
        30,
    )
    .unwrap();
    let offers = j.attendance.clone().unwrap().offers;
    assert_ne!(offers[0].id, offers[1].id);
    assert_eq!(
        j.settle(&read_log(&d), 40),
        (false, None),
        "nothing taken yet"
    );
    // the game: the second one, driven and signed off
    append(&d, &Record::at_counter(&offers[1], "taken", 41)).unwrap();
    let c = |stops| Counts {
        stops,
        ..Default::default()
    };
    let mut run = Run::of(&d, offers[1].clone()).counting_from(c(7));
    assert_eq!(run.progress(), (0, 1));
    let mut early = j.clone();
    assert_eq!(early.settle(&read_log(&d), 42), (true, None));
    assert_eq!(early.shift.as_ref(), Some(&offers[1]));
    assert!(early.attendance.is_none());
    let (r, last) = run
        .trip_ended("1", "1", 12.0 * 3600.0, "arrived", [90.0, 90.0], c(10))
        .unwrap()
        .unwrap();
    assert_eq!((r.stops, last, run.earned()), (3, true, r.pay));
    append(&d, &Record::at_counter(&offers[1], "signed_off", 43)).unwrap();
    let log = read_log(&d);
    assert_eq!(j.settle(&log, 44), (true, Some(false)));
    assert!(j.shift.is_none() && j.attendance.is_none());
    assert_eq!(j.days[&a], "2024-02-29");
    assert_eq!(j.settle(&log, 45), (false, None), "once");
    assert_eq!(Standing::of(&j, &log).trips, 1);
}
