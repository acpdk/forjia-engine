mod around;
mod flat;
mod passes;
mod rain_map;
mod rooms;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use forja_schema::{Camera, Look, Screen};
use glam::Mat4;

pub(crate) use self::passes::begin_again;
use self::passes::{begin_maps, begin_over, enter};
use crate::adapt::Adapt;
use crate::cloths::{self, Cloths};
use crate::coats::{self, Coats};
use crate::contact::{Contact, create_shade};
use crate::cull::{self, Cull, Target};
use crate::device::{Device, Known};
use crate::error::gpu;
use crate::eye::LightSense;
use crate::fills::Filled;
use crate::finish::{self, Finish, create_step};
use crate::flat_bounces::FlatBounces;
use crate::flat_shadows::{FlatMaps, FlatShadows};
use crate::frame::view_projection;
use crate::grid::Grid;
use crate::hairs::{self, Hairs};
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
use crate::pools::PoolPainter;
use crate::puppets::{self, Puppets};
use crate::rain::{self, FromAbove, RainMap};
use crate::reflections::{self, Reflections};
use crate::shadows::{self, ShadowMap};
use crate::sight::Sight;
use crate::sky::SkyPainter;
use crate::slots::{KeptLamps, Slots};
use crate::smoke::{self, SmokePainter};
use crate::spread::{SunMaps, SunTurns};
use crate::sprites::Sprites;
use crate::squeeze;
use crate::stages::{self, Stages};
use crate::steady::{self, Fresh, Steady};
use crate::still::{self, StillMaps, StillThings, Way};
use crate::summed::{Adder, Summed};
use crate::texts::Texts;
use crate::view::{Eye, RoomView, ShadowViews, Stage, Views, create_map};
use crate::volume::Volume;
use crate::water::WaterPainter;
use crate::world::{Around, World};
use crate::{
    Art, Frame, Item, LEAST_RESOLUTION, PreparedLight, Quality, RenderError, items, models,
    sprites, view,
};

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
    pub(crate) device: Device,
    pub(crate) queue: wgpu::Queue,
    views: Views,
    sky: SkyPainter,
    /// Made when a scene first has a lit fog, because it takes a while.
    volume: OnceCell<Volume>,
    /// The same for water.
    water: OnceCell<WaterPainter>,
    /// The same for pools.
    pools: OnceCell<PoolPainter>,
    /// Made when a scene first asks for its light.
    world: OnceCell<World>,
    prepared: BTreeMap<String, Summed>,
    adder: OnceCell<Adder>,
    items: Items,
    coats: Coats,
    pub(crate) models: Models,
    cloths: Cloths,
    hairs: Hairs,
    /// Made when a scene first asks for it, because it takes a while.
    pub(crate) cull: OnceCell<Cull>,
    sprites: Sprites,
    flat_shadows: FlatShadows,
    /// Made when a scene first asks for them.
    flat_bounces: OnceCell<FlatBounces>,
    puppets: Puppets,
    particles: Particles,
    smoke: SmokePainter,
    /// Made when a scene first asks for them.
    pub(crate) contact: OnceCell<Contact>,
    adapt: Adapt,
    eye: LightSense,
    finish: Finish,
    pub(crate) letters: Letters,
    labels: Labels,
    texts: Texts,
    emptier: Emptier,
    sun_maps: KeptMaps,
    sun_turns: SunTurns,
    lamp_maps: KeptMaps,
    still: StillThings,
    /// The same maps with only what is still.
    still_sun_maps: StillMaps,
    rain: RainMap,
    still_lamp_maps: StillMaps,
    /// Made when one is first copied.
    copier: OnceCell<Copier>,
    /// Which lamps have them when they are many.
    slots: Slots,
    /// Made when a scene first has a room.
    reflections: OnceCell<Reflections>,
    steady: Steady,
    /// Made when a scene first has them.
    pub(crate) mirrors: OnceCell<Mirrors>,
    /// Width and height of the picture of a pixel art level.
    small_size: Option<(u32, u32)>,
    /// The shapes that the picture may have.
    shapes: Option<Screen>,
    /// Those that the next picture prepares.
    looks: RefCell<Vec<Look>>,
    first_time: RefCell<Option<crate::first_time::FirstTime>>,
    /// Whether some may have fewer pixels.
    enlarges: Cell<bool>,
    /// Most of the width and height at which things are drawn, whatever the scene asks for.
    pub(crate) most_resolution: f32,
    palette: Option<Palette>,
    /// The light of the last picture before it had colours, only while `Some` waits for it.
    pub(crate) wanted_light: RefCell<Option<Option<wgpu::Texture>>>,
    /// Whether the last picture had work that `Quality::spread` shares out.
    pub(crate) has_shared: Cell<bool>,
    /// Only while a picture is measured.
    pub(crate) stages: RefCell<Option<Stages>>,
}

/// Where the maps of the sun are in their texture, the finest first.
const SUN_CORNERS: [(u32, u32); shadows::MAPS] =
    [(0, 0), (shadows::SIDE, 0), (0, shadows::SIDE), (shadows::SIDE, shadows::SIDE)];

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
    cloths: cloths::Prepared<'a>,
    hairs: hairs::Prepared,
    sprites: sprites::Prepared<'a>,
    puppets: puppets::Prepared<'a>,
    labels: labels::Prepared,
    particles: particles::Prepared,
    smoke: smoke::Prepared,
    /// The light copy of the scene for what reflects.
    small: Option<wgpu::BindGroup>,
    /// What the rain sees from above, and the way from the scene to it.
    rain: Option<FromAbove<'a>>,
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
    fn mark(&self, matrix: Mat4, side: u32) -> u64 {
        let sight = Sight::new(matrix, side);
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
        Self::with(Device::new(device, Known::default()), queue)
    }

    /// Prepares everything that `device` draws with.
    fn with(device: Device, queue: wgpu::Queue) -> Result<Self, RenderError> {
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
            pools: OnceCell::new(),
            world: OnceCell::new(),
            prepared: BTreeMap::new(),
            adder: OnceCell::new(),
            items,
            coats,
            models,
            cloths,
            hairs,
            cull: OnceCell::new(),
            sprites,
            flat_shadows: FlatShadows::default(),
            flat_bounces: OnceCell::new(),
            puppets,
            particles,
            smoke: SmokePainter::default(),
            contact: OnceCell::new(),
            adapt,
            eye: LightSense::default(),
            finish,
            letters: Letters::default(),
            labels,
            texts,
            emptier,
            sun_maps: KeptMaps::default(),
            sun_turns: SunTurns::default(),
            lamp_maps: KeptMaps::default(),
            still: StillThings::default(),
            still_sun_maps: StillMaps::default(),
            rain: RainMap::default(),
            still_lamp_maps: StillMaps::default(),
            copier: OnceCell::new(),
            slots: Slots::default(),
            reflections: OnceCell::new(),
            steady,
            mirrors: OnceCell::new(),
            small_size: None,
            shapes: None,
            looks: RefCell::default(),
            first_time: RefCell::default(),
            enlarges: Cell::new(false),
            most_resolution: 1.0,
            palette: None,
            wanted_light: RefCell::default(),
            has_shared: Cell::new(false),
            stages: RefCell::default(),
        })
    }

    /// Prepares what the next frames name, instead of what there was.
    pub(crate) fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        let known = Known::of(art);
        if known != self.device.known {
            // No game that needs only one kind of light waits for shaders that have both.
            let device = Device::new(wgpu::Device::clone(&self.device), known);
            let new = Self::with(device, self.queue.clone())?;
            *self = Self { most_resolution: self.most_resolution, ..new };
        }
        let memory = Watch::start(&self.device, wgpu::ErrorFilter::OutOfMemory);
        let watch = Watch::start(&self.device, wgpu::ErrorFilter::Validation);
        self.forget_all();
        self.forget_last();
        let images = self.models.load_coat_images(&self.device, &self.queue, art);
        self.coats.load(&self.device, art, &images);
        let result = self.models.load(&self.device, &self.queue, &self.views, art, &images);
        self.sprites.load(&self.device, &self.queue, art);
        self.flat_shadows.load(art);
        self.puppets.load(&self.device, (&self.views, &self.sprites), art);
        self.particles.load(&self.device, &self.queue, (art, &self.views));
        let prepared = art.prepared_light.iter();
        let sum = |light: &PreparedLight| Summed::new(&self.device, &self.queue, light);
        self.prepared = prepared.map(|(name, it)| (name.clone(), sum(it))).collect();
        self.letters.load(&art.fonts);
        if !art.fonts.is_empty() {
            self.labels.get_ready();
        }
        self.looks.replace(art.looks.clone());
        self.first_time.replace(Some(crate::first_time::FirstTime::of(art)));
        self.enlarges.set(art.enlarges && art.pixels.is_none());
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
        self.rain.all.forget();
        self.sun_turns.forget();
        self.lamp_maps.forget();
        self.still.forget();
        self.still_sun_maps.forget();
        self.rain.still.forget();
        self.still_lamp_maps.forget();
        if let Some(reflections) = self.reflections.get() {
            reflections.forget();
        }
        if let Some(world) = self.world.get() {
            world.forget();
        }
        if let Some(bounces) = self.flat_bounces.get() {
            bounces.forget();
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
        if let Some(mirrors) = self.mirrors.get() {
            mirrors.forget();
        }
        self.eye.forget();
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

    /// Refuses a picture of `size` that would take too long.
    pub(crate) fn check_work(&self, frame: &Frame, size: (u32, u32)) -> Result<(), RenderError> {
        let (width, height) = self.picture_size(size);
        let matrix = view_projection(&frame.camera, width as f32 / height as f32);
        self.models.check_work(frame, &Sight::new(matrix, height))?;
        self.coats.check_work(frame)?;
        self.particles.check_work(frame)?;
        self.letters.check_work(frame)
    }

    /// The share of the width and height that `frame` asks for; nothing if its pixels are never enlarged.
    pub(crate) fn resolution(&self, frame: &Frame) -> Option<f32> {
        self.small_size.is_none().then_some(frame.quality.resolution)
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
        let mut later: Vec<Frame> = looks
            .into_iter()
            .map(|look| {
                let frame = Frame { look: Some(look), ..frame.clone() };
                Frame { quality: frame.quality.with(Quality::of(&frame)), ..frame }
            })
            .collect();
        if self.enlarges.take() {
            let quality = Quality { resolution: LEAST_RESOLUTION, ..frame.quality };
            later.push(Frame { quality, ..frame.clone() });
        }
        if std::env::var_os("FORJA_WARM").is_some()
            && let Some(first) = self.first_time.take()
        {
            self.draw_first_time(encoder, &first, std::iter::once(frame).chain(&later));
            self.letters.prepare(&self.device, &self.queue, frame);
        }
        if later.is_empty() {
            return;
        }
        let hidden = self.create_picture(HIDDEN_SIDE, HIDDEN_SIDE);
        for frame in later {
            self.draw_things(encoder, &frame, &hidden, true);
        }
        self.forget_last();
    }

    /// Makes with every core the pipelines that the next pictures would make one by one.
    fn get_ready_for(&self, first: &crate::first_time::FirstTime, frames: &[&Frame]) {
        let mut stages = vec![Stage::Depth, Stage::Shadows];
        for frame in frames {
            for all in first.frames(frame, 0.0) {
            stages.push(Stage::of_picture(&all));
            stages.extend((!all.rooms.is_empty()).then_some(Stage::Room));
            stages.extend(self.has_mirrors(&all).then_some(Stage::Shiny));
            stages.extend(Quality::of(&all).steady.then_some(Stage::Moved));
            }
        }
        let (cloth, coated) = first.has_cloth();
        let mut late = self.models.late(&self.device, &stages);
        late.extend(self.items.late(&stages));
        late.extend(self.coats.late(&stages, coated));
        if cloth {
            late.extend(self.cloths.late(&self.device, &stages));
        }
        if first.has_hair() {
            late.extend(self.hairs.late(&self.device, &stages));
        }
        view::get_ready(late);
    }

    /// Draws one of each thing that may come later, in two pictures, because the second one knows what moved.
    fn draw_first_time<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        first: &crate::first_time::FirstTime,
        frames: impl Iterator<Item = &'a Frame>,
    ) {
        let frames: Vec<_> = frames.collect();
        self.get_ready_for(first, &frames);
        let side = HIDDEN_SIDE * 2;
        let hidden = self.create_picture(side, side);
        for frame in frames {
            let pair = first.frames(frame, 0.0).into_iter().zip(first.frames(frame, 1.0));
            for all in pair.flat_map(|(one, other)| [one, other]) {
                let quality = all.quality.with(Quality::of(&all));
                let all = Frame { quality, ..all };
                self.letters.prepare(&self.device, &self.queue, &all);
                self.draw_things(encoder, &all, &hidden, false);
            }
        }
        // Nothing of them may stay in what is kept.
        self.forget_all();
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
        self.has_shared.set(false);
        let frame = &*self.coats.apart(frame);
        let resolution = self.resolution(frame).map_or(1.0, |it| it.min(self.most_resolution));
        let (width, height) = (
            finish::share_of(picture.width(), resolution),
            finish::share_of(picture.height(), resolution),
        );
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let light = self.create_texture(LIGHT, usage, &[], width, height);
        if let Some(wanted) = self.wanted_light.borrow_mut().as_mut() {
            *wanted = Some(light.clone());
        }
        let light = light.create_view(&Default::default());
        let mut camera = frame.camera.clone();
        let grid = self.small_size.and_then(|size| Grid::snap(&mut camera, size));
        let is_steady = self.small_size.is_none() && frame.quality.steady;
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
        let skips_hidden = frame.quality.skip_hidden;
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
            cloths: self.cloths.prepare(
                &self.device,
                &frame.cloths,
                past,
                |cloth| self.models.carry(frame, cloth.on.as_ref()),
                |cloth, place| {
                    self.coats.of_cloth((&self.device, &self.queue), frame, cloth, place)
                },
            ),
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
            small: self.has_mirrors(frame).then(|| {
                let coats = self.coats.solid(frame).map(|it| it.item);
                let shapes = shapes.iter().copied().chain(coats).chain(frame.boxes_of_pieces());
                self.models.small_world((&self.device, &self.queue), frame, (shapes, is_alone))
            }),
            rain: None,
        };
        self.find_still(frame, &mut things);
        let is_raining = rain::wets(frame) && self.small_size.is_none();
        let boxes = (frame.sun.shadows || is_raining)
            .then(|| frame.boxes(self.models.boxes(frame).chain(things.puppets.boxes())));
        things.rain = boxes
            .as_ref()
            .filter(|_| is_raining)
            .and_then(|boxes| rain::map_of(&camera, boxes))
            .map(|map| self.draw_rain_map(encoder, frame, &things, map));
        let boxes = boxes.filter(|_| frame.sun.shadows);
        // In pixel art every edge is a step.
        let matters = shadows::ball_of(&frame.focused).filter(|_| self.small_size.is_none());
        let maps_of = |camera: &Camera, aspect| {
            let boxes = boxes.as_ref();
            boxes.and_then(|it| shadows::maps_of(&frame.sun, camera, aspect, it, matters))
        };
        let is_many = is_steady && frame.quality.many_lamps;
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
        let prepared = self.light_prepared(encoder, frame, is_alone || self.small_size.is_some());
        let rooms = reflections::rooms_of(&frame.rooms, camera.position.into());
        // A picture alone cannot wait, and in pixel art every pixel is exact.
        let spread = if is_alone || self.small_size.is_some() { 1 } else { frame.quality.spread };
        self.draw_rooms(encoder, frame, &things, (&rooms, spread, prepared), |room| {
            let map =
                boxes.as_ref().and_then(|boxes| shadows::map_of_room(&frame.sun, room, boxes));
            RoomView::new(room, frame, map, (many.as_ref(), &flat))
        });
        let reflected = (!rooms.is_empty()).then(|| {
            [self.reflections().view(&self.device), self.reflections().bounces(&self.device)]
        });
        let maps = maps_of(&camera, aspect).map(|maps| {
            let is_kept = |index: usize| {
                let corner = SUN_CORNERS.get(index);
                corner.is_some_and(|corner| self.sun_maps.mark_at(*corner).is_some())
            };
            self.sun_turns.next(&maps, spread, is_kept)
        });
        let size = (width, height);
        let world = prepared
            .cloned()
            .or_else(|| self.light_world(encoder, (frame, is_alone, spread), &shapes))
            .or_else(|| {
                self.light_flat(encoder, (frame, is_alone), (&camera, size), &things, &flat)
            });
        if world.is_some() {
            self.end_stage(encoder, "bounced light");
        }
        let rooms = reflected.as_ref().map(|reflected| (&rooms[..], reflected));
        let size = (width, height);
        let full = (picture.width(), picture.height());
        let mut joined = None;
        let last = past.map_or(matrix, |past| past.matrix);
        for _ in 0..if is_steady && is_alone { steady::PICTURES } else { 1 } {
            let shift = if is_steady { self.steady.shift() } else { [0.0; 2] };
            let has_grid = grid.is_some();
            let many = many.as_ref().map(|kept| (kept, self.steady.count()));
            let flat = &flat;
            let camera = &camera;
            let has_mirrors = things.small.is_some();
            let eye = Eye {
                camera,
                size,
                has_grid,
                resolution,
                shift,
                last,
                matters,
                many,
                flat,
                has_mirrors,
                follows: is_steady && !is_alone,
            };
            let (depth, moves) = self.draw_seen(
                encoder,
                frame,
                &things,
                eye,
                (maps.as_ref(), rooms, world.as_ref()),
                &light,
            );
            joined = is_steady.then(|| {
                let (light, camera, is_same) = (&light, &camera, is_alone);
                let fresh = Fresh { light, depth, camera, moves, matrix, is_same, last };
                let joined = self.steady.join(&self.device, encoder, fresh, full);
                self.end_stage(encoder, "steady");
                joined
            });
        }
        if is_steady {
            let soft = things.cloths.points.into_iter().chain(things.hairs.points);
            let soft = soft.chain(things.puppets.points);
            self.steady.remember(Past::new(frame, things.models.poses, soft, matrix));
        }
        self.models.keep_broken(broken);
        let light = joined.as_ref().map_or((&light, size), |joined| (joined, full));
        if is_alone {
            self.adapt.forget();
            self.eye.forget();
        }
        let exposure = self.adapt.follow(&self.device, encoder, frame, light.0);
        if exposure.is_some() {
            self.end_stage(encoder, "auto exposure");
        }
        self.finish.apply(
            &self.device,
            encoder,
            (
                frame.look.as_ref(),
                exposure.as_ref(),
                self.eye.follow(frame, self.small_size.is_some()),
            ),
            (light.0, light.1, picture),
            (self.small_size.is_some(), is_steady),
        );
        self.end_stage(encoder, "finish");
    }

    fn has_mirrors(&self, frame: &Frame) -> bool {
        self.small_size.is_none() && frame.look.as_ref().is_some_and(|look| look.mirrors)
    }

    /// Draws in `light` what `eye` sees. Returns its depth, and where what moved was.
    fn draw_seen(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        eye: Eye<'_>,
        (maps, rooms, world): (Option<&SunMaps>, Option<view::Rooms<'_>>, Option<&Around>),
        light: &wgpu::TextureView,
    ) -> (wgpu::TextureView, Option<wgpu::TextureView>) {
        let eye_size = eye.size;
        let camera = eye.camera.position.into();
        let (width, height) = eye_size;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let depth = self.create_texture(DEPTH, usage, &[], width, height);
        let has_contact = self.small_size.is_none()
            && frame.look.as_ref().is_some_and(|look| look.contact_shade || look.rain.is_some());
        let half = wgpu::Extent3d {
            width: width.div_ceil(2),
            height: height.div_ceil(2),
            depth_or_array_layers: 1,
        };
        let contact = has_contact.then(|| create_shade(&self.device, half));
        let textures = (contact.as_ref(), rooms, world);
        let views = {
            let maps = maps.map(|maps| maps.map(|(map, _)| map));
            self.views.prepare(&self.device, &self.queue, eye, frame, maps.as_ref(), textures)
        };
        let sight = Sight::new(views.matrix, height);
        if let Some(contact) = &contact {
            // With the pixels that the shade has, because more detail than them is not seen in it.
            let sight = Sight::new(views.matrix, half.height);
            self.draw_contact(encoder, things, (&views, &sight), (half, contact));
            self.end_stage(encoder, "contact shade");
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
        let mut depth = depth.create_view(&Default::default());
        let has_mirrors = things.small.is_some();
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
        let goes_on = has_mirrors
            || has_water
            || !frame.pools.is_empty()
            || !things.behind.is_empty()
            || !things.films.is_empty()
            || !things.particles.is_empty()
            || !things.fills.is_empty()
            || !things.smoke.is_empty();
        let keeps_depth = goes_on || frame.quality.steady;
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
            if let Some((first, small)) = first.as_ref().zip(things.small.as_ref()) {
                let surfaces = self.draw_shiny(encoder, things, lit, &depth, eye_size);
                let mirrors = self.mirrors.get_or_init(|| Mirrors::new(&self.device, &self.views));
                let view = (&views.picture, views.matrix);
                let sources = (first, &depth, &surfaces);
                let small = (small, eye_size, frame.has_flat());
                let follows = eye.follows.then_some(eye.camera);
                mirrors.draw(&self.device, encoder, view, sources, small, (light, follows));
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
            // Letters and smoke are not crossed by the lines of a drawing, so they go after them.
            if !things.films.is_empty() {
                let view = (&views.picture, views.matrix);
                let to = (light, &depth);
                self.coats.through().lay(&self.device, encoder, view, &things.films, to);
                self.end_stage(encoder, "films");
            }
            if !frame.pools.is_empty() {
                let pools = self.pools.get_or_init(|| PoolPainter::new(&self.device, &self.views));
                let view = (&views.picture, views.matrix, stage);
                let card = (&self.device, &self.queue);
                pools.draw(card, encoder, view, frame, (light, &depth));
                self.end_stage(encoder, "pools");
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
        self.cloths.draw(&mut pass, Stage::Shiny, &things.cloths, sight);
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
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store }),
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

    /// Measures in `target`, of `size`, the light from all sides that reaches each place.
    fn draw_contact(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (views, sight): (&view::Prepared, &Sight),
        (size, target): (wgpu::Extent3d, &wgpu::TextureView),
    ) {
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
        contact.shade(&self.device, encoder, &views.depth, &depth, target, things.rain);
    }

    /// Draws what the sun sees in each map, two by two in one texture.
    fn draw_sun_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (maps, views): (&[(ShadowMap, bool)], &ShadowViews),
    ) {
        if maps.is_empty() {
            return;
        }
        let side = shadows::SIDE;
        // A room takes the place of the first map of what the camera sees.
        let is_of_camera = views.sun.len() > 1;
        let maps = SUN_CORNERS.into_iter().zip(maps).zip(&views.sun);
        let (maps, of_maps): (Vec<Map>, Vec<_>) = maps
            .filter(|((_, (_, is_turn)), _)| *is_turn)
            .map(|((corner, (map, _)), view)| {
                let origin = is_of_camera.then_some(map.origin);
                (Map { corner, side, matrix: map.matrix, origin }, view)
            })
            .unzip();
        let are_all = maps.len() == shadows::MAPS;
        let kept = Maps { all: &self.sun_maps, still: &self.still_sun_maps };
        let kept = (kept, self.views.shadows(&self.device), side);
        // The finest map never waits.
        let has_far = self.draw_maps(encoder, things, kept, (maps, of_maps, are_all));
        self.has_shared.set(self.has_shared.get() || has_far);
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
        self.draw_maps(encoder, things, kept, (maps, of_maps, true));
    }

    /// Draws in `target` the maps that show something else than what `kept` has, each with its view. They
    /// may be all that the texture has, or only some. Returns whether one was not in the first corner.
    fn draw_maps(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (kept, target, side): (Maps<'_>, &wgpu::TextureView, u32),
        (maps, views, are_all): (Vec<Map>, Vec<&wgpu::BindGroup>, bool),
    ) -> bool {
        let mark = |map: &Map| things.mark(map.matrix, map.side);
        let (are_new, are_all) = kept.all.changed(side, &maps, are_all, mark);
        let changed = maps.into_iter().zip(views).zip(are_new).filter(|(_, is_new)| *is_new);
        let changed: Vec<_> = changed.map(|(it, _)| it).collect();
        let is_after_first = changed.iter().any(|(map, _): &(Map, _)| map.corner != (0, 0));
        self.draw_changed(encoder, things, (target, kept.still, are_all), changed);
        is_after_first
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
        let mark = |map: &Map| things.mark(map.matrix, map.side);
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
        if !frame.sun.shadows && !rain::wets(frame) && !frame.lamps.iter().any(|it| it.lamp.shadows)
        {
            self.still.forget();
            return;
        }
        let all = &mut [&mut things.items.things, &mut things.models.things];
        let changed = self.still.update(all);
        self.still_sun_maps.update(&changed);
        self.rain.still.update(&changed);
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
