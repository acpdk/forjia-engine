//! Experiment: how long the light around the camera takes to follow a change, and whether it ends as
//! that of a picture alone. `WHAT=one,many`, `STATS=1` and `IMAGE=1` choose what to print, `MODELS` is a
//! folder of `.glb` files for a scene with models, `SMOOTH=1` plays at 60 pictures per second, and
//! `DUMP` is a folder for the pictures.
use forja_assets::Model;
use forja_render::*;
use forja_schema::*;
fn b(p: [f32; 3], s: [f32; 3], c: [f32; 3]) -> Item {
    Item { id: 0, shape: Shape::Box, position: p, rotation: [0., 0., 0., 1.], size: s, color: c }
}
const STILL: [&str; 6] = [
    "gothic_statue",
    "potted_plant_02",
    "stone_fire_pit",
    "boulder_01",
    "shrub_03",
    "horse_statue_01",
];
const MOVING: [&str; 4] = ["wooden_crate_02", "wine_barrel_01", "treasure_chest", "marble_bust_01"];
fn placed(name: &str, p: [f32; 3], side: f32, angle: f32) -> PlacedModel {
    let rotation = [0., (angle / 2.).sin(), 0., (angle / 2.).cos()];
    let item = Item { rotation, ..b(p, [side; 3], [1.; 3]) };
    PlacedModel { model: name.into(), animation: None, expression: Default::default(), item }
}
fn art() -> Option<Art> {
    let folder = std::env::var("MODELS").ok()?;
    let read = |name: &str| {
        let bytes = std::fs::read(format!("{folder}/{name}.glb")).unwrap();
        (name.to_string(), Model::from_glb(&bytes).unwrap())
    };
    let models = STILL.iter().chain(&MOVING).map(|it| read(it)).collect();
    let looks = vec![Look { bounced_light: true, ..Look::default() }];
    Some(Art { models, looks, ..Art::default() })
}
fn scene(has_models: bool) -> Frame {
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
        let c = [0.3 + 0.6 * ((i * 0.37) % 1.), 0.6, 0.4];
        if has_models {
            let r = if i < 8. { 2.2 + i * 0.12 } else { r };
            f.models.push(placed(STILL[i as usize % 6], [a.cos() * r, 0.8, a.sin() * r], 1.6, a));
        } else {
            f.items.push(b([a.cos() * r, 0.5, a.sin() * r], [1., 1. + i % 3., 1.], c));
        }
    }
    f.sky = Some(Sky { top: [0.3, 0.4, 0.6], horizon: [0.5; 3], ground: [0.2; 3] });
    f.sun.color = [3.; 3];
    // Their maps would hide what the light takes.
    f.sun.shadows = std::env::var("IMAGE").is_ok();
    f.sun.direction = [0.3, 1., 0.8];
    f.look = Some(Look { bounced_light: true, contact_shade: false, ..Look::default() });
    f.tick_seconds = 1. / 60.;
    f
}
fn at(f: &Frame, what: &str, t: f32) -> Frame {
    let mut g = f.clone();
    let (n, s) = match what {
        "small1" => (1, 0.3),
        "one" => (1, 1.),
        "eight" => (8, 1.),
        "many" | "all" => (64, 1.),
        "crowd" => (200, 1.),
        _ => (0, 0.),
    };
    for i in 0..n {
        let k = i as f32;
        let a = k * 2.4 + t * 0.5;
        let r = if n == 1 { 2. } else { 1.5 + k * 0.4 };
        let p = [a.cos() * r, 1., a.sin() * r];
        if f.models.is_empty() {
            g.items.push(b(p, [s; 3], [0.8, 0.2, 0.2]));
        } else {
            g.models.push(placed(MOVING[i % 4], p, s, a));
        }
    }
    if what == "appears" && (t * 20.) as i32 % 2 == 1 {
        g.items.insert(1, b([1., 1., -1.], [1.; 3], [0.8, 0.2, 0.2]));
    }
    if what == "camera" {
        g.camera.position[2] += t * 5.;
        g.camera.target[2] += t * 5.;
    }
    if what == "sun" || what == "all" {
        g.sun.direction[0] += t;
    }
    if what == "lamp" {
        let item = b([(t * 0.5).cos() * 2., 1.5, (t * 0.5).sin() * 2.], [0.1; 3], [1.; 3]);
        let lamp = Lamp { color: [8., 5., 2.], reach: 6., shadows: true };
        g.lamps.push(PlacedLamp { lamp, item });
        g.items.push(item);
    }
    g
}
fn renderer(art: &Option<Art>) -> Renderer {
    let mut r = Renderer::new().unwrap();
    if let Some(art) = art {
        r.load(art).unwrap();
    }
    r
}
/// `render_next` after a second gives all of a change at once: each picture is a whole update.
#[test]
fn causes() {
    let has = |name| std::env::var(name).is_ok();
    let (stats, image, smooth) = (has("STATS"), has("IMAGE"), has("SMOOTH"));
    let dump = std::env::var("DUMP").ok();
    let only = std::env::var("WHAT")
        .unwrap_or("small1,one,eight,many,crowd,appears,lamp,camera,sun,all".into());
    let art = art();
    let f = scene(art.is_some());
    let r = renderer(&art);
    for what in only.split(',') {
        r.forget();
        let mut t = vec![];
        let mut tick = 0;
        let (mut first, mut last) = (vec![], vec![]);
        let (mut means, mut worst) = (vec![], 0u8);
        let (skip, count) = if smooth { (12, 66) } else { (2, 14) };
        for step in 0..count {
            let time = step as f32 * if smooth { 1. / 60. } else { 0.05 };
            tick += if smooth { 1 } else { 60 };
            let g = Frame { tick, ..at(&f, what, time) };
            let s = std::time::Instant::now();
            r.render_next(&g, 64, 36).unwrap();
            if step >= skip {
                t.push(s.elapsed().as_secs_f32() * 1000.);
            }
            if stats {
                last = r.light_stats();
                if step + 1 == skip {
                    first = last.clone();
                }
            }
            if image && step % 6 == 3 {
                tick += 60;
                let a = r.render_next(&Frame { tick, ..g.clone() }, 320, 180).unwrap();
                if let Some(dump) = &dump {
                    std::fs::write(format!("{dump}/{what}{step}"), &a.rgba).unwrap();
                } else {
                    let c = renderer(&art).render(&g, 320, 180).unwrap();
                    let d = a.rgba.iter().zip(&c.rgba).map(|(a, b)| a.abs_diff(*b));
                    let d: Vec<u8> = d.collect();
                    means.push(d.iter().map(|&x| x as f32).sum::<f32>() / (d.len() as f32 * 0.75));
                    worst = worst.max(*d.iter().max().unwrap());
                }
            }
        }
        let mean = t.iter().sum::<f32>() / t.len() as f32;
        t.sort_by(f32::total_cmp);
        print!("CAUSES {what:8}");
        if image {
            print!(" diff {:.3} worst {worst}", means.iter().sum::<f32>() / means.len() as f32);
        } else {
            print!(" mean {mean:6.1} middle {:6.1} worst {:6.1}", t[t.len() / 2], t[t.len() - 1]);
        }
        if stats {
            let part = |it: usize| (last[it] - first[it]) as f32 / 102.4 / (count - skip) as f32;
            let names = ["cells", "traced", "reread", "changed", "bounced", "final"];
            names.iter().enumerate().for_each(|(it, name)| print!(" {name} {:.0}%", part(it)));
        }
        println!();
    }
}
