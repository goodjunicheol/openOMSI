//! Collision damage on a vehicle instance, from the hits the simulation recorded: cracks
//! over its broken glass, scratches over its paint (overlays lying on its meshes), dents
//! in its body and panes fallen out (copies of its own meshes). The shapes themselves are
//! `omsi_geometry::damage`'s.
use crate::scene::*;
use omsi_geometry::damage::{self as shape, Glass};
use omsi_render::{Renderer, Scene};
use omsi_sim::vehicle::{BodyMark, BrokenGlass};
use std::time::{Duration, Instant};

/// What a frame of the game gives to new damage: a crash's marks come over a few frames.
pub const DAMAGE_BUDGET: Duration = Duration::from_millis(2);

/// Draw all the damage `vehicle` took since.
pub fn sync_vehicle_damage(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &mut VehicleRender,
) {
    sync_vehicle_damage_within(renderer, scene, vehicle, render, Duration::MAX);
}

/// As [`sync_vehicle_damage`]; past `budget` the rest waits for the next call.
pub fn sync_vehicle_damage_within(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &mut VehicleRender,
    budget: Duration,
) {
    let start = Instant::now();
    let local = |m: usize| vehicle.mesh_local_transform(m);
    // (not a layer faded out: the rain films on a dry day are panes switched on too)
    let on = |m: usize| {
        vehicle
            .mesh_props
            .get(m)
            .is_some_and(|p| p.visible && p.slot_alpha.iter().any(|a| *a > 0.01))
    };
    place_cracks(renderer, scene, render, vehicle.position, local, Some(&on));
    // (edited build: the dents first - a pane pushed in by the blow cracks where it went)
    while let Some(mark) = vehicle.next_body_mark() {
        let local = |m: usize| vehicle.mesh_local_transform(m);
        add_mark(
            renderer,
            scene,
            render,
            &vehicle.ty,
            vehicle.position,
            &mark,
            local,
        );
        if start.elapsed() >= budget {
            return;
        }
    }
    while let Some(glass) = vehicle.next_broken_glass() {
        let Some(transform) = vehicle.mesh_transforms.get(glass.mesh) else {
            continue;
        };
        let glass = BrokenGlass {
            point: transform.inverse().transform_point3(glass.point),
            ..glass
        };
        let local = vehicle.mesh_local_transform(glass.mesh);
        add_crack(
            renderer,
            scene,
            render,
            &vehicle.ty,
            vehicle.position,
            &glass,
            local,
        );
        if start.elapsed() >= budget {
            return;
        }
    }
    while let Some(mark) = vehicle.next_body_mark() {
        let local = |m: usize| vehicle.mesh_local_transform(m);
        add_mark(
            renderer,
            scene,
            render,
            &vehicle.ty,
            vehicle.position,
            &mark,
            local,
        );
        if start.elapsed() >= budget {
            return;
        }
    }
}

/// The overlays a vehicle has (cracks, scratches), where its meshes are (`local`: a mesh's
/// transform relative to `position`) and shown with them.
pub(crate) fn place_cracks(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &VehicleRender,
    position: glam::DVec3,
    local: impl Fn(usize) -> glam::Mat4,
    switched_on: Option<&dyn Fn(usize) -> bool>,
) {
    for &(mesh, instance, _) in &render.glass_cracks {
        renderer.set_transform(scene, instance, position, local(mesh));
        // shown with the mesh it lies on: a bus's inner and outer window meshes (one for the
        // cab view, one for outside) both crack, and drawn always, both crack stars showed
        let shown = |m: usize| {
            render
                .instances
                .get(m)
                .is_none_or(|&i| scene.instances[i].visible)
        };
        let mut visible = shown(mesh);
        // (edited build) a crack on a pane its model switches on is drawn from both sides
        // of the bus, whichever view draws the pane: a bus's windscreen is two meshes (one
        // for the cab view, one for outside), each with its own web of cracks, and from
        // inside both showed while outside only the outer one did - the same blow looked
        // half as broken from outside
        if let Some(on) = switched_on {
            visible = visible || on(mesh);
        }
        // (edited build) a crack on a pane only the cab view draws - a bus's inside window
        // mesh - is drawn from outside too, unless a crack on a pane drawn now lies there
        // (the outside mesh's own): a windscreen cracked from inside showed nothing outside
        if !visible {
            if let Some((_, at, _)) = render.crack_marks.iter().find(|c| c.0 == instance) {
                let here = local(mesh).transform_point3(*at);
                visible = !render.crack_marks.iter().any(|(other, p, _)| {
                    *other != instance
                        && render
                            .glass_cracks
                            .iter()
                            .find(|g| g.1 == *other)
                            .is_some_and(|g| {
                                shown(g.0) && local(g.0).transform_point3(*p).distance(here) < 1.2
                            })
                });
            }
        }
        // (an overlay has three or four materials: their alpha is copied onto the stack, not
        // into a fresh vector for every overlay of every car each frame)
        let own = &scene.instances[instance].slot_alpha;
        let mut buf = [1.0f32; 4];
        if own.len() <= buf.len() {
            let n = own.len();
            buf[..n].copy_from_slice(own);
            renderer.set_params(scene, instance, &buf[..n], visible, &[]);
        } else {
            let alpha = own.clone();
            renderer.set_params(scene, instance, &alpha, visible, &[]);
        }
    }
}

/// An overlay's materials (`omsi_geometry::damage`'s slots: dark, bright, frost, rub),
/// lit as the surface they lie on: a crack shows by the light it scatters, and drawn unlit
/// its pale lines glowed at night.
fn overlay_materials<const N: usize>(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    colors: [[f32; 4]; N],
) -> Vec<omsi_render::MaterialId> {
    let mats: Vec<_> = colors
        .into_iter()
        .map(|c| renderer.add_material(scene, None, omsi_render::AlphaMode::Blend, c, false))
        .collect();
    render.own_materials.extend(mats.iter().copied());
    mats
}

/// A pane of mesh `glass.mesh` broken at `glass.point` (in the mesh's frame): its crack
/// overlay made (`local`: the mesh's transform relative to `position`).
pub(crate) fn add_crack(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    position: glam::DVec3,
    glass: &BrokenGlass,
    local: glam::Mat4,
) {
    // (edited build: on the pane as it is now - a windscreen pushed in cracks where it went)
    let dented = render
        .damaged
        .iter()
        .find(|(m, _, _)| *m == glass.mesh)
        .map(|(_, _, d)| d.clone());
    let Some(pane) = dented.or_else(|| ty.mesh_data(glass.mesh).map(|d| d.into_owned())) else {
        return;
    };
    let data = shape::glass_crack_mesh(&pane, glass.seed, glass.point, glass.energy, glass.glass);
    // (edited build) for the log: which pane, and whether anything was made on it
    let name = ty
        .meshes
        .get(glass.mesh)
        .map(|m| m.file.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shown = render
        .instances
        .get(glass.mesh)
        .is_some_and(|&i| scene.instances[i].visible);
    log::info!(
        "damage: crack on {name}: {} triangles, pane drawn now: {shown}",
        data.indices.len() / 3
    );
    if data.indices.is_empty() {
        return;
    }
    let data = both_faces(data);
    let colors = match glass.glass {
        Glass::Laminated => [
            [0.025, 0.095, 0.13, 1.0],
            [0.72, 0.94, 1.0, 1.0],
            [0.86, 0.93, 0.95, 0.55],
        ],
        // (the crumbs' faces catch the light all over: the pane goes milky)
        Glass::Tempered => [
            [0.05, 0.11, 0.13, 0.9],
            [0.82, 0.93, 0.96, 0.85],
            [0.8, 0.88, 0.9, 0.38],
        ],
    };
    let mats = overlay_materials(renderer, scene, render, colors);
    let id = renderer.add_mesh(scene, &data);
    let instance = renderer.add_instance(scene, id, position, local, mats);
    render.glass_cracks.push((glass.mesh, instance, id));
    render.crack_marks.push((instance, glass.point, data));
}

/// (edited build) A crack overlay on both faces of its pane: made just off one face, it lay
/// behind a tinted pane seen from the other side - a bus's windscreen cracked, and from
/// outside nothing showed. The copy lies as far off the other face.
fn both_faces(mut data: omsi_geometry::MeshData) -> omsi_geometry::MeshData {
    let n = data.positions.len();
    if n == 0 || data.normals.len() != n {
        return data;
    }
    // (the overlay lies at most 0.6 mm off the pane: 1.2 mm back puts the copy as far off
    // the other side)
    for k in 0..n {
        let normal = data.normals[k].normalize_or_zero();
        data.positions.push(data.positions[k] - normal * 0.0012);
        data.normals.push(-normal);
        data.uvs.push(data.uvs.get(k).copied().unwrap_or_default());
    }
    let ranges = std::mem::take(&mut data.ranges);
    let indices = std::mem::take(&mut data.indices);
    for (first, count, slot) in ranges {
        let tris = &indices[first as usize..(first + count) as usize];
        let start = data.indices.len() as u32;
        data.indices.extend_from_slice(tris);
        // (the copy's faces turned round, as they face the other way)
        for t in tris.chunks_exact(3) {
            data.indices.extend([t[0] + n as u32, t[2] + n as u32, t[1] + n as u32]);
        }
        data.ranges.push((start, count * 2, slot));
    }
    data
}

/// What a vehicle's body took: a dent, a scratch, a pane fallen out, or all of it mended.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_mark(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    position: glam::DVec3,
    mark: &BodyMark,
    local: impl Fn(usize) -> glam::Mat4,
) {
    match mark {
        BodyMark::Dent(d) => {
            add_dent(renderer, scene, render, ty, d);
        }
        BodyMark::Scratch(s) => {
            add_scratch(renderer, scene, render, ty, position, s, local(s.mesh));
        }
        BodyMark::PaneLost { mesh, point } => lose_pane(renderer, scene, render, ty, *mesh, *point),
        BodyMark::Repaired => repair(renderer, scene, render),
    }
}

/// A dent in mesh `d.mesh`, which is drawn from a copy of this vehicle's own from the first
/// dent that moves any of it.
fn add_dent(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    d: &omsi_sim::vehicle::VehicleDent,
) {
    if ty.meshes.get(d.mesh).is_none_or(|m| !m.skin.is_empty()) {
        return;
    }
    // (as the first upload had it: the glass keeps its snow's coordinates in metres)
    let Some(rest) = omsi_scene::gpu_mesh_of(ty, d.mesh) else {
        return;
    };
    // (edited build) the cracks over a pane go in with it
    for k in 0..render.glass_cracks.len() {
        let (m, instance, id) = render.glass_cracks[k];
        if m != d.mesh {
            continue;
        }
        if let Some((_, _, data)) = render.crack_marks.iter_mut().find(|c| c.0 == instance) {
            if shape::apply_dent(data, None, &d.dent) {
                renderer.update_mesh(scene, id, &data.positions, &data.normals, &data.uvs);
            }
        }
    }
    if let Some((_, id, data)) = render.damaged.iter_mut().find(|(m, _, _)| *m == d.mesh) {
        if shape::apply_dent(data, Some(&rest), &d.dent) {
            renderer.update_mesh(scene, *id, &data.positions, &data.normals, &data.uvs);
        }
        return;
    }
    let Some(&instance) = render.instances.get(d.mesh) else {
        return;
    };
    let mut data = rest.clone();
    if !shape::apply_dent(&mut data, Some(&rest), &d.dent) {
        return;
    }
    let original = scene.instances[instance].mesh;
    render.damage_originals.push((d.mesh, original));
    let id = renderer.add_mesh(scene, &data);
    renderer.set_instance_mesh(scene, instance, id);
    render.damaged.push((d.mesh, id, data));
}

/// A scratch on mesh `s.mesh`, added to that mesh's scratch layer (one overlay a mesh,
/// made anew with each scratch it takes).
fn add_scratch(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    position: glam::DVec3,
    s: &omsi_sim::vehicle::VehicleScratch,
    local: glam::Mat4,
) {
    // (on the body as it is now: a dented panel is scratched where it was pushed to)
    let dented = render.damaged.iter().find(|(m, _, _)| *m == s.mesh);
    let mut fresh = match dented {
        Some((_, _, data)) => shape::scratch_mesh(data, &s.scratch),
        None => match ty.mesh_data(s.mesh) {
            Some(data) => shape::scratch_mesh(&data, &s.scratch),
            None => return,
        },
    };
    if fresh.indices.is_empty() {
        return;
    }
    let layer = render.glass_cracks.iter().position(|&(m, instance, _)| {
        m == s.mesh && render.scratch_layers.iter().any(|(i, _)| *i == instance)
    });
    match layer {
        Some(k) => {
            let (_, instance, old) = render.glass_cracks[k];
            let Some(data) = render
                .scratch_layers
                .iter_mut()
                .find(|(i, _)| *i == instance)
                .map(|(_, d)| d)
            else {
                return;
            };
            // (a layer grown past what is worth drawing takes no more)
            if data.positions.len() > 120_000 {
                return;
            }
            append(data, &fresh);
            let id = renderer.add_mesh(scene, data);
            renderer.set_instance_mesh(scene, instance, id);
            renderer.free_mesh(scene, old);
            render.glass_cracks[k].2 = id;
        }
        None => {
            // gouged paint, bare metal, the scuffed band round them, the dark rub mark
            let colors = [
                [0.11, 0.1, 0.09, 0.85],
                [0.74, 0.74, 0.72, 0.92],
                [0.5, 0.49, 0.47, 0.3],
                [0.045, 0.042, 0.038, 0.13],
            ];
            let mats = overlay_materials(renderer, scene, render, colors);
            // (an instance keeps the slots of its first mesh: a later scratch may need this one)
            if fresh.ranges.iter().all(|r| r.2 != shape::SLOT_RUB) {
                let first = fresh.indices.len() as u32;
                fresh.indices.extend([0; 3]);
                fresh.ranges.push((first, 3, shape::SLOT_RUB));
            }
            let id = renderer.add_mesh(scene, &fresh);
            let instance = renderer.add_instance(scene, id, position, local, mats);
            render.glass_cracks.push((s.mesh, instance, id));
            render.scratch_layers.push((instance, fresh));
        }
    }
}

/// `more`'s faces added to `mesh`, slot by slot.
fn append(mesh: &mut omsi_geometry::MeshData, more: &omsi_geometry::MeshData) {
    let mut by_slot: Vec<(u32, Vec<u32>)> = Vec::new();
    let mut take = |m: &omsi_geometry::MeshData, base: u32| {
        for &(first, count, slot) in &m.ranges {
            let list = match by_slot.iter_mut().find(|(s, _)| *s == slot) {
                Some((_, l)) => l,
                None => {
                    by_slot.push((slot, Vec::new()));
                    &mut by_slot.last_mut().expect("just pushed").1
                }
            };
            let range = first as usize..(first + count) as usize;
            list.extend(m.indices[range].iter().map(|i| i + base));
        }
    };
    take(mesh, 0);
    take(more, mesh.positions.len() as u32);
    mesh.positions.extend_from_slice(&more.positions);
    mesh.normals.extend_from_slice(&more.normals);
    mesh.uvs.extend_from_slice(&more.uvs);
    by_slot.sort_by_key(|(s, _)| *s);
    mesh.indices.clear();
    mesh.ranges.clear();
    for (slot, list) in by_slot {
        let first = mesh.indices.len() as u32;
        mesh.ranges.push((first, list.len() as u32, slot));
        mesh.indices.extend(list);
    }
}

/// Nothing to draw: one triangle of no size.
fn nothing() -> omsi_geometry::MeshData {
    omsi_geometry::MeshData {
        positions: vec![glam::Vec3::ZERO; 3],
        normals: vec![glam::Vec3::Z; 3],
        uvs: vec![glam::Vec2::ZERO; 3],
        ranges: vec![(0, 3, 0)],
        indices: vec![0, 1, 2],
        one_sided: false,
    }
}

/// A shattered pane fell out: the pane of mesh `mesh` round `point` (the mesh's frame) and
/// the cracks over it are not drawn any more; the mesh's other windows stay.
fn lose_pane(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    mesh: usize,
    point: glam::Vec3,
) {
    let Some(&instance) = render.instances.get(mesh) else {
        return;
    };
    let current = match render.damaged.iter().find(|(m, _, _)| *m == mesh) {
        Some((_, _, data)) => Some(data.clone()),
        None => omsi_scene::gpu_mesh_of(ty, mesh),
    };
    let Some(current) = current else {
        return;
    };
    let mut left = shape::without_pane(&current, point);
    if left.indices.is_empty() {
        left = nothing();
    }
    let id = renderer.add_mesh(scene, &left);
    match render.damaged.iter().position(|(m, _, _)| *m == mesh) {
        Some(k) => {
            let old = render.damaged[k].1;
            renderer.set_instance_mesh(scene, instance, id);
            renderer.free_mesh(scene, old);
            render.damaged[k] = (mesh, id, left);
        }
        None => {
            let original = scene.instances[instance].mesh;
            render.damage_originals.push((mesh, original));
            renderer.set_instance_mesh(scene, instance, id);
            render.damaged.push((mesh, id, left));
        }
    }
    // (a mesh's glass breaks once: its cracks are those of this pane)
    for k in 0..render.glass_cracks.len() {
        let (m, crack, old) = render.glass_cracks[k];
        if m != mesh || render.scratch_layers.iter().any(|(i, _)| *i == crack) {
            continue;
        }
        let id = renderer.add_mesh(scene, &nothing());
        renderer.set_instance_mesh(scene, crack, id);
        renderer.free_mesh(scene, old);
        render.glass_cracks[k].2 = id;
        render.crack_marks.retain(|c| c.0 != crack);
    }
}

/// Everything mended: the model's own meshes drawn again and the overlays gone.
fn repair(renderer: &Renderer, scene: &mut Scene, render: &mut VehicleRender) {
    for (mesh, original) in std::mem::take(&mut render.damage_originals) {
        let Some(&instance) = render.instances.get(mesh) else {
            continue;
        };
        renderer.set_instance_mesh(scene, instance, original);
        if let Some(k) = render.damaged.iter().position(|(m, _, _)| *m == mesh) {
            let (_, id, _) = render.damaged.remove(k);
            renderer.free_mesh(scene, id);
        }
    }
    for (_, instance, mesh) in std::mem::take(&mut render.glass_cracks) {
        let materials = scene.instances[instance].materials.clone();
        render.own_materials.retain(|m| !materials.contains(m));
        renderer.remove_instance(scene, instance);
        renderer.free_mesh(scene, mesh);
    }
    render.scratch_layers.clear();
    render.crack_marks.clear();
}

pub(crate) fn carry_damage(
    renderer: &Renderer,
    scene: &mut Scene,
    from: &mut VehicleRender,
    to: &mut VehicleRender,
) {
    for (mesh, id, data) in std::mem::take(&mut from.damaged) {
        match to.instances.get(mesh) {
            Some(&instance) => {
                renderer.set_instance_mesh(scene, instance, id);
                to.damaged.push((mesh, id, data));
                if let Some(k) = from.damage_originals.iter().position(|(m, _)| *m == mesh) {
                    to.damage_originals.push(from.damage_originals.remove(k));
                }
            }
            None => from.damaged.push((mesh, id, data)),
        }
    }
    for crack in std::mem::take(&mut from.glass_cracks) {
        let materials = &scene.instances[crack.1].materials;
        from.own_materials.retain(|m| !materials.contains(m));
        to.own_materials.extend(materials.iter().copied());
        to.glass_cracks.push(crack);
    }
    to.scratch_layers.append(&mut from.scratch_layers);
    to.crack_marks.append(&mut from.crack_marks);
}

#[cfg(test)]
mod vehicle_damage_tests {
    use super::*;

    #[test]
    fn a_crack_lies_on_both_faces_of_its_pane() {
        let one = omsi_geometry::MeshData {
            positions: vec![glam::Vec3::new(0.0, 0.0, 0.0005), glam::Vec3::new(1.0, 0.0, 0.0005), glam::Vec3::new(0.0, 1.0, 0.0005)],
            normals: vec![glam::Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            ranges: vec![(0, 3, 0)],
            indices: vec![0, 1, 2],
            one_sided: false,
        };
        let two = both_faces(one);
        assert_eq!(two.positions.len(), 6);
        assert_eq!(two.ranges, [(0, 6, 0)]);
        assert!(two.positions[3].z < 0.0 && (two.positions[3].z + 0.0007).abs() < 1e-6);
        assert_eq!(&two.indices[3..], &[3, 5, 4]);
        assert_eq!(two.normals[4], -glam::Vec3::Z);
    }

    #[test]
    fn a_layer_takes_more_faces_slot_by_slot() {
        let tri = |slot: u32, z: f32| omsi_geometry::MeshData {
            positions: vec![glam::Vec3::new(0.0, 0.0, z); 3],
            normals: vec![glam::Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            ranges: vec![(0, 3, slot)],
            indices: vec![0, 1, 2],
            one_sided: false,
        };
        let mut layer = tri(1, 0.0);
        append(&mut layer, &tri(0, 1.0));
        append(&mut layer, &tri(1, 2.0));
        assert_eq!(layer.positions.len(), 9);
        assert_eq!(layer.ranges, [(0, 3, 0), (3, 6, 1)]);
        assert_eq!(&layer.indices[..3], &[3, 4, 5]);
        assert_eq!(&layer.indices[3..], &[0, 1, 2, 6, 7, 8]);
    }
}
