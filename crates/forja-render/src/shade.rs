use glam::{Vec2, Vec3};

/// Squares to each side of the grid that adds what the light goes through.
const SIDE: usize = 16;
/// Share of a puff that hides, because it is thin towards its edge.
const DENSITY: f32 = 0.5;
/// Share of the light that turns inside the smoke, and how much less of it is lost.
const TURNED: f32 = 0.3;
const FARTHER: f32 = 0.2;

/// What gives shade: a ball of smoke.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Puff {
    pub(crate) centre: Vec3,
    pub(crate) size: f32,
    /// How much its middle hides, from 0 to 1.
    pub(crate) hides: f32,
}

/// How much of the light that comes from `toward` reaches each puff through the others: 0 to 1.
/// From the nearest to the light to the farthest, each one leaves its shade on a grid that
/// looks at the light.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
pub(crate) fn shares_of_light(puffs: &[Puff], toward: Vec3) -> Vec<f32> {
    let right = toward.any_orthonormal_vector();
    let top = toward.cross(right);
    let flat = |puff: &Puff| Vec2::new(puff.centre.dot(right), puff.centre.dot(top));
    let edges = puffs.iter().map(|it| (flat(it) - it.size / 2.0, flat(it) + it.size / 2.0));
    let Some((low, high)) = edges.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else {
        return Vec::new();
    };
    let square = ((high - low) / SIDE as f32).max(Vec2::splat(0.0001));
    let mut order: Vec<usize> = (0..puffs.len()).collect();
    let depth = |at: &usize| puffs.get(*at).map_or(0.0, |it| it.centre.dot(toward));
    order.sort_by(|a, b| depth(b).total_cmp(&depth(a)));

    let mut hidden = [[0.0_f32; SIDE]; SIDE];
    let mut shares = vec![1.0; puffs.len()];
    for at in order {
        let (Some(puff), Some(share)) = (puffs.get(at), shares.get_mut(at)) else { continue };
        let [from, to] = [-0.5, 0.5].map(|half| (flat(puff) + puff.size * half - low) / square);
        // What it covers of each square, by rows and columns.
        let covers = |from: f32, to: f32| {
            let mut covered = [0.0; SIDE];
            for (at, share) in covered.iter_mut().enumerate() {
                *share = (to.min(at as f32 + 1.0) - from.max(at as f32)).max(0.0);
            }
            covered
        };
        let (across, up) = (covers(from.x, to.x), covers(from.y, to.y));
        let cells = || up.iter().flat_map(|y| across.iter().map(move |x| x * y));
        let area = cells().sum::<f32>().max(0.0001);
        let before: f32 = hidden.iter().flatten().zip(cells()).map(|(it, part)| it * part).sum();
        let through = before / area;
        // Some of the light turns inside the smoke many times and goes farther.
        *share = (-through).exp() * (1.0 - TURNED) + (-through * FARTHER).exp() * TURNED;
        for (it, part) in hidden.iter_mut().flatten().zip(cells()) {
            *it += puff.hides * DENSITY * part;
        }
    }
    shares
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_puff_only_shades_what_is_behind_it() {
        let puff = |x: f32, y: f32| Puff { centre: Vec3::new(x, y, 0.0), size: 1.0, hides: 1.0 };
        // Three in a row under the light, and one far to the side.
        let puffs = [puff(0.0, 0.0), puff(0.0, 2.0), puff(0.0, 1.0), puff(9.0, 0.0)];
        let shares = shares_of_light(&puffs, Vec3::Y);
        assert_eq!([shares[1], shares[3]], [1.0; 2]);
        assert!(shares[0] < shares[2] && shares[2] < 0.75, "{shares:?}");
        assert!((shares_of_light(&puffs, Vec3::NEG_Y)[0] - 1.0).abs() < 1e-6);
        let aside = shares_of_light(&puffs, Vec3::X);
        assert!(aside[0] < 0.75 && aside[1] > 0.95, "{aside:?}");
        let clear = puffs.map(|it| Puff { hides: 0.0, ..it });
        assert_eq!(shares_of_light(&clear, Vec3::Y), [1.0; 4]);
        assert!(shares_of_light(&[], Vec3::Y).is_empty());
    }
}
