//! The ground made of heights.

use std::sync::Arc;

use forja_core::Vec3;
use forja_schema::{Entity, Heights, Land, Scene, Shape, Space};

use super::characters::{person, walk_right};
use super::{SECOND, cube, dynamic, fixed, play, scene};

fn with_land(heights: Heights, size: [f32; 3], mut others: Vec<Entity>) -> Scene {
    others.push(Entity {
        land: Some("hills".to_string()),
        size,
        ..cube("ground", [0.0; 3], fixed())
    });
    let mut scene = scene(Space::Full, others);
    let land = Land { heights: String::new(), colors: None, read: Some(Arc::new(heights)) };
    scene.lands.insert("hills".to_string(), land);
    scene
}

/// The height of the ground at a place, between its heights.
fn height(heights: &Heights, size: [f32; 3], at: Vec3) -> f32 {
    let last = [heights.columns - 1, heights.rows() - 1].map(|it| it as f32);
    let (x, z) = ((at.x / size[0] + 0.5) * last[0], (at.z / size[2] + 0.5) * last[1]);
    let (column, row) = (x.floor(), z.floor());
    let of = |more, down| heights.at(row as usize + down, column as usize + more) * size[1];
    let above = of(0, 0) + (of(1, 0) - of(0, 0)) * (x - column);
    let below = of(0, 1) + (of(1, 1) - of(0, 1)) * (x - column);
    above + (below - above) * (z - row)
}

#[test]
fn a_person_walks_over_the_ground_and_balls_rest_on_it() {
    let hill = |place: u32| {
        let (x, z) = ((place % 129) as f32, (place / 129) as f32);
        let high = (x * 0.2).sin() * (z * 0.17).cos();
        ((high * 0.45 + 0.5) * 65_535.0) as u16
    };
    let heights = Heights { columns: 129, values: (0..129 * 129).map(hill).collect() };
    let size = [128.0, 6.0, 128.0];
    let at = |x: f32, z: f32| height(&heights, size, Vec3::new(x, 0.0, z));
    let start = at(-20.0, 0.0);
    let mut others = vec![person(Shape::Capsule, -20.0, start + 0.5)];
    for index in 0..40 {
        let (x, z) = ((index % 20) as f32 * 2.3 - 20.0, (index / 20) as f32 * 3.1 - 12.0);
        others.push(Entity {
            shape: Shape::Ball,
            ..cube(&format!("ball{index}"), [x, at(x, z) + 2.0, z], dynamic())
        });
    }
    let scene = with_land(heights.clone(), size, others);
    let (mut worst, mut lowest, mut last, mut ticks) = (0.0_f32, f32::MAX, Vec3::ZERO, 0);
    play(&scene, 10 * SECOND, walk_right, |world| {
        ticks += 1;
        let person = &world.bodies["person"];
        last = person.position;
        if ticks > SECOND {
            let feet = person.position.y - 0.9;
            worst = worst.max((feet - at(last.x, last.z)).abs());
        }
        for (_, ball) in world.bodies.iter().filter(|(id, _)| id.starts_with("ball")) {
            lowest = lowest.min(ball.position.y - 0.5 - at(ball.position.x, ball.position.z));
        }
    });
    assert!(lowest > -0.05, "{lowest}");
    assert!(last.x > 5.0, "{last}");
    assert!(worst < 0.1, "{worst}");
}
