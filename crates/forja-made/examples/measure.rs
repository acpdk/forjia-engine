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
