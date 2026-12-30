//! The things that stand beside the roads: OMSI's own where the installation has them, else
//! plain ones made here. Houses, lamps, trees and traffic lights are always made here.

use crate::mesh::{Material, Mesh};
use crate::texture::FACADES;
use glam::DVec3;

/// An object file: its `.sco` text and the meshes it names.
pub struct Model {
    pub name: String,
    pub sco: String,
    pub meshes: Vec<(String, Mesh)>,
}

fn head(friendly: &str, group: &str) -> String {
    format!("[friendlyname]\n{friendly}\n\n[groups]\n1\n{group}\n\n")
}

pub fn house(name: &str, group: &str, w: f64, d: f64, floors: usize, style: usize) -> Model {
    let mut m = Mesh::default();
    let front = m.material(Material::textured(&format!(
        "front_{}.png",
        style % FACADES
    )));
    let roof = m.material(Material::textured("roof.png"));
    let base = m.material(Material::textured("kerb.png"));
    let h = floors as f64 * 3.0;
    // (whole bays: a window is never cut at a corner)
    let bays = |l: f64| (l / 3.2).round().max(1.0) / l / 4.0;
    m.cuboid(
        base,
        base,
        DVec3::new(0.0, 0.0, -1.5),
        DVec3::new(w + 0.2, d + 0.2, 1.9),
        [0.5; 2],
        0.5,
    );
    let ring = [(w, 0.0, d), (d, 90.0, w)];
    for (length, turn, across) in ring {
        for side in [1.0, -1.0] {
            let a = f64::to_radians(turn);
            let (ux, uy) = (a.cos(), a.sin());
            let n = DVec3::new(uy, -ux, 0.0) * side;
            let u = DVec3::new(ux, uy, 0.0) * side;
            let mid = n * across / 2.0;
            let l = length * bays(length);
            let (p0, p1) = (mid - u * length / 2.0, mid + u * length / 2.0);
            let (lo, hi) = (DVec3::Z * 0.4, DVec3::Z * (0.4 + h));
            m.polygon(
                front,
                &[
                    (p0 + lo, [0.0, 0.0]),
                    (p1 + lo, [l, 0.0]),
                    (p1 + hi, [l, -(floors as f64) / 4.0]),
                    (p0 + hi, [0.0, -(floors as f64) / 4.0]),
                ],
                n,
            );
        }
    }
    let top = h + 0.4;
    m.cuboid(
        base,
        roof,
        // (a hand's breadth down over the wall, or the sky shows between them)
        DVec3::new(0.0, 0.0, top - 0.2),
        DVec3::new(w + 0.3, d + 0.3, 0.9),
        [0.5; 2],
        0.25,
    );
    m.cuboid(
        base,
        roof,
        DVec3::new(w * 0.2, d * 0.15, top + 0.7),
        DVec3::new(3.4, 3.4, 2.4),
        [0.5; 2],
        0.25,
    );
    let style = style % FACADES;
    let sco = head(&format!("House {w:.0} x {d:.0} m, {floors} floors"), group)
        + &format!(
            "[mesh]\n{name}.o3d\n\n[matl]\nfront_{style}.png\n0\n\n[matl_nightmap]\nfront_{style}_night.png\n\n[NightMapMode]\n0\n\n[shadow]\n\n[fixed]\n\n[collision_mesh]\n{name}.o3d\n"
        );
    Model {
        name: name.to_string(),
        sco,
        meshes: vec![(format!("{name}.o3d"), m)],
    }
}

/// A street lamp; its arm reaches ahead (over the road when it faces it).
pub fn lamp(group: &str) -> Model {
    let mut m = Mesh::default();
    let steel = m.material(Material::textured("steel.png"));
    m.post(steel, DVec3::new(0.0, 0.0, -0.6), 0.11, 0.06, 8.8, 8);
    m.cuboid(
        steel,
        steel,
        DVec3::new(0.0, 0.9, 8.1),
        DVec3::new(0.07, 1.9, 0.07),
        [1.0; 2],
        1.0,
    );
    let mut lit = Mesh::default();
    let glass = lit.material(Material::textured("lamp.png"));
    lit.cuboid(
        glass,
        glass,
        DVec3::new(0.0, 1.9, 8.0),
        DVec3::new(0.26, 0.75, 0.13),
        [1.0; 2],
        1.0,
    );
    lit.polygon(
        glass,
        &[
            (DVec3::new(-0.12, 1.55, 7.995), [0.0, 0.0]),
            (DVec3::new(0.12, 1.55, 7.995), [1.0, 0.0]),
            (DVec3::new(0.12, 2.25, 7.995), [1.0, 1.0]),
            (DVec3::new(-0.12, 2.25, 7.995), [0.0, 1.0]),
        ],
        -DVec3::Z,
    );
    let sco = head("Street lamp", group)
        + "[mesh]\nlamp.o3d\n\n[mesh]\nlamp_head.o3d\n\n[matl]\nlamp.png\n0\n\n[matl_nightmap]\nlamp_night.png\n\n[NightMapMode]\n0\n\n[shadow]\n\n[fixed]\n\n[maplight]\n0\n2.2\n7.6\n1\n0.82\n0.58\n12\n";
    Model {
        name: "lamp".into(),
        sco,
        meshes: vec![("lamp.o3d".into(), m), ("lamp_head.o3d".into(), lit)],
    }
}

pub fn tree(name: &str, group: &str, height: f64) -> Model {
    let mut trunk = Mesh::default();
    let bark = trunk.material(Material::textured("bark.png"));
    let clear = height * 0.3;
    trunk.post(
        bark,
        DVec3::new(0.0, 0.0, -0.5),
        height * 0.022,
        height * 0.012,
        height * 0.7,
        7,
    );
    let mut crown = Mesh::default();
    let leaves = crown.material(Material::textured("leaves.png"));
    let r = height * 0.33;
    for i in 0..4 {
        let a = i as f64 * std::f64::consts::PI / 4.0 + 0.2;
        let u = DVec3::new(a.cos(), a.sin(), 0.0) * r;
        for side in [1.0, -1.0] {
            let n = DVec3::new(a.sin(), -a.cos(), 0.0) * side;
            crown.polygon(
                leaves,
                &[
                    (-u + DVec3::Z * clear, [0.0, 1.0]),
                    (u + DVec3::Z * clear, [1.0, 1.0]),
                    (u + DVec3::Z * height, [1.0, 0.0]),
                    (-u + DVec3::Z * height, [0.0, 0.0]),
                ],
                n,
            );
        }
    }
    for z in [0.5, 0.7] {
        let z = DVec3::Z * height * z;
        let r = r * 0.95;
        for n in [DVec3::Z, -DVec3::Z] {
            crown.polygon(
                leaves,
                &[
                    (DVec3::new(-r, -r, 0.0) + z, [0.0, 0.0]),
                    (DVec3::new(r, -r, 0.0) + z, [1.0, 0.0]),
                    (DVec3::new(r, r, 0.0) + z, [1.0, 1.0]),
                    (DVec3::new(-r, r, 0.0) + z, [0.0, 1.0]),
                ],
                n,
            );
        }
    }
    let sco = head(&format!("Tree {height:.0} m"), group)
        + &format!(
            "[mesh]\n{name}.o3d\n\n[mesh]\n{name}_crown.o3d\n\n[matl]\nleaves.png\n0\n\n[matl_alpha]\n1\n\n[shadow]\n\n[fixed]\n"
        );
    Model {
        name: name.to_string(),
        sco,
        meshes: vec![
            (format!("{name}.o3d"), trunk),
            (format!("{name}_crown.o3d"), crown),
        ],
    }
}

/// A bus stop's sign on its post, readable from both sides.
pub fn stop_sign(group: &str) -> Model {
    let mut m = Mesh::default();
    let steel = m.material(Material::textured("steel.png"));
    let blue = m.material(Material::textured("stop.png"));
    m.post(steel, DVec3::new(0.0, 0.0, -0.4), 0.035, 0.035, 3.1, 8);
    m.cuboid(
        blue,
        blue,
        DVec3::new(0.0, 0.0, 2.05),
        DVec3::new(0.5, 0.05, 0.62),
        [2.0, 1.0 / 0.62],
        1.0,
    );
    let sco = head("Bus stop sign", group) + "[mesh]\nstop_sign.o3d\n\n[shadow]\n\n[fixed]\n";
    Model {
        name: "stop_sign".into(),
        sco,
        meshes: vec![("stop_sign.o3d".into(), m)],
    }
}

/// A shelter, open towards the road ahead of it.
pub fn shelter(group: &str) -> Model {
    let mut m = Mesh::default();
    let steel = m.material(Material::textured("steel.png"));
    let wood = m.material(Material::textured("bark.png"));
    let mut slab = |mat: u16, at: (f64, f64, f64), size: (f64, f64, f64)| {
        m.cuboid(mat, mat, at.into(), size.into(), [0.5; 2], 0.5)
    };
    slab(steel, (0.0, 0.0, 2.35), (4.2, 1.6, 0.1));
    for x in [-2.0, 2.0] {
        for y in [-0.7, 0.7] {
            slab(steel, (x, y, -0.3), (0.08, 0.08, 2.65));
        }
    }
    slab(steel, (0.0, -0.72, 0.3), (4.0, 0.04, 1.9));
    slab(wood, (0.0, -0.4, 0.42), (3.0, 0.4, 0.06));
    for x in [-1.3, 1.3] {
        slab(steel, (x, -0.4, -0.2), (0.06, 0.3, 0.62));
    }
    let sco = head("Bus shelter", group) + "[mesh]\nshelter.o3d\n\n[shadow]\n\n[fixed]\n";
    Model {
        name: "shelter".into(),
        sco,
        meshes: vec![("shelter.o3d".into(), m)],
    }
}

/// A traffic light on its post, its lamps to the front.
pub fn signal(group: &str, walk: bool) -> Model {
    let name = if walk { "signal_walk" } else { "signal_car" };
    let lamps: &[(&str, f64)] = if walk {
        &[("red", 2.62), ("green", 2.32)]
    } else {
        &[("red", 3.42), ("yellow", 3.12), ("green", 2.82)]
    };
    let mut m = Mesh::default();
    let steel = m.material(Material::textured("steel.png"));
    let dark = m.material(Material::textured("dark.png"));
    let (low, high) = (lamps[lamps.len() - 1].1 - 0.18, lamps[0].1 + 0.18);
    m.post(steel, DVec3::new(0.0, 0.0, -0.4), 0.06, 0.06, high + 0.3, 8);
    m.cuboid(
        dark,
        dark,
        DVec3::new(0.0, 0.14, low),
        DVec3::new(0.32, 0.16, high - low),
        [1.0; 2],
        1.0,
    );
    let disc = |m: &mut Mesh, mat: u16, z: f64, y: f64| {
        let ring: Vec<(DVec3, [f64; 2])> = (0..12)
            .map(|i| {
                let a = i as f64 / 12.0 * std::f64::consts::TAU;
                (
                    DVec3::new(a.cos() * 0.115, y, z + a.sin() * 0.115),
                    [0.5, 0.5],
                )
            })
            .collect();
        m.polygon(mat, &ring, DVec3::Y);
    };
    let off = m.material(Material {
        texture: "dark.png".into(),
        diffuse: [0.5; 3],
        emissive: 0.0,
    });
    for (_, z) in lamps {
        disc(&mut m, off, *z, 0.222);
    }
    let mut meshes = vec![(format!("{name}.o3d"), m)];
    let mut sco = head(
        if walk {
            "Traffic light for people"
        } else {
            "Traffic light"
        },
        group,
    ) + &format!("[trafficlight]\n\n[mesh]\n{name}.o3d\n\n");
    for (colour, z) in lamps {
        let mut lamp = Mesh::default();
        let mat = lamp.material(Material {
            texture: format!("{colour}.png"),
            diffuse: [1.0; 3],
            emissive: 1.0,
        });
        disc(&mut lamp, mat, *z, 0.228);
        let file = format!("{name}_{colour}.o3d");
        sco += &format!("[mesh]\n{file}\n\n[visible]\n{colour}\n1\n\n");
        meshes.push((file, lamp));
    }
    sco += "[NightMapMode]\n0\n\n[fixed]\n";
    Model {
        name: name.into(),
        sco,
        meshes,
    }
}

/// OMSI's own objects by the names a table may use: (names, file, labels).
pub type Stock = (
    &'static [&'static str],
    &'static str,
    &'static [&'static str],
);
pub const STOCK: &[Stock] = &[
    (
        &["벤치", "bench"],
        r"Sceneryobjects\Streetobjects_MC\parkbench_1.sco",
        &[],
    ),
    (
        &["쓰레기통", "bin"],
        r"Sceneryobjects\Streetobjects_MC\muelleinmer_alt_orange.sco",
        &[],
    ),
    (
        &["볼라드", "bollard"],
        r"Sceneryobjects\Streetobjects_MC\bollard_metal_1.sco",
        &[],
    ),
    (
        &["전나무", "fir"],
        r"Sceneryobjects\Trees_MC\fir_medium_02.sco",
        &["Fir_Medium_02.tga", "10.18", "0.525"],
    ),
    (
        &["큰나무", "large tree"],
        r"Sceneryobjects\Trees_MC\tree_large_02.sco",
        &["Tree_Large_02.tga", "16.53", "0.856"],
    ),
    (
        &["주차", "주차칸", "parking"],
        r"Sceneryobjects\Generic\car_park.sco",
        &[],
    ),
];
pub const STOCK_TREE: (&str, &[&str]) = (
    r"Sceneryobjects\Trees_MC\tree_avenue_01.sco",
    &["Tree_Large_01.tga", "6.37", "0.798"],
);
pub const STOCK_STOP: &str = r"Sceneryobjects\Generic\bus_stop.sco";
pub const STOCK_ENTRY: &str = r"Sceneryobjects\Generic\entrypoint_bus.sco";
pub const STOCK_SIGN: &str = r"Sceneryobjects\Streetobjects_RUE\Busstop_Name_Timetable_1.sco";

/// Where an installation has no stop or entry point of its own.
pub fn marker(name: &str, group: &str, keyword: &str) -> Model {
    let mut m = Mesh::default();
    let mat = m.material(Material::textured("stop.png"));
    m.cuboid(
        mat,
        mat,
        DVec3::ZERO,
        DVec3::new(0.4, 0.4, 1.0),
        [1.0; 2],
        1.0,
    );
    Model {
        name: name.into(),
        sco: head(name, group)
            + &format!("[onlyeditor]\n\n[{keyword}]\n\n[nocollision]\n\n[mesh]\n{name}.o3d\n"),
        meshes: vec![(format!("{name}.o3d"), m)],
    }
}
