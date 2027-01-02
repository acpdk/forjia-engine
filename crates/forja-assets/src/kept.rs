//! Keeps on the disk what takes long to find out of a model, so that it is found out once.
//!
//! What is kept is named after everything that it was made from: the corners, the triangles, the pixels
//! and the code of this crate. So a model that changes, or another version of the engine, never finds
//! what is old, and nobody has to delete anything. What is read is exactly, bit by bit, what would be
//! worked out again; a file that is damaged or cut counts as one that is not there.

use std::path::Path;

use glam::{Mat4, UVec3, Vec3};

use crate::{Alpha, Field, FieldCell, Mesh, Model, Patch, Patches, Step, TextureUse, Vertex};

/// The code that works it out, from `build.rs`.
const CODE: &str = env!("FORJA_ASSETS_CODE");
/// Largest file that is read. The largest model takes less.
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const BYTES_PER_MARK: usize = 16;

/// What the processor finds out of a model: the patches of each mesh, and the field if it was asked for.
pub type Found = (Vec<Patches>, Option<Field>);

impl Model {
    /// [`Self::patches`] and, with `has_field`, [`Self::field`]. They are read from `folder` if they are
    /// there, and left there otherwise. Without a folder, or if it cannot be used, they are worked out.
    pub fn found(&self, has_field: bool, folder: Option<&Path>) -> Found {
        let work = || (self.patches(), has_field.then(|| self.field()).flatten());
        // It takes longer to look for one without triangles, such as a ground.
        let Some(folder) = folder.filter(|_| self.triangles() > 0) else { return work() };
        let name = format!("{:032x}", self.mark(has_field));
        let kept = forja_files::read_kept(folder, &name, MAX_BYTES);
        if let Some(found) = kept.and_then(|bytes| self.read_found(&bytes)) {
            return found;
        }
        let found = work();
        forja_files::keep(folder, &name, &write(&found));
        found
    }

    /// What its patches and its field are made from, as a number.
    fn mark(&self, has_field: bool) -> u128 {
        let mut mark = Mark::default();
        CODE.bytes().for_each(|byte| mark.add(byte.into()));
        mark.add(has_field.into());
        mark.points(&self.bounds);
        if let Some(rig) = &self.rig {
            let bones: Vec<Mat4> = rig.pose(&[]);
            mark.numbers(bones.iter().flat_map(Mat4::to_cols_array));
            mark.numbers(rig.weights(&[], &Default::default()));
        }
        for mesh in &self.meshes {
            mark.mesh(mesh);
            let textures = [mesh.material.base_texture, mesh.material.emissive_texture];
            for texture in textures.into_iter().filter(|_| has_field) {
                mark.texture(self, texture);
            }
        }
        mark.end()
    }

    fn read_found(&self, bytes: &[u8]) -> Option<Found> {
        let (bytes, end) = bytes.split_at_checked(bytes.len().checked_sub(BYTES_PER_MARK)?)?;
        if mark_of(bytes).to_le_bytes() != *end {
            return None;
        }
        let mut reading = Reading(bytes);
        let patches = self.meshes.iter().map(|mesh| reading.patches(mesh.vertices.len()));
        let patches = patches.collect::<Option<_>>()?;
        let field = if reading.count()? == 0 { None } else { Some(reading.field()?) };
        reading.0.is_empty().then_some((patches, field))
    }
}

fn write((patches, field): &Found) -> Vec<u8> {
    let mut writing = Writing(Vec::new());
    patches.iter().for_each(|it| writing.patches(it));
    writing.count(field.is_some().into());
    if let Some(field) = field {
        writing.field(field);
    }
    let mark = mark_of(&writing.0);
    writing.0.extend(mark.to_le_bytes());
    writing.0
}

/// Two numbers of 64 bits that take in words, each in its own way. It finds differences, and is not for
/// security.
struct Mark([u64; 2]);

impl Default for Mark {
    fn default() -> Self {
        Self([0x9e37_79b9_7f4a_7c15, 0xc2b2_ae3d_27d4_eb4f])
    }
}

impl Mark {
    fn add(&mut self, word: u64) {
        let [a, b] = self.0;
        self.0 = [
            (a ^ word).wrapping_mul(0x9fb2_1c65_1e98_df25).rotate_left(29),
            b.rotate_left(31).wrapping_add(word).wrapping_mul(0xd6e8_feb8_6659_fd93),
        ];
    }

    fn end(mut self) -> u128 {
        // The last words reach every bit.
        (0..4).for_each(|_| self.add(0));
        let [a, b] = self.0.map(|it| u128::from(it ^ (it >> 32)));
        (a << 64) | b
    }

    fn numbers(&mut self, numbers: impl IntoIterator<Item = f32>) {
        let mut count = 0_u64;
        for number in numbers {
            self.add(number.to_bits().into());
            count = count.wrapping_add(1);
        }
        self.add(count);
    }

    fn points(&mut self, points: &[Vec3]) {
        points.iter().for_each(|it| self.point(*it));
    }

    fn point(&mut self, Vec3 { x, y, z }: Vec3) {
        self.pair(x, y);
        self.add(z.to_bits().into());
    }

    fn pair(&mut self, a: f32, b: f32) {
        self.add((u64::from(a.to_bits()) << 32) | u64::from(b.to_bits()));
    }

    fn four(&mut self, four: [u16; 4]) {
        let [[a, b], [c, d], [e, f], [g, h]] = four.map(u16::to_le_bytes);
        self.add(u64::from_le_bytes([a, b, c, d, e, f, g, h]));
    }

    fn mesh(&mut self, mesh: &Mesh) {
        self.add(mesh.vertices.len() as u64);
        for vertex in &mesh.vertices {
            self.points(&[vertex.position, vertex.normal]);
            let [u, v] = vertex.uv;
            self.pair(u, v);
            [vertex.color, vertex.bones, vertex.weights].into_iter().for_each(|it| self.four(it));
        }
        self.add(mesh.indices.len() as u64);
        mesh.indices.iter().for_each(|it| self.add((*it).into()));
        self.add(mesh.shifts.len() as u64);
        for shift in &mesh.shifts {
            self.add((u64::from(shift.corner) << 16) | u64::from(shift.shape));
            self.points(&[shift.position, shift.normal]);
        }
        let material = &mesh.material;
        self.numbers(material.base_color.into_iter().chain(material.emissive));
        self.add(material.double_sided.into());
        match material.alpha {
            Alpha::Opaque => self.add(0),
            Alpha::Blend => self.add(1),
            Alpha::Mask(cutoff) => self.add((u64::from(cutoff.to_bits()) << 2) | 2),
        }
    }

    fn texture(&mut self, model: &Model, texture: Option<TextureUse>) {
        let Some(texture) = texture else { return self.add(0) };
        self.add(1);
        [texture.wrap_u, texture.wrap_v].into_iter().for_each(|it| self.add(it as u64));
        if let Some(image) = model.textures.get(texture.index) {
            self.add((u64::from(image.width) << 32) | u64::from(image.height));
            self.bytes(&image.rgba);
        }
    }

    fn bytes(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        words.iter().for_each(|it| self.add(u64::from_le_bytes(*it)));
        rest.iter().for_each(|it| self.add((*it).into()));
        self.add(bytes.len() as u64);
    }
}

fn mark_of(bytes: &[u8]) -> u128 {
    let mut mark = Mark::default();
    mark.bytes(bytes);
    mark.end()
}

struct Writing(Vec<u8>);

impl Writing {
    /// Small numbers take few bytes: 7 bits in each one, and whether another follows.
    fn count(&mut self, mut number: u64) {
        while number >= 0x80 {
            self.0.push((number & 0x7f) as u8 | 0x80);
            number >>= 7;
        }
        self.0.push(number as u8);
    }

    /// Nothing is 0, and the others are one more.
    fn place(&mut self, place: Option<usize>) {
        self.count(place.map_or(0, |it| (it as u64).saturating_add(1)));
    }

    fn number(&mut self, number: f32) {
        self.0.extend(number.to_le_bytes());
    }

    fn point(&mut self, point: Vec3) {
        point.to_array().into_iter().for_each(|it| self.number(it));
    }

    fn patches(&mut self, found: &Patches) {
        self.count(found.added.len() as u64);
        for vertex in &found.added {
            self.point(vertex.position);
            self.point(vertex.normal);
            vertex.uv.into_iter().for_each(|it| self.number(it));
            let whole = [vertex.color, vertex.bones, vertex.weights];
            self.0.extend(whole.as_flattened().iter().flat_map(|it| it.to_le_bytes()));
        }
        self.count(found.steps.len() as u64);
        for step in &found.steps {
            self.point(step.middle);
            [step.radius, step.mistake, step.outline].into_iter().for_each(|it| self.number(it));
        }
        self.count(found.patches.len() as u64);
        for patch in &found.patches {
            self.place(patch.made_by);
            self.place(patch.replaced_by);
            self.count(patch.indices.len() as u64);
            // Those that follow each other are near, so most take one or two bytes.
            let mut last = 0_i64;
            for index in &patch.indices {
                let index = i64::from(*index);
                let step = index.wrapping_sub(last);
                self.count(((step << 1) ^ (step >> 63)) as u64);
                last = index;
            }
        }
    }

    fn field(&mut self, field: &Field) {
        field.size.to_array().into_iter().for_each(|it| self.count(it.into()));
        self.point(field.corner);
        self.number(field.cell);
        field.cells.iter().for_each(|it| self.number(it.distance));
        // Many cells that follow each other have the colours of the same surface.
        let bits =
            |it: &FieldCell| [it.color, it.emissive].map(|it| it.to_array().map(f32::to_bits));
        for same in field.cells.chunk_by(|a, b| bits(a) == bits(b)) {
            let Some(first) = same.first() else { continue };
            self.count(same.len() as u64);
            self.point(first.color);
            self.point(first.emissive);
        }
    }
}

/// What is left to read. Each part is nothing when it is not as [`Writing`] leaves it.
struct Reading<'a>(&'a [u8]);

impl Reading<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (taken, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*taken)
    }

    fn count(&mut self) -> Option<u64> {
        let mut number = 0_u64;
        for shift in (0..64).step_by(7) {
            let [byte] = self.take()?;
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    /// How many things follow that take a byte or more each.
    fn length(&mut self) -> Option<usize> {
        usize::try_from(self.count()?).ok().filter(|it| *it <= self.0.len())
    }

    /// As [`Writing::place`], below `end`.
    fn place(&mut self, end: usize) -> Option<Option<usize>> {
        match usize::try_from(self.count()?).ok()?.checked_sub(1) {
            Some(place) => (place < end).then_some(Some(place)),
            None => Some(None),
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes)
    }

    fn point(&mut self) -> Option<Vec3> {
        Some(Vec3::new(self.number()?, self.number()?, self.number()?))
    }

    fn four(&mut self) -> Option<[u16; 4]> {
        let bytes: [u8; 8] = self.take()?;
        let [a, b, c, d, e, f, g, h] = bytes;
        Some([[a, b], [c, d], [e, f], [g, h]].map(u16::from_le_bytes))
    }

    fn patches(&mut self, corners: usize) -> Option<Patches> {
        let added = (0..self.length()?).map(|_| {
            Some(Vertex {
                position: self.point()?,
                normal: self.point()?,
                uv: [self.number()?, self.number()?],
                color: self.four()?,
                bones: self.four()?,
                weights: self.four()?,
            })
        });
        let added: Vec<Vertex> = added.collect::<Option<_>>()?;
        let steps = (0..self.length()?).map(|_| {
            Some(Step {
                middle: self.point()?,
                radius: self.number()?,
                mistake: self.number()?,
                outline: self.number()?,
            })
        });
        let steps: Vec<Step> = steps.collect::<Option<_>>()?;
        let corners = corners.saturating_add(added.len());
        let patches = (0..self.length()?).map(|_| {
            let (made_by, replaced_by) = (self.place(steps.len())?, self.place(steps.len())?);
            let count = self.length()?;
            let mut indices = Vec::with_capacity(count);
            let mut last = 0_i64;
            for _ in 0..count {
                let step = self.count()?;
                last = last.checked_add((step >> 1) as i64 ^ (step & 1).wrapping_neg() as i64)?;
                let index = u32::try_from(last).ok().filter(|it| (*it as usize) < corners)?;
                indices.push(index);
            }
            Some(Patch { indices, made_by, replaced_by })
        });
        let patches = patches.collect::<Option<_>>()?;
        Some(Patches { patches, added, steps })
    }

    fn field(&mut self) -> Option<Field> {
        let side = |it: &mut Self| u32::try_from(it.count()?).ok();
        let size = UVec3::new(side(self)?, side(self)?, side(self)?);
        let (corner, cell) = (self.point()?, self.number()?);
        let sides = size.to_array().map(|it| it as usize);
        let count = sides.into_iter().try_fold(1_usize, usize::checked_mul)?;
        if count > self.0.len() {
            return None;
        }
        let far = |_| Some(FieldCell { distance: self.number()?, ..FieldCell::default() });
        let mut cells: Vec<FieldCell> = (0..count).map(far).collect::<Option<_>>()?;
        let mut left = &mut cells[..];
        while !left.is_empty() {
            let same = usize::try_from(self.count()?).ok().filter(|it| *it > 0)?;
            let (now, rest) = left.split_at_mut_checked(same)?;
            let (color, emissive) = (self.point()?, self.point()?);
            now.iter_mut().for_each(|it| (it.color, it.emissive) = (color, emissive));
            left = rest;
        }
        Some(Field { size, corner, cell, cells })
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
