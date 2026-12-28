use glam::{Mat4, Quat, Vec4};
use gltf::animation::{Channel, Interpolation};

use crate::AssetError;
use crate::accessor::read_floats;
use crate::geometry::MAX_COORDINATE;
use crate::source::Source;

/// A value that changes in time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Curve {
    pub(crate) property: Property,
    way: Way,
    /// Seconds, none before the one in front of it. There is one at least.
    times: Vec<f32>,
    /// One for each time; with [`Way::Smooth`] three: speed before, value and speed after.
    values: Vec<Vec4>,
}

/// What a curve changes. A translation or a scale uses the first three numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Property {
    Translation,
    /// Its values are unit quaternions.
    Rotation,
    Scale,
    /// How much of a shape is seen: the first number.
    Weight,
}

/// How a curve goes from one value to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Step,
    Straight,
    Smooth,
}

/// Numbers each value of a smooth curve takes.
const SMOOTH_VALUES: usize = 3;

impl Curve {
    /// How many values the curve of `channel` has, before reading them.
    pub(crate) fn count(channel: &Channel<'_>) -> usize {
        let sampler = channel.sampler();
        sampler.input().count().max(sampler.output().count()).max(1)
    }

    pub(crate) fn read(
        source: &Source,
        channel: &Channel<'_>,
        property: Property,
    ) -> Result<Self, AssetError> {
        let (way, times) = read_times(source, channel)?;
        let count = times.len().saturating_mul(way.values());
        let output = channel.sampler().output();
        let mut values: Vec<Vec4> = if property == Property::Rotation {
            read_floats::<4>(source, &output, count)?.into_iter().map(Vec4::from).collect()
        } else {
            let values = read_floats::<3>(source, &output, count)?;
            values.into_iter().map(|[x, y, z]| Vec4::new(x, y, z, 0.0)).collect()
        };
        if values.iter().any(|value| value.abs().max_element() > MAX_COORDINATE) {
            return Err(AssetError::broken("an animation goes too far away"));
        }
        if property == Property::Rotation && way != Way::Smooth {
            values.iter_mut().for_each(|value| *value = unit(*value));
        }
        Ok(Self { property, way, times, values })
    }

    /// One curve for each of the `shapes` of the part that `channel` changes.
    pub(crate) fn read_weights(
        source: &Source,
        channel: &Channel<'_>,
        shapes: usize,
    ) -> Result<Vec<Self>, AssetError> {
        let (way, times) = read_times(source, channel)?;
        let count = times.len().saturating_mul(way.values()).saturating_mul(shapes);
        let all = read_floats::<1>(source, &channel.sampler().output(), count)?;
        if all.as_flattened().iter().any(|weight| weight.abs() > MAX_COORDINATE) {
            return Err(AssetError::broken("an animation goes too far away"));
        }
        // The file has the weights of every shape together, and so the speeds of a smooth curve.
        let curve = |shape: usize| {
            let values = all.iter().skip(shape).step_by(shapes.max(1));
            let values = values.map(|[weight]| Vec4::new(*weight, 0.0, 0.0, 0.0)).collect();
            Self { property: Property::Weight, way, times: times.clone(), values }
        };
        Ok((0..shapes).map(curve).collect())
    }

    pub(crate) fn seconds(&self) -> f32 {
        self.times.last().copied().unwrap_or_default()
    }

    pub(crate) fn bytes(&self) -> usize {
        size_of_val(&self.times[..]).saturating_add(size_of_val(&self.values[..]))
    }

    /// The value at a moment; before the first time and after the last one it does not change.
    pub(crate) fn at(&self, seconds: f32) -> Vec4 {
        let next = self.times.partition_point(|time| *time <= seconds);
        if next == 0 {
            return self.finish(self.value(0));
        }
        let last = next.saturating_sub(1);
        let (Some(start), Some(end)) = (self.times.get(last), self.times.get(next)) else {
            return self.finish(self.value(last));
        };
        if self.way == Way::Step {
            return self.finish(self.value(last));
        }
        let gap = end - start;
        let share = (seconds - start) / gap;
        let (from, to) = (self.value(last), self.value(next));
        let value = match self.way {
            Way::Smooth => {
                let (square, cube) = (share * share, share * share * share);
                let values = Mat4::from_cols(from, self.smooth(last, 2), to, self.smooth(next, 0));
                values.mul_vec4(Vec4::new(
                    2.0 * cube - 3.0 * square + 1.0,
                    (cube - 2.0 * square + share) * gap,
                    3.0 * square - 2.0 * cube,
                    (cube - square) * gap,
                ))
            }
            _ if self.property == Property::Rotation => {
                Quat::from_vec4(from).slerp(Quat::from_vec4(to), share).into()
            }
            _ => from.lerp(to, share),
        };
        self.finish(value)
    }

    fn finish(&self, value: Vec4) -> Vec4 {
        if self.property == Property::Rotation { unit(value) } else { value }
    }

    fn value(&self, index: usize) -> Vec4 {
        if self.way == Way::Smooth {
            return self.smooth(index, 1);
        }
        self.values.get(index).copied().unwrap_or_default()
    }

    /// One of the three values that a smooth curve has at a time.
    fn smooth(&self, index: usize, which: usize) -> Vec4 {
        let at = index.saturating_mul(SMOOTH_VALUES).saturating_add(which);
        self.values.get(at).copied().unwrap_or_default()
    }
}

impl Way {
    /// How many values it has for each time.
    fn values(self) -> usize {
        if self == Self::Smooth { SMOOTH_VALUES } else { 1 }
    }
}

/// How the curve of `channel` goes, and its times.
fn read_times(source: &Source, channel: &Channel<'_>) -> Result<(Way, Vec<f32>), AssetError> {
    let sampler = channel.sampler();
    let way = match sampler.interpolation() {
        Interpolation::Step => Way::Step,
        Interpolation::Linear => Way::Straight,
        Interpolation::CubicSpline => Way::Smooth,
    };
    let times = read_floats::<1>(source, &sampler.input(), sampler.input().count())?;
    let times: Vec<f32> = times.into_iter().flatten().collect();
    if times.is_empty() || times.first().is_some_and(|it| *it < 0.0) || !times.is_sorted() {
        return Err(AssetError::broken("the times of an animation are not in order"));
    }
    Ok((way, times))
}

/// A rotation of length 1; none when it has no length.
fn unit(rotation: Vec4) -> Vec4 {
    rotation.try_normalize().unwrap_or(Vec4::W)
}
