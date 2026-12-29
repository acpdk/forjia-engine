//! Experiment: what surfaces remember. `WHAT` chooses the scene, `DO` what to measure and `OUT` where
//! pictures go. The `FORJA_*` variables are in `surfaces.rs`.
use forja_render::*;
use forja_schema::*;
fn b(p: [f32; 3], s: [f32; 3], c: [f32; 3]) -> Item {
    Item { id: 0, shape: Shape::Box, position: p, rotation: [0., 0., 0., 1.], size: s, color: c }
}
/// A house of 8 metres open to a street, with small things in it.
fn scene() -> Frame {
    let g = [0.75; 3];
    let mut f = Frame::new(
        Camera {
            position: [1.5, 1.8, 3.6],
            target: [-1.5, 0.7, -2.],
            projection: Projection::Perspective { fov_degrees: 60. },
        },
        [0.; 3],
    );
    f.items = vec![
        b([0., -0.5, 0.], [300., 1., 300.], g),
        b([-4., 2., 0.], [0.3, 4., 8.], [0.8, 0.25, 0.2]),
        b([4., 2., 0.], [0.3, 4., 8.], [0.2, 0.6, 0.25]),
        b([0., 2., -4.], [8., 4., 0.3], g),
        b([0., 4., 0.], [8.3, 0.3, 8.3], g),
        // A table, shelves and what is on them.
        b([-1., 0.75, -1.2], [1.6, 0.06, 0.9], [0.6, 0.45, 0.3]),
        b([-1.7, 0.36, -1.5], [0.07, 0.72, 0.07], [0.6, 0.45, 0.3]),
        b([-0.3, 0.36, -1.5], [0.07, 0.72, 0.07], [0.6, 0.45, 0.3]),
        b([-1.7, 0.36, -0.9], [0.07, 0.72, 0.07], [0.6, 0.45, 0.3]),
        b([-0.3, 0.36, -0.9], [0.07, 0.72, 0.07], [0.6, 0.45, 0.3]),
        b([-1.3, 0.88, -1.2], [0.2; 3], [0.9, 0.9, 0.3]),
        b([-2.5, 1., -3.6], [2., 0.06, 0.5], g),
        b([-2.5, 1.5, -3.6], [2., 0.06, 0.5], g),
        b([-2.5, 2., -3.6], [2., 0.06, 0.5], g),
        b([1.2, 0.5, -2.], [1.; 3], [0.7; 3]),
        b([1.2, 1.2, -2.], [0.4; 3], [0.3, 0.4, 0.9]),
        b([-3., 0.25, 0.8], [0.5; 3], [0.8; 3]),
    ];
    let ball = |p, s: f32| Item { shape: Shape::Ball, ..b(p, [s; 3], [0.8; 3]) };
    f.items.push(ball([0.3, 0.3, -0.4], 0.6));
    f.items.push(ball([-0.7, 0.88, -1.1], 0.2));
    f.sky = Some(Sky { top: [0.25, 0.35, 0.6], horizon: [0.45; 3], ground: [0.2; 3] });
    f.sun.color = [1.6; 3];
    f.sun.shadows = true;
    f.sun.direction = [0.5, 1., 0.45];
    f.look = Some(Look { bounced_light: true, contact_shade: true, ..Look::default() });
    f.tick_seconds = 1. / 60.;
    f
}
fn at(f: &Frame, what: &str, t: f32) -> Frame {
    let mut g = f.clone();
    match what {
        "cube" => g.items.push(b([-1.5 + t, 0.4, 0.8], [0.8; 3], [0.8, 0.2, 0.2])),
        "many" => {
            for i in 0..64 {
                let (k, a) = (i as f32, i as f32 * 2.4 + t);
                let r = 0.8 + k * 0.05;
                g.items.push(b(
                    [a.cos() * r, 0.3 + 0.03 * k, a.sin() * r],
                    [0.25; 3],
                    [0.8, 0.2, 0.2],
                ));
            }
        }
        "camera" => {
            g.camera.position[0] -= t * 1.5;
            g.camera.target[0] += t * 2.;
        }
        "walk" => {
            g.camera.position[2] += t * 5.;
            g.camera.target[2] += t * 5.;
        }
        // Forty statues and chests of thousands of triangles.
        "models" | "modelcube" | "modelcam" => {
            for i in 0..40 {
                let (k, a) = (i as f32, i as f32 * 2.4);
                let r = 1. + k * 0.11;
                let model = ["bust", "chest", "barrel"][i % 3];
                let item = Item {
                    size: [1.; 3],
                    ..b([a.cos() * r, 0., a.sin() * r - 0.5], [1.; 3], [1.; 3])
                };
                g.models.push(PlacedModel {
                    model: model.into(),
                    animation: None,
                    expression: Default::default(),
                    item,
                });
            }
            if what == "modelcam" {
                g.camera.position[0] -= t * 1.5;
                g.camera.target[0] += t * 2.;
            }
            if what == "modelcube" {
                g.items.push(b([-1.5 + t, 0.4, 1.8], [0.5; 3], [0.8, 0.2, 0.2]));
            }
        }
        "sun" => g.sun.direction[0] += t * 0.5,
        "lamp" => g.lamps.push(PlacedLamp {
            lamp: Lamp { color: [12., 5., 2.], reach: 8., shadows: true },
            item: b([1.5, 2.5, 0.5], [0.05; 3], [1.; 3]),
        }),
        _ => (),
    }
    g
}
fn save(name: &str, i: &Image) {
    if let Ok(out) = std::env::var("OUT") {
        let mut bytes = format!("P6\n{} {}\n255\n", i.width, i.height).into_bytes();
        bytes.extend(i.rgba.chunks(4).flat_map(|it| it[..3].to_vec()));
        std::fs::write(format!("{out}/{name}.ppm"), bytes).unwrap();
    }
}
#[test]
fn surfaces() {
    let var = |name: &str, usual: &str| std::env::var(name).unwrap_or(usual.into());
    let (what, tag) = (var("WHAT", "none"), var("TAG", "x"));
    let (w, h) = (var("W", "640").parse().unwrap(), var("H", "360").parse().unwrap());
    let f = scene();
    let mut r = Renderer::new().unwrap();
    let mut models: std::collections::BTreeMap<String, forja_assets::Model> = Default::default();
    if what.contains("model") {
        let folder = "/mnt/project-files/graficos/referencia/glb/";
        for (name, file) in
            [("bust", "marble_bust_01"), ("chest", "treasure_chest"), ("barrel", "wine_barrel_01")]
        {
            let bytes = std::fs::read(format!("{folder}{file}.glb")).unwrap();
            models.insert(name.into(), forja_assets::Model::from_glb(&bytes).unwrap());
        }
        let looks = vec![f.look.clone().unwrap()];
        r.load(&Art { models: models.clone(), looks, ..Art::default() }).unwrap();
    }
    match &var("DO", "alone")[..] {
        "alone" => {
            for what in what.split(',') {
                let s = std::time::Instant::now();
                let i = r.render(&at(&f, what, var("T", "0.5").parse().unwrap()), w, h).unwrap();
                save(&format!("{tag}-{what}"), &i);
                if let Ok(to) = std::env::var("DUMP") {
                    let all = r.surface_pieces();
                    std::fs::write(
                        to,
                        all.iter().flat_map(|it| it.to_le_bytes()).collect::<Vec<u8>>(),
                    )
                    .unwrap();
                }
                println!(
                    "ALONE {what} {:.0} ms {:?}",
                    s.elapsed().as_secs_f32() * 1000.,
                    r.surface_stats()
                );
            }
        }
        // The right light, from the judge.
        "judge" => {
            for what in what.split(',') {
                let t: f32 = var("T", "0.5").parse().unwrap();
                let g = at(&f, what, t);
                let paths = var("PATHS", "256").parse().unwrap();
                let right = forja_judge::Judge::new(&g, &models).picture(w, h, paths);
                let rgba = right.light.iter().flat_map(|it| {
                    let c = forja_judge::shown(*it, g.look.as_ref());
                    [c.x, c.y, c.z, 255.].map(|it| it.clamp(0., 255.) as u8)
                });
                save(
                    &format!("{tag}-{what}"),
                    &Image { width: w, height: h, rgba: rgba.collect() },
                );
            }
        }
        // Pictures one after another, of which some are kept.
        "play" => {
            let keep: Vec<usize> =
                var("KEEP", "").split(',').filter_map(|it| it.parse().ok()).collect();
            let from: usize = var("FROM", "20").parse().unwrap();
            let to: usize = var("TO", "60").parse().unwrap();
            let is_switch = what == "lamp";
            let mut sums: Vec<(String, Vec<f32>)> = vec![];
            let mut stats = vec![];
            for k in 0..to {
                // Before `from` everything is still; a lamp is on until then.
                let t = k.saturating_sub(from) as f32 / 60.;
                let mut g = if is_switch {
                    at(&f, if k < from { "lamp" } else { "none" }, 0.)
                } else {
                    at(&f, &what, t)
                };
                g.tick = k as u64;
                if keep.contains(&k) {
                    save(&format!("{tag}-{what}-{k}"), &r.render_next(&g, w, h).unwrap());
                } else if let Some(times) = r.draw_in_stages(&g, w, h).unwrap() {
                    if k > from {
                        let mut all = 0.;
                        for (name, time) in times {
                            let ms = time.as_secs_f32() * 1000.;
                            all += ms;
                            match sums.iter_mut().find(|it| it.0 == name) {
                                Some(it) => it.1.push(ms),
                                None => sums.push((name.into(), vec![ms])),
                            }
                        }
                        match sums.iter_mut().find(|it| it.0 == "all") {
                            Some(it) => it.1.push(all),
                            None => sums.push(("all".into(), vec![all])),
                        }
                    }
                }
                if k > from {
                    stats.push(r.surface_stats());
                }
            }
            for (name, mut t) in sums {
                t.sort_by(f32::total_cmp);
                println!(
                    "PLAY {tag} {what} {name:18} mean {:6.1} most {:6.1}",
                    t.iter().sum::<f32>() / t.len() as f32,
                    t[t.len() - 1]
                );
            }
            if stats.iter().all(|it| it.len() == 8) {
                for (k, name) in
                    ["urgent", "later", "seen", "rays", "made", "done", "lost"].iter().enumerate()
                {
                    let all: Vec<u32> = stats.iter().map(|it| it[k]).collect();
                    println!(
                        "COUNT {tag} {what} {name:8} mean {} most {}",
                        all.iter().sum::<u32>() / all.len() as u32,
                        all.iter().max().unwrap()
                    );
                }
            }
        }
        _ => panic!(),
    }
}
