use super::*;

const SECOND: u64 = 120;

fn smoke(volume: f32) -> Smoke {
    Smoke { volume, life: 20.0, fill: 1.0, visibility: 1.0, color: [0.5; 3], start: 0 }
}

/// How far the wall `x = 0` is from `from`, except in a door of a metre and a half.
fn wall_with_a_door(from: Vec3, to: Vec3) -> Option<f32> {
    let part = -from.x / (to.x - from.x);
    let at = from + (to - from) * part;
    let is_door = at.z.abs() < 0.75 && (0.0..2.0).contains(&at.y);
    ((0.0..=1.0).contains(&part) && !is_door).then_some(part)
}

fn cloud(smoke: &Smoke, from: Vec3, seconds: f32, walls: &cloud::Walls) -> Cloud {
    let mut cloud = Cloud::new(0, 0.0);
    for _ in 0..(seconds * SECOND as f32) as u32 {
        cloud.advance(1.0 / SECOND as f32, smoke, from, walls);
    }
    cloud
}

fn total(cloud: &Cloud) -> f32 {
    cloud.cells().map(|(_, amount)| amount / 8.0).sum()
}

#[test]
fn in_the_open_it_is_a_ball_with_all_its_smoke() {
    let cloud = cloud(&smoke(200.0), Vec3::new(3.1, 4.2, -5.3), 5.0, &|_, _| None);
    assert!((total(&cloud) - 200.0).abs() < 0.1, "{}", total(&cloud));
    assert!(cloud.cells().all(|(_, amount)| (0.0..1.01).contains(&amount)));
    // A ball of 200 cubic metres has a radius of 3.63.
    let middle = Vec3::new(3.25, 4.25, -5.25);
    let ways = [Vec3::X, Vec3::NEG_Y, Vec3::Z, Vec3::ONE.normalize(), Vec3::new(0.8, 0.0, -0.6)];
    for way in ways {
        assert!(cloud.amount_at(middle + way * 2.8) > 0.95, "{way}");
        assert!(cloud.amount_at(middle + way * 4.3) < 0.1, "{way}");
    }
}

#[test]
fn it_leaves_a_room_only_through_its_door() {
    let from = Vec3::new(1.2, 1.0, 4.0);
    let cloud = cloud(&smoke(800.0), from, 6.0, &wall_with_a_door);
    let [through, behind] = [Vec3::new(-0.6, 1.0, 0.0), Vec3::new(-0.6, 1.0, 4.0)];
    assert!(cloud.amount_at(through) > 0.9);
    assert!(cloud.amount_at(behind) < 0.05, "nothing crosses the wall beside it");
    let near = [0.02, -0.02].map(|x| cloud.amount_at(Vec3::new(x, 1.0, 4.0)));
    assert!(near[0] > 0.95 && near[1] < 0.05, "full up to the wall: {near:?}");
}

#[test]
fn ticks_of_any_length_give_the_same_smoke() {
    let smoke = smoke(50.0);
    let play = |ticks: u16| {
        let mut cloud = Cloud::new(0, 0.0);
        for _ in 0..ticks.saturating_mul(2) {
            cloud.advance(1.0 / f32::from(ticks), &smoke, Vec3::ZERO, &wall_with_a_door);
        }
        cloud.cells().map(|(place, amount)| (place, amount.to_bits())).collect::<Vec<_>>()
    };
    for ticks in [30, 60, 1000] {
        assert!(play(ticks) == play(120), "{ticks}");
    }
}

#[test]
fn it_goes_a_limited_way() {
    // A tunnel of one square metre along x.
    let tunnel = |_: Vec3, to: Vec3| {
        let is_inside = (0.0..1.0).contains(&to.y) && (0.0..1.0).contains(&to.z);
        (!is_inside).then_some(0.5)
    };
    let cloud = cloud(&smoke(1000.0), Vec3::new(0.2, 0.2, 0.2), 10.0, &tunnel);
    let (low, high) = cloud.bounds().unwrap();
    assert!((low.x, high.x) == (-16.5, 17.0), "{low} {high}");
    let grid = cloud.grid().unwrap();
    assert_eq!(grid.amounts.len(), grid.size.iter().product::<usize>());
}

#[test]
fn what_is_drawn_is_what_the_rules_see() {
    let cloud = cloud(&smoke(60.0), Vec3::new(0.7, 0.3, 0.1), 3.0, &wall_with_a_door);
    let grid = cloud.grid().unwrap();
    let mut index = 0;
    for z in 0..grid.size[2] {
        for y in 0..grid.size[1] {
            for x in 0..grid.size[0] {
                let at = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * GRID_METRES;
                let expected = cloud.amount_at(grid.corner + at);
                assert!((f32::from(grid.amounts[index]) / 255.0 - expected).abs() < 0.01);
                index += 1;
            }
        }
    }
}

#[test]
fn a_line_is_cut_by_a_box() {
    let ends = (Vec3::ZERO, Vec3::ONE);
    let cut = |from: [f32; 3], to: [f32; 3]| crossed((from.into(), to.into()), ends);
    let half = [Vec3::new(0.0, 0.5, 0.5), Vec3::new(1.0, 0.5, 0.5)];
    assert_eq!(cut([-1.0, 0.5, 0.5], [3.0, 0.5, 0.5]), Some((half[0], half[1])));
    assert_eq!(cut([-1.0, 0.5, 0.5], [-3.0, 0.5, 0.5]), None);
    assert_eq!(cut([-1.0, 2.0, 0.5], [3.0, 2.0, 0.5]), None);
    assert_eq!(cut([0.5; 3], [0.5; 3]), Some((Vec3::splat(0.5), Vec3::splat(0.5))));
}
