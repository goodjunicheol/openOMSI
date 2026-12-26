//! The bus company's building as the game makes it itself: one room with a counter, a board,
//! lockers and a bench, a door towards the road and a ramp down to the ground. No content file
//! is needed for it, so it stands on every map.
//!
//! Its own frame: x to the right along the front, y out of the front door, z up from the
//! floor, metres from the middle of the room.

use glam::{DVec2, DVec3};
use omsi_scene::plugin_meshes::{Light, Mesh, MeshKey, Picture};
use omsi_sim::collision::Obb;
use omsi_ui::text::{Fonts, Weight};

const HALF_W: f64 = 6.0;
pub(super) const HALF_D: f64 = 4.0;
const HEIGHT: f64 = 3.0;
const WALL: f64 = 0.2;
/// The front door's opening.
const DOOR: [f64; 2] = [2.75, 4.25];
const COUNTER: [f64; 4] = [-5.8, -1.5, -1.0, -0.9];
/// Slope of the ramp at the door.
const RAMP: f64 = 0.2;

/// Where the driver comes in, and the dispatcher behind the counter (both look at the other).
pub(super) const ENTRANCE: DVec2 = DVec2::new(3.4, 1.8);
pub(super) const DISPATCHER: DVec2 = DVec2::new(-3.0, -2.2);

const COLORS: [[f32; 4]; 9] = [
    [0.72, 0.70, 0.64, 1.0],
    [0.40, 0.41, 0.42, 1.0],
    [0.42, 0.40, 0.37, 1.0],
    [0.34, 0.20, 0.10, 1.0],
    [0.06, 0.07, 0.08, 1.0],
    [0.30, 0.36, 0.40, 1.0],
    [0.08, 0.20, 0.42, 1.0],
    [0.95, 0.95, 0.92, 1.0],
    [0.55, 0.70, 0.78, 0.22],
];
const PLASTER: usize = 0;
const ROOF: usize = 1;
const FLOOR: usize = 2;
const WOOD: usize = 3;
const DARK: usize = 4;
const LOCKER: usize = 5;
const SEAT: usize = 6;
const LAMP: usize = 7;
const GLASS: usize = 8;

struct Block {
    lo: [f64; 3],
    hi: [f64; 3],
    color: usize,
    solid: bool,
}

/// The building put down on the ground.
pub(crate) struct Building {
    pub center: DVec2,
    /// Degrees: where the front door looks.
    pub heading: f64,
    /// Height of the floor.
    pub floor: f64,
    /// How far the ground at the ramp's end lies under the floor, and how long the ramp is.
    drop: f64,
    ramp: f64,
    walls: Vec<Obb>,
}

/// A face given counter-clockwise as seen from its front (the scene draws the clockwise side,
/// so its triangles go the other way round).
fn quad(m: &mut Mesh, p: [[f64; 3]; 4], n: [f64; 3]) {
    let at = m.positions.len() as u32;
    let f = |v: [f64; 3]| v.map(|x| x as f32);
    m.positions.extend(p.map(f));
    m.normals.extend([f(n); 4]);
    m.uvs
        .extend([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    m.indices.extend([at, at + 2, at + 1, at, at + 3, at + 2]);
}

fn cuboid(m: &mut Mesh, [x0, y0, z0]: [f64; 3], [x1, y1, z1]: [f64; 3]) {
    // (each face counter-clockwise as seen from outside)
    quad(
        m,
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [0.0, 0.0, 1.0],
    );
    quad(
        m,
        [[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]],
        [0.0, 0.0, -1.0],
    );
    quad(
        m,
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [0.0, -1.0, 0.0],
    );
    quad(
        m,
        [[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]],
        [0.0, 1.0, 0.0],
    );
    quad(
        m,
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
        [1.0, 0.0, 0.0],
    );
    quad(
        m,
        [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        [-1.0, 0.0, 0.0],
    );
}

/// Walls, furniture, roof: everything of the building but its floor's foot and its ramp.
fn blocks() -> Vec<Block> {
    let mut out = Vec::new();
    let mut add = |lo: [f64; 3], hi: [f64; 3], color: usize, solid: bool| {
        out.push(Block {
            lo,
            hi,
            color,
            solid,
        })
    };
    let (w, d, h, t) = (HALF_W, HALF_D, HEIGHT, WALL);
    let front = d - t;
    // back and sides
    add([-w, -d, 0.0], [w, -d + t, h], PLASTER, true);
    add([-w, -d + t, 0.0], [-w + t, front, h], PLASTER, true);
    add([w - t, -d + t, 0.0], [w, front, h], PLASTER, true);
    // the front: a window and the door
    add([-w, front, 0.0], [-5.0, d, h], PLASTER, true);
    add([-5.0, front, 0.0], [1.5, d, 0.9], PLASTER, true);
    add([-5.0, front, 2.2], [1.5, d, h], PLASTER, true);
    add([1.5, front, 0.0], [DOOR[0], d, h], PLASTER, true);
    add([DOOR[0], front, 2.2], [DOOR[1], d, h], PLASTER, true);
    add([DOOR[1], front, 0.0], [w, d, h], PLASTER, true);
    for x in [-5.0, -2.83, -0.67, 1.44] {
        add(
            [x, front + 0.06, 0.9],
            [x + 0.06, d - 0.06, 2.2],
            DARK,
            false,
        );
    }
    add([-5.0, front + 0.09, 0.9], [1.5, d - 0.09, 2.2], GLASS, true);
    // the door, open inwards
    add(
        [DOOR[1] - 0.05, 2.45, 0.02],
        [DOOR[1], front, 2.15],
        DARK,
        true,
    );
    // the roof and the lamps under it
    add(
        [-w - 0.3, -d - 0.3, h],
        [w + 0.3, d + 0.6, h + 0.2],
        ROOF,
        false,
    );
    add(
        [-w + t, -d + t, h - 0.02],
        [w - t, front, h],
        PLASTER,
        false,
    );
    for x in [-3.0, 3.0] {
        add([x - 0.6, -0.15, h - 0.05], [x + 0.6, 0.15, h], LAMP, false);
    }
    // the counter with its screen
    let [x0, x1, y0, y1] = [COUNTER[0], COUNTER[2], COUNTER[1], COUNTER[3]];
    add([x0, y0, 0.0], [x1, y1, 1.0], WOOD, true);
    add(
        [x0, y0 - 0.05, 1.0],
        [x1 + 0.05, y1 + 0.05, 1.05],
        DARK,
        false,
    );
    add([-2.1, -1.35, 1.05], [-1.6, -1.31, 1.4], DARK, false);
    // lockers at the back, a bench at the side
    for k in 0..5 {
        let x = 1.0 + k as f64 * 0.7;
        add([x, -d + t, 0.0], [x + 0.66, -3.3, 1.9], LOCKER, true);
    }
    add([5.2, -2.6, 0.0], [w - t, 0.8, 0.45], SEAT, true);
    out
}

fn mesh(color: usize) -> Mesh {
    Mesh {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        indices: Vec::new(),
        color: COLORS[color],
        on_bus: false,
        origin: [0.0; 3],
        rotation: [0.0; 3],
        two_sided: false,
        texture: None,
    }
}

fn key(name: &str) -> MeshKey {
    (0, name.to_string())
}

impl Building {
    /// At `center`, the door towards `heading`; `ground` is the height of the ground. None
    /// while some of the ground there is not loaded.
    pub(super) fn put(
        center: DVec2,
        heading: f64,
        ground: impl Fn(f64, f64) -> Option<f64>,
    ) -> Option<Building> {
        let mut b = Building {
            center,
            heading,
            floor: 0.0,
            drop: 0.0,
            ramp: 1.0,
            walls: Vec::new(),
        };
        let at = |b: &Building, x: f64, y: f64| {
            let p = b.world(DVec2::new(x, y));
            ground(p.x, p.y)
        };
        let mut top = f64::MIN;
        for i in -4..=4 {
            for k in -3..=4 {
                let (x, y) = (i as f64 / 4.0 * HALF_W, k as f64 / 3.0 * HALF_D);
                top = top.max(at(&b, x, y)?);
            }
        }
        b.floor = top + 0.06;
        // (the ramp ends where it meets the ground, which may fall away before the door)
        let door = (DOOR[0] + DOOR[1]) / 2.0;
        b.ramp = 10.0;
        for k in 4..=40 {
            let len = k as f64 * 0.25;
            if (b.floor - at(&b, door, HALF_D + len)?) / len <= RAMP {
                b.ramp = len;
                break;
            }
        }
        b.drop = (b.floor - at(&b, door, HALF_D + b.ramp)?).max(0.0);
        b.walls = blocks()
            .iter()
            .filter(|x| x.solid)
            .map(|x| Obb {
                center: b.world(DVec2::new(
                    (x.lo[0] + x.hi[0]) / 2.0,
                    (x.lo[1] + x.hi[1]) / 2.0,
                )),
                half: DVec2::new((x.hi[0] - x.lo[0]) / 2.0, (x.hi[1] - x.lo[1]) / 2.0),
                heading: heading.to_radians(),
                z0: b.floor + x.lo[2],
                z1: b.floor + x.hi[2],
                velocity: DVec2::ZERO,
                mass: 0.0,
                pole: None,
                id: -1,
            })
            .collect();
        Some(b)
    }

    fn axes(&self) -> (DVec2, DVec2) {
        let (s, c) = self.heading.to_radians().sin_cos();
        (DVec2::new(c, -s), DVec2::new(s, c))
    }

    pub(super) fn world(&self, l: DVec2) -> DVec2 {
        let (right, fwd) = self.axes();
        self.center + right * l.x + fwd * l.y
    }

    fn local(&self, p: DVec2) -> DVec2 {
        let (right, fwd) = self.axes();
        let d = p - self.center;
        DVec2::new(d.dot(right), d.dot(fwd))
    }

    /// The walls and the furniture, for whoever walks near.
    pub(crate) fn walls(&self) -> &[Obb] {
        &self.walls
    }

    /// Within the building's outline (the map's own fences and hedges do not reach in).
    pub(crate) fn covers(&self, p: DVec2) -> bool {
        let l = self.local(p);
        l.x.abs() <= HALF_W && l.y.abs() <= HALF_D
    }

    /// The floor under `p`: the room's, or the ramp's at the door.
    pub(crate) fn floor_at(&self, p: DVec2) -> Option<f64> {
        let l = self.local(p);
        if l.x.abs() <= HALF_W && l.y.abs() <= HALF_D {
            return Some(self.floor);
        }
        let out = l.y - HALF_D;
        let on = (DOOR[0]..=DOOR[1]).contains(&l.x) && (0.0..=self.ramp).contains(&out);
        on.then(|| self.floor - self.drop * out / self.ramp)
    }

    /// In front of the counter, near enough to talk over it.
    pub(crate) fn at_counter(&self, p: DVec3) -> bool {
        let l = self.local(p.truncate());
        (p.z - self.floor).abs() < 1.0
            && l.x > -HALF_W
            && l.x < COUNTER[2] + 0.6
            && l.y > COUNTER[3]
            && l.y < COUNTER[3] + 1.6
    }

    fn placed(&self, mut m: Mesh) -> Mesh {
        m.origin = [self.center.x, self.center.y, self.floor];
        m.rotation = [0.0, 0.0, self.heading as f32];
        m
    }

    /// The building's meshes, one for each colour.
    pub(super) fn meshes(&self) -> Vec<(MeshKey, Option<Mesh>)> {
        let mut by: Vec<Mesh> = (0..COLORS.len()).map(mesh).collect();
        for b in blocks() {
            cuboid(&mut by[b.color], b.lo, b.hi);
        }
        // the floor on its foot, down into the ground on a slope
        let foot = -self.drop - 1.5;
        cuboid(
            &mut by[FLOOR],
            [-HALF_W, -HALF_D, foot],
            [HALF_W, HALF_D, 0.0],
        );
        let (a, b, y0, y1, z) = (DOOR[0], DOOR[1], HALF_D, HALF_D + self.ramp, -self.drop);
        let n = DVec2::new(self.drop, self.ramp).normalize();
        quad(
            &mut by[FLOOR],
            [[a, y0, 0.0], [b, y0, 0.0], [b, y1, z], [a, y1, z]],
            [0.0, n.x, n.y],
        );
        for (x, nx) in [(a, -1.0), (b, 1.0)] {
            let mut p = [[x, y1, z], [x, y0, 0.0], [x, y0, foot], [x, y1, foot]];
            if nx < 0.0 {
                p.reverse();
            }
            quad(&mut by[FLOOR], p, [nx, 0.0, 0.0]);
        }
        let mut out: Vec<(MeshKey, Option<Mesh>)> = by
            .into_iter()
            .enumerate()
            .map(|(k, m)| (key(&format!("part{k}")), Some(self.placed(m))))
            .collect();
        // the board behind the counter and the sign over the window: seen from the front
        for (name, x, y, z) in [
            ("board", [-5.2, -1.2], -HALF_D + WALL + 0.02, [1.15, 2.75]),
            ("sign", [-5.6, 1.6], HALF_D + 0.02, [2.3, 2.9]),
        ] {
            let mut m = mesh(LAMP);
            m.color = [1.0; 4];
            m.texture = Some(key(name));
            quad(
                &mut m,
                [
                    [x[1], y, z[1]],
                    [x[1], y, z[0]],
                    [x[0], y, z[0]],
                    [x[0], y, z[1]],
                ],
                [0.0, 1.0, 0.0],
            );
            m.uvs = vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
            out.push((key(name), Some(self.placed(m))));
        }
        out
    }

    /// The room's lamps.
    pub(super) fn lights(&self) -> Vec<Light> {
        [-3.0, 3.0]
            .map(|x| {
                let p = self.world(DVec2::new(x, 0.0));
                Light {
                    pos: [p.x, p.y, self.floor + HEIGHT - 0.35],
                    radius: 12.0,
                    color: [1.0, 0.97, 0.92],
                    intensity: 1.2,
                    direction: [0.0; 3],
                    cone: [0.0; 2],
                    on_bus: false,
                }
            })
            .to_vec()
    }
}

/// A sheet of one colour with lines of text on it.
struct Sheet {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Sheet {
    fn new(w: u32, h: u32, c: [u8; 3]) -> Sheet {
        let rgba = [c[0], c[1], c[2], 255].repeat((w * h) as usize);
        Sheet { w, h, rgba }
    }

    fn text(&mut self, f: &Fonts, t: &str, px: f32, weight: Weight, at: [f32; 2], c: [u8; 3]) {
        let b = f.render(t, px, weight);
        for y in 0..b.h {
            for x in 0..b.w {
                let (sx, sy) = (at[0] as i64 + x as i64, at[1] as i64 + y as i64);
                if sx < 0 || sy < 0 || sx >= self.w as i64 || sy >= self.h as i64 {
                    continue;
                }
                let a = b.alpha[(y * b.w + x) as usize] as u32;
                let i = ((sy as u32 * self.w + sx as u32) * 4) as usize;
                for k in 0..3 {
                    let old = self.rgba[i + k] as u32;
                    self.rgba[i + k] = ((old * (255 - a) + c[k] as u32 * a) / 255) as u8;
                }
            }
        }
    }

    fn picture(self) -> Picture {
        Picture::Pixels(omsi_texture::Image {
            width: self.w,
            height: self.h,
            rgba: self.rgba,
            has_alpha: false,
        })
    }
}

/// The company's name over the window.
pub(super) fn sign(company: &str) -> (MeshKey, Option<Picture>) {
    let f = Fonts::new();
    let mut s = Sheet::new(1152, 96, [24, 42, 74]);
    let name = f.fit(company, 60.0, Weight::Bold, 1080.0);
    let x = (1152.0 - f.width_as_is(&name, 60.0, Weight::Bold)) / 2.0;
    s.text(&f, &name, 60.0, Weight::Bold, [x, 8.0], [255; 3]);
    (key("sign"), Some(s.picture()))
}

/// The board behind the counter: `rows` of the day, the one marked taken in another colour.
pub(super) fn board(
    title: &str,
    date: &str,
    rows: &[(String, bool)],
) -> (MeshKey, Option<Picture>) {
    let f = Fonts::new();
    let mut s = Sheet::new(1000, 400, [20, 44, 36]);
    let white = [236, 240, 236];
    let title = f.fit(title, 46.0, Weight::Bold, 640.0);
    s.text(&f, &title, 46.0, Weight::Bold, [32.0, 14.0], white);
    let x = 968.0 - f.width_as_is(date, 30.0, Weight::Regular);
    s.text(&f, date, 30.0, Weight::Regular, [x, 24.0], white);
    let (px, step) = if rows.len() <= 4 {
        (56.0, 76.0)
    } else {
        (42.0, 52.0)
    };
    for (k, (row, taken)) in rows.iter().take(6).enumerate() {
        let row = f.fit(row, px, Weight::Medium, 936.0);
        let c = if *taken { [250, 208, 90] } else { white };
        let y = 82.0 + k as f32 * step;
        s.text(&f, &row, px, Weight::Medium, [32.0, y], c);
    }
    (key("board"), Some(s.picture()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(heading: f64) -> Building {
        Building::put(DVec2::new(100.0, 50.0), heading, |_, _| Some(20.0)).unwrap()
    }

    /// Walk from `a` towards `b` (building's frame) as the walker does; where it ends.
    fn walk(b: &Building, from: DVec2, to: DVec2) -> DVec2 {
        let (mut p, goal) = (b.world(from), b.world(to));
        for _ in 0..800 {
            let step = (goal - p).clamp_length_max(0.03);
            p += step;
            let z = b.floor_at(p).unwrap_or(20.0);
            for o in b
                .walls()
                .iter()
                .filter(|o| o.z0 < z + 1.6 && o.z1 > z + 0.45)
            {
                p = crate::on_foot::push_out(p, o, crate::on_foot::RADIUS);
            }
        }
        b.local(p)
    }

    #[test]
    fn one_walks_in_by_the_door_only_and_up_to_the_counter() {
        for h in [0.0, 37.0, 200.0] {
            let b = flat(h);
            let door = DVec2::new(3.4, 7.0);
            let inside = walk(&b, door, ENTRANCE);
            assert!((inside - ENTRANCE).length() < 0.1, "{h}: {inside}");
            // through the window wall: no
            let p = walk(&b, DVec2::new(-2.0, 7.0), DVec2::new(-2.0, 0.0));
            assert!(p.y > HALF_D, "{h}: {p}");
            // to the counter and no further
            let p = walk(&b, DVec2::new(-3.0, 1.5), DVec2::new(-3.0, -3.0));
            assert!(p.y > COUNTER[3], "{h}: {p}");
            let w = b.world(p);
            assert!(b.at_counter(DVec3::new(w.x, w.y, b.floor)), "{h}: {p}");
            assert!(!b.at_counter(DVec3::new(w.x, w.y, b.floor + 5.0)));
            let e = b.world(ENTRANCE);
            assert!(!b.at_counter(DVec3::new(e.x, e.y, b.floor)));
        }
    }

    #[test]
    fn on_a_slope_the_floor_is_level_and_the_ramp_meets_the_ground() {
        // (the ground falls by one in ten towards the road)
        let ground = |_: f64, y: f64| Some(20.0 - 0.1 * (y - 50.0));
        let b = Building::put(DVec2::new(100.0, 50.0), 0.0, ground).unwrap();
        assert!(b.floor >= 20.4);
        let door = |y: f64| b.world(DVec2::new(3.5, y));
        assert_eq!(b.floor_at(door(0.0)), Some(b.floor));
        let end = door(HALF_D + b.ramp);
        let (z, g) = (b.floor_at(end).unwrap(), ground(end.x, end.y).unwrap());
        assert!((z - g).abs() < 0.01, "{z} {g}");
        assert!(b.drop / b.ramp <= RAMP + 0.01 || b.ramp == 10.0);
        assert_eq!(b.floor_at(door(HALF_D + b.ramp + 0.5)), None);
        assert!(Building::put(DVec2::ZERO, 0.0, |x, _| (x < 5.0).then_some(0.0)).is_none());
    }

    #[test]
    fn the_meshes_face_outwards() {
        for (_, m) in flat(0.0).meshes() {
            let m = m.unwrap();
            for t in m.indices.chunks(3) {
                let p = |k: usize| glam::Vec3::from_array(m.positions[t[k] as usize]);
                // (the front of a triangle is its clockwise side: `omsi_render`'s)
                let n = (p(2) - p(0)).cross(p(1) - p(0)).normalize();
                let want = glam::Vec3::from_array(m.normals[t[0] as usize]);
                assert!(n.dot(want) > 0.99, "{n} {want}");
            }
        }
    }

    /// Pictures of the building as the game draws it, for a look by eye (needs a graphics
    /// adapter): written as PPM to the folder `OMSI_OFFICE_SHOT`.
    #[test]
    #[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
    fn pictures() {
        use omsi_render::{Camera, Lighting, RenderOptions, Renderer};
        let Some(dir) = std::env::var_os("OMSI_OFFICE_SHOT").map(std::path::PathBuf::from) else {
            return;
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let b = Building::put(DVec2::ZERO, 0.0, |_, y| Some(-0.04 * y)).unwrap();
        let rows = [
            ("5 & 5N   08:51 - 10:00   2회 운행".to_string(), false),
            ("5 & 5N   21:05 - 22:02   2회 운행".to_string(), true),
        ];
        let at = |x: f64, y: f64, z: f64| b.world(DVec2::new(x, y)).extend(b.floor + z);
        let views = [
            ("in", at(3.4, 1.8, 1.6), at(-3.0, -2.6, 1.4), 0.0f32),
            ("out", at(9.0, 15.0, 2.2), at(0.0, 2.0, 1.3), 0.0),
            ("door", at(-2.0, -0.2, 1.6), at(3.6, 4.0, 1.2), 0.0),
            ("night", at(3.4, 1.8, 1.6), at(-3.0, -2.6, 1.4), 1.0),
        ];
        for (mode, no_enhanced) in [("vanilla", true), ("enhanced", false)] {
            let mut r = pollster::block_on(Renderer::new_with(
                &instance,
                None,
                Some(wgpu::TextureFormat::Rgba8UnormSrgb),
                RenderOptions {
                    msaa: 4,
                    shadow_size: 1024,
                    render_scale: 1.0,
                    no_enhanced,
                    ..Default::default()
                },
            ))
            .expect("test renderer");
            for (name, eye, to, night) in views {
                let mut scene = r.new_scene();
                let mut drawn = omsi_scene::plugin_meshes::PluginMeshes::default();
                let board = board("제1운수", "2024-05-30", &rows);
                drawn.sync_textures(|_| vec![sign("제1운수"), board], &r, &mut scene);
                let mut ground = mesh(FLOOR);
                ground.color = [0.12, 0.2, 0.08, 1.0];
                let (e, z) = (60.0, |y: f64| -0.04 * y);
                quad(
                    &mut ground,
                    [[-e, -e, z(-e)], [e, -e, z(-e)], [e, e, z(e)], [-e, e, z(e)]],
                    [0.0, 0.04, 1.0],
                );
                let mut all = b.meshes();
                all.push((key("ground"), Some(ground)));
                drawn.sync(|_| all, None, &r, &mut scene);
                omsi_scene::plugin_meshes::push_lights(&mut scene, b.lights().iter(), None);
                let d = to - eye;
                let camera = Camera {
                    position: eye,
                    yaw: d.x.atan2(d.y).to_degrees() as f32,
                    pitch: d.z.atan2(d.truncate().length()).to_degrees() as f32,
                    roll: 0.0,
                    fov_deg: 65.0,
                    near: 0.05,
                    far: 500.0,
                };
                let lighting = Lighting {
                    night,
                    sun_dir: glam::Vec3::new(0.4, 0.5, 0.7).normalize(),
                    ..Default::default()
                };
                let (w, h) = (960u32, 600u32);
                let mut rgba = Vec::new();
                for _ in 0..3 {
                    rgba = r
                        .render_to_image(&mut scene, w, h, &camera, &lighting)
                        .unwrap();
                }
                let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
                for p in rgba.chunks_exact(4) {
                    ppm.extend_from_slice(&p[..3]);
                }
                std::fs::write(dir.join(format!("office-{mode}-{name}.ppm")), ppm).unwrap();
            }
        }
    }
}
