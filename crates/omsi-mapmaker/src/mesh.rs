//! Meshes, written as OMSI's own `.o3d` (version 1, plain).

use glam::{DVec2, DVec3, Vec3};

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub texture: String,
    pub diffuse: [f32; 3],
    pub emissive: f32,
}

impl Material {
    pub fn textured(name: &str) -> Material {
        Material {
            texture: name.to_string(),
            diffuse: [1.0; 3],
            emissive: 0.0,
        }
    }
}

struct Vertex {
    p: Vec3,
    n: Vec3,
    uv: [f32; 2],
}

/// Triangles by material; places are x right, y forward, z up, as in the `.sco`.
#[derive(Default)]
pub struct Mesh {
    vertices: Vec<Vertex>,
    triangles: Vec<([u32; 3], u16)>,
    materials: Vec<Material>,
}

impl Mesh {
    pub fn material(&mut self, m: Material) -> u16 {
        match self.materials.iter().position(|x| *x == m) {
            Some(i) => i as u16,
            None => {
                self.materials.push(m);
                (self.materials.len() - 1) as u16
            }
        }
    }

    /// A flat polygon seen from the side `normal` points to, whichever way round it is given.
    pub fn polygon(&mut self, m: u16, points: &[(DVec3, [f64; 2])], normal: DVec3) {
        let first = self.vertices.len() as u32;
        for (p, uv) in points {
            self.vertices.push(Vertex {
                p: p.as_vec3(),
                n: normal.normalize_or_zero().as_vec3(),
                uv: uv.map(|v| v as f32),
            });
        }
        for i in 1..points.len() as u32 - 1 {
            self.triangle(m, [first, first + i, first + i + 1]);
        }
    }

    /// Triangles between flat points at one height, seen from above.
    pub fn flat(&mut self, m: u16, points: &[DVec2], z: f64, triangles: &[[usize; 3]], uv: f64) {
        let first = self.vertices.len() as u32;
        for p in points {
            self.vertices.push(Vertex {
                p: p.extend(z).as_vec3(),
                n: Vec3::Z,
                uv: [(p.x * uv) as f32, (p.y * uv) as f32],
            });
        }
        for t in triangles {
            self.triangle(m, t.map(|i| first + i as u32));
        }
    }

    /// One triangle, turned so that its front is where its corners' normals point.
    fn triangle(&mut self, m: u16, mut t: [u32; 3]) {
        let v = t.map(|i| &self.vertices[i as usize]);
        let up = v[0].n + v[1].n + v[2].n;
        let face = (v[1].p - v[0].p).cross(v[2].p - v[0].p);
        if face.length_squared() < 1e-14 {
            return;
        }
        // (clockwise from the front, as Direct3D draws)
        if face.dot(up) > 0.0 {
            t.swap(1, 2);
        }
        self.triangles.push((t, m));
    }

    /// An upright box: its middle on the ground, width along x, depth along y. `uv` scales the
    /// walls' texture: repeats per metre across and up.
    #[allow(clippy::too_many_arguments)]
    pub fn cuboid(
        &mut self,
        walls: u16,
        top: u16,
        at: DVec3,
        size: DVec3,
        uv: [f64; 2],
        top_uv: f64,
    ) {
        let (w, d, h) = (size.x / 2.0, size.y / 2.0, size.z);
        let ring = [(-w, -d), (w, -d), (w, d), (-w, d)].map(DVec2::from);
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let l = (b - a).length() * uv[0];
            let v = h * uv[1];
            let n = DVec2::new((b - a).y, -(b - a).x).extend(0.0);
            self.polygon(
                walls,
                &[
                    (at + a.extend(0.0), [0.0, 0.0]),
                    (at + b.extend(0.0), [l, 0.0]),
                    (at + b.extend(h), [l, -v]),
                    (at + a.extend(h), [0.0, -v]),
                ],
                n,
            );
        }
        let lid = ring.map(|p| (at + p.extend(h), [p.x * top_uv, p.y * top_uv]));
        self.polygon(top, &lid, DVec3::Z);
    }

    /// A round post or trunk of `sides` sides.
    pub fn post(&mut self, m: u16, at: DVec3, r0: f64, r1: f64, height: f64, sides: usize) {
        let p = |i: usize, r: f64, z: f64| {
            let a = i as f64 / sides as f64 * std::f64::consts::TAU;
            at + DVec3::new(a.cos() * r, a.sin() * r, z)
        };
        for i in 0..sides {
            let mid = (i as f64 + 0.5) / sides as f64 * std::f64::consts::TAU;
            let (u, v) = (i as f64 / sides as f64, (i + 1) as f64 / sides as f64);
            self.polygon(
                m,
                &[
                    (p(i, r0, 0.0), [u, 1.0]),
                    (p(i + 1, r0, 0.0), [v, 1.0]),
                    (p(i + 1, r1, height), [v, 0.0]),
                    (p(i, r1, height), [u, 0.0]),
                ],
                DVec3::new(mid.cos(), mid.sin(), 0.0),
            );
        }
    }

    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The file. Its indices have two bytes: a mesh of more than 65535 corners has none.
    pub fn to_o3d(&self) -> Option<Vec<u8>> {
        let count = |n: usize| u16::try_from(n).ok().map(u16::to_le_bytes);
        let mut out = vec![0x84, 0x19, 1];
        let floats = |out: &mut Vec<u8>, v: &[f32]| {
            for f in v {
                out.extend_from_slice(&f.to_le_bytes());
            }
        };
        out.push(0x17);
        out.extend(count(self.vertices.len())?);
        for v in &self.vertices {
            // (the file has height second, forward third)
            floats(
                &mut out,
                &[v.p.x, v.p.z, v.p.y, v.n.x, v.n.z, v.n.y, v.uv[0], v.uv[1]],
            );
        }
        out.push(0x49);
        out.extend(count(self.triangles.len())?);
        for (t, m) in &self.triangles {
            for i in t {
                out.extend((*i as u16).to_le_bytes());
            }
            out.extend(m.to_le_bytes());
        }
        out.push(0x26);
        out.extend(count(self.materials.len())?);
        for m in &self.materials {
            let [r, g, b] = m.diffuse;
            let e = m.emissive;
            floats(
                &mut out,
                &[r, g, b, 1.0, 0.0, 0.0, 0.0, r * e, g * e, b * e, 1.0],
            );
            out.push(m.texture.len() as u8);
            out.extend_from_slice(m.texture.as_bytes());
        }
        out.push(0x79);
        for i in 0..16 {
            floats(&mut out, &[if i % 5 == 0 { 1.0 } else { 0.0 }]);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_own_reader_reads_a_box_with_its_faces_outwards() {
        let mut m = Mesh::default();
        let a = m.material(Material::textured("wall.png"));
        m.cuboid(a, a, DVec3::ZERO, DVec3::new(4.0, 6.0, 9.0), [0.1; 2], 0.1);
        let read = omsi_o3d::parse_o3d(&m.to_o3d().unwrap()).unwrap();
        assert_eq!(read.vertices.len(), 20);
        assert_eq!(read.triangles.len(), 10);
        assert_eq!(read.materials[0].texture, "wall.png");
    }
}
