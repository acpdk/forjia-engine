use std::cell::{OnceCell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};

use forja_schema::{Camera, Look, Screen};
use glam::Mat4;

use crate::adapt::Adapt;
use crate::cloths::{self, Cloths};
use crate::coats::{self, Coats};
use crate::contact::{Contact, create_shade};
use crate::cull::{self, Cull, Target};
use crate::error::gpu;
use crate::fills::Filled;
use crate::finish::{self, Finish, create_step};
use crate::flat_shadows::{FlatMaps, FlatShadows};
use crate::frame::view_projection;
use crate::grid::Grid;
use crate::hairs::{self, Hairs};
use crate::ink::Ink;
use crate::items::Items;
use crate::kept::{Copier, Emptier, KeptMaps, Map};
use crate::labels::{self, Labels};
use crate::lamp_shadows::LampShadow;
use crate::letters::Letters;
use crate::mirrors::{Mirrors, Surfaces};
use crate::mistakes::Watch;
use crate::models::Models;
use crate::order::{Order, Part};
use crate::palette::Palette;
use crate::particles::{self, Particles};
use crate::past::Past;
use crate::puppets::{self, Puppets};
use crate::reflections::{self, Reflections};
use crate::shadows::{self, ShadowMap};
use crate::sight::Sight;
use crate::sky::SkyPainter;
use crate::slots::{KeptLamps, Slots};
use crate::smoke::{self, SmokePainter};
use crate::sprites::Sprites;
use crate::squeeze;
use crate::stages::{self, Stages};
use crate::steady::{self, Fresh, Steady};
use crate::still::{self, StillMaps, StillThings, Way};
use crate::texts::Texts;
use crate::things::Thing;
use crate::view::{Eye, RoomView, ShadowViews, Stage, Views, create_map};
use crate::volume::Volume;
use crate::water::WaterPainter;
use crate::world::{Around, World};
use crate::{Art, Frame, Item, RenderError, items, models, sprites, view};

pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Lowest picture where large particles may have a quarter of the pixels. In a lower one that is too few.
const COARSE_FROM: u32 = 64;
/// `screen.rs` also reads the bytes of a picture as they are.
const PICTURE_VIEWS: [wgpu::TextureFormat; 1] = [wgpu::TextureFormat::Rgba8Unorm];

/// Every picture has this format, whether it ends in a file or in a window: sRGB with 8 bits.
pub(crate) const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// The light of a scene, before it is a picture: it may be brighter than white.
pub(crate) const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Where each pixel of what moved was in the last picture.
pub(crate) const MOVES: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Width and height of the pictures that only prepare a look. Not a power of two, as those of most
/// windows are not, because the software driver prepares each kind apart.
const HIDDEN_SIDE: u32 = 60;

/// Draws frames on textures of its own.
pub(crate) struct Painter {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    views: Views,
    sky: SkyPainter,
    /// Made when a scene first has a lit fog, because it takes a while.
    volume: OnceCell<Volume>,
    /// The same for water.
    water: OnceCell<WaterPainter>,
    /// Made when a scene first asks for its light.
    world: OnceCell<World>,
    items: Items,
    coats: Coats,
    models: Models,
    cloths: Cloths,
    hairs: Hairs,
    /// Made when a scene first asks for it, because it takes a while.
    pub(crate) cull: OnceCell<Cull>,
    sprites: Sprites,
    flat_shadows: FlatShadows,
    puppets: Puppets,
    particles: Particles,
    smoke: SmokePainter,
    /// Made when a scene first asks for them.
    pub(crate) contact: OnceCell<Contact>,
    pub(crate) ink: OnceCell<Ink>,
    adapt: Adapt,
    finish: Finish,
    pub(crate) letters: Letters,
    labels: Labels,
    texts: Texts,
    emptier: Emptier,
    sun_maps: KeptMaps,
    lamp_maps: KeptMaps,
    still: StillThings,
    /// The same maps with only what is still.
    still_sun_maps: StillMaps,
    still_lamp_maps: StillMaps,
    /// Made when one is first copied.
    copier: OnceCell<Copier>,
    /// Which lamps have them when they are many.
    slots: Slots,
    /// Made when a scene first has a room.
    reflections: OnceCell<Reflections>,
    steady: Steady,
    /// Made when a scene first has them.
    mirrors: OnceCell<Mirrors>,
    /// Width and height of the picture of a pixel art level.
    small_size: Option<(u32, u32)>,
    /// The shapes that the picture may have.
    shapes: Option<Screen>,
    /// Those that the next picture prepares.
    looks: RefCell<Vec<Look>>,
    /// Most of the width and height at which things are drawn, whatever the scene asks for.
    pub(crate) most_resolution: f32,
    palette: Option<Palette>,
    /// The light of the last picture before it had colours, only while `Some` waits for it.
    pub(crate) wanted_light: RefCell<Option<Option<wgpu::Texture>>>,
    /// Only while a picture is measured.
    pub(crate) stages: RefCell<Option<Stages>>,
}

/// The shadow maps of one texture, and the same with only what is still.
struct Maps<'a> {
    all: &'a KeptMaps,
    still: &'a StillMaps,
}

/// Everything of one picture, ready to draw.
struct Things<'a> {
    items: items::Prepared,
    coats: coats::Prepared<'a>,
    /// Those that are drawn over the others.
    behind: Vec<coats::Behind<'a>>,
    films: Vec<coats::Film<'a>>,
    fills: Vec<Filled<'a>>,
    models: models::Prepared<'a>,
    cloths: cloths::Prepared,
    hairs: hairs::Prepared,
    sprites: sprites::Prepared<'a>,
    puppets: puppets::Prepared<'a>,
    labels: labels::Prepared,
    particles: particles::Prepared,
    smoke: smoke::Prepared,
}

impl Things<'_> {
    /// Whether something is not where it was in the last picture.
    fn have_moved(&self) -> bool {
        self.items.moves.is_some()
            || self.coats.have_moved()
            || self.models.moves.is_some()
            || self.sprites.moves.is_some()
            || self.puppets.have_moved()
            || self.cloths.have_moved()
            || self.hairs.have_moved()
    }

    /// When everything that is mixed with what is behind it is drawn.
    fn order(&self, sight: &Sight) -> Order {
        let is_seen = |index| self.sprites.is_seen(index, sight);
        Order::new(
            &self.sprites.turns,
            is_seen,
            &self.puppets.turns,
            &self.labels.turns,
            &self.particles.turns,
        )
    }

    /// How much work is all that is still in a map.
    fn still_work(&self, map: &Map) -> u32 {
        let sight = Sight::new(map.matrix, map.side);
        self.items.things.still_work(&sight).saturating_add(self.models.things.still_work(&sight))
    }

    /// A number that changes with what a map that sees with `matrix` shows.
    fn mark(&self, matrix: Mat4) -> u64 {
        // Only what is in sight matters here, not how large it is seen.
        let sight = Sight::new(matrix, 1);
        let mut hasher = DefaultHasher::new();
        matrix.to_cols_array().map(f32::to_bits).hash(&mut hasher);
        self.items.things.mark(&sight, &mut hasher);
        self.coats.things().for_each(|it| it.mark(&sight, &mut hasher));
        self.sprites.things.mark(&sight, &mut hasher);
        self.puppets.things.mark(&sight, &mut hasher);
        self.models.mark(&sight, &mut hasher);
        self.cloths.things.mark(&sight, &mut hasher);
        self.hairs.things.mark(&sight, &mut hasher);
        hasher.finish()
    }
}

/// Those of WebGPU, except what passes from one vertex shader to its fragment shader: an iPhone with
/// an A10 or older, and a simulated one, take one value less.
const LIMITS: wgpu::Limits =
    wgpu::Limits { max_inter_stage_shader_variables: 15, ..wgpu::Limits::defaults() };

impl Painter {
    /// Finds the best graphics device, or a software one when there is no other. With a surface,
    /// one that can show pictures on it.
    pub(crate) async fn find_adapter(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<wgpu::Adapter, RenderError> {
        let options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        };
        let found = instance.request_adapter(&options).await;
        found.map_err(|error| {
            // wgpu would list every system that a browser is not.
            let is_page = cfg!(target_arch = "wasm32");
            let reason = "this browser has no WebGPU, or not for this graphics card";
            RenderError::NoAdapter(if is_page { reason.to_string() } else { error.to_string() })
        })
    }

    /// Opens the device and prepares everything it draws with, which may take seconds.
    /// With `may_measure` the graphics card can say how long each part of a picture takes, if it knows.
    pub(crate) async fn new(
        adapter: wgpu::Adapter,
        may_measure: bool,
    ) -> Result<Self, RenderError> {
        // A software one has no memory of its own to save, and reads them slower.
        let is_software = adapter.get_info().device_type == wgpu::DeviceType::Cpu;
        let optional = if is_software { wgpu::Features::empty() } else { squeeze::FEATURES };
        let clock = if may_measure { stages::FEATURES } else { wgpu::Features::empty() };
        let descriptor = wgpu::DeviceDescriptor {
            required_features: adapter.features() & (optional | clock),
            required_limits: LIMITS,
            ..Default::default()
        };
        let (device, queue) = adapter.request_device(&descriptor).await.map_err(gpu)?;
        #[cfg(target_arch = "wasm32")]
        crate::mistakes::keep(&device);
        let watch = Watch::start(&device, wgpu::ErrorFilter::Validation);
        let views = Views::new(&device);
        let sky = SkyPainter::new(&device, &views);
        let items = Items::new(&device, &views);
        let coats = Coats::new(&device, &views);
        let models = Models::new(&device, &views);
        let cloths = Cloths::new(&device, &views);
        let hairs = Hairs::new(&device, &views);
        let sprites = Sprites::new(&device, &queue, &views);
        let puppets = Puppets::default();
        let particles = Particles::new(&device, &views);
        let adapt = Adapt::new(&device);
        let finish = Finish::new(&device);
        let labels = Labels::new(&device, &views);
        let texts = Texts::new(&device, COLOR);
        let emptier = Emptier::new(&device);
        let steady = Steady::new(&device);
        watch.end()?;
        Ok(Self {
            device,
            queue,
            views,
            sky,
            volume: OnceCell::new(),
            water: OnceCell::new(),
            world: OnceCell::new(),
            items,
            coats,
            models,
            cloths,
            hairs,
            cull: OnceCell::new(),
            sprites,
            flat_shadows: FlatShadows::default(),
            puppets,
            particles,
            smoke: SmokePainter::default(),
            contact: OnceCell::new(),
            ink: OnceCell::new(),
            adapt,
            finish,
            letters: Letters::default(),
            labels,
            texts,
            emptier,
            sun_maps: KeptMaps::default(),
            lamp_maps: KeptMaps::default(),
            still: StillThings::default(),
            still_sun_maps: StillMaps::default(),
            still_lamp_maps: StillMaps::default(),
            copier: OnceCell::new(),
            slots: Slots::default(),
            reflections: OnceCell::new(),
            steady,
            mirrors: OnceCell::new(),
            small_size: None,
            shapes: None,
            looks: RefCell::default(),
            most_resolution: 1.0,
            palette: None,
            wanted_light: RefCell::default(),
            stages: RefCell::default(),
        })
    }

    /// Prepares what the next frames name, instead of what there was.
    pub(crate) fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        let memory = Watch::start(&self.device, wgpu::ErrorFilter::OutOfMemory);
        let watch = Watch::start(&self.device, wgpu::ErrorFilter::Validation);
        self.forget_all();
        self.forget_last();
        let images = self.models.load_coat_images(&self.device, &self.queue, art);
        self.coats.load(&self.device, art, &images);
        let result = self.models.load(&self.device, &self.queue, art, &images);
        self.sprites.load(&self.device, &self.queue, art);
        self.flat_shadows.load(art);
        self.puppets.load(&self.device, (&self.views, &self.sprites), art);
        self.particles.load(&self.device, &self.queue, (art, &self.views));
        self.letters.load(&art.fonts);
        if !art.fonts.is_empty() {
            self.labels.get_ready();
        }
        self.looks.replace(art.looks.clone());
        self.small_size = art.pixels.as_ref().map(|it| (it.width, it.height));
        self.shapes.clone_from(&art.screen);
        let colors = art.pixels.as_ref().map(|it| it.colors()).filter(|it| !it.is_empty());
        self.palette = colors.map(|colors| Palette::new(&self.device, &colors));
        // Both end, the last one that started first.
        let mistakes = [watch.end(), memory.end()];
        mistakes.into_iter().collect::<Result<(), _>>()?;
        result
    }

    /// Draws every shadow and reflection again in the next picture, even if nothing moved.
    pub(crate) fn forget(&self) {
        self.sun_maps.forget();
        self.lamp_maps.forget();
        self.still.forget();
        self.still_sun_maps.forget();
        self.still_lamp_maps.forget();
        if let Some(reflections) = self.reflections.get() {
            reflections.forget();
        }
        if let Some(world) = self.world.get() {
            world.forget();
        }
    }

    /// The same when nobody knows what the textures have.
    fn forget_all(&self) {
        self.forget();
        self.slots.forget();
    }

    /// The next picture has nothing of those before.
    fn forget_last(&self) {
        self.steady.forget();
        self.adapt.forget();
    }

    /// The result of a picture, or the mistake in `watch`. After either error nobody knows what is
    /// in what is kept.
    pub(crate) fn end<T>(
        &self,
        watch: Watch,
        result: Result<T, RenderError>,
    ) -> Result<T, RenderError> {
        let result = watch.end().and(result);
        if result.is_err() {
            self.forget_all();
            self.forget_last();
        }
        result
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn count_particles(&self, frame: &Frame, aspect: f32) -> Vec<Option<(usize, f32)>> {
        self.particles.count(frame, aspect)
    }

    /// Refuses a picture that would take too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        self.models.check_work(frame)?;
        self.coats.check_work(frame)?;
        self.particles.check_work(frame)?;
        self.letters.check_work(frame)
    }

    /// The share of the width and height that `frame` asks for; nothing if its pixels are never enlarged.
    pub(crate) fn resolution(&self, frame: &Frame) -> Option<f32> {
        self.small_size.is_none().then(|| frame.look.as_ref().map_or(1.0, |look| look.resolution))
    }

    /// The same, if its pixels need not stay as they are.
    pub(crate) fn resolution_that_may_change(&self, frame: &Frame) -> Option<f32> {
        let is_smooth = frame.look.as_ref().is_none_or(|look| look.smooth_edges);
        self.resolution(frame).filter(|_| is_smooth)
    }

    /// The picture to draw for a window or file of `size`.
    pub(crate) fn picture_size(&self, size: (u32, u32)) -> (u32, u32) {
        let fitted = self.shapes.as_ref().map_or(size, |shapes| shapes.fit(size));
        self.small_size.unwrap_or(fitted)
    }

    /// With `is_alone` the picture has nothing of those before.
    pub(crate) fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        picture: &wgpu::Texture,
        is_alone: bool,
    ) {
        self.letters.prepare(&self.device, &self.queue, frame);
        self.end_stage(encoder, "start");
        self.prepare_looks(encoder, frame);
        let Some(palette) = &self.palette else {
            self.draw_things(encoder, frame, picture, is_alone);
            return self.draw_texts(encoder, frame, picture);
        };
        let every_color = self.create_picture(picture.width(), picture.height());
        self.draw_things(encoder, frame, &every_color, is_alone);
        self.draw_texts(encoder, frame, &every_color);
        palette.apply(&self.device, encoder, &every_color, picture);
        self.end_stage(encoder, "pixel art");
    }

    /// While a picture is measured, everything asked for since the last call is of `part`.
    pub(crate) fn end_stage(&self, encoder: &mut wgpu::CommandEncoder, part: &'static str) {
        if let Some(stages) = self.stages.borrow_mut().as_mut() {
            stages.end(encoder, part);
        }
    }

    /// Draws `frame` with each look that it may have later where nobody sees it, because what draws them is
    /// made with the first picture that needs it, and the graphics card may finish it when it is used.
    fn prepare_looks(&self, encoder: &mut wgpu::CommandEncoder, frame: &Frame) {
        let mut looks = self.looks.take();
        looks.retain(|look| frame.look.as_ref() != Some(look));
        if looks.is_empty() {
            return;
        }
        let hidden = self.create_picture(HIDDEN_SIDE, HIDDEN_SIDE);
        for look in looks {
            let frame = Frame { look: Some(look), ..frame.clone() };
            self.draw_things(encoder, &frame, &hidden, true);
        }
        self.forget_last();
    }

    fn draw_texts(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        picture: &wgpu::Texture,
    ) {
        let picture = (picture, self.small_size.is_some());
        self.texts.draw(&self.device, encoder, (&self.letters, &frame.texts), picture);
        self.end_stage(encoder, "texts");
    }

    fn draw_things(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        picture: &wgpu::Texture,
        is_alone: bool,
    ) {
        let frame = &*self.coats.apart(frame);
        let is_sparse = crate::sparse::is_on();
        let resolution = self.resolution(frame).map_or(1.0, |it| it.min(self.most_resolution));
        let resolution = if is_sparse { crate::sparse::share() } else { resolution };
        let (width, height) = (
            finish::share_of(picture.width(), resolution),
            finish::share_of(picture.height(), resolution),
        );
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let light = self.create_texture(LIGHT, usage, &[], width, height);
        if let Some(wanted) = self.wanted_light.borrow_mut().as_mut() {
            *wanted = Some(light.clone());
        }
        let mut light = light.create_view(&Default::default());
        let mut camera = frame.camera.clone();
        let warp = crate::sparse::warp();
        if let Some(([turn, x, y, z], _)) = warp {
            let (from, to) =
                (glam::Vec3::from(camera.position), glam::Vec3::from(camera.target));
            let front = glam::Quat::from_rotation_y(turn.to_radians()) * (to - from);
            let from = from + glam::vec3(x, y, z);
            (camera.position, camera.target) = (from.into(), (from + front).into());
        }
        let grid = self.small_size.and_then(|size| Grid::snap(&mut camera, size));
        let is_steady =
            self.small_size.is_none() && frame.look.as_ref().is_some_and(|look| look.steady);
        if !is_steady || is_alone {
            self.steady.forget();
        }
        let past = self.steady.take_past();
        let past = past.as_ref();
        // What was not loaded is drawn as a shape, to make the mistake visible.
        let shapes = frame.items.iter().copied().chain(self.models.missing(frame));
        let shapes = shapes.chain(self.sprites.missing(frame));
        let shapes: Vec<Item> =
            shapes.chain(self.puppets.missing(frame)).chain(self.coats.missing(frame)).collect();
        let new_cull = || Cull::new(&self.device, &self.views, self.models.materials());
        let skips_hidden = frame.look.as_ref().is_some_and(|look| look.skip_hidden);
        let cull = skips_hidden.then(|| self.cull.get_or_init(new_cull));
        let aspect = width as f32 / height as f32;
        let matrix = view_projection(&camera, aspect);
        let broken = self.models.broken_in(&self.device, &self.queue, frame);
        let sprites = self.sprites.prepare((&self.device, &self.queue), frame, grid.as_ref(), past);
        let puppets =
            self.puppets.prepare(&self.device, (frame, &self.sprites), grid.as_ref(), past);
        // Drawings in the layer of the particles go between them, one by one.
        let are_mixed = sprites.turns.iter().chain(&puppets.turns).any(|it| it.layer == 0);
        let may_be_coarse = self.small_size.is_none() && height >= COARSE_FROM && !are_mixed;
        let mut things = Things {
            items: Items::prepare(&self.device, &shapes, past),
            coats: self.coats.prepare((&self.device, &self.queue), frame, past),
            behind: self.coats.prepare_behind(
                (&self.device, &self.queue),
                frame,
                &Sight::new(matrix, height),
            ),
            films: self.coats.prepare_films((&self.device, &self.queue), frame),
            fills: self.coats.prepare_fills(
                (&self.device, &self.queue),
                frame,
                &Sight::new(matrix, height),
            ),
            models: self.models.prepare(&self.device, (frame, &broken), past, cull),
            cloths: self.cloths.prepare(&self.device, &frame.cloths, past, |cloth| {
                self.models.carry(frame, cloth.on.as_ref())
            }),
            hairs: self.hairs.prepare(
                &self.device,
                &frame.hairs,
                past,
                (&Sight::new(matrix, height), is_steady),
                |hair| self.models.carry(frame, hair.on.as_ref()),
            ),
            sprites,
            puppets,
            labels: self.labels.prepare(
                &self.device,
                &self.letters,
                frame,
                (&camera, grid.as_ref(), self.small_size.is_some()),
            ),
            particles: self.particles.prepare(
                &self.device,
                frame,
                may_be_coarse.then_some((matrix, aspect)),
            ),
            smoke: self.smoke.prepare(&self.device, &self.queue, frame),
        };
        self.find_still(frame, &mut things);
        let boxes = frame
            .sun
            .shadows
            .then(|| frame.boxes(self.models.boxes(frame).chain(things.puppets.boxes())));
        let maps_of = |camera: &Camera, aspect| {
            boxes.as_ref().and_then(|boxes| shadows::maps_of(&frame.sun, camera, aspect, boxes))
        };
        let is_many = is_steady && frame.look.as_ref().is_some_and(|look| look.many_lamps);
        let many = is_many.then(|| {
            if is_alone {
                self.slots.forget();
            }
            let kept = self.slots.update(&frame.lamps, camera.position.into());
            self.draw_kept_lamps(encoder, frame, &things, &kept);
            self.end_stage(encoder, "lamp shadows");
            kept
        });
        if !is_many {
            self.slots.forget();
        }
        let flat = if Stage::of_picture(frame) == Stage::Flat {
            self.flat_shadows.update((&self.device, &self.queue), frame, grid.as_ref())
        } else {
            FlatMaps::default()
        };
        let rooms = reflections::rooms_of(&frame.rooms, camera.position.into());
        for (index, room) in (0..).zip(&rooms) {
            let map =
                boxes.as_ref().and_then(|boxes| shadows::map_of_room(&frame.sun, room, boxes));
            let view = RoomView::new(room, frame, map, (many.as_ref(), &flat));
            self.draw_room(encoder, frame, &things, (index, room, view));
            self.end_stage(encoder, "rooms");
        }
        let reflected = (!rooms.is_empty()).then(|| {
            [self.reflections().view(&self.device), self.reflections().bounces(&self.device)]
        });
        let maps = maps_of(&camera, aspect);
        let world = self.light_world(encoder, (frame, is_alone), &shapes);
        if world.is_some() {
            self.end_stage(encoder, "bounced light");
        }
        let rooms = reflected.as_ref().map(|reflected| (&rooms[..], reflected));
        let size = (width, height);
        let full = (picture.width(), picture.height());
        let mut joined = None;
        let mut half_depth = None;
        let last = past.map_or(matrix, |past| past.matrix);
        // EXPERIMENT: first the surfaces, to know which light of the last picture may be used again.
        let whole = is_sparse.then(|| {
            let eye = Eye {
                camera: &camera,
                size: full,
                has_grid: false,
                resolution: 1.0,
                shift: [0.0; 2],
                last,
                many: None,
                flat: &flat,
            };
            self.draw_surfaces(encoder, frame, &things, eye)
        });
        if is_alone {
            crate::sparse::forget();
        }
        let picked = whole.as_ref().zip(crate::sparse::budget()).map(|((depth, _), numbers)| {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING;
            let primed = self.create_texture(DEPTH, usage, &[], width, height);
            let primed = primed.create_view(&Default::default());
            let seen = (depth, matrix, size);
            let picked = crate::sparse::pick(&self.device, encoder, seen, &primed, numbers);
            self.end_stage(encoder, "pick");
            crate::sparse::PRIMED.set(Some(primed));
            picked
        });
        for _ in 0..if is_steady && is_alone { steady::PICTURES } else { 1 } {
            let shift = if is_steady { self.steady.shift() } else { [0.0; 2] };
            let resolution = if is_sparse { 1.0 } else { resolution };
            let has_grid = grid.is_some();
            let many = many.as_ref().map(|kept| (kept, self.steady.count()));
            let eye =
                Eye { camera: &camera, size, has_grid, resolution, shift, last, many, flat: &flat };
            let (depth, moves) = self.draw_seen(
                encoder,
                frame,
                &things,
                eye,
                (maps.as_ref(), rooms, world.as_ref()),
                &light,
            );
            half_depth = Some(depth.clone());
            joined = is_steady.then(|| {
                let (light, camera, is_same) = (&light, &camera, is_alone);
                let fresh = Fresh { light, depth, camera, moves, matrix, is_same, last };
                let joined = self.steady.join(&self.device, encoder, fresh, full);
                self.end_stage(encoder, "steady");
                joined
            });
        }
        if let Some(depth) = half_depth.as_ref().filter(|_| warp.is_some_and(|it| it.1)) {
            let to = view_projection(&frame.camera, aspect);
            let eyes = (matrix, to);
            light =
                crate::sparse::draw_warp(&self.device, encoder, (&light, depth, size), eyes);
            self.end_stage(encoder, "warp");
        }
        let size = if let Some((depth, whole)) = half_depth.zip(whole) {
            let picked = picked.as_ref().map(|it| (it, matrix));
            light = self.join_light(encoder, &whole, (&light, &depth, size), full, picked);
            full
        } else {
            size
        };
        if is_steady {
            let soft = things.cloths.points.into_iter().chain(things.hairs.points);
            let soft = soft.chain(things.puppets.points);
            self.steady.remember(Past::new(frame, things.models.poses, soft, matrix));
        }
        self.models.keep_broken(broken);
        let light = joined.as_ref().map_or((&light, size), |joined| (joined, full));
        if is_alone {
            self.adapt.forget();
        }
        let exposure = self.adapt.follow(&self.device, encoder, frame, light.0);
        if exposure.is_some() {
            self.end_stage(encoder, "auto exposure");
        }
        self.finish.apply(
            &self.device,
            encoder,
            (frame.look.as_ref(), exposure.as_ref()),
            (light.0, light.1, picture),
            (self.small_size.is_some(), is_steady),
        );
        self.end_stage(encoder, "finish");
    }

    /// The light that arrives from all sides around the camera, if the scene asks for it.
    fn light_world(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (frame, is_alone): (&Frame, bool),
        shapes: &[Item],
    ) -> Option<Around> {
        if Stage::of_picture(frame) != Stage::Around {
            return None;
        }
        let world = self.world.get_or_init(|| World::new(&self.device, &self.views));
        let coats = self.coats.solid(frame).map(|it| it.item);
        let shapes = shapes.iter().copied().chain(coats).chain(frame.boxes_of_pieces());
        let shapes = shapes.map(|item| Thing::of_shape(&item));
        let things = shapes.chain(self.models.things(frame)).collect();
        let things = (things, self.models.fields(&self.device));
        Some(world.light(
            (&self.device, &self.queue),
            encoder,
            &self.views,
            (frame, is_alone),
            things,
        ))
    }

    /// EXPERIMENT: the surfaces with every pixel, and on them the light of a smaller picture.
    fn draw_surfaces(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        eye: Eye<'_>,
    ) -> (wgpu::TextureView, Surfaces) {
        let size = eye.size;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let depth = self.create_texture(DEPTH, usage, &[], size.0, size.1);
        let depth = depth.create_view(&Default::default());
        let views =
            self.views.prepare(&self.device, &self.queue, eye, frame, None, (None, None, None));
        let sight = Sight::new(views.matrix, size.1);
        let surfaces = Surfaces::new(&self.device, size);
        let targets = [&surfaces.normals, &surfaces.shares].map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("surfaces"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &views.picture, &[]);
        self.items.draw(&mut pass, Stage::Shiny, &things.items, &sight);
        self.models.draw(&mut pass, Stage::Shiny, &things.models, &sight, false);
        drop(pass);
        self.end_stage(encoder, "surfaces");
        (depth, surfaces)
    }

    fn join_light(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (depth, surfaces): &(wgpu::TextureView, Surfaces),
        (light, half_depth, half): (&wgpu::TextureView, &wgpu::TextureView, (u32, u32)),
        size: (u32, u32),
        picked: Option<(&crate::sparse::Picked, Mat4)>,
    ) -> wgpu::TextureView {
        let target = create_step(&self.device, LIGHT, size);
        static SPARSE: std::sync::OnceLock<crate::sparse::Sparse> = std::sync::OnceLock::new();
        SPARSE.get_or_init(|| crate::sparse::Sparse::new(&self.device)).draw(
            &self.device,
            encoder,
            (light, half_depth, half),
            (depth, surfaces),
            (&target, picked),
        );
        self.end_stage(encoder, "light on surfaces");
        target
    }

    /// Draws in `light` what `eye` sees. Returns its depth, and where what moved was.
    fn draw_seen(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        eye: Eye<'_>,
        (maps, rooms, world): (
            Option<&[ShadowMap; shadows::MAPS]>,
            Option<view::Rooms<'_>>,
            Option<&Around>,
        ),
        light: &wgpu::TextureView,
    ) -> (wgpu::TextureView, Option<wgpu::TextureView>) {
        let eye_size = eye.size;
        let camera = eye.camera.position.into();
        let (width, height) = eye_size;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let depth = self.create_texture(DEPTH, usage, &[], width, height);
        let has_contact =
            self.small_size.is_none() && frame.look.as_ref().is_some_and(|look| look.contact_shade);
        let half = wgpu::Extent3d {
            width: width.div_ceil(2),
            height: height.div_ceil(2),
            depth_or_array_layers: 1,
        };
        let contact = has_contact.then(|| create_shade(&self.device, half));
        let textures = (contact.as_ref(), rooms, world);
        let views = self.views.prepare(&self.device, &self.queue, eye, frame, maps, textures);
        // The same one for the shade of contact, though smaller, so that its surfaces are the same.
        let sight = Sight::new(views.matrix, height);
        if let Some(contact) = &contact {
            let depth = self.draw_contact(encoder, things, (&views, &sight), (half, contact));
            self.end_stage(encoder, "contact shade");
            let count = crate::sparse::asks("FORJA_POLISH").and_then(|it| it.parse::<u32>().ok());
            for index in 0..count.unwrap_or(0) {
                let part = (index as f32 + 0.5) / count.unwrap_or(1) as f32;
                let turn = (index as f32 * 0.618_034).fract() * std::f32::consts::TAU;
                let side = (1.0 - part * part).sqrt();
                let mut frame = frame.clone();
                frame.sun.direction = [side * turn.cos(), part, side * turn.sin()];
                frame.sun.shadows = true;
                let boxes = frame.boxes(self.models.boxes(&frame).chain(things.puppets.boxes()));
                let aspect = width as f32 / height as f32;
                let maps = shadows::maps_of(&frame.sun, eye.camera, aspect, &boxes);
                let nothing = (None, None, None);
                let device = (&self.device, &self.queue);
                let views =
                    self.views.prepare(device.0, device.1, eye, &frame, maps.as_ref(), nothing);
                if let Some(maps) = &maps {
                    self.draw_sun_shadows(encoder, things, (maps, &views.shadows));
                }
                let shade =
                    self.contact.get_or_init(|| Contact::new(&self.device, &self.views));
                shade.add_sky(&self.device, encoder, &views.picture, &depth, contact);
                self.end_stage(encoder, "sky");
            }
        }
        if let Some(maps) = maps {
            self.draw_sun_shadows(encoder, things, (maps, &views.shadows));
            self.end_stage(encoder, "sun shadows");
        }
        if !views.shadows.lamps.is_empty() {
            self.draw_lamp_shadows(encoder, things, &views.shadows);
            self.end_stage(encoder, "lamp shadows");
        }
        if let Some(view) = &views.volume {
            let volume = self.volume.get_or_init(|| Volume::new(&self.device, &self.views));
            volume.light(&self.device, encoder, view, self.views.volume(&self.device));
            self.end_stage(encoder, "lit fog");
        }
        let lit_smoke = (&self.views, &views.picture);
        self.smoke.light(&self.device, &self.queue, encoder, lit_smoke, &things.smoke);
        self.coats.fills().light(&self.device, encoder, &views.picture, &things.fills);
        if !things.smoke.is_empty() || !things.fills.is_empty() {
            self.end_stage(encoder, "smoke");
        }
        let primed = crate::sparse::PRIMED.with_borrow(Clone::clone);
        let mut depth = primed.unwrap_or_else(|| depth.create_view(&Default::default()));
        let look = frame.look.as_ref();
        let is_drawn = look.is_some_and(|look| look.drawn);
        let has_mirrors = self.small_size.is_none() && look.is_some_and(|look| look.mirrors);
        // A picture cannot be read while it is drawn.
        let first = has_mirrors.then(|| create_step(&self.device, LIGHT, eye_size));
        let targets = (first.as_ref().unwrap_or(light), None, &depth);
        let lit = (&views.picture, &sight);
        let from = cull::Eye {
            target: Target::Picture,
            sight: &sight,
            matrix: views.matrix,
            size: eye_size,
        };
        let has_water = !frame.waters.is_empty();
        let goes_on = is_drawn
            || has_mirrors
            || has_water
            || !things.behind.is_empty()
            || !things.films.is_empty()
            || !things.particles.is_empty()
            || !things.fills.is_empty()
            || !things.smoke.is_empty();
        let keeps_depth = crate::sparse::is_on() || crate::sparse::warp().is_some() || goes_on || look.is_some_and(|look| look.steady);
        let mut coarse = None;
        let order = things.order(&sight);
        // What is out of layer 0 goes behind or over everything, so no depth hides it.
        let is_layered = !order.behind.is_empty() || !order.front.is_empty();
        let no_depth = is_layered.then(|| self.draw_no_depth(encoder, eye_size));
        let stage = Stage::of_picture(frame);
        let is_begun = !order.behind.is_empty();
        if let Some(no_depth) = no_depth.as_ref().filter(|_| is_begun) {
            let mut pass =
                self.begin_picture(encoder, frame, (targets.0, no_depth, &views.picture));
            self.draw_parts(&mut pass, stage, things, (&order.behind, no_depth), None);
        }
        let extras = (keeps_depth, Some(from), is_begun);
        let mut pass = self.draw_lit(encoder, frame, things, targets, lit, extras);
        if goes_on {
            drop(pass);
            self.end_stage(encoder, "things");
            if let Some(first) = &first {
                let surfaces = self.draw_shiny(encoder, things, lit, &depth, eye_size);
                let mirrors = self.mirrors.get_or_init(|| Mirrors::new(&self.device, &self.views));
                let view = (&views.picture, views.matrix);
                let sources = (first, &depth, &surfaces);
                mirrors.draw(&self.device, encoder, view, sources, light);
                self.end_stage(encoder, "mirrors");
            }
            if has_water {
                let water = self.water.get_or_init(|| WaterPainter::new(&self.device, &self.views));
                let view = (&views.picture, views.matrix, camera);
                depth = water.draw(&self.device, encoder, view, frame, (light, &depth));
                self.end_stage(encoder, "water");
            }
            if !things.behind.is_empty() {
                let view = (&views.picture, views.matrix, stage);
                let to = (light, &depth);
                depth = self.coats.through().draw(&self.device, encoder, view, &things.behind, to);
                self.end_stage(encoder, "things that see behind them");
            }
            // Letters and smoke are not crossed by the lines, so they go after them.
            if is_drawn {
                let ink = self.ink.get_or_init(|| Ink::new(&self.device, &self.views));
                ink.draw(&self.device, encoder, &views.picture, (&depth, light));
                self.end_stage(encoder, "drawn lines");
            }
            if !things.films.is_empty() {
                let view = (&views.picture, views.matrix);
                let to = (light, &depth);
                self.coats.through().lay(&self.device, encoder, view, &things.films, to);
                self.end_stage(encoder, "films");
            }
            let whole = (&depth, eye_size);
            coarse = self.particles.draw_coarse(
                &self.device,
                encoder,
                (&views.picture, stage),
                &things.particles,
                whole,
            );
            pass = begin_again(encoder, light, &depth);
            pass.set_bind_group(0, &views.picture, &[]);
        }
        let among = (order.among.as_slice(), &depth);
        self.draw_parts(&mut pass, stage, things, among, coarse.as_ref());
        if let Some(no_depth) = no_depth.as_ref().filter(|_| !order.front.is_empty()) {
            drop(pass);
            pass = begin_again(encoder, light, no_depth);
            pass.set_bind_group(0, &views.picture, &[]);
            self.draw_parts(&mut pass, stage, things, (&order.front, no_depth), None);
        }
        drop(pass);
        // Without what goes over the others, the same pass draws both.
        self.end_stage(encoder, if goes_on { "smoke, particles and labels" } else { "things" });
        let moves =
            things.have_moved().then(|| self.draw_moves(encoder, things, lit, &depth, eye_size));
        (depth, moves)
    }

    /// Draws what is mixed with what is behind, in its order. `depth` is that of the pass.
    fn draw_parts(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        things: &Things<'_>,
        (parts, depth): (&[Part], &wgpu::TextureView),
        coarse: Option<&particles::Drawn>,
    ) {
        for part in parts {
            match part {
                Part::Images(some) => {
                    self.sprites.draw_painted(pass, stage, (&things.sprites, some.clone()));
                }
                Part::Puppets(some) => {
                    let some = (&things.puppets, some.clone());
                    self.puppets.draw_painted(pass, stage, some, &self.sprites);
                }
                Part::Labels(some) => self.labels.draw(pass, stage, (&things.labels, some.clone())),
                Part::Particles(some) => {
                    let some = (&things.particles, some.clone());
                    self.particles.draw_part(&self.device, (pass, stage), some, depth, coarse);
                }
                Part::Smoke => {
                    self.smoke.draw(&self.device, pass, &things.smoke, depth);
                    self.coats.fills().draw(&self.device, pass, &things.fills, depth);
                }
            }
        }
    }

    /// The depth of a picture with nothing in it.
    fn draw_no_depth(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (width, height): (u32, u32),
    ) -> wgpu::TextureView {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let depth = self.create_texture(DEPTH, usage, &[], width, height);
        let depth = depth.create_view(&Default::default());
        drop(begin_maps(encoder, &depth, wgpu::LoadOp::Clear(1.0)));
        depth
    }

    /// Draws the background, before what goes behind everything.
    fn begin_picture<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        frame: &Frame,
        (light, no_depth, view): (&wgpu::TextureView, &wgpu::TextureView, &wgpu::BindGroup),
    ) -> wgpu::RenderPass<'a> {
        let [r, g, b] = frame.background.map(f64::from);
        let load = wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 });
        let mut pass = begin_over(encoder, light, no_depth, load);
        pass.set_bind_group(0, view, &[]);
        if has_sky(frame, false) {
            self.sky.draw(&mut pass, false);
        }
        pass
    }

    /// Writes how each pixel shines. `depth` has everything.
    fn draw_shiny(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (view, sight): (&wgpu::BindGroup, &Sight),
        depth: &wgpu::TextureView,
        size: (u32, u32),
    ) -> Surfaces {
        let surfaces = Surfaces::new(&self.device, size);
        let targets = [&surfaces.normals, &surfaces.shares].map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shiny"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, view, &[]);
        things.coats.draw(&mut pass, Stage::Shiny, sight);
        self.models.draw(&mut pass, Stage::Shiny, &things.models, sight, false);
        self.draw_chosen(&mut pass, Stage::Shiny, things, sight);
        drop(pass);
        surfaces
    }

    /// Writes where each pixel of what moved was in the last picture. `depth` has everything.
    fn draw_moves(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (view, sight): (&wgpu::BindGroup, &Sight),
        depth: &wgpu::TextureView,
        size: (u32, u32),
    ) -> wgpu::TextureView {
        let target = create_step(&self.device, MOVES, size);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("moves"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, view, &[]);
        self.draw_solid(&mut pass, Stage::Moved, things, sight);
        if things.models.moves.is_some() {
            self.draw_chosen(&mut pass, Stage::Moved, things, sight);
        }
        drop(pass);
        target
    }

    /// Draws everything but letters and particles with its light, on the sky. With a second target, as the
    /// middle of a room sees it. With `keeps_depth` the depth can be read later. With an `eye` the
    /// graphics card may choose what to draw. With `is_begun` the light has already what is behind.
    fn draw_lit(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        (light, share, depth): (&wgpu::TextureView, Option<&wgpu::TextureView>, &wgpu::TextureView),
        (view, sight): (&wgpu::BindGroup, &Sight),
        (keeps_depth, eye, is_begun): (bool, Option<cull::Eye<'_>>, bool),
    ) -> wgpu::RenderPass<'static> {
        let [r, g, b] = frame.background.map(f64::from);
        let target = |view, load| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })
        };
        let chosen = self.choose(encoder, things, eye);
        let is_primed = !share.is_some() && crate::sparse::PRIMED.take().is_some();
        let clear = if is_primed { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(1.0) };
        let behind = wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 });
        let mut targets = vec![target(light, if is_begun { wgpu::LoadOp::Load } else { behind })];
        targets.extend(share.map(|share| target(share, wgpu::LoadOp::Clear(wgpu::Color::BLACK))));
        let is_room = share.is_some();
        let store = if keeps_depth || chosen.is_some() {
            wgpu::StoreOp::Store
        } else {
            wgpu::StoreOp::Discard
        };
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("items"),
                color_attachments: &targets,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations { load: clear, store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            })
            .forget_lifetime();
        pass.set_bind_group(0, view, &[]);
        if !is_begun && has_sky(frame, is_room) {
            self.sky.draw(&mut pass, is_room);
        }
        let stage = if is_room { Stage::Room } else { Stage::of_picture(frame) };
        self.draw_solid(&mut pass, stage, things, sight);
        if let Some(chosen) = &chosen {
            chosen.cull.draw(&self.device, &mut pass, stage, &chosen.seen, false);
            drop(pass);
            pass = self.draw_rest(encoder, chosen, stage, (Some(light), depth, view));
        }
        self.models.draw(&mut pass, stage, &things.models, sight, true);
        pass
    }

    /// Chooses what `eye` sees first of what the graphics card may choose from.
    fn choose<'a>(
        &'a self,
        encoder: &mut wgpu::CommandEncoder,
        things: &'a Things<'_>,
        eye: Option<cull::Eye<'a>>,
    ) -> Option<Chosen<'a>> {
        let eye = eye?;
        let cull = self.cull.get()?;
        let seen = things.models.choices(eye.sight)?;
        cull.choose(&self.device, encoder, &seen, eye);
        Some(Chosen { cull, seen, eye })
    }

    /// Draws again everything that the graphics card chose for the picture.
    fn draw_chosen(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        things: &Things<'_>,
        sight: &Sight,
    ) {
        let Some((cull, seen)) = self.cull.get().zip(things.models.choices(sight)) else { return };
        for is_rest in [false, true] {
            cull.draw(&self.device, pass, stage, &seen, is_rest);
        }
    }

    /// Draws in `light` and `depth`, which have everything else that is solid, what was missing in what
    /// was chosen first.
    fn draw_rest(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        Chosen { cull, seen, eye }: &Chosen<'_>,
        stage: Stage,
        (light, depth, view): (Option<&wgpu::TextureView>, &wgpu::TextureView, &wgpu::BindGroup),
    ) -> wgpu::RenderPass<'static> {
        cull.choose_rest(&self.device, encoder, seen, *eye, depth);
        let mut pass = go_on(encoder, light, depth);
        pass.set_bind_group(0, view, &[]);
        cull.draw(&self.device, &mut pass, stage, seen, true);
        pass
    }

    fn reflections(&self) -> &Reflections {
        self.reflections.get_or_init(|| Reflections::new(&self.device, &self.views))
    }

    /// Draws what is seen from the middle of a room, if it changed.
    fn draw_room(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        (index, item, room): (u32, &Item, RoomView),
    ) {
        let mut hasher = DefaultHasher::new();
        room.mark(&mut hasher);
        for matrix in room.matrices() {
            things.mark(matrix).hash(&mut hasher);
        }
        for corner in room.kept_corners() {
            self.lamp_maps.mark_at(corner).hash(&mut hasher);
        }
        for matrix in room.faces {
            let sight = Sight::new(matrix, reflections::SIDE);
            things.labels.mark(&sight, &mut hasher);
            things.particles.mark(&sight, &mut hasher);
        }
        let reflections = self.reflections();
        if !reflections.has_changed(index, hasher.finish()) {
            return;
        }
        let (matrices, sun_map) = (room.faces, room.sun_map);
        let bounces = reflections.bounces_of(&self.device, index);
        let of_room = (item, &bounces);
        let (faces, relight, shadows) =
            self.views.prepare_room(&self.device, &self.queue, frame, of_room, room);
        self.draw_sun_shadows(encoder, things, (sun_map.as_slice(), &shadows));
        self.draw_lamp_shadows(encoder, things, &shadows);
        for ((face, view), matrix) in (0..).zip(&faces).zip(matrices) {
            let [light, share, depth] = reflections.side(&self.device, face);
            let sight = Sight::new(matrix, reflections::SIDE);
            let targets = (&light, Some(&share), &depth);
            let mut pass =
                self.draw_lit(encoder, frame, things, targets, (view, &sight), (true, None, false));
            self.labels.draw(&mut pass, Stage::Room, (&things.labels, things.labels.all()));
        }
        // First bounces the light that comes straight, and then also what that leaves everywhere.
        reflections.bounce(&self.device, encoder, (index, item, false));
        reflections.relight(&self.device, encoder, &relight);
        reflections.bounce(&self.device, encoder, (index, item, true));
        // Flames are seen in the reflections, but the light of a fire comes from its lamp.
        for ((face, view), matrix) in (0..).zip(&faces).zip(matrices) {
            if things.particles.are_seen(&Sight::new(matrix, reflections::SIDE)) {
                let [light, depth] = reflections.relit_side(&self.device, face);
                let mut pass = begin_again(encoder, &light, &depth);
                pass.set_bind_group(0, view, &[]);
                let all = (&things.particles, things.particles.all());
                self.particles.draw(&self.device, (&mut pass, Stage::Room), all, &depth);
            }
        }
        reflections.join(&self.device, encoder, index);
    }

    /// Measures in `target`, of `size`, the light from all sides that reaches each place.
    fn draw_contact(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (views, sight): (&view::Prepared, &Sight),
        (size, target): (wgpu::Extent3d, &wgpu::TextureView),
    ) -> wgpu::TextureView {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let depth = self.create_texture(DEPTH, usage, &[], size.width, size.height);
        let depth_view = depth.create_view(&Default::default());
        let eye = cull::Eye {
            target: Target::Contact,
            sight,
            matrix: views.matrix,
            size: (size.width, size.height),
        };
        let chosen = self.choose(encoder, things, Some(eye));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("depth"),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &views.depth, &[]);
        self.draw_solid(&mut pass, Stage::Depth, things, sight);
        if let Some(chosen) = &chosen {
            chosen.cull.draw(&self.device, &mut pass, Stage::Depth, &chosen.seen, false);
        }
        drop(pass);
        if let Some(chosen) = &chosen {
            let targets = (None, &depth_view, &views.depth);
            drop(self.draw_rest(encoder, chosen, Stage::Depth, targets));
        }
        let contact = self.contact.get_or_init(|| Contact::new(&self.device, &self.views));
        contact.shade(&self.device, encoder, &views.depth, &depth, target);
        depth_view
    }

    /// Draws what the sun sees in each map, two by two in one texture.
    fn draw_sun_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (maps, views): (&[ShadowMap], &ShadowViews),
    ) {
        if maps.is_empty() {
            return;
        }
        let side = shadows::SIDE;
        let corners = [(0, 0), (side, 0), (0, side), (side, side)];
        let maps = corners.into_iter().zip(maps);
        let maps = maps.map(|(corner, map)| Map {
            corner,
            side,
            matrix: map.matrix,
            // A room takes the place of the first map of what the camera sees.
            origin: (views.sun.len() > 1).then_some(map.origin),
        });
        let kept = Maps { all: &self.sun_maps, still: &self.still_sun_maps };
        let kept = (kept, self.views.shadows(&self.device), side);
        self.draw_maps(encoder, things, kept, (maps.collect(), views.sun.iter().collect()));
    }

    /// Draws what each lamp sees to its six sides, all in one texture.
    fn draw_lamp_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        views: &ShadowViews,
    ) {
        if views.lamps.is_empty() {
            return;
        }
        let maps = views.lamps.iter().flat_map(|(lamp, _)| maps_of_lamp(lamp)).collect();
        let of_maps = views.lamps.iter().flat_map(|(_, views)| views).collect();
        let kept = Maps { all: &self.lamp_maps, still: &self.still_lamp_maps };
        let kept = (kept, self.views.lamp_shadows(&self.device), views.lamp_side);
        self.draw_maps(encoder, things, kept, (maps, of_maps));
    }

    /// Draws in `target` the maps that show something else than what `kept` has, each with its view.
    fn draw_maps(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (kept, target, side): (Maps<'_>, &wgpu::TextureView, u32),
        (maps, views): (Vec<Map>, Vec<&wgpu::BindGroup>),
    ) {
        let mark = |map: &Map| things.mark(map.matrix);
        let (are_new, are_all) = kept.all.changed(side, &maps, true, mark);
        let changed = maps.into_iter().zip(views).zip(are_new).filter(|(_, is_new)| *is_new);
        let changed = changed.map(|(it, _)| it).collect();
        self.draw_changed(encoder, things, (target, kept.still, are_all), changed);
    }

    /// Draws the maps of the lamps whose turn it is, when they are many, if they show something else.
    fn draw_kept_lamps(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        lamps: &KeptLamps,
    ) {
        let maps: Vec<Map> = lamps.due.iter().flat_map(maps_of_lamp).collect();
        let mark = |map: &Map| things.mark(map.matrix);
        let (are_new, are_all) = self.lamp_maps.changed(0, &maps, lamps.is_first, mark);
        let changed = maps.into_iter().zip(are_new).filter(|(_, is_new)| *is_new);
        let changed: Vec<Map> = changed.map(|(map, _)| map).collect();
        let views = self.views.prepare_kept(&self.device, &self.queue, frame, &changed);
        let target = self.views.lamp_shadows(&self.device);
        let changed = changed.into_iter().zip(&views).collect();
        self.draw_changed(encoder, things, (target, &self.still_lamp_maps, are_all), changed);
    }

    /// Draws in `target` some maps, or all that it has.
    fn draw_changed(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (target, still, are_all): (&wgpu::TextureView, &StillMaps, bool),
        changed: Vec<(Map, &wgpu::BindGroup)>,
    ) {
        if changed.is_empty() {
            return;
        }
        let ways: Vec<Way> =
            changed.iter().map(|(map, _)| still.way(map, things.still_work(map))).collect();
        let size = target.texture().size();
        let new = || {
            let texture = create_map(&self.device, (size.width, size.height));
            let source = self.copier().bind(&self.device, &texture);
            (texture, source)
        };
        let maps = || changed.iter().zip(&ways);
        let has_new = |way: &Way| matches!(way, Way::Copied(parts) if !parts.is_empty());
        if ways.iter().any(has_new) {
            let mut pass = begin_maps(encoder, &still.texture(new).0, wgpu::LoadOp::Load);
            for ((map, view), way) in maps() {
                let Way::Copied(parts) = way else { continue };
                for part in parts {
                    let sight = still::sight_of(map, *part).only(true);
                    for piece in still::pieces_of(map, *part) {
                        let ((left, top), side) = (piece.corner, map.side as f32);
                        let [x, y, width, height] = piece.square;
                        pass.set_viewport(left, top, side, side, 0.0, 1.0);
                        pass.set_scissor_rect(x, y, width, height);
                        self.emptier.draw(&mut pass);
                        pass.set_bind_group(0, *view, &[]);
                        self.draw_solid(&mut pass, Stage::Shadows, things, &sight);
                    }
                }
            }
        }
        let load = if are_all { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load };
        let mut pass = begin_maps(encoder, target, load);
        for ((map, view), way) in maps() {
            let mut sight = enter(&mut pass, map);
            if *way != Way::Whole {
                self.copier().draw(&mut pass, &still.texture(new).1, still::start_of(map));
                sight = sight.only(false);
            } else if !are_all {
                self.emptier.draw(&mut pass);
            }
            pass.set_bind_group(0, *view, &[]);
            self.draw_solid(&mut pass, Stage::Shadows, things, &sight);
        }
    }

    fn copier(&self) -> &Copier {
        self.copier.get_or_init(|| Copier::new(&self.device))
    }

    /// Finds which things have not moved for a while, if something casts a shadow.
    fn find_still(&self, frame: &Frame, things: &mut Things<'_>) {
        if !frame.sun.shadows && !frame.lamps.iter().any(|it| it.lamp.shadows) {
            self.still.forget();
            return;
        }
        let all = &mut [&mut things.items.things, &mut things.models.things];
        let changed = self.still.update(all);
        self.still_sun_maps.update(&changed);
        self.still_lamp_maps.update(&changed);
    }

    /// Draws all but see-through models and what the graphics card chooses. What is out of `sight` is
    /// left out, which is only faster.
    fn draw_solid(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        things: &Things<'_>,
        sight: &Sight,
    ) {
        self.items.draw(pass, stage, &things.items, sight);
        self.models.draw(pass, stage, &things.models, sight, false);
        if sight.is_only_still() {
            return;
        }
        things.coats.draw(pass, stage, sight);
        self.sprites.draw(pass, stage, &things.sprites);
        self.puppets.draw(pass, stage, &things.puppets, (&self.sprites, sight));
        self.cloths.draw(pass, stage, &things.cloths, sight);
        self.hairs.draw(pass, stage, &things.hairs, sight);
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

/// What the graphics card chose of what `eye` sees.
struct Chosen<'a> {
    cull: &'a Cull,
    seen: cull::Seen<'a>,
    eye: cull::Eye<'a>,
}

/// Whether something is seen behind all things, besides one colour.
fn has_sky(frame: &Frame, is_room: bool) -> bool {
    let is_covered = !is_room && frame.fog.as_ref().is_some_and(|fog| fog.lit);
    frame.sky.is_some() || is_covered
}

/// Goes on drawing over what `light` and `depth` have. The pass has to end before anything else is
/// written down in `encoder`.
fn go_on(
    encoder: &mut wgpu::CommandEncoder,
    light: Option<&wgpu::TextureView>,
    depth: &wgpu::TextureView,
) -> wgpu::RenderPass<'static> {
    let light = light.map(|view| wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
    });
    encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clusters"),
            color_attachments: if light.is_some() { std::slice::from_ref(&light) } else { &[] },
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        })
        .forget_lifetime()
}

fn maps_of_lamp(lamp: &LampShadow) -> impl Iterator<Item = Map> {
    let side = lamp.side;
    lamp.maps.iter().map(move |map| Map {
        corner: map.corner,
        side,
        matrix: map.matrix,
        origin: Some((0, 0)),
    })
}

/// Goes on drawing over what `light` has, behind the things that are nearer in `depth`.
fn begin_again<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    light: &wgpu::TextureView,
    depth: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    begin_over(encoder, light, depth, wgpu::LoadOp::Load)
}

fn begin_over<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    light: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("particles"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: light,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            // It is only read, by the shaders too.
            depth_ops: None,
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

fn begin_maps<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<f32>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("shadows"),
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: target,
            depth_ops: Some(wgpu::Operations { load, store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

/// Draws only in the place of a map from now on. Returns what is seen in it.
fn enter(pass: &mut wgpu::RenderPass<'_>, map: &Map) -> Sight {
    let ((left, top), side) = (map.corner, map.side as f32);
    pass.set_viewport(left as f32, top as f32, side, side, 0.0, 1.0);
    Sight::new(map.matrix, map.side)
}
