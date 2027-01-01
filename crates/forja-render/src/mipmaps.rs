use std::cell::OnceCell;

use forja_assets::Texture;
use wgpu::util::DeviceExt;

use crate::coverage::{Opacity, opacities, with_colored_holes};

const BYTES_PER_PIXEL: u32 = 4;

/// Puts textures in the graphics card with smaller copies of each, so far surfaces do not flicker.
pub(crate) struct Mipmaps {
    color: wgpu::RenderPipeline,
    data: wgpu::RenderPipeline,
    /// These two are made when they are first needed.
    mixed: OnceCell<wgpu::RenderPipeline>,
    with_holes: OnceCell<wgpu::RenderPipeline>,
    shader: wgpu::ShaderModule,
}

/// What the numbers of a texture are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Colours in sRGB.
    Color,
    /// Colours in sRGB already multiplied by their opacity.
    Mixed,
    /// Plain numbers.
    Data,
}

impl Mipmaps {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = crate::log_made::module(device, wgpu::include_wgsl!("mipmap.wgsl"));
        let pipeline = |kind| create_pipeline(device, &shader, (kind, "plain"));
        let (color, data) = (pipeline(Kind::Color), pipeline(Kind::Data));
        Self { color, data, mixed: OnceCell::new(), with_holes: OnceCell::new(), shader }
    }

    /// Uploads `texture`. With a cutoff, which only colours have, it has holes where its opacity is
    /// less, what is not a hole covers the same in each smaller copy, and it has no copy too small for that.
    pub(crate) fn upload(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &Texture,
        (kind, cutoff): (Kind, Option<f32>),
    ) -> wgpu::Texture {
        let size = wgpu::Extent3d {
            width: texture.width,
            height: texture.height,
            depth_or_array_layers: 1,
        };
        let opacities = cutoff.map(|it| opacities(texture, it));
        let most = size.max_mips(wgpu::TextureDimension::D2);
        let levels = opacities
            .as_ref()
            .map_or(most, |it| u32::try_from(it.len()).unwrap_or(u32::MAX).saturating_add(1));
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("texture"),
            size,
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: format_of(kind),
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            // How its bytes are read to compress them.
            view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
            texture_binding_view_dimension: None,
        });
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(texture.width.saturating_mul(BYTES_PER_PIXEL)),
            rows_per_image: None,
        };
        let colored = cutoff.map(|_| with_colored_holes(texture));
        let rgba = colored.as_ref().unwrap_or(&texture.rgba);
        queue.write_texture(target.as_image_copy(), rgba, layout, size);
        let mut encoder = device.create_command_encoder(&Default::default());
        let opacities = opacities.iter().flatten().map(|it| upload_opacity(device, queue, it));
        let opacities = opacities.map(Some).chain(std::iter::repeat(None));
        for (level, opacity) in (1..levels).zip(opacities) {
            self.shrink(device, &mut encoder, (&target, opacity.as_ref()), (level, kind));
        }
        queue.submit([encoder.finish()]);
        target
    }

    /// Fills a level with the one above it at half the size, and with its own opacity if it has one.
    fn shrink(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (texture, opacity): (&wgpu::Texture, Option<&wgpu::TextureView>),
        (level, kind): (u32, Kind),
    ) {
        let view = |level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let create = |entry| create_pipeline(device, &self.shader, (kind, entry));
        let pipeline = match kind {
            _ if opacity.is_some() => self.with_holes.get_or_init(|| create("with_holes")),
            Kind::Color => &self.color,
            Kind::Data => &self.data,
            Kind::Mixed => self.mixed.get_or_init(|| create("plain")),
        };
        let larger = view(level.saturating_sub(1));
        let entries: Vec<_> = (0..)
            .zip([Some(&larger), opacity].into_iter().flatten())
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .collect();
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mipmaps"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mipmaps"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view(level),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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

fn upload_opacity(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    opacity: &Opacity,
) -> wgpu::TextureView {
    let descriptor = wgpu::TextureDescriptor {
        label: Some("opacity of a smaller copy"),
        size: wgpu::Extent3d {
            width: opacity.width,
            height: opacity.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    };
    let order = wgpu::util::TextureDataOrder::LayerMajor;
    let texture = device.create_texture_with_data(queue, &descriptor, order, &opacity.bytes);
    texture.create_view(&Default::default())
}

fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    (kind, entry): (Kind, &str),
) -> wgpu::RenderPipeline {
    crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
        label: Some("mipmaps"),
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
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("IS_COLOR", f64::from(u8::from(kind == Kind::Color)))],
                ..Default::default()
            },
            targets: &[Some(format_of(kind).into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn format_of(kind: Kind) -> wgpu::TextureFormat {
    if kind == Kind::Data {
        wgpu::TextureFormat::Rgba8Unorm
    } else {
        wgpu::TextureFormat::Rgba8UnormSrgb
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::squeeze::tests::{read, with_each};

    /// Green stripes of 24 pixels with 40 of clear red between them.
    fn stripes() -> Texture {
        let pixel = |x: u32| if x % 64 < 24 { [0, 200, 0, 255] } else { [200, 0, 0, 0] };
        let rgba = (0..128).flat_map(|_| (0..128).flat_map(pixel)).collect();
        Texture { width: 128, height: 128, rgba }
    }

    #[test]
    fn a_copy_with_holes_has_its_own_opacity_and_the_colour_of_its_leaves() {
        with_each(|device, queue| {
            let (texture, holes) = (stripes(), (Kind::Color, Some(0.5)));
            let made = Mipmaps::new(device).upload(device, queue, &texture, holes);
            let wanted = opacities(&texture, 0.5);
            assert_eq!(made.mip_level_count() as usize, wanted.len() + 1);
            assert!((2..7).contains(&wanted.len()), "{}", wanted.len());
            for (level, wanted) in (1..).zip(&wanted) {
                let found = read(device, queue, &made, (level, 0));
                assert_eq!(found.len(), wanted.bytes.len());
                for (found, wanted) in found.iter().zip(&wanted.bytes) {
                    assert!((found[3] - f32::from(*wanted)).abs() < 0.1, "{found:?} {wanted}");
                    // No red comes from the holes.
                    assert!(found[3] < 128.0 || found[0] < 1.0, "{level}: {found:?}");
                }
            }
            let whole = Mipmaps::new(device).upload(device, queue, &texture, (Kind::Color, None));
            assert_eq!(whole.mip_level_count(), 8);
        });
    }
}
