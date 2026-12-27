use crate::error::gpu;
use crate::finish::Finish;
use crate::grid::Grid;
use crate::items::Items;
use crate::models::Models;
use crate::palette::Palette;
use crate::particles::{self, Particles};
use crate::shadows::{self, MAPS};
use crate::sprites::Sprites;
use crate::view::{Stage, Views};
use crate::{Art, Frame, Item, RenderError, items, models, sprites};

pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// `screen.rs` also reads the bytes of a picture as they are.
const PICTURE_VIEWS: [wgpu::TextureFormat; 1] = [wgpu::TextureFormat::Rgba8Unorm];

/// Every picture has this format, whether it ends in a file or in a window: sRGB with 8 bits.
pub(crate) const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// The light of a scene, before it is a picture: it may be brighter than white.
pub(crate) const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Draws frames on textures of its own.
pub(crate) struct Painter {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) adapter: wgpu::Adapter,
    views: Views,
    items: Items,
    models: Models,
    sprites: Sprites,
    particles: Particles,
    finish: Finish,
    /// Width and height of the picture of a pixel art level.
    small_size: Option<(u32, u32)>,
    palette: Option<Palette>,
}

/// Everything of one picture, ready to draw.
struct Things<'a> {
    items: items::Prepared,
    models: models::Prepared<'a>,
    sprites: sprites::Prepared<'a>,
    particles: particles::Prepared,
}

impl Painter {
    /// Opens the best graphics device, or a software one when there is no other. With a surface,
    /// one that can show pictures on it.
    pub(crate) async fn new(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        let options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        };
        let adapter = instance
            .request_adapter(&options)
            .await
            .map_err(|error| RenderError::NoAdapter(error.to_string()))?;
        let (device, queue) =
            adapter.request_device(&wgpu::DeviceDescriptor::default()).await.map_err(gpu)?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let views = Views::new(&device);
        let items = Items::new(&device, &views);
        let models = Models::new(&device, &views);
        let sprites = Sprites::new(&device, &queue, &views);
        let particles = Particles::new(&device, &views);
        let finish = Finish::new(&device);
        scope.pop().await.map_or(Ok(()), |error| Err(gpu(error)))?;
        Ok(Self {
            device,
            queue,
            adapter,
            views,
            items,
            models,
            sprites,
            particles,
            finish,
            small_size: None,
            palette: None,
        })
    }

    /// Prepares what the next frames name, instead of what there was.
    pub(crate) fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = self.models.load(&self.device, &self.queue, &art.models);
        self.sprites.load(&self.device, &self.queue, art);
        self.particles.load(art);
        self.small_size = art.pixels.as_ref().map(|it| (it.width, it.height));
        let colors = art.pixels.as_ref().map(|it| it.colors()).filter(|it| !it.is_empty());
        self.palette = colors.map(|colors| Palette::new(&self.device, &colors));
        let mistake = pollster::block_on(scope.pop());
        let mistake = mistake.or(pollster::block_on(memory.pop()));
        mistake.map_or(result, |error| Err(gpu(error)))
    }

    /// Refuses a picture that would take too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        self.models.check_work(frame)?;
        self.particles.check_work(frame)
    }

    /// The picture to draw for a window or file of `size`.
    pub(crate) fn picture_size(&self, size: (u32, u32)) -> (u32, u32) {
        self.small_size.unwrap_or(size)
    }

    pub(crate) fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        picture: &wgpu::Texture,
    ) {
        let Some(palette) = &self.palette else { return self.draw_things(encoder, frame, picture) };
        let every_color = self.create_picture(picture.width(), picture.height());
        self.draw_things(encoder, frame, &every_color);
        palette.apply(&self.device, encoder, &every_color, picture);
    }

    fn draw_things(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        picture: &wgpu::Texture,
    ) {
        let (width, height) = (picture.width(), picture.height());
        let depth = self.create_texture(DEPTH, wgpu::TextureUsages::empty(), &[], width, height);
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let light = self.create_texture(LIGHT, usage, &[], width, height);
        let light = light.create_view(&Default::default());
        let mut camera = frame.camera.clone();
        let grid = self.small_size.and_then(|size| Grid::snap(&mut camera, size));
        // What was not loaded is drawn as a shape, to make the mistake visible.
        let shapes = frame.items.iter().copied().chain(self.models.missing(frame));
        let shapes: Vec<Item> = shapes.chain(self.sprites.missing(frame)).collect();
        let things = Things {
            items: Items::prepare(&self.device, &shapes),
            models: self.models.prepare(&self.device, frame),
            sprites: self.sprites.prepare(&self.device, frame, grid.as_ref()),
            particles: self.particles.prepare(&self.device, frame),
        };
        let aspect = width as f32 / height as f32;
        let maps = frame.sun.shadows.then(|| frame.boxes(self.models.boxes(frame)));
        let maps = maps.and_then(|boxes| shadows::maps_of(&frame.sun, &camera, aspect, &boxes));
        let seen = (&camera, aspect, grid.is_some());
        let views = self.views.prepare(&self.device, seen, frame, maps.as_ref());
        if maps.is_some() {
            self.draw_shadows(encoder, &things, &views.shadows);
        }
        let [r, g, b] = frame.background.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("items"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &light,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth.create_view(&Default::default()),
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &views.picture, &[]);
        self.draw_all(&mut pass, Stage::Picture, &things);
        self.particles.draw(&mut pass, &things.particles);
        drop(pass);
        let look = frame.look.as_ref();
        self.finish.apply(
            &self.device,
            encoder,
            look,
            (&light, picture),
            self.small_size.is_some(),
        );
    }

    /// Draws what the sun sees in each map, two by two in one texture.
    fn draw_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        views: &[wgpu::BindGroup],
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadows"),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: self.views.shadows(&self.device),
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        let side = shadows::SIDE as f32;
        for (index, view) in views.iter().enumerate().take(MAPS) {
            let (column, row) = ((index % 2) as f32, (index / 2) as f32);
            pass.set_viewport(column * side, row * side, side, side, 0.0, 1.0);
            pass.set_bind_group(0, view, &[]);
            self.draw_all(&mut pass, Stage::Shadows, things);
        }
    }

    /// See-through models go last, because what is behind them has to be there.
    fn draw_all(&self, pass: &mut wgpu::RenderPass<'_>, stage: Stage, things: &Things<'_>) {
        self.items.draw(pass, stage, &things.items);
        self.sprites.draw(pass, stage, &things.sprites);
        self.models.draw(pass, stage, &things.models);
    }

    /// A place to draw, that a window can show and a file can hold.
    pub(crate) fn create_picture(&self, width: u32, height: u32) -> wgpu::Texture {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        self.create_texture(COLOR, usage, &PICTURE_VIEWS, width, height)
    }

    fn create_texture(
        &self,
        format: wgpu::TextureFormat,
        extra_usage: wgpu::TextureUsages,
        view_formats: &[wgpu::TextureFormat],
        width: u32,
        height: u32,
    ) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | extra_usage,
            view_formats,
            texture_binding_view_dimension: None,
        })
    }
}
