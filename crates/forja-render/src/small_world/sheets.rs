//! Cloth and hair in the light copy of the scene for what reflects: few triangles, made again for each
//! picture from the points of the game.

use glam::{Mat4, Vec3};

use crate::{PlacedCloth, PlacedHair};

/// Points of a cloth along each side, at most.
const SIDE: usize = 24;
/// The cosine and the sine of each side of a lock of hair, and the first again.
const AROUND: [(f32, f32); 4] = [(1.0, 0.0), (-0.5, 0.866_025_4), (-0.5, -0.866_025_4), (1.0, 0.0)];
/// How much of a lock is left at its end.
const TIP: f32 = 0.3;

/// Where a corner is and where it looks.
pub(crate) type Corner = (Vec3, Vec3);

/// Triangles in their places of the scene, with a colour.
pub(crate) struct Sheet {
    pub(crate) triangles: Vec<[Corner; 3]>,
    pub(crate) color: [f32; 3],
}

/// Joins `rows` of corners, each with its neighbours.
fn woven(rows: &[Vec<Corner>]) -> Vec<[Corner; 3]> {
    let pairs = rows.iter().zip(rows.iter().skip(1));
    let squares = pairs.flat_map(|(above, below)| {
        let sides = above.windows(2).zip(below.windows(2));
        sides.filter_map(|pair| match pair {
            ([a, b], [c, d]) => Some([[*a, *c, *d], [*a, *d, *b]]),
            _ => None,
        })
    });
    squares.flatten().collect()
}

/// Some of `count` places, always with the first and the last.
fn few(count: usize) -> Vec<usize> {
    let step = count.saturating_sub(1).div_ceil(SIDE).max(1);
    let last = count.saturating_sub(1);
    (0..last).step_by(step).chain([last]).collect()
}

/// `carry` takes its points to where they are.
pub(crate) fn of_cloth(cloth: &PlacedCloth, carry: &Mat4) -> Option<Sheet> {
    if cloth.row < 2 || cloth.points.len() < cloth.row.saturating_mul(2) {
        return None;
    }
    let rows: Vec<&[[f32; 3]]> = cloth.points.chunks_exact(cloth.row).collect();
    let columns = few(cloth.row);
    let place = |row: &[[f32; 3]], column: &usize| {
        row.get(*column).map(|it| carry.transform_point3(Vec3::from(*it)))
    };
    let rows = few(rows.len()).into_iter().filter_map(|row| rows.get(row));
    let rows: Vec<Vec<Vec3>> =
        rows.map(|row| columns.iter().filter_map(|it| place(row, it)).collect()).collect();
    let at = |row: usize, column: usize| rows.get(row).and_then(|row| row.get(column)).copied();
    let corner = |row: usize, column: usize, own: Vec3| {
        let beside = |after: Option<Vec3>, before: Option<Vec3>| {
            after.unwrap_or(own) - before.unwrap_or(own)
        };
        let down = beside(at(row.saturating_add(1), column), at(row.saturating_sub(1), column));
        let across = beside(at(row, column.saturating_add(1)), at(row, column.saturating_sub(1)));
        (own, down.cross(across).normalize_or(Vec3::Z))
    };
    let corners: Vec<Vec<Corner>> = rows
        .iter()
        .enumerate()
        .map(|(row, points)| {
            points.iter().enumerate().map(|(column, it)| corner(row, column, *it)).collect()
        })
        .collect();
    Some(Sheet { triangles: woven(&corners), color: cloth.item.color })
}

/// The locks that its hairs follow, as wide as it takes to cover the ball where they grow.
/// With more than `most` triangles, some locks as wide as all.
pub(crate) fn of_hair(hair: &PlacedHair, carry: &Mat4, most: usize) -> Option<Sheet> {
    let locks = hair.points.len().checked_div(hair.row)?;
    if hair.row < 2 || locks == 0 || locks != hair.hair.roots().len() {
        return None;
    }
    let each = (hair.row - 1) * AROUND.len().saturating_sub(1) * 2;
    let step = locks.saturating_mul(each).div_ceil(most.max(1)).max(1);
    let locks = locks.div_ceil(step);
    let [width, height, depth] = hair.item.size.map(|it| it / 2.0);
    // Locks of a hairstyle grow on half of the ball, more or less.
    let share = if hair.hair.guides.is_empty() { 4.0 } else { 2.0 };
    let wide = (share * width.max(depth) * height / locks as f32).sqrt();
    let last = hair.row.saturating_sub(1) as f32;
    let mut triangles = Vec::new();
    for lock in hair.points.chunks_exact(hair.row).step_by(step) {
        let places: Vec<Vec3> =
            lock.iter().map(|it| carry.transform_point3(Vec3::from(*it))).collect();
        let (Some(root), Some(end)) = (places.first(), places.last()) else { continue };
        let along = (*end - *root).normalize_or(Vec3::Y);
        let side = along.any_orthonormal_vector();
        let other = along.cross(side);
        let around = |(index, place): (usize, &Vec3)| {
            let wide = wide * (1.0 + (TIP - 1.0) * index as f32 / last);
            AROUND
                .iter()
                .map(|(cosine, sine)| {
                    let normal = side * *cosine + other * *sine;
                    (*place + normal * wide, normal)
                })
                .collect()
        };
        let rows: Vec<Vec<Corner>> = places.iter().enumerate().map(around).collect();
        triangles.extend(woven(&rows));
    }
    Some(Sheet { triangles, color: hair.item.color })
}
