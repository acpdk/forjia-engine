use std::cell::OnceCell;

use forja_schema::Camera;
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::Frame;
use crate::contact::create_shade;
use crate::frame::{eye_of, to_bytes, view_projection};
use crate::lamp_shadows::{self, LampShadow};
use crate::lamps::LampTiles;
use crate::painter::{DEPTH, LIGHT};
use crate::shadows::{MAPS, SIDE, ShadowMap};

/// What is drawn: the picture, only how far each thing is, or what the sun sees.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    Picture,
    Depth,
    Shadows,
}

/// The first group of bindings of every shader that draws things: the camera, the sun and the
/// shadows.
pub(crate) struct Views {
    pub(crate) layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Takes the place of the maps when there are none, and while they are drawn.
    no_shadows: wgpu::TextureView,
    /// Takes the place of the contact shade.
    no_contact: wgpu::TextureView,
    /// Made when a scene first has shadows.
    shadows: OnceCell<wgpu::TextureView>,
    lamp_shadows: OnceCell<wgpu::TextureView>,
}

/// The views of one picture.
pub(crate) struct Prepared {
    pub(crate) picture: wgpu::BindGroup,
    /// From the scene to the picture.
    pub(crate) matrix: Mat4,
    /// The camera without contact shade, to measure it.
    pub(crate) depth: wgpu::BindGroup,
    pub(crate) shadows: Vec<wgpu::BindGroup>,
    /// The lamps with shadows, with a view for each map.
    pub(crate) lamps: Vec<(LampShadow, Vec<wgpu::BindGroup>)>,
    /// Pixels of a side of those maps.
    pub(crate) lamp_side: u32,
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
            Self::Depth | Self::Shadows => "shadow",
        }
    }

    pub(crate) fn targets(
        self,
        blend: Option<wgpu::BlendState>,
    ) -> Vec<Option<wgpu::ColorTargetState>> {
        let write_mask = wgpu::ColorWrites::ALL;
        match self {
            Self::Picture => {
                vec![Some(wgpu::ColorTargetState { format: LIGHT, blend, write_mask })]
            }
            Self::Depth | Self::Shadows => Vec::new(),
        }
    }

    pub(crate) fn depth(self, writes: bool) -> Option<wgpu::DepthStencilState> {
        let bias = match self {
            Self::Picture | Self::Depth => Default::default(),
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
                entry(
                    3,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    4,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    5,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    6,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadows"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        Self {
            layout,
            sampler,
            no_shadows: create_map(device, (1, 1)),
            no_contact: create_shade(device, wgpu::Extent3d::default()),
            shadows: OnceCell::new(),
            lamp_shadows: OnceCell::new(),
        }
    }

    /// Where the shadows are drawn, the maps two by two.
    pub(crate) fn shadows(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        let side = SIDE.saturating_mul(2);
        self.shadows.get_or_init(|| create_map(device, (side, side)))
    }

    /// Where the shadows of the lamps are drawn.
    pub(crate) fn lamp_shadows(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        self.lamp_shadows.get_or_init(|| create_map(device, lamp_shadows::SIZE))
    }

    /// `camera` is the one of `frame`, maybe moved. With `has_grid`, images are moved to a whole
    /// pixel.
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (camera, size, has_grid): (&Camera, (u32, u32), bool),
        frame: &Frame,
        maps: Option<&[ShadowMap; MAPS]>,
        contact: Option<&wgpu::TextureView>,
    ) -> Prepared {
        let bytes = |matrix: Mat4, has_grid, maps: &[ShadowMap]| {
            view_bytes(matrix, camera, (has_grid, contact.is_some()), frame, maps)
        };
        let shadows = maps.map_or(&self.no_shadows, |_| self.shadows(device));
        let maps = maps.map_or(&[][..], |maps| &maps[..]);
        let matrix = view_projection(camera, size.0 as f32 / size.1 as f32);
        let picture = bytes(matrix, has_grid, maps);
        let found = LampTiles::new(&frame.lamps, matrix, camera.position.into(), size);
        let lamps = Lamps::new(device, queue, &found);
        let of_lamps =
            if found.shadows.is_empty() { &self.no_shadows } else { self.lamp_shadows(device) };
        let nothing = (&self.no_shadows, &self.no_contact, &self.no_shadows);
        let from = |matrix| self.bind(device, &bytes(matrix, false, &[]), nothing, &lamps);
        Prepared {
            matrix,
            picture: self.bind(
                device,
                &picture,
                (shadows, contact.unwrap_or(&self.no_contact), of_lamps),
                &lamps,
            ),
            depth: self.bind(device, &picture, nothing, &lamps),
            shadows: maps.iter().map(|map| from(map.matrix)).collect(),
            lamp_side: found.shadow_side,
            lamps: found
                .shadows
                .into_iter()
                .map(|lamp| {
                    let views = lamp.maps.iter().map(|map| from(map.matrix)).collect();
                    (lamp, views)
                })
                .collect(),
        }
    }

    fn bind(
        &self,
        device: &wgpu::Device,
        contents: &[u8],
        (shadows, contact, of_lamps): (&wgpu::TextureView, &wgpu::TextureView, &wgpu::TextureView),
        lamps: &Lamps,
    ) -> wgpu::BindGroup {
        let usage = wgpu::BufferUsages::UNIFORM;
        let label = Some("view");
        let numbers =
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage });
        let resources = [
            numbers.as_entire_binding(),
            wgpu::BindingResource::TextureView(shadows),
            wgpu::BindingResource::Sampler(&self.sampler),
            lamps.lamps.as_entire_binding(),
            wgpu::BindingResource::TextureView(&lamps.tiles),
            wgpu::BindingResource::TextureView(contact),
            wgpu::BindingResource::TextureView(of_lamps),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let layout = &self.layout;
        device.create_bind_group(&wgpu::BindGroupDescriptor { label, layout, entries: &entries })
    }
}

/// The lamps of a picture, in the graphics card.
struct Lamps {
    lamps: wgpu::Buffer,
    tiles: wgpu::TextureView,
}

impl Lamps {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, found: &LampTiles) -> Self {
        let lamps = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("lamps"),
            contents: &found.lamps,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let (width, height) = found.size;
        let descriptor = wgpu::TextureDescriptor {
            label: Some("lamps of each tile"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        let order = wgpu::util::TextureDataOrder::LayerMajor;
        let tiles = device.create_texture_with_data(queue, &descriptor, order, &found.tiles);
        Self { lamps, tiles: tiles.create_view(&Default::default()) }
    }
}

/// Fog that leaves 5 % of what is behind it, as the exponent of e.
const NEARLY_HIDDEN: f32 = 3.0;

/// The shader's `View`.
fn view_bytes(
    matrix: Mat4,
    camera: &Camera,
    (has_grid, has_contact): (bool, bool),
    Frame { sun, sky, fog, background, lamps, .. }: &Frame,
    maps: &[ShadowMap],
) -> Vec<u8> {
    let direction = Vec3::from(sun.direction).normalize_or_zero();
    let (color, ambient) = (Vec3::from(sun.color), Vec3::from(sun.ambient));
    let mut numbers = matrix.to_cols_array().to_vec();
    numbers.extend(eye_of(camera));
    let thickness = fog.as_ref().map_or(0.0, |fog| NEARLY_HIDDEN / fog.visibility);
    let thinning = fog.as_ref().and_then(|fog| fog.height).map_or(0.0, f32::recip);
    let fog_color = fog.as_ref().and_then(|fog| fog.color);
    let fog_color = fog_color.or(sky.as_ref().map(|sky| sky.horizon)).unwrap_or(*background);
    numbers.extend(Vec3::from(camera.position).extend(thickness).to_array());
    numbers.extend(Vec3::from(fog_color).extend(thinning).to_array());
    numbers.extend(direction.extend(f32::from(u8::from(has_grid))).to_array());
    numbers.extend(color.extend(maps.len() as f32).to_array());
    numbers.extend(ambient.extend(f32::from(u8::from(sky.is_some()))).to_array());
    let colors = sky.as_ref().map_or([[0.0; 3]; 3], |sky| [sky.top, sky.horizon, sky.ground]);
    for (color, is_used) in colors.into_iter().zip([!lamps.is_empty(), has_contact, false]) {
        numbers.extend(Vec3::from(color).extend(f32::from(u8::from(is_used))).to_array());
    }
    let map = |index| maps.get(index);
    numbers.extend(
        (0..MAPS).flat_map(|it| map(it).map_or(Mat4::IDENTITY, |map| map.matrix).to_cols_array()),
    );
    numbers.extend((0..MAPS).map(|it| map(it).map_or(0.0, |map| map.pixel)));
    to_bytes(&numbers)
}

fn create_map(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadows"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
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
