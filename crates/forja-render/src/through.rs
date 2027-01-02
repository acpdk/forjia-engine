use glam::{Mat4, Vec3, Vec4Swizzles};

use crate::coats::{Behind, Film};
use crate::picture_device::PictureDevice;
use crate::sight::Ball;
use crate::view::{Stage, Views};
use crate::water::{begin, copy, uniform};

/// Draws what sees what is behind it, over a picture that has everything else.
pub(crate) struct Through {
    /// What its shaders read of the picture.
    layout: wgpu::BindGroupLayout,
    pub(crate) pipeline_layout: wgpu::PipelineLayout,
    sampler: wgpu::Sampler,
}

/// The picture before what is being drawn.
struct Before {
    light: wgpu::TextureView,
    depth: wgpu::TextureView,
    bindings: wgpu::BindGroup,
}

/// A part of the picture: its left bottom and its right top corner, from -1 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part([f32; 2], [f32; 2]);

impl Through {
    /// `coats` is the group of a material of the game.
    pub(crate) fn new(device: &wgpu::Device, views: &Views, coats: &wgpu::BindGroupLayout) -> Self {
        let texture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let kinds = [
            numbers,
            texture(wgpu::TextureSampleType::Depth),
            texture(wgpu::TextureSampleType::Float { filterable: true }),
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        ];
        let entries = (0..).zip(kinds).map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("through"),
            entries: &entries.collect::<Vec<_>>(),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("through"),
            bind_group_layouts: &[Some(&views.layout), Some(coats), Some(&layout)],
            immediate_size: 0,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("through"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { layout, pipeline_layout, sampler }
    }

    /// Draws `things`, the farthest first, in `light`, whose things are in `depth`. Returns the depth
    /// with them too. The camera is in `view`, and `matrix` goes from the scene to the picture.
    pub(crate) fn draw(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (view, matrix, stage): (&wgpu::BindGroup, Mat4, Stage),
        things: &[Behind<'_>],
        (light, depth): (&wgpu::TextureView, &wgpu::TextureView),
    ) -> wgpu::TextureView {
        let with_things = device.take_like(depth);
        copy(encoder, depth, &with_things);
        let before = self.prepare(device, matrix, light, depth);
        for together in groups(things, matrix) {
            copy(encoder, light, &before.light);
            copy(encoder, &with_things, &before.depth);
            let mut pass = begin(encoder, light, Some(&with_things));
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(2, &before.bindings, &[]);
            together.iter().for_each(|it| it.draw(&mut pass, stage));
        }
        with_things
    }

    /// Lays `films` over the picture in `light`, one after another.
    pub(crate) fn lay(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (view, matrix): (&wgpu::BindGroup, Mat4),
        films: &[Film<'_>],
        (light, depth): (&wgpu::TextureView, &wgpu::TextureView),
    ) {
        let before = self.prepare(device, matrix, light, depth);
        copy(encoder, depth, &before.depth);
        for film in films {
            copy(encoder, light, &before.light);
            let mut pass = begin(encoder, light, None);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(2, &before.bindings, &[]);
            film.draw(&mut pass);
        }
    }

    /// Neither the picture nor its depth can be read while they are drawn, so they are copied here.
    fn prepare(
        &self,
        device: &PictureDevice,
        matrix: Mat4,
        light: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) -> Before {
        // In 64 bits, because far things are only told apart by the last digits.
        let to_scene = matrix.as_dmat4().inverse().as_mat4().to_cols_array();
        let to_scene = uniform(device, &to_scene);
        let (light, depth) = (device.take_like(light), device.take_like(depth));
        let resources = [
            to_scene.as_entire_binding(),
            wgpu::BindingResource::TextureView(&depth),
            wgpu::BindingResource::TextureView(&light),
            wgpu::BindingResource::Sampler(&self.sampler),
        ];
        let entries = (0..).zip(resources);
        let entries = entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("through"),
            layout: &self.layout,
            entries: &entries.collect::<Vec<_>>(),
        });
        Before { light, depth, bindings }
    }
}

/// Those that may be drawn one after another with the same copy of the picture, because none is in
/// front of another.
fn groups<'a, 'b>(things: &'a [Behind<'b>], matrix: Mat4) -> Vec<&'a [Behind<'b>]> {
    let mut groups = Vec::new();
    let mut first = 0;
    let mut parts: Vec<Part> = Vec::new();
    for (index, thing) in things.iter().enumerate() {
        let part = Part::of(thing.ball, matrix);
        if parts.iter().any(|it| it.touches(&part)) {
            groups.extend(things.get(first..index));
            first = index;
            parts.clear();
        }
        parts.push(part);
    }
    groups.extend(things.get(first..).filter(|it| !it.is_empty()));
    groups
}

impl Part {
    const WHOLE: Self = Self([-1.0; 2], [1.0; 2]);

    /// Where a ball is seen, or more.
    fn of(ball: Ball, matrix: Mat4) -> Self {
        let mut part = Self([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for index in 0..8_u8 {
            let side = |bit: u8| if index & bit == 0 { -1.0 } else { 1.0 };
            let corner = ball.middle + Vec3::new(side(1), side(2), side(4)) * ball.radius;
            let clip = matrix.mul_vec4(corner.extend(1.0));
            // Behind the camera a place has no pixel.
            if clip.w < 0.001 || clip.w.is_nan() {
                return Self::WHOLE;
            }
            let [x, y] = (clip.xy() / clip.w).to_array();
            part.0 = [part.0[0].min(x), part.0[1].min(y)];
            part.1 = [part.1[0].max(x), part.1[1].max(y)];
        }
        part
    }

    fn touches(&self, other: &Self) -> bool {
        let meets = |axis: usize| {
            let parts = [self.0, self.1, other.0, other.1].map(|it| it.get(axis).copied());
            let [Some(start), Some(end), Some(first), Some(last)] = parts else { return true };
            start <= last && first <= end
        };
        meets(0) && meets(1)
    }
}

#[cfg(test)]
mod tests {
    use forja_schema::{Camera, Projection};

    use super::*;
    use crate::frame::view_projection;

    #[test]
    fn knows_which_parts_of_the_picture_touch() {
        let projection = Projection::Perspective { fov_degrees: 57.0 };
        let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
        let matrix = view_projection(&camera, 1.0);
        let part =
            |x: f32, z: f32| Part::of(Ball { middle: Vec3::new(x, 0.0, z), radius: 0.5 }, matrix);
        assert!(part(0.0, -5.0).touches(&part(0.0, -9.0)));
        assert!(!part(-1.5, -5.0).touches(&part(1.5, -5.0)));
        // Around the camera it may be anywhere.
        assert_eq!(part(0.0, 0.2), Part::WHOLE);
    }
}
