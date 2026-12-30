//! The example town, made and read again with the game's own readers.

use omsi_map::{GlobalCfg, Terrain, Tile};
use omsi_timetable::TimetableData;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let p = std::env::temp_dir().join(format!("mapmaker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Folder(p)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn find(root: &Path, rel: &str) -> PathBuf {
    root.join(rel.replace('\\', "/"))
}

type P3 = [f64; 3];
type Key = (usize, i64, usize);

/// Every street lane of the map: where it begins and ends (world), by tile index, id, path.
fn lanes(root: &Path, dir: &Path, g: &GlobalCfg) -> HashMap<Key, (P3, P3)> {
    let mut out = HashMap::new();
    let end = |x: f64, y: f64, h: f64, len: f64, r: f64| {
        if r == 0.0 {
            return (x + h.sin() * len, y + h.cos() * len, h);
        }
        let k = h + len / r;
        (x + r * (h.cos() - k.cos()), y - r * (h.sin() - k.sin()), k)
    };
    for t in &g.tiles {
        let tile = Tile::parse(&omsi_cfg::CfgFile::read(dir.join(&t.file)).unwrap());
        assert!(
            tile.unknown_keywords.is_empty(),
            "{:?}",
            tile.unknown_keywords
        );
        let (ox, oy) = (t.x as f64 * 300.0, t.y as f64 * 300.0);
        for s in &tile.splines {
            let f = omsi_cfg::CfgFile::read(find(root, &s.file)).unwrap();
            let def = omsi_scenery::Spline::parse(&f);
            let h = s.heading.to_radians();
            let (x, y) = (s.pos[0] + ox, s.pos[1] + oy);
            let (ex, ey, eh) = end(x, y, h, s.length, s.radius);
            for (i, p) in def.paths.iter().enumerate().filter(|(_, p)| p.kind == 0) {
                let d = p.start[0] as f64;
                let a = [x + h.cos() * d, y - h.sin() * d, s.pos[2]];
                let z = s.pos[2] + s.delta_h.unwrap_or(0.0);
                let b = [ex + eh.cos() * d, ey - eh.sin() * d, z];
                out.insert(
                    (t.index, s.id, i),
                    if p.direction == 1 { (b, a) } else { (a, b) },
                );
            }
        }
        for o in tile.objects.iter().filter(|o| o.file.contains("node_")) {
            let f = omsi_cfg::CfgFile::read(find(root, &o.file)).unwrap();
            let mut r = f.reader();
            let mut i = 0;
            while let Some(k) = r.next_keyword() {
                if k != "path" {
                    continue;
                }
                let v = r.f64s::<12>();
                if v[8] == 0.0 {
                    let (x, y) = (o.pos[0] + ox + v[0], o.pos[1] + oy + v[1]);
                    let (ex, ey, _) = end(x, y, v[3].to_radians(), v[5], v[4]);
                    let z = o.pos[2];
                    out.insert((t.index, o.id, i), ([x, y, z], [ex, ey, z]));
                }
                i += 1;
            }
        }
    }
    out
}

fn away(a: P3, b: P3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[test]
fn the_example_becomes_a_map_whose_buses_find_their_way() {
    let tables = Folder::new("tables");
    let out = Folder::new("out");
    let project = tables.0.join("새 맵");
    omsi_mapmaker::example::write(&project, "강변시, \"본선\"").unwrap();
    let r = omsi_mapmaker::make(&project, &out.0, &|_| false).unwrap();
    let errors: Vec<_> = r
        .issues
        .iter()
        // (this test has no OMSI to take things from)
        .filter(|i| !i.text.contains("설치"))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    assert_eq!(r.name, "강변시, \"본선\"");
    let path = out.0.join(r.map.as_ref().unwrap());
    let g = GlobalCfg::load(&path).unwrap();
    let dir = path.parent().unwrap();
    assert!(g.unknown_keywords.is_empty(), "{:?}", g.unknown_keywords);
    assert_eq!(g.entry_points.len(), r.stops);
    let lanes = lanes(&out.0, dir, &g);
    // every lane goes on into another one
    for (k, l) in &lanes {
        let next = lanes.iter().any(|(n, m)| n != k && away(l.1, m.0) < 0.3);
        assert!(next, "{k:?} ends at {:?}", l.1);
    }
    let tt = TimetableData::load(dir);
    assert!(tt.errors.is_empty(), "{:?}", tt.errors);
    assert_eq!((tt.lines.len(), tt.trips.len()), (2, 4));
    for t in &tt.trips {
        for w in t.stations.windows(2) {
            let link = tt
                .stn_links
                .iter()
                .find(|l| l.from_id == w[0] && l.to_id == w[1])
                .unwrap_or_else(|| panic!("{}: no way {w:?}", t.name));
            let on: Vec<Key> = link
                .entries
                .iter()
                .map(|e| {
                    (
                        e.values[2] as usize,
                        e.values[0] as i64,
                        e.values[1] as usize,
                    )
                })
                .collect();
            for p in on.windows(2) {
                let (a, b) = (lanes[&p[0]], lanes[&p[1]]);
                // (the same spline twice: a change of lanes)
                let change = p[0].1 == p[1].1 && p[0].2 != p[1].2;
                assert!(
                    change || away(a.1, b.0) < 0.3,
                    "{}: {p:?}: {a:?} {b:?}",
                    t.name
                );
            }
        }
    }
    // the ground stays under the roads
    let mut checked = 0;
    for t in &g.tiles {
        let ground = Terrain::load(&dir.join(format!("{}.terrain", t.file))).unwrap();
        for (_, (a, _)) in lanes.iter().filter(|(k, _)| k.0 == t.index) {
            let (x, y) = (a[0] - t.x as f64 * 300.0, a[1] - t.y as f64 * 300.0);
            if (0.0..300.0).contains(&x) && (0.0..300.0).contains(&y) {
                let over = a[2] + 0.1 - ground.sample(x as f32, y as f32) as f64;
                assert!((0.02..0.55).contains(&over), "{a:?}: {over}");
                checked += 1;
            }
        }
    }
    assert!(checked > 100);
    // made again it takes its own place, but never another map's
    omsi_mapmaker::make(&project, &out.0, &|_| false).unwrap();
    std::fs::remove_file(dir.join("csvmap.txt")).unwrap();
    let e = omsi_mapmaker::make(&project, &out.0, &|_| false).unwrap_err();
    assert!(matches!(e, omsi_mapmaker::Error::Taken(_)));
}

#[test]
fn mistakes_are_told_by_file_and_line_and_the_rest_is_made() {
    let tables = Folder::new("bad");
    let out = Folder::new("bad-out");
    let w = |n: &str, s: &str| {
        std::fs::write(tables.0.join(n), encoding_rs::EUC_KR.encode(s).0).unwrap()
    };
    w(
        "도로.csv",
        "도로,종류,x,y\n가,2차로,0,0\n,,300,0\n나,2차로,abc,0\n",
    );
    w(
        "정류장.csv",
        "이름,도로,위치\n하나,가,50\n둘,없는길,50\n셋,가,250\n",
    );
    w(
        "노선.csv",
        "노선,정류장,첫차\n1,하나>셋,6시\n2,하나>넷,06:00\n",
    );
    let r = omsi_mapmaker::make(&tables.0, &out.0, &|_| false).unwrap();
    let at: Vec<(&str, usize)> = r
        .issues
        .iter()
        .filter(|i| i.error)
        .map(|i| (i.file.as_str(), i.line))
        .collect();
    for want in [
        ("도로.csv", 4),
        ("정류장.csv", 3),
        ("노선.csv", 2),
        ("노선.csv", 3),
    ] {
        assert!(at.contains(&want), "{want:?} not in {at:?}");
    }
    assert!(r.map.is_some() && r.lines == 1 && r.stops == 4, "{r:?}");
}

#[test]
fn stops_given_by_latitude_and_longitude_take_the_side_they_are_on() {
    let tables = Folder::new("earth");
    let out = Folder::new("earth-out");
    let w = |n: &str, s: &str| std::fs::write(tables.0.join(n), s).unwrap();
    // a road to the north of 1.1 km; stops 9 m east and west of it, one far off
    w(
        "도로.csv",
        "도로,종류,경도,위도\n가,2차로,127.0,37.5\n,,127.0,37.51\n",
    );
    w(
        "정류장.csv",
        "정류소명,위도,경도\n동쪽,37.505,127.0001\n서쪽,37.505,126.9999\n먼곳,37.505,127.01\n",
    );
    let r = omsi_mapmaker::make(&tables.0, &out.0, &|_| false).unwrap();
    assert!((r.road_km - 1.07).abs() < 0.05, "{}", r.road_km);
    assert_eq!(r.stops, 2, "{:?}", r.issues);
    assert!(r.issues.iter().any(|i| i.error && i.line == 4));
    let path = out.0.join(r.map.unwrap());
    let g = GlobalCfg::load(&path).unwrap();
    let heading = |name: &str| {
        let q = g.entry_points.iter().find(|e| e.name == name).unwrap().quat;
        (2.0 * q[1].atan2(q[3]))
            .to_degrees()
            .rem_euclid(360.0)
            .round() as i32
            % 360
    };
    assert_eq!((heading("동쪽"), heading("서쪽")), (0, 180));
}
