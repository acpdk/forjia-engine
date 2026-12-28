use gltf::Accessor;
use gltf::accessor::sparse::{IndexType, Sparse};
use gltf::accessor::{DataType, Dimensions};
use gltf::buffer::View;

use crate::AssetError;
use crate::source::Source;

/// An element that the file leaves out. The largest is a 4 by 4 matrix.
const ZEROS: [u8; 64] = [0; 64];

/// Reads `N` numbers of each of the `count` corners. Whole numbers that stand for 0 to 1 become that.
pub(crate) fn read_floats<const N: usize>(
    source: &Source,
    accessor: &Accessor<'_>,
    count: usize,
) -> Result<Vec<[f32; N]>, AssetError> {
    if accessor.count() != count {
        return Err(AssetError::broken("its corners do not all have the same data"));
    }
    if accessor.dimensions().multiplicity() != N {
        return Err(AssetError::broken("a list has the wrong number of numbers for each corner"));
    }
    let is_float = accessor.data_type() == DataType::F32;
    if !is_float && !accessor.normalized() {
        return Err(AssetError::broken("a list of numbers has the wrong type"));
    }
    let read = |bytes: &[u8]| match (accessor.data_type(), bytes) {
        (DataType::F32, &[a, b, c, d]) => f32::from_le_bytes([a, b, c, d]),
        (DataType::U8, &[a]) => f32::from(a) / f32::from(u8::MAX),
        (DataType::I8, &[a]) => (f32::from(a as i8) / f32::from(i8::MAX)).max(-1.0),
        (DataType::U16, &[a, b]) => f32::from(u16::from_le_bytes([a, b])) / f32::from(u16::MAX),
        (DataType::I16, &[a, b]) => {
            (f32::from(i16::from_le_bytes([a, b])) / f32::from(i16::MAX)).max(-1.0)
        }
        _ => f32::NAN,
    };
    let elements = elements(source, accessor)?;
    let size = accessor.data_type().size();
    let mut values = Vec::with_capacity(count);
    for element in elements {
        let mut value = [0.0; N];
        for (value, bytes) in value.iter_mut().zip(element.chunks_exact(size)) {
            *value = read(bytes);
        }
        if !value.iter().all(|number| number.is_finite()) {
            return Err(AssetError::broken("a list of numbers has one that is not a number"));
        }
        values.push(value);
    }
    Ok(values)
}

/// Reads whole numbers, for the corners of the triangles.
pub(crate) fn read_indices(
    source: &Source,
    accessor: &Accessor<'_>,
) -> Result<Vec<u32>, AssetError> {
    if accessor.dimensions() != Dimensions::Scalar {
        return Err(AssetError::broken("its triangles have the wrong type"));
    }
    let read = |bytes: &[u8]| match (accessor.data_type(), bytes) {
        (DataType::U8, &[a]) => Ok(u32::from(a)),
        (DataType::U16, &[a, b]) => Ok(u32::from(u16::from_le_bytes([a, b]))),
        (DataType::U32, &[a, b, c, d]) => Ok(u32::from_le_bytes([a, b, c, d])),
        _ => Err(AssetError::broken("its triangles have the wrong type")),
    };
    elements(source, accessor)?.map(read).collect()
}

/// Reads the four bones that each of the `count` corners follows.
pub(crate) fn read_bones(
    source: &Source,
    accessor: &Accessor<'_>,
    count: usize,
) -> Result<Vec<[u16; 4]>, AssetError> {
    let is_right = accessor.count() == count && accessor.dimensions() == Dimensions::Vec4;
    let read = |bytes: &[u8]| match (accessor.data_type(), bytes) {
        (DataType::U8, &[a, b, c, d]) if is_right => Ok([a, b, c, d].map(u16::from)),
        (DataType::U16, &[a, b, c, d, e, f, g, h]) if is_right => {
            Ok([[a, b], [c, d], [e, f], [g, h]].map(u16::from_le_bytes))
        }
        _ => Err(AssetError::broken("the bones of its corners have the wrong type")),
    };
    elements(source, accessor)?.map(read).collect()
}

/// The bytes of each element, checked to be inside the file. One that the file leaves out is 0.
fn elements<'a>(
    source: &'a Source,
    accessor: &Accessor<'a>,
) -> Result<impl Iterator<Item = &'a [u8]>, AssetError> {
    let (count, size) = (accessor.count(), accessor.size());
    let view = accessor.view();
    let stride = view.as_ref().and_then(|view| view.stride()).unwrap_or(size);
    let all = view.map(|view| slice(source, &view, accessor.offset(), (count, stride, size)));
    let all = all.transpose()?;
    let changes = accessor.sparse().map(|sparse| changes(source, &sparse, (count, size)));
    let mut changes = changes.transpose()?.unwrap_or_default().into_iter().peekable();
    let zeros = ZEROS.get(..size).unwrap_or_default();
    Ok((0..count).map(move |index| {
        let changed = changes.next_if(|(changed, _)| *changed == index);
        let own = || {
            let start = index.checked_mul(stride)?;
            all?.get(start..start.checked_add(size)?)
        };
        changed.map(|(_, bytes)| bytes).or_else(own).unwrap_or(zeros)
    }))
}

/// The elements that a list writes apart, by their order in it. Shape keys leave out this way what
/// they do not move.
fn changes<'a>(
    source: &'a Source,
    sparse: &Sparse<'a>,
    (count, size): (usize, usize),
) -> Result<Vec<(usize, &'a [u8])>, AssetError> {
    let (places, values) = (sparse.indices(), sparse.values());
    let width = match places.index_type() {
        IndexType::U8 => 1,
        IndexType::U16 => 2,
        IndexType::U32 => 4,
    };
    let few = sparse.count();
    let bytes = slice(source, &places.view(), places.offset(), (few, width, width))?;
    let values = slice(source, &values.view(), values.offset(), (few, size, size))?;
    let place =
        |bytes: &[u8]| bytes.iter().rev().fold(0, |sum, byte| sum << 8 | usize::from(*byte));
    let places = bytes.chunks_exact(width).map(place);
    let changes: Vec<_> = places.zip(values.chunks_exact(size)).collect();
    let is_in_order = changes.is_sorted_by(|a, b| a.0 < b.0);
    if !is_in_order || changes.last().is_some_and(|(last, _)| *last >= count) {
        return Err(AssetError::broken("a sparse list changes what it does not have"));
    }
    Ok(changes)
}

/// The part of `view` with `count` elements of `size` bytes, each `stride` after the one before.
fn slice<'a>(
    source: &'a Source,
    view: &View<'_>,
    offset: usize,
    (count, stride, size): (usize, usize, usize),
) -> Result<&'a [u8], AssetError> {
    let bytes = source.view(view)?.get(offset..).unwrap_or_default();
    let last = count.checked_sub(1);
    let end = last.and_then(|last| last.checked_mul(stride)?.checked_add(size));
    end.and_then(|end| bytes.get(..end))
        .filter(|_| stride >= size)
        .ok_or_else(|| AssetError::broken("a list of numbers is longer than its data"))
}
