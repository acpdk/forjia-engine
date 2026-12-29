//! Experiment: how long the light around the camera takes to follow a change, and whether it ends as
//! that of a picture alone. `WHAT=one,many`, `STATS=1` and `IMAGE=1` choose what to print.
use forja_render::*;
use forja_schema::*;
fn b(p: [f32; 3], s: [f32; 3], c: [f32; 3]) -> Item {
    Item { id: 0, shape: Shape::Box, position: p, rotation: [0., 0., 0., 1.], size: s, color: c }
}
pub fn scene() -> Frame {
    let g = [0.7; 3];
    let mut f = Frame::new(
        Camera {
            position: [0., 2., 3.],
            target: [-3., 1., -4.],
            projection: Projection::Perspective { fov_degrees: 60. },
        },
        [0.; 3],
    );
    f.items = vec![
        b([0., -0.5, 0.], [300., 1., 300.], g),
        b([-4., 2., 0.], [0.3, 4., 8.], g),
        b([4., 2., 0.], [0.3, 4., 8.], g),
        b([0., 2., -4.], [8., 4., 0.3], g),
        b([0., 4., 0.], [8.3, 0.3, 8.3], g),
    ];
    // Eighty things that do not move, inside and in the street.
    for i in 0..80 {
        let i = i as f32;
        let a = i * 2.4;
        let r = 5.0 + i * 0.5;
        f.items.push(b(
            [a.cos() * r, 0.5, a.sin() * r],
            [1., 1. + i % 3., 1.],
            [0.3 + 0.6 * ((i * 0.37) % 1.), 0.6, 0.4],
        ));
    }
    f.sky = Some(Sky { top: [0.3, 0.4, 0.6], horizon: [0.5; 3], ground: [0.2; 3] });
    f.sun.color = [3.; 3];
    f.sun.direction = [0.3, 1., 0.8];
    f.look = Some(Look { bounced_light: true, contact_shade: false, ..Look::default() });
    f.tick_seconds = 1. / 60.;
    f
}
pub fn at(f: &Frame, what: &str, t: f32) -> Frame {
    let mut g = f.clone();
    let (n, s) = match what {
        "small1" => (1, 0.3),
        "one" => (1, 1.),
        "eight" => (8, 1.),
        "many" => (64, 1.),
        "far" => (0, 0.),
        _ => (0, 0.),
    };
    for i in 0..n {
        let k = i as f32;
        let a = k * 2.4 + t * 0.5;
        let r = if n == 1 { 2. } else { 1.5 + k * 0.4 };
        g.items.push(b([a.cos() * r, 1., a.sin() * r], [s; 3], [0.8, 0.2, 0.2]));
    }
    if what == "far" {
        g.items.push(b([20. + t, 1., 20.], [1.; 3], [0.8, 0.2, 0.2]));
    }
    if what == "appears" && (t * 20.) as i32 % 2 == 1 {
        g.items.insert(1, b([1., 1., -1.], [1.; 3], [0.8, 0.2, 0.2]));
    }
    if what == "camera" {
        g.camera.position[2] += t * 5.;
        g.camera.target[2] += t * 5.;
    }
    if what == "sun" {
        g.sun.direction[0] += t;
    }
    if what == "lamp" {
        g.lamps.push(PlacedLamp {
            lamp: Lamp { color: [8., 5., 2.], reach: 6., shadows: true },
            item: b([(t * 0.5).cos() * 2., 1.5, (t * 0.5).sin() * 2.], [0.1; 3], [1.; 3]),
        });
    }
    if what == "lamp" {
        let i = g.lamps[0].item;
        g.items.push(i);
    }
    g
}
/// `render_next` after a second gives all of a change at once: each picture is a whole update.
#[test]
fn causes() {
    let f = scene();
    let only = std::env::var("WHAT").ok();
    let stats = std::env::var("STATS").is_ok();
    let image = std::env::var("IMAGE").is_ok();
    for what in
        ["none", "small1", "one", "eight", "many", "far", "appears", "lamp", "camera", "sun"]
    {
        if only.as_ref().is_some_and(|it| !it.split(',').any(|it| it == what)) {
            continue;
        }
        let r = Renderer::new().unwrap();
        let (mut t, mut whole) = (vec![], vec![]);
        let mut tick = 0;
        let mut last = vec![0u32; 6];
        let mut sums = vec![0u32; 6];
        let (mut means, mut worst) = (vec![], 0u8);
        for step in 0..14 {
            let g = at(&f, what, step as f32 * 0.05);
            tick += 60;
            let g = Frame { tick, ..g };
            let s = std::time::Instant::now();
            r.render_next(&g, 64, 36).unwrap();
            if step > 1 {
                t.push(s.elapsed().as_secs_f32() * 1000.);
            }
            if stats {
                let now = r.light_stats();
                if step > 1 {
                    for k in 0..6 {
                        sums[k] += now[k] - last[k];
                    }
                }
                last = now;
            }
            let _ = (&mut last, &mut sums, stats);
            if image && step % 4 == 1 {
                tick += 60;
                let a = r.render_next(&Frame { tick, ..g.clone() }, 320, 180).unwrap();
                let c = Renderer::new().unwrap().render(&g, 320, 180).unwrap();
                let d: Vec<u8> = a.rgba.iter().zip(&c.rgba).map(|(a, b)| a.abs_diff(*b)).collect();
                means.push(d.iter().map(|&x| x as f32).sum::<f32>() / (d.len() as f32 * 0.75));
                worst = worst.max(*d.iter().max().unwrap());
            }
        }
        if !image {
            for _ in 0..5 {
                r.forget();
                tick += 60;
                let g = Frame { tick, ..at(&f, what, 0.7) };
                let s = std::time::Instant::now();
                r.render_next(&g, 64, 36).unwrap();
                whole.push(s.elapsed().as_secs_f32() * 1000.);
            }
            whole.sort_by(f32::total_cmp);
        }
        t.sort_by(f32::total_cmp);
        print!("CAUSES {what:8}");
        if !image {
            print!(
                " update {:6.1}  worst {:6.1}  whole {:6.1} ms",
                t[t.len() / 2],
                t[t.len() - 1],
                whole[2]
            );
        } else {
            print!(" diff {:.3} worst {worst}", means.iter().sum::<f32>() / means.len() as f32);
        }
        if stats {
            print!(
                "  % of cells {:.0} traced {:.0} reread {:.0} changed {:.0} bounced {:.0} final {:.0}",
                sums[0] as f32 / 1228.8,
                sums[1] as f32 / 1228.8,
                sums[2] as f32 / 1228.8,
                sums[3] as f32 / 1228.8,
                sums[4] as f32 / 1228.8,
                sums[5] as f32 / 1228.8
            );
        }
        println!();
    }
}
