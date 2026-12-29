//! The pieces of what broke last, for whoever asks next.
//!
//! They only depend on the numbers of their cut, so nobody can tell whether they were here or were
//! computed again, and a game that breaks nothing keeps nothing.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use glam::Vec3;

use crate::{Cell, Cut};

/// Most pieces that are kept, of the last cuts. Those of a ball take up to about 3 kilobytes each.
const MAX_KEPT: usize = 2_048;

type Cells = Arc<[Option<Cell>]>;

static RECENT: Recent = Recent(Mutex::new(VecDeque::new()));

/// The oldest first.
struct Recent(Mutex<VecDeque<(Key, Cells)>>);

/// The numbers of a cut, bit by bit: two that are equal but not the same, such as 0 and -0, are not
/// confused.
type Key = [u32; 11];

pub(crate) fn cells_of(cut: &Cut) -> Cells {
    RECENT.get(cut)
}

impl Recent {
    fn get(&self, cut: &Cut) -> Cells {
        let key = key_of(cut);
        if let Some(cells) = self.find(&key) {
            return cells;
        }
        // Without the lock, because another play may ask for another cut meanwhile.
        let cells: Cells = cut.cells().into();
        self.keep(key, &cells);
        cells
    }

    fn find(&self, key: &Key) -> Option<Cells> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.iter().rev().find(|(other, _)| other == key).map(|(_, cells)| Arc::clone(cells))
    }

    fn keep(&self, key: Key, cells: &Cells) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.push_back((key, Arc::clone(cells)));
        let mut count = kept.iter().map(|(_, cells)| cells.len()).fold(0, usize::saturating_add);
        while count > MAX_KEPT {
            let Some((_, oldest)) = kept.pop_front() else { break };
            count = count.saturating_sub(oldest.len());
        }
    }
}

fn key_of(cut: &Cut) -> Key {
    // Every field is named, so that a new one cannot be forgotten.
    let Cut { shape, size, is_flat, pieces, seed, hit } = *cut;
    let [x, y, z] = size.to_array().map(f32::to_bits);
    let [hit_x, hit_y, hit_z] = hit.unwrap_or(Vec3::ZERO).to_array().map(f32::to_bits);
    let (is_flat, is_hit) = (is_flat.into(), hit.is_some().into());
    [shape as u32, x, y, z, is_flat, pieces, seed, is_hit, hit_x, hit_y, hit_z]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use forja_schema::Shape;

    use super::*;

    fn cut(seed: u32) -> Cut {
        let size = Vec3::ONE;
        Cut { shape: Shape::Box, size, is_flat: false, pieces: 64, seed, hit: None }
    }

    #[test]
    fn what_broke_is_cut_once_and_gives_the_same_pieces() {
        let recent = Recent(Mutex::default());
        let whole = cut(1);
        let near = |x| Cut { hit: Some(Vec3::new(x, 0.1, 0.0)), ..whole };
        let others = [
            Cut { shape: Shape::Ball, ..whole },
            Cut { size: Vec3::new(1.0, 1.0, 1.1), ..whole },
            Cut { is_flat: true, ..whole },
            Cut { pieces: 63, ..whole },
            Cut { hit: Some(Vec3::ZERO), ..whole },
            near(0.3),
            near(-0.3),
            cut(2),
        ];
        let all = || others.iter().chain([&whole]);
        let first: Vec<_> = all().map(|it| recent.get(it)).collect();
        for (cut, first) in all().zip(&first) {
            assert!(Arc::ptr_eq(&recent.get(cut), first), "{cut:?} was cut twice");
            assert_eq!(first[..], cut.cells()[..], "{cut:?}");
        }
    }

    #[test]
    fn only_the_last_ones_are_kept() {
        let recent = Recent(Mutex::default());
        let first = recent.get(&cut(0));
        for seed in 1..40 {
            recent.get(&cut(seed));
        }
        let kept = recent.0.lock().unwrap().iter().map(|(_, cells)| cells.len()).sum::<usize>();
        assert_eq!(kept, MAX_KEPT);
        assert!(!Arc::ptr_eq(&recent.get(&cut(0)), &first), "forgotten");
        assert_eq!(recent.get(&cut(0)), first, "and cut again in the same way");
    }
}
