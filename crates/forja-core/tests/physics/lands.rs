//! The ground made of heights.

use std::sync::Arc;

use forja_core::Vec3;
use forja_schema::{Entity, Heights, Land, Scene, Shape, Space};

use super::characters::{person, walk_right};
use super::{SECOND, cube, dynamic, fixed, nothing, play, scene};

pub(super) fn with_land(heights: Heights, size: [f32; 3], others: Vec<Entity>) -> Scene {
    let mut scene = scene(Space::Full, others);
    let land = Land { heights: String::new(), colors: None, read: Some(Arc::new(heights)) };
    scene.lands.insert("hills".to_string(), land);
    scene.entities.push(Entity {
        land: Some("hills".to_string()),
        size,
        ..cube("ground", [0.0; 3], fixed())
    });
    assert_eq!(scene.validate(), []);
    scene
}

/// The height of the ground at a place, between its heights.
pub(super) fn height(heights: &Heights, size: [f32; 3], at: Vec3) -> f32 {
    let last = [heights.columns - 1, heights.rows() - 1].map(|it| it as f32);
    let (x, z) = ((at.x / size[0] + 0.5) * last[0], (at.z / size[2] + 0.5) * last[1]);
    let (column, row) = (x.floor(), z.floor());
    let of = |more, down| heights.at(row as usize + down, column as usize + more) * size[1];
    let (east, south) = (x - column, z - row);
    // Two triangles, cut from the top right to the bottom left.
    if east + south <= 1.0 {
        of(0, 0) + (of(1, 0) - of(0, 0)) * east + (of(0, 1) - of(0, 0)) * south
    } else {
        of(1, 1) + (of(0, 1) - of(1, 1)) * (1.0 - east) + (of(1, 0) - of(1, 1)) * (1.0 - south)
    }
}

/// 129 heights a side, a metre from each other when the ground is 128 metres wide.
pub(super) fn hills() -> Heights {
    let hill = |place: u32| {
        let (x, z) = ((place % 129) as f32, (place / 129) as f32);
        let high = glam::Vec2::from_angle(x * 0.2).y * glam::Vec2::from_angle(z * 0.17).x;
        ((high * 0.45 + 0.5) * 65_535.0) as u16
    };
    Heights { columns: 129, values: (0..129 * 129).map(hill).collect() }
}

#[test]
fn a_person_walks_over_the_ground_and_balls_rest_on_it() {
    let heights = hills();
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
        // Some roll over the edge.
        let on_it = |at: Vec3| at.x.abs() < 64.0 && at.z.abs() < 64.0;
        let balls = world.bodies.iter().filter(|(id, _)| id.starts_with("ball"));
        for (_, ball) in balls.filter(|(_, ball)| on_it(ball.position)) {
            lowest = lowest.min(ball.position.y - 0.5 - at(ball.position.x, ball.position.z));
        }
    });
    assert!(lowest > -0.05, "{lowest}");
    assert!(last.x > 5.0, "{last}");
    assert!(worst < 0.1, "{worst}");
}

#[test]
fn what_is_small_and_fast_does_not_go_through_the_ground() {
    let (heights, size) = (hills(), [128.0, 30.0, 128.0]);
    let shapes = [Shape::Ball, Shape::Box, Shape::Capsule];
    let grains = (0..90_u8).map(|index| {
        let (x, z) = (f32::from(index % 10) * 3.0 - 15.0, f32::from(index / 10) * 3.0 - 13.0);
        let shape = shapes[usize::from(index) % shapes.len()];
        let height = 30.0 + f32::from(index) * 2.3;
        Entity {
            shape,
            size: [0.1; 3],
            ..cube(&format!("grain{index}"), [x, height, z], dynamic())
        }
    });
    let scene = with_land(heights.clone(), size, grains.collect());
    let mut lowest = f32::MAX;
    play(&scene, 8 * SECOND, nothing, |world| {
        for (_, grain) in world.bodies.iter().filter(|(id, _)| id.starts_with("grain")) {
            let at = grain.position;
            if at.x.abs() < 64.0 && at.z.abs() < 64.0 {
                lowest = lowest.min(at.y - height(&heights, size, at));
            }
        }
    });
    assert!(lowest > 0.0 && lowest < 0.1, "{lowest}");
}
