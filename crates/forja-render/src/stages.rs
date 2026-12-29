//! How long the graphics card takes with each part of a picture, by its own clock.

use std::time::Duration;

/// More than the parts of any picture.
const MOST_MARKS: u32 = 64;
const BYTES_PER_MARK: u64 = 8;

/// What a graphics card needs to say it. Some have none, and a browser neither.
pub(crate) const FEATURES: wgpu::Features =
    wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

/// The time on the graphics card at the end of each part of one picture.
pub(crate) struct Stages {
    marks: wgpu::QuerySet,
    /// Of the part that ends in each mark. The first is the start of the picture.
    names: Vec<&'static str>,
}

impl Stages {
    /// Nothing if the graphics card cannot say the time.
    pub(crate) fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(FEATURES) {
            return None;
        }
        let marks = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("stages"),
            ty: wgpu::QueryType::Timestamp,
            count: MOST_MARKS,
        });
        Some(Self { marks, names: Vec::new() })
    }

    /// Everything asked for since the last mark is of `name`.
    pub(crate) fn end(&mut self, encoder: &mut wgpu::CommandEncoder, name: &'static str) {
        let mark = self.count();
        if mark < MOST_MARKS {
            encoder.write_timestamp(&self.marks, mark);
            self.names.push(name);
        }
    }

    fn count(&self) -> u32 {
        self.names.len() as u32
    }

    /// Asks for the marks, which can be read when `encoder` is done.
    pub(crate) fn resolve(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        let size = u64::from(self.count()).saturating_mul(BYTES_PER_MARK);
        let create = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("stages"),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let marks = create(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC);
        let readable = create(wgpu::BufferUsages::MAP_READ);
        encoder.resolve_query_set(&self.marks, 0..self.count(), &marks, 0);
        encoder.copy_buffer_to_buffer(&marks, 0, &readable, 0, size);
        readable
    }

    /// Each part once, in order, from the bytes of the marks. `period` is the nanoseconds of their unit.
    pub(crate) fn times(&self, bytes: &[u8], period: f32) -> Vec<(&'static str, Duration)> {
        let marks: Vec<u64> =
            bytes.as_chunks().0.iter().map(|mark| u64::from_le_bytes(*mark)).collect();
        times_of(&self.names, &marks, period)
    }
}

fn times_of(names: &[&'static str], marks: &[u64], period: f32) -> Vec<(&'static str, Duration)> {
    let mut times: Vec<(&'static str, Duration)> = Vec::new();
    for (name, (start, end)) in names.iter().skip(1).zip(marks.iter().zip(marks.iter().skip(1))) {
        let nanoseconds = end.saturating_sub(*start) as f64 * f64::from(period);
        let time = Duration::from_nanos(nanoseconds as u64);
        match times.iter_mut().find(|(other, _)| other == name) {
            Some((_, sum)) => *sum = sum.saturating_add(time),
            None => times.push((name, time)),
        }
    }
    times
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_between_two_marks_is_of_the_part_that_ends_there() {
        let times = times_of(&["start", "things", "smoke", "things"], &[100, 400, 500, 550], 2.0);
        let nanoseconds = Duration::from_nanos;
        assert_eq!(times, [("things", nanoseconds(700)), ("smoke", nanoseconds(200))]);
        assert_eq!(times_of(&["start", "things"], &[9, 4], 1.0), [("things", Duration::ZERO)]);
    }
}
