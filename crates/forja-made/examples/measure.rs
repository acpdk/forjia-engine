//! Tells how long a program takes to become triangles, and how much work a pixel of it is.
#![allow(
    clippy::disallowed_types,
    clippy::unwrap_used,
    clippy::print_stdout,
    missing_docs,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
use std::time::Instant;

fn main() {
    for file in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&file).unwrap();
        let start = Instant::now();
        let made = match forja_made::Made::read(&text, 0.0) {
            Ok(it) => it,
            Err(it) => return println!("{file}: {it:?}"),
        };
        let read = start.elapsed().as_secs_f32() * 1000.0;
        let [shape, pixel, noises] = made.work();
        println!(
            "{file}: read {read:.1} ms, {shape} operations a distance, {pixel} and {noises} noises a pixel, {} bytes of WGSL",
            made.wgsl().len()
        );
        touched(&made);
        parts(&made);
        for cells in [30_000, 500_000] {
            let start = Instant::now();
            match made.model(cells) {
                Ok(model) => {
                    println!(
                        "  up to {cells}: {:.0} ms, {} triangles, {:.1} MB, {:?}",
                        start.elapsed().as_secs_f32() * 1000.0,
                        model.triangles(),
                        model.graphics_bytes() as f32 / 1e6,
                        (model.bounds[1] - model.bounds[0]).to_array(),
                    );
                    // How far the middles of its triangles are from the surface with all its detail.
                    let mesh = &model.meshes[0];
                    let at = |it: u32| mesh.vertices[it as usize].position;
                    let middles: Vec<_> = mesh
                        .indices
                        .chunks(3)
                        .step_by(7)
                        .map(|it| (at(it[0]) + at(it[1]) + at(it[2])) / 3.0)
                        .collect();
                    let start = Instant::now();
                    let mut far: Vec<_> = made
                        .distances(&middles, 0.0005)
                        .iter()
                        .map(|it| it.abs() * 1000.0)
                        .collect();
                    let each = start.elapsed().as_secs_f32() * 1e6 / middles.len() as f32;
                    far.sort_by(f32::total_cmp);
                    let part = |it: usize| far[far.len() * it / 1000];
                    println!(
                        "    from the true surface: half under {:.1} mm, 99% under {:.1} mm, the worst {:.1} mm; {each:.1} us a distance",
                        part(500),
                        part(990),
                        far[far.len() - 1]
                    );
                }
                Err(it) => println!("  up to {cells}: {it:?}"),
            }
        }
    }
}

/// How close what others touch is to the surface. Nine places of each triangle, by its area.
fn touched(made: &forja_made::Made) {
    {
        let start = Instant::now();
        let Ok(forja_made::Solid { corners, triangles, .. }) = made.solid(500_000) else { return };
        let took = start.elapsed().as_secs_f32() * 1000.0;
        let mut places = Vec::new();
        for triangle in &triangles {
            let [a, b, c] = triangle.map(|it| corners[it as usize]);
            let area = (b - a).cross(c - a).length() / 2.0;
            for (x, y) in [
                (0.33, 0.33),
                (0.1, 0.1),
                (0.8, 0.1),
                (0.1, 0.8),
                (0.45, 0.45),
                (0.1, 0.45),
                (0.45, 0.1),
            ] {
                places.push((a + (b - a) * x + (c - a) * y, area));
            }
        }
        let at: Vec<_> = places.iter().map(|it| it.0).collect();
        let far = made.distances(&at, 0.0005);
        let mut far: Vec<_> =
            far.iter().zip(&places).map(|(far, it)| (far.abs() * 1000.0, it.1)).collect();
        far.sort_by(|a, b| a.0.total_cmp(&b.0));
        let whole: f32 = far.iter().map(|it| it.1).sum();
        let part = |share: f32| {
            let mut sum = 0.0;
            far.iter()
                .find(|it| {
                    sum += it.1;
                    sum >= whole * share
                })
                .map_or(0.0, |it| it.0)
        };
        println!(
            "  touched: {} triangles in {took:.0} ms; half under {:.1} mm, 90% {:.1}, 99% {:.1}",
            triangles.len(),
            part(0.5),
            part(0.9),
            part(0.99)
        );
    }
}

/// How close the solids that fill the thing are to its surface.
fn parts(made: &forja_made::Made) {
    let Ok(forja_made::Solid { corners, triangles, .. }) = made.solid(500_000) else { return };
    let start = Instant::now();
    let parts =
        forja_pieces::parts_of(&corners, &triangles, &|places| made.distances(places, 0.01));
    let took = start.elapsed().as_secs_f32() * 1000.0;
    let sides: usize = parts.iter().map(|it| it.faces.len()).sum();
    // How far their flat sides stick out, and how far under the surface they stay.
    let out: Vec<_> = parts
        .iter()
        .flat_map(|it| &it.faces)
        .flat_map(|it| it.triangles())
        .map(|[a, b, c]| (a + b + c) / 3.0)
        .collect();
    let mut out: Vec<_> = made.distances(&out, 0.0005).iter().map(|it| it.max(0.0)).collect();
    let far = |corner: glam::Vec3| {
        let of_part = |it: &forja_pieces::Cell| {
            let far = it.faces.iter().map(|it| it.normal.dot(corner - it.corners[0]));
            far.fold(f32::NEG_INFINITY, f32::max)
        };
        parts.iter().map(of_part).fold(f32::INFINITY, f32::min).max(0.0)
    };
    let mut under: Vec<_> = corners.iter().step_by(9).map(|it| far(*it)).collect();
    print!("  {} solids with {sides} sides in {took:.0} ms;", parts.len());
    for (name, far) in [("stick out", &mut out), ("stay under", &mut under)] {
        far.sort_by(f32::total_cmp);
        let part = |it: usize| far[(far.len() - 1) * it / 100] * 1000.0;
        print!(
            " {name}: half {:.1} mm, 90% {:.1} mm, the worst {:.1} mm;",
            part(50),
            part(90),
            part(100)
        );
    }
    println!();
}
