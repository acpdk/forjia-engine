use forja_assets::Field;
use forja_schema::Shape;
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::Item;
use crate::frame::to_bytes;

/// Most bytes of the cells of all the models: what one buffer may have in every graphics card.
const MAX_BYTES: usize = 128 * 1024 * 1024;

/// One thing of the scene as `things.wgsl` reads it, which light meets on its way.
pub(crate) struct Thing {
    pub(crate) bytes: Vec<u8>,
    /// Lowest and highest corner of the box around it, in the scene.
    pub(crate) bounds: [Vec3; 2],
}

/// The cells of all the models, one after another.
#[derive(Default)]
pub(crate) struct Fields {
    pub(crate) bytes: Vec<u8>,
}

/// Where the cells of a model are in [`Fields`].
#[derive(Clone, Copy)]
pub(crate) struct FieldPlace {
    corner: Vec3,
    cell: f32,
    size: [u32; 3],
    start: u32,
}

impl Fields {
    const BYTES_PER_CELL: usize = 8;

    /// Nothing when there is no place left for it.
    pub(crate) fn add(&mut self, field: &Field) -> Option<FieldPlace> {
        let more = field.cells.len().saturating_mul(Self::BYTES_PER_CELL);
        if self.bytes.len().saturating_add(more) > MAX_BYTES {
            return None;
        }
        let start = u32::try_from(self.bytes.len() / Self::BYTES_PER_CELL).ok()?;
        for cell in &field.cells {
            let color = cell.color.clamp(Vec3::ZERO, Vec3::ONE);
            // As roots, which leave more steps to the dark colours.
            let [red, green, blue] = color.to_array().map(f32::sqrt);
            let part = |it: f32, most: f32| (it * most).round() as u32;
            let color = part(red, 31.0) << 11 | part(green, 63.0) << 5 | part(blue, 31.0);
            let distance = u32::from(half_float(cell.distance));
            self.bytes.extend((color << 16 | distance).to_le_bytes());
            self.bytes.extend(pack_light(cell.emissive).to_le_bytes());
        }
        let Field { corner, cell, size, .. } = *field;
        Some(FieldPlace { corner, cell, size: size.to_array(), start })
    }
}

impl Thing {
    pub(crate) fn of_shape(item: &Item) -> Self {
        let kind = match item.shape {
            Shape::Box => 0.0,
            Shape::Ball => 1.0,
            Shape::Capsule => 2.0,
        };
        let half = Vec3::from(item.size) / 2.0;
        let turn = Quat::from_array(item.rotation);
        let place = Mat4::from_rotation_translation(turn, item.position.into());
        let numbers = [half.extend(kind), Vec3::from(item.color).extend(1.0), Vec4::ZERO];
        Self::new(place, [-half, half], numbers, [0; 4])
    }

    /// `place` moves a point of the model to its place, and `bounds` is the box around its points.
    pub(crate) fn of_model(
        place: Mat4,
        color: [f32; 3],
        bounds: [Vec3; 2],
        field: FieldPlace,
    ) -> Self {
        let scale = place.x_axis.truncate().length();
        let FieldPlace { corner, cell, size: [x, y, z], start } = field;
        let kind = Vec3::ZERO.extend(3.0);
        let numbers = [kind, Vec3::from(color).extend(scale), corner.extend(cell)];
        Self::new(place, bounds, numbers, [x, y, z, start])
    }

    fn new(place: Mat4, [low, high]: [Vec3; 2], numbers: [Vec4; 3], size: [u32; 4]) -> Self {
        let back = place.inverse();
        let rows = [back.row(0), back.row(1), back.row(2)].into_iter().chain(numbers);
        let numbers: Vec<f32> = rows.flat_map(|row| row.to_array()).collect();
        let mut bytes = to_bytes(&numbers);
        bytes.extend(size.into_iter().flat_map(u32::to_le_bytes));
        let half = (high - low) / 2.0;
        let around = [0, 1, 2].map(|row| place.row(row).truncate().abs().dot(half));
        let (middle, around) = (place.transform_point3(low.midpoint(high)), Vec3::from(around));
        Self { bytes, bounds: [middle - around, middle + around] }
    }

    /// Whether every number is one, because rules may write anything.
    pub(crate) fn is_real(&self) -> bool {
        let numbers = self.bytes.as_chunks().0.iter().take(24);
        numbers.copied().map(f32::from_le_bytes).all(f32::is_finite)
    }
}

/// The 16 bits of a number between -1000 and 1000, towards zero. Smaller than 0.0001 is 0.
fn half_float(number: f32) -> u16 {
    let bits = number.clamp(-1000.0, 1000.0).to_bits();
    let sign = (bits >> 16) & 0x8000;
    let power = (bits >> 23) & 0xFF;
    let rest = (bits >> 13) & 0x3FF;
    let power = power.saturating_sub(112);
    let value = if power == 0 { 0 } else { power << 10 | rest };
    u16::try_from(sign | value).unwrap_or(0)
}

/// The same as `pack_light` in `things.wgsl`.
fn pack_light(light: Vec3) -> u32 {
    let bright = light.clamp(Vec3::ZERO, Vec3::splat(65408.0));
    let most = bright.max_element();
    if most < 0.000_001 {
        return 0;
    }
    // The power of two below it, from its bits.
    let power = (most.to_bits() >> 23).saturating_sub(111).min(31);
    let scale = f32::from_bits(151_u32.saturating_sub(power) << 23);
    let [red, green, blue] = (bright * scale).round().to_array().map(|it| (it as u32).min(511));
    red | green << 9 | blue << 18 | power << 27
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_light_keep_their_value_in_a_few_bits() {
        let wide = |bits: u16| {
            let bits = u32::from(bits);
            let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
            let (power, rest) = ((bits >> 10) & 31, bits & 0x3FF);
            if power == 0 { 0.0 } else { sign * f32::from_bits((power + 112) << 23 | rest << 13) }
        };
        for number in [0.0, 0.001, 0.25, -0.33, 1.0, -7.7, 999.0, -1000.0] {
            let found = wide(half_float(number));
            assert!((found - number).abs() <= number.abs() * 0.001, "{number} {found}");
        }
        for light in [[1.0, 0.5, 0.0], [300.0, 2.0, 90.0], [0.01, 0.02, 0.03], [0.0; 3]] {
            let word = pack_light(light.into());
            let scale = f32::from_bits((word >> 27).wrapping_add(103) << 23);
            let found = [word, word >> 9, word >> 18].map(|it| (it & 511) as f32 * scale);
            let most = Vec3::from(light).max_element();
            assert!(
                Vec3::from(found).abs_diff_eq(light.into(), most * 0.003),
                "{light:?} {found:?}"
            );
        }
    }

    #[test]
    fn the_box_around_a_turned_thing_has_all_of_it() {
        let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4);
        let item = Item {
            id: 0,
            shape: Shape::Box,
            position: [5.0, 0.0, 0.0],
            rotation: turn.to_array(),
            size: [2.0, 2.0, 4.0],
            color: [1.0; 3],
        };
        let [low, high] = Thing::of_shape(&item).bounds;
        let wide = 2.0_f32.sqrt();
        assert!(low.abs_diff_eq(Vec3::new(5.0 - wide, -wide, -2.0), 0.001), "{low}");
        assert!(high.abs_diff_eq(Vec3::new(5.0 + wide, wide, 2.0), 0.001), "{high}");
        assert!(!Thing::of_shape(&Item { size: [f32::NAN; 3], ..item }).is_real());
    }
}
