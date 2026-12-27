use std::cell::OnceCell;

use forja_schema::{Camera, Sun};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::frame::{eye_of, to_bytes, view_projection};
use crate::painter::{COLOR, DEPTH};
use crate::shadows::{MAPS, SIDE, ShadowMap};

/// What is drawn: the picture, or what the sun sees.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    Picture,
    Shadows,
}

/// The first group of bindings of every shader that draws things: the camera, the sun and the
/// shadows.
pub(crate) struct Views {
    pub(crate) layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Takes the place of the maps when there are none, and while they are drawn.
    no_shadows: wgpu::TextureView,
    /// Made when a scene first has shadows.
    shadows: OnceCell<wgpu::TextureView>,
}

/// The views of one picture.
pub(crate) struct Prepared {
    pub(crate) picture: wgpu::BindGroup,
    pub(crate) shadows: Vec<wgpu::BindGroup>,
}

impl Stage {
    /// Joins a shader with what all of them share.
    pub(crate) fn compile(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
        let source = [include_str!("light.wgsl"), source].concat();
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        })
    }

    /// The function of the shader for each pixel. Those that need none to draw their shadow have no
    /// function with that name.
    pub(crate) fn entry_point(self) -> &'static str {
        match self {
            Self::Picture => "fragment",
            Self::Shadows => "shadow",
        }
    }

    pub(crate) fn targets(
        self,
        blend: Option<wgpu::BlendState>,
    ) -> Vec<Option<wgpu::ColorTargetState>> {
        let write_mask = wgpu::ColorWrites::ALL;
        match self {
            Self::Picture => {
                vec![Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask })]
            }
            Self::Shadows => Vec::new(),
        }
    }

    pub(crate) fn depth(self, writes: bool) -> Option<wgpu::DepthStencilState> {
        let bias = match self {
            Self::Picture => Default::default(),
            // Pushes the shadow into the thing, more where the light grazes it.
            Self::Shadows => wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
        };
        Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(writes),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias,
        })
    }
}

impl Views {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadows"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        Self { layout, sampler, no_shadows: create_map(device, 1), shadows: OnceCell::new() }
    }

    /// Where the shadows are drawn, the maps two by two.
    pub(crate) fn shadows(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        self.shadows.get_or_init(|| create_map(device, SIDE.saturating_mul(2)))
    }

    /// With `has_grid`, images are moved to a whole pixel.
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        (camera, aspect, has_grid): (&Camera, f32, bool),
        sun: &Sun,
        maps: Option<&[ShadowMap; MAPS]>,
    ) -> Prepared {
        let bytes = |matrix: Mat4, has_grid, maps: &[ShadowMap]| {
            view_bytes(matrix, eye_of(camera), has_grid, sun, maps)
        };
        let shadows = maps.map_or(&self.no_shadows, |_| self.shadows(device));
        let maps = maps.map_or(&[][..], |maps| &maps[..]);
        let picture = bytes(view_projection(camera, aspect), has_grid, maps);
        Prepared {
            picture: self.bind(device, &picture, shadows),
            shadows: maps
                .iter()
                .map(|map| self.bind(device, &bytes(map.matrix, false, &[]), &self.no_shadows))
                .collect(),
        }
    }

    fn bind(
        &self,
        device: &wgpu::Device,
        contents: &[u8],
        shadows: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let usage = wgpu::BufferUsages::UNIFORM;
        let label = Some("view");
        let numbers =
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage });
        let resources = [
            numbers.as_entire_binding(),
            wgpu::BindingResource::TextureView(shadows),
            wgpu::BindingResource::Sampler(&self.sampler),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let layout = &self.layout;
        device.create_bind_group(&wgpu::BindGroupDescriptor { label, layout, entries: &entries })
    }
}

/// The shader's `View`.
fn view_bytes(
    matrix: Mat4,
    eye: [f32; 4],
    has_grid: bool,
    sun: &Sun,
    maps: &[ShadowMap],
) -> Vec<u8> {
    let direction = Vec3::from(sun.direction).normalize_or_zero();
    let (color, ambient) = (Vec3::from(sun.color), Vec3::from(sun.ambient));
    let mut numbers = matrix.to_cols_array().to_vec();
    numbers.extend(eye);
    numbers.extend(direction.extend(f32::from(u8::from(has_grid))).to_array());
    numbers.extend(color.extend(maps.len() as f32).to_array());
    numbers.extend(ambient.extend(0.0).to_array());
    let map = |index| maps.get(index);
    numbers.extend(
        (0..MAPS).flat_map(|it| map(it).map_or(Mat4::IDENTITY, |map| map.matrix).to_cols_array()),
    );
    numbers.extend((0..MAPS).map(|it| map(it).map_or(0.0, |map| map.pixel)));
    to_bytes(&numbers)
}

fn create_map(device: &wgpu::Device, side: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadows"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
