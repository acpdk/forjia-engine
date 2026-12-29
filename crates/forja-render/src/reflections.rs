use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;

use forja_schema::{FAR_METRES, NEAR_METRES};
use glam::camera::rh::{proj::directx, view};
use glam::{Mat3, Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::Item;
use crate::frame::to_bytes;
use crate::painter::{DEPTH, LIGHT};
use crate::view::{Stage, Views};

/// How much of the light around it each thing sends back.
pub(crate) const SHARE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Most rooms with reflections in one picture, as in `light.wgsl`.
pub(crate) const MAX_ROOMS: usize = 8;
/// How many times light bounces in a room before it reaches what is seen. `judge` says that with 2, two
/// rooms of light colours lost a sixth of all their light.
pub(crate) const BOUNCED_TIMES: usize = 6;
/// Pixels of a side of what a room sees to each side, and of the square that joins them, as in
/// `reflections.wgsl`.
pub(crate) const SIDE: u32 = 256;
/// Sizes of the square, for a mirror and for each roughness, as in `reflections.wgsl`.
const LEVELS: u32 = 6;
pub(crate) const FACES: u32 = 6;
/// Places along each side of a room where the light from all sides is known, as in `light.wgsl`.
const CELLS: u32 = 8;
/// Patches along a side of what is seen to each direction, as in `bounce.wgsl`.
const PATCHES: u32 = 16;

/// The rooms of a picture: when there are too many, the nearest to `eye`. The smallest goes first,
/// because one may be inside another.
pub(crate) fn rooms_of(rooms: &[Item], eye: Vec3) -> Vec<Item> {
    let distance =
        |it: &Item| Vec3::from(it.position).distance(eye) - Vec3::from(it.size).length() / 2.0;
    let volume = |it: &Item| it.size.iter().product::<f32>();
    let mut rooms = rooms.to_vec();
    rooms.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
    rooms.truncate(MAX_ROOMS);
    let place = |it: &Item| it.position.map(f32::to_bits);
    rooms.sort_by(|a, b| volume(a).total_cmp(&volume(b)).then_with(|| place(a).cmp(&place(b))));
    rooms
}

/// The shader's `rooms`.
pub(crate) fn room_bytes(rooms: &[Item]) -> Vec<u8> {
    let mut numbers = Vec::new();
    for room in rooms {
        let middle = Vec3::from(room.position);
        let turn = Mat3::from_quat(Quat::from_array(room.rotation));
        for (axis, side) in [turn.x_axis, turn.y_axis, turn.z_axis].into_iter().zip(room.size) {
            let row = axis * (2.0 / side);
            numbers.extend(row.extend(-row.dot(middle)).to_array());
        }
        numbers.extend(middle.extend(0.0).to_array());
    }
    numbers.resize(MAX_ROOMS.saturating_mul(16), 0.0);
    to_bytes(&numbers)
}

/// What the middle of a room sees to each side, in the order of a cube. A cube has its scene in a
/// mirror, so the first axis goes the other way.
pub(crate) fn faces_of(room: &Item) -> [Mat4; FACES as usize] {
    let turns = [
        (Vec3::NEG_X, Vec3::Y),
        (Vec3::X, Vec3::Y),
        (Vec3::Y, Vec3::NEG_Z),
        (Vec3::NEG_Y, Vec3::Z),
        (Vec3::Z, Vec3::Y),
        (Vec3::NEG_Z, Vec3::Y),
    ];
    let near = NEAR_METRES;
    let projection = directx::frustum(-near, near, -near, near, near, FAR_METRES);
    turns.map(|(forward, up)| {
        projection.mul_mat4(&view::look_to_mat4(room.position.into(), forward, up))
    })
}

/// Where the reflections of all the rooms, and the light that bounces in them, are drawn and kept.
pub(crate) struct Reflections {
    finest: wgpu::RenderPipeline,
    rougher: wgpu::RenderPipeline,
    patches: wgpu::RenderPipeline,
    gather: wgpu::RenderPipeline,
    relight: Relight,
    smoothing: wgpu::Sampler,
    /// Made when a scene first has them.
    textures: OnceCell<Textures>,
    /// What each room shows, by its place in the texture.
    marks: RefCell<BTreeMap<u32, u64>>,
}

struct Relight {
    pipeline: wgpu::RenderPipeline,
    sources: wgpu::BindGroupLayout,
}

struct Textures {
    kept: wgpu::Texture,
    /// What a room sees to each side with the light that comes straight from the sun, the sky and
    /// the lamps, how much of the rest it sends back, and how far it is.
    sides: wgpu::Texture,
    shares: wgpu::Texture,
    depths: wgpu::Texture,
    /// `sides` with all the light.
    relit: wgpu::Texture,
    /// Light that arrives at each place of each room from its six sides.
    bounces: wgpu::Texture,
    /// Light, place and slope of each patch of what a room sees.
    patches: [wgpu::TextureView; 3],
}

impl Relight {
    fn new(device: &wgpu::Device, views: &Views) -> Self {
        let source = concat!(include_str!("seen.wgsl"), include_str!("relight.wgsl"));
        let shader = Stage::compile(device, "relight", source);
        let color = wgpu::TextureSampleType::Float { filterable: false };
        let kinds = [color, color, wgpu::TextureSampleType::Depth];
        let entries: Vec<_> = (0..)
            .zip(kinds)
            .map(|(binding, sample_type)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type,
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            })
            .collect();
        let sources = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("relight"),
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("relight"),
            bind_group_layouts: &[Some(&views.layout), Some(&sources)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("relight"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(LIGHT.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, sources }
    }
}

impl Reflections {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "reflections", include_str!("reflections.wgsl"));
        let bounce = Stage::compile(
            device,
            "bounce",
            concat!(include_str!("seen.wgsl"), include_str!("bounce.wgsl")),
        );
        let pipeline = |shader: &wgpu::ShaderModule, entry_point, targets: usize| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: None,
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &vec![Some(LIGHT.into()); targets],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            finest: pipeline(&shader, "finest", 1),
            rougher: pipeline(&shader, "rougher", 1),
            patches: pipeline(&bounce, "patches", 3),
            gather: pipeline(&bounce, "gather", 1),
            relight: Relight::new(device, views),
            smoothing: create_sampler(device),
            textures: OnceCell::new(),
            marks: RefCell::default(),
        }
    }

    pub(crate) fn forget(&self) {
        self.marks.borrow_mut().clear();
    }

    /// Whether the texture does not have what a room shows yet. Then the caller must draw it.
    pub(crate) fn has_changed(&self, room: u32, mark: u64) -> bool {
        self.marks.borrow_mut().insert(room, mark) != Some(mark)
    }

    fn textures(&self, device: &wgpu::Device) -> &Textures {
        self.textures.get_or_init(|| {
            let layers = u32::try_from(MAX_ROOMS).unwrap_or(1);
            Textures {
                kept: create_layers(device, LIGHT, (SIDE, layers, LEVELS)),
                sides: create_layers(device, LIGHT, (SIDE, FACES, 1)),
                shares: create_layers(device, SHARE, (SIDE, FACES, 1)),
                relit: create_layers(device, LIGHT, (SIDE, FACES, 1)),
                depths: create_layers(device, DEPTH, (SIDE, FACES, 1)),
                bounces: create_texture(device, LIGHT, (CELLS * CELLS, CELLS * FACES, layers, 1)),
                patches: std::array::from_fn(|_| {
                    create_texture(device, LIGHT, (PATCHES * FACES, PATCHES, 1, 1))
                        .create_view(&Default::default())
                }),
            }
        })
    }

    /// All of them, for the shaders.
    pub(crate) fn view(&self, device: &wgpu::Device) -> wgpu::TextureView {
        view_of_all(&self.textures(device).kept)
    }

    /// Those of one room alone.
    pub(crate) fn bounces_of(&self, device: &wgpu::Device, room: u32) -> wgpu::TextureView {
        self.textures(device).bounces.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_array_layer: room,
            array_layer_count: Some(1),
            ..Default::default()
        })
    }

    /// The light that bounces in all of them.
    pub(crate) fn bounces(&self, device: &wgpu::Device) -> wgpu::TextureView {
        view_of_all(&self.textures(device).bounces)
    }

    /// Spreads through the room the light of what its middle sees, the one that comes straight or
    /// all.
    pub(crate) fn bounce(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (index, room, is_relit): (u32, &Item, bool),
    ) {
        let Textures { sides, relit, depths, bounces, patches, .. } = self.textures(device);
        let sides = if is_relit { relit } else { sides };
        let turn = Mat3::from_quat(Quat::from_array(room.rotation));
        let axes = [turn.x_axis, turn.y_axis, turn.z_axis].into_iter().zip(room.size);
        let numbers: Vec<f32> =
            axes.flat_map(|(axis, side)| (axis * (side / 2.0)).extend(0.0).to_array()).collect();
        let axes = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("room"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let sources = [view_of_all(sides), view_of_all(depths)];
        let target = view_of_one(bounces, index, 0);
        let view = wgpu::BindingResource::TextureView;
        let [light, places, normals] = patches;
        let steps = [
            (
                &self.patches,
                vec![(0, view(&sources[0])), (1, view(&sources[1]))],
                vec![light, places, normals],
            ),
            (
                &self.gather,
                vec![
                    (2, view(light)),
                    (3, view(places)),
                    (4, view(normals)),
                    (5, axes.as_entire_binding()),
                ],
                vec![&target],
            ),
        ];
        for (pipeline, resources, targets) in steps {
            let entries: Vec<_> = resources
                .into_iter()
                .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
                .collect();
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bounce"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            let attachments: Vec<_> = targets
                .into_iter()
                .map(|view| {
                    Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })
                })
                .collect();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bounce"),
                color_attachments: &attachments,
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Adds the light that bounces in the room of `view` to what its middle sees.
    pub(crate) fn relight(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
    ) {
        let textures = self.textures(device);
        let sources = [&textures.sides, &textures.shares, &textures.depths].map(view_of_all);
        let resources = sources.each_ref().map(wgpu::BindingResource::TextureView);
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let sources = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("relight"),
            layout: &self.relight.sources,
            entries: &entries,
        });
        for face in 0..FACES {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("relight"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_of_one(&textures.relit, face, 0),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.relight.pipeline);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &sources, &[]);
            pass.draw(0..3, face..face.saturating_add(1));
        }
    }

    /// Where to draw what a room sees to a side: its light, its share and its depth.
    pub(crate) fn side(&self, device: &wgpu::Device, face: u32) -> [wgpu::TextureView; 3] {
        let textures = self.textures(device);
        [&textures.sides, &textures.shares, &textures.depths].map(|it| view_of_one(it, face, 0))
    }

    /// Where to add to what a room sees to a side, with all its light: it and its depth.
    pub(crate) fn relit_side(&self, device: &wgpu::Device, face: u32) -> [wgpu::TextureView; 2] {
        let textures = self.textures(device);
        [&textures.relit, &textures.depths].map(|it| view_of_one(it, face, 0))
    }

    /// Joins the six sides in the texture of the room, for every roughness.
    pub(crate) fn join(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        room: u32,
    ) {
        let Textures { kept, relit, .. } = self.textures(device);
        let sides = relit.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        for level in 0..LEVELS {
            let (pipeline, binding, source) = match level.checked_sub(1) {
                None => (&self.finest, 0, &sides),
                Some(finer) => (&self.rougher, 1, &view_of_one(kept, room, finer)),
            };
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("reflections"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.smoothing),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("reflections"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_of_one(kept, room, level),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

pub(crate) fn create_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("reflections"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

/// Takes the place of the reflections when there are none, and while they are drawn.
pub(crate) fn no_reflections(device: &wgpu::Device) -> wgpu::TextureView {
    view_of_all(&create_layers(device, LIGHT, (1, 1, 1)))
}

fn create_layers(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    (side, layers, levels): (u32, u32, u32),
) -> wgpu::Texture {
    create_texture(device, format, (side, side, layers, levels))
}

fn create_texture(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    (width, height, layers, levels): (u32, u32, u32, u32),
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("reflections"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: layers },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn view_of_all(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

fn view_of_one(texture: &wgpu::Texture, layer: u32, level: u32) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        base_array_layer: layer,
        array_layer_count: Some(1),
        base_mip_level: level,
        mip_level_count: Some(1),
        ..Default::default()
    })
}
