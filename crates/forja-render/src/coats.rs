use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use forja_assets::Texture;
use forja_schema::{Coat, MaterialCorners, MaterialNumber, Shape};
use wgpu::util::DeviceExt;

use crate::bends::Orders;
use crate::budget::MAX_PICTURE_TRIANGLES;
use crate::cloths::{self, Coated};
use crate::coat_images::CoatImages;
use crate::device::{Device, Known};
use crate::fills::{self, Filled, Filling, Fills};
use crate::frame::{eye_of, to_bytes};
use crate::items::{self, create_pipeline};
use crate::painter::LIGHT;
use crate::past::Past;
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::through::Through;
use crate::view::{LatePipeline, Stage, Views};
use crate::{
    Art, Frame, Item, PlacedCloth, PlacedCoat, PlacedGrid, RenderError, bends, cull, grids,
};

/// A material of the game, ready to be prepared by the graphics card.
#[derive(Clone, Debug)]
pub struct MaterialArt {
    /// The text of its file.
    pub source: String,
    /// Its numbers for an entity that does not change them.
    pub numbers: BTreeMap<String, MaterialNumber>,
    /// Its images, by the name that the file gives them.
    pub images: BTreeMap<String, ImageArt>,
    /// Whether it moves the corners of things.
    pub corners: Option<MaterialCorners>,
    /// Whether it reads what the picture has behind it. Only shapes can have it.
    pub sees_behind: bool,
    /// Whether it reads the grid of each thing. Only shapes can have it.
    pub reads_grid: bool,
    /// Whether it fills the box of a shape, instead of being its surface.
    pub fills: bool,
}

/// An image that a material reads.
#[derive(Clone, Debug)]
pub struct ImageArt {
    /// Its pixels.
    pub image: Texture,
    /// Whether they are colours, and not plain numbers.
    pub is_color: bool,
}

/// What is wrong in the file of a material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialMistake {
    /// Its line, from 1, when it is in one.
    pub line: Option<u32>,
    /// Its explanation.
    pub message: String,
}

/// The shaders before the file of the game, without the light that all have.
const BEFORE: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("noise.wgsl"),
    include_str!("shape.wgsl"),
    include_str!("sheen.wgsl"),
    include_str!("surface.wgsl"),
    include_str!("at.wgsl"),
    include_str!("coat.wgsl")
);
/// What goes after them for a material that sees what is behind.
const THROUGH: &str = concat!(
    include_str!("picture_rays.wgsl"),
    include_str!("behind.wgsl"),
    include_str!("through.wgsl"),
    include_str!("film.wgsl")
);
/// The same for models.
const BEFORE_OF_MODELS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("noise.wgsl"),
    include_str!("place.wgsl"),
    include_str!("sheen.wgsl"),
    include_str!("surface.wgsl"),
    include_str!("model.wgsl"),
    include_str!("at.wgsl"),
    include_str!("turn.wgsl"),
    include_str!("coat_model.wgsl")
);
/// The same for the ground.
const BEFORE_OF_LANDS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("noise.wgsl"),
    include_str!("place.wgsl"),
    include_str!("sheen.wgsl"),
    include_str!("surface.wgsl"),
    include_str!("model.wgsl"),
    include_str!("land.wgsl"),
    include_str!("at.wgsl"),
    include_str!("turn.wgsl"),
    include_str!("land_coat.wgsl")
);
/// The same for cloth.
const BEFORE_OF_CLOTHS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("noise.wgsl"),
    include_str!("sheen.wgsl"),
    include_str!("surface.wgsl"),
    include_str!("at.wgsl"),
    include_str!("sheet.wgsl"),
    include_str!("coat_cloth.wgsl")
);
/// What goes after them when the graphics card chooses what to draw.
const CHOSEN: &str = concat!(include_str!("cluster.wgsl"), include_str!("chosen.wgsl"));
/// How a function that says how a surface takes light begins.
const LIGHT_FUNCTION: &str = "fn light(";
/// In place of `share.wgsl` for a material that has it.
const OWN_SHARE: &str = "const LIGHTS_BEHIND = true;\n\
    fn lit_share(facing: f32, clear: f32) -> vec3f {\n    \
        return max(light(lit_place, facing, clear), vec3f(0));\n}\n";
/// Those that read a material.
pub(crate) const STAGES: wgpu::ShaderStages =
    wgpu::ShaderStages::VERTEX_FRAGMENT.union(wgpu::ShaderStages::COMPUTE);
/// Where a material finds its numbers in the third group of bindings of a model, after the bones.
pub(crate) const BINDING_OF_MODELS: u32 = 2;

/// Draws the shapes that have a material of the game.
pub(crate) struct Coats {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    through: Through,
    fills: Fills,
    /// For what has no grid.
    no_grid: OnceCell<wgpu::TextureView>,
    /// Of the shapes that bend.
    orders: Orders,
    loaded: BTreeMap<String, Loaded>,
}

pub(crate) struct Loaded {
    pipelines: BTreeMap<Stage, LatePipeline>,
    pub(crate) numbers: BTreeMap<String, MaterialNumber>,
    /// Whether its shadow may change without the thing.
    has_holes: bool,
    is_soft: bool,
    images: CoatImages,
    corners: Option<MaterialCorners>,
    sees_behind: bool,
    reads_grid: bool,
    /// For one that fills things.
    filling: Option<Filling>,
    /// For cloth.
    cloth: Option<BTreeMap<Stage, LatePipeline>>,
    /// To lay it over the whole picture.
    film: Option<LatePipeline>,
}

/// The things of one material in a picture.
struct Group<'a> {
    loaded: &'a Loaded,
    items: items::Prepared,
    coats: wgpu::BindGroup,
}

/// Those that see nothing behind them.
pub(crate) struct Prepared<'a>(Vec<Group<'a>>);

/// A thing that sees what is behind it, ready to draw.
pub(crate) struct Behind<'a> {
    group: Group<'a>,
    pub(crate) ball: Ball,
}

/// A material over the whole picture, ready to draw.
pub(crate) struct Film<'a> {
    pipeline: &'a LatePipeline,
    coats: wgpu::BindGroup,
}

/// For what does not look for the camera.
pub(crate) const NO_EYE: [f32; 4] = [0.0; 4];

/// What a film goes on.
const NO_ITEM: Item = Item {
    id: 0,
    shape: Shape::Box,
    position: [0.0; 3],
    rotation: [0.0, 0.0, 0.0, 1.0],
    size: [0.0; 3],
    color: [1.0; 3],
};

impl MaterialArt {
    /// What the graphics card runs for shapes, for who reads it without one.
    pub fn shader(&self) -> String {
        [self.shader_of_shapes(), Known::default().source()].concat()
    }

    /// The same with the file of the game at the end.
    fn shader_of_shapes(&self) -> String {
        let through = if self.sees_behind { THROUGH } else { "" };
        let grid = if self.reads_grid { include_str!("grid.wgsl") } else { "" };
        let filled = if self.fills { fills::SHADER } else { "" };
        self.after(&[BEFORE, through, grid, filled].concat(), (1, 0))
    }

    /// The same for models.
    pub(crate) fn shader_of_models(&self) -> String {
        self.after(BEFORE_OF_MODELS, (2, BINDING_OF_MODELS))
    }

    /// The same for the ground, where the heights are in place of the bones.
    pub(crate) fn shader_of_lands(&self) -> String {
        self.after(BEFORE_OF_LANDS, (2, BINDING_OF_MODELS))
    }

    /// The same when the graphics card chooses what to draw of them.
    pub(crate) fn shader_of_chosen(&self) -> String {
        self.after(&[BEFORE_OF_MODELS, CHOSEN].concat(), (2, cull::BINDING_OF_COATS))
    }

    /// The same for cloth.
    fn shader_of_cloths(&self) -> String {
        self.after(BEFORE_OF_CLOTHS, (1, 0))
    }

    /// Whether models and cloth may have it.
    pub(crate) fn goes_on_models(&self) -> bool {
        !self.sees_behind && !self.reads_grid && !self.fills
    }

    /// Whether light may go into it.
    pub(crate) fn is_soft(&self) -> bool {
        self.source.contains("softness") && !self.sees_behind && !self.fills
    }

    /// Whether it uses what only the engine draws: the light that goes inside, the oil over it, and how a
    /// model is at rest and where its expression presses it.
    pub fn knows_pictures(&self) -> bool {
        [".softness", ".oil", ".rest", ".pressed"].iter().any(|it| self.source.contains(it))
    }

    /// Whether its surface may have holes, so that its shadow may change without the thing.
    pub fn has_holes(&self) -> bool {
        ["opacity", "cutoff"].iter().any(|it| self.source.contains(it))
    }

    /// Whether what it bends may move while its numbers stay the same.
    pub(crate) fn moves_with_time(&self) -> bool {
        ["seconds", "wind"].iter().any(|it| self.source.contains(it))
    }

    /// The file goes last, after what says its numbers and where they are.
    fn after(&self, before: &str, (group, binding): (u32, u32)) -> String {
        // A structure cannot be empty, nor a list.
        let mut fields = String::from("    unused: f32,\n");
        let mut values = String::from("0");
        for (index, (name, number)) in self.numbers.iter().enumerate() {
            let (kind, parts) = match number {
                MaterialNumber::One(_) => ("f32", "x"),
                MaterialNumber::Two(_) => ("vec2f", "xy"),
                MaterialNumber::Three(_) => ("vec3f", "xyz"),
                MaterialNumber::Four(_) => ("vec4f", "xyzw"),
            };
            fields.push_str(&format!("    {name}: {kind},\n"));
            values.push_str(&format!(", coats.all[thing].numbers[{index}].{parts}"));
        }
        let count = self.numbers.len().max(1);
        let numbers = format!(
            "const COUNT = {count};\n\
             @group({group}) @binding({binding}) var<storage, read> coats: Coats;\n\
             struct Numbers {{\n{fields}}}\n\
             fn numbers_of(thing: u32) -> Numbers {{\n    return Numbers({values});\n}}\n"
        );
        let images = CoatImages::declare((group, binding.saturating_add(1)), self.images.iter());
        let bends = bends::declare(self.corners.as_ref());
        let own = [before, &numbers, &images, &bends, &self.source].concat();
        let share = if self.has_light() { OWN_SHARE } else { Stage::SHARE };
        let alone = if own.contains("fn from_picture(") { "" } else { Stage::ALONE };
        Stage::source_with(share, alone, &own)
    }

    /// Whether the file says how the surface takes light.
    fn has_light(&self) -> bool {
        self.source.lines().any(|line| line.trim_start().starts_with(LIGHT_FUNCTION))
    }

    /// Looks for mistakes without a graphics card.
    ///
    /// # Errors
    /// With the first mistake.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn check(&self) -> Result<(), MaterialMistake> {
        for (line, text) in (1..).zip(self.source.lines()) {
            if text.split("//").next().is_some_and(|code| code.contains('@')) {
                let message =
                    "a material only has functions, constants and structures, without `@`";
                return Err(MaterialMistake { line: Some(line), message: message.to_string() });
            }
        }
        self.check_in(&self.shader_of_shapes())?;
        if self.goes_on_models() {
            self.check_in(&self.shader_of_models())?;
            self.check_in(&self.shader_of_chosen())?;
            self.check_in(&self.shader_of_cloths())?;
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn check_in(&self, whole: &str) -> Result<(), MaterialMistake> {
        use wgpu::naga::front::wgsl;
        use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};

        // With what the shaders of any game have at their end.
        let whole = &[whole, &Known::default().source()].concat();
        let after = Known::default().source().len();
        let before = whole.len().saturating_sub(after).saturating_sub(self.source.len());
        let first = whole.get(..before).unwrap_or_default().matches('\n').count();
        let mistake = |at: Option<wgpu::naga::SourceLocation>, message: String| {
            let line = at.and_then(|at| at.line_number.checked_sub(u32::try_from(first).ok()?));
            MaterialMistake { line: line.filter(|line| *line > 0), message }
        };
        let module = wgsl::parse_str(whole)
            .map_err(|error| mistake(error.location(whole), error.message().to_string()))?;
        let is_light = |it: &wgpu::naga::Function| it.name.as_deref() == Some("light");
        if !self.has_light() && module.functions.iter().any(|(_, it)| is_light(it)) {
            let message =
                format!("the function `light` must begin its line with `{LIGHT_FUNCTION}`");
            return Err(mistake(None, message));
        }
        // Only what every graphics card has.
        let mut validator = Validator::new(ValidationFlags::all(), Capabilities::empty());
        validator.validate(&module).map(drop).map_err(|error| {
            let mut message = error.as_inner().to_string();
            let mut source = std::error::Error::source(error.as_inner());
            while let Some(cause) = source {
                message.push_str(&format!(": {cause}"));
                source = cause.source();
            }
            // The smallest of the places that it names is the nearest to the mistake.
            let places = error.spans().map(|(span, _)| *span).filter(|span| span.is_defined());
            let nearest = places.min_by_key(|span| span.to_range().map(|range| range.len()));
            mistake(nearest.map(|span| span.location(whole)), message)
        })
    }
}

impl Coats {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let numbers = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: STAGES,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("coats"),
            entries: &[numbers, grids::layout()]
                .into_iter()
                .chain(CoatImages::layout(1))
                .collect::<Vec<_>>(),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("coats"),
            bind_group_layouts: &[Some(&views.layout), Some(&layout)],
            immediate_size: 0,
        });
        let through = Through::new(device, views, &layout);
        let fills = Fills::new(device, views, &layout);
        let (no_grid, loaded) = (OnceCell::new(), BTreeMap::new());
        Self { layout, pipeline_layout, through, fills, no_grid, orders: Orders::default(), loaded }
    }

    pub(crate) fn load(
        &mut self,
        device: &Device,
        art: &Art,
        images: &BTreeMap<String, CoatImages>,
    ) {
        let bounces = art.looks.iter().any(|look| look.bounced_light);
        let common = Stage::of_game(art);
        let load = |name: &String, material: &MaterialArt, images: &CoatImages| {
            let shader =
                Stage::compile_whole(device, "material of the game", material.shader_of_shapes());
            let filling = material.fills.then(|| self.fills.prepare(device, &shader));
            let has_holes = material.has_holes();
            let sees_behind = material.sees_behind;
            let layout =
                if sees_behind { &self.through.pipeline_layout } else { &self.pipeline_layout };
            let is_soft = material.is_soft();
            let pipelines: BTreeMap<_, _> = Stage::of_material(is_soft)
                .map(|stage| {
                    let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
                    let pipeline = LatePipeline::new(Box::new(move || {
                        create_pipeline(&device, &layout, &shader, stage, has_holes)
                    }));
                    // The others are for some games, and wait until they are used.
                    let is_common = if sees_behind {
                        stage == Stage::Picture
                    } else {
                        common.contains(&stage)
                            || matches!(stage, Stage::Depth | Stage::Shadows)
                            || stage.is_soft_of(common)
                    };
                    let is_common = is_common || (stage == Stage::Around && bounces);
                    if is_common && !material.fills {
                        LatePipeline::force(&pipeline);
                    }
                    (stage, pipeline)
                })
                .collect();
            let film = sees_behind.then(|| {
                let (device, layout) = (device.clone(), layout.clone());
                LatePipeline::new(Box::new(move || create_film(&device, &layout, &shader)))
            });
            let is_film = art.looks.iter().flat_map(|it| &it.films).any(|it| it.name == *name);
            if let Some(film) = film.as_ref().filter(|_| is_film) {
                LatePipeline::force(film);
            }
            let cloth = material.goes_on_models().then(|| {
                let is_used = art.coated_cloths.contains(name);
                self.load_cloth(device, material, (has_holes, is_used.then_some(common)))
            });
            Loaded {
                cloth,
                film,
                filling,
                pipelines,
                numbers: material.numbers.clone(),
                has_holes,
                is_soft,
                images: images.clone(),
                corners: material.corners,
                sees_behind,
                reads_grid: material.reads_grid,
            }
        };
        let loaded = art.materials.iter().filter_map(|(name, material)| {
            Some((name.clone(), load(name, material, images.get(name)?)))
        });
        self.loaded = loaded.collect();
    }

    /// What draws a cloth with `material`, ready before the game starts for the stages in `used`.
    fn load_cloth(
        &self,
        device: &Device,
        material: &MaterialArt,
        (has_holes, used): (bool, Option<&[Stage]>),
    ) -> BTreeMap<Stage, LatePipeline> {
        // Without a cloth that has it, not even its shader is compiled.
        let shader = Arc::new(OnceLock::new());
        let source: Arc<str> = material.shader_of_cloths().into();
        let pipelines = Stage::ALL.map(|stage| {
            let (device, layout) = (device.clone(), self.pipeline_layout.clone());
            let (shader, source) = (Arc::clone(&shader), Arc::clone(&source));
            let pipeline = LatePipeline::new(Box::new(move || {
                let compile =
                    || Stage::compile_whole(&device, "material of the game", source.to_string());
                cloths::create_pipeline(
                    &device,
                    &layout,
                    shader.get_or_init(compile),
                    stage,
                    has_holes,
                )
            }));
            let is_shadow = matches!(stage, Stage::Depth | Stage::Shadows);
            if used.is_some_and(|used| is_shadow || used.contains(&stage)) {
                LatePipeline::force(&pipeline);
            }
            (stage, pipeline)
        });
        pipelines.into()
    }

    /// Refuses a picture that would keep the graphics card busy for too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        let vertices = frame.coats.iter().filter_map(|it| {
            let corners = self.loaded.get(&it.coat.name)?.corners.as_ref()?;
            Some(u64::from(bends::vertices_of(corners, &it.item)))
        });
        let triangles = vertices.fold(0, u64::saturating_add) / 3;
        if triangles > MAX_PICTURE_TRIANGLES { Err(RenderError::TooMuch) } else { Ok(()) }
    }

    /// The shapes whose material is not loaded.
    pub(crate) fn missing<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let missing = frame.coats.iter().filter(|it| !self.loaded.contains_key(&it.coat.name));
        missing.map(|it| it.item)
    }

    /// Those that see nothing behind them, which hide what is there.
    pub(crate) fn solid<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = &'a PlacedCoat> {
        frame.coats.iter().filter(|it| !self.sees_behind(it))
    }

    fn sees_behind(&self, placed: &PlacedCoat) -> bool {
        self.loaded.get(&placed.coat.name).is_some_and(|it| it.sees_behind)
    }

    /// To call once for each picture, before the rest of what it has.
    pub(crate) fn prepare(
        &self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        frame: &Frame,
        past: Option<&Past>,
    ) -> Prepared<'_> {
        self.orders.begin();
        let groups = self.loaded.iter().filter(|(_, it)| !it.sees_behind);
        let groups = groups.flat_map(|(name, loaded)| {
            let mut placed: Vec<_> =
                frame.coats.iter().filter(|it| it.coat.name == *name).collect();
            placed.sort_by_key(|it| it.item.shape != Shape::Box);
            // Each one with its own grid is drawn by itself.
            let together = if loaded.reads_grid { 1 } else { placed.len().max(1) };
            let group = |it: &[_]| self.group(gpu, loaded, it, (frame, past));
            placed.chunks(together).map(group).collect::<Vec<_>>()
        });
        Prepared(groups.collect())
    }

    /// Those that `sight` sees and that see what is behind them, the farthest first.
    pub(crate) fn prepare_behind(
        &self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        frame: &Frame,
        sight: &Sight,
    ) -> Vec<Behind<'_>> {
        let mut things: Vec<_> = frame
            .coats
            .iter()
            .filter_map(|it| {
                let loaded = self.loaded.get(&it.coat.name).filter(|it| it.sees_behind)?;
                let mut ball = Ball::around(&it.item);
                ball.radius += loaded.corners.map_or(0.0, |it| it.reach);
                let away = frame.distance(it.item.position);
                sight.sees(ball).then_some((away, ball, loaded, it))
            })
            .collect();
        things.sort_by(|a, b| b.0.total_cmp(&a.0));
        let prepare = |(_, ball, loaded, placed)| {
            let group = self.group(gpu, loaded, &[placed], (frame, None));
            Behind { group, ball }
        };
        things.into_iter().map(prepare).collect()
    }

    /// The materials that go over the whole picture. One that is not loaded does nothing.
    pub(crate) fn prepare_films(
        &self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        frame: &Frame,
    ) -> Vec<Film<'_>> {
        let films = frame.look.iter().flat_map(|look| &look.films);
        let prepare = |coat: &Coat| {
            let loaded = self.loaded.get(&coat.name)?;
            let bytes =
                coat_bytes((coat, &NO_ITEM), (&loaded.numbers, None), (seconds_of(frame), NO_EYE));
            let coats = self.bind(
                gpu,
                &create_coats(gpu.0, (0, (0.0, Bends::WHOLE), wind_of(frame, 0.0)), &bytes),
                loaded,
                None,
            );
            Some(Film { pipeline: loaded.film.as_ref()?, coats })
        };
        films.filter_map(prepare).collect()
    }

    /// Those that `sight` sees and that a material fills, the farthest first.
    pub(crate) fn prepare_fills(
        &self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        frame: &Frame,
        sight: &Sight,
    ) -> Vec<Filled<'_>> {
        let find = |placed: &PlacedCoat| {
            let loaded = self.loaded.get(&placed.coat.name)?;
            Some((loaded, loaded.filling.as_ref()?))
        };
        Filled::all(gpu.0, (frame, sight), find, |coats, loaded, placed| {
            self.bind(gpu, coats, loaded, placed.grid.as_ref().filter(|_| loaded.reads_grid))
        })
    }

    /// The same frame with what a material fills in its own list, because it hides nothing by itself.
    pub(crate) fn apart<'a>(&self, frame: &'a Frame) -> Cow<'a, Frame> {
        let is_filled =
            |it: &PlacedCoat| self.loaded.get(&it.coat.name).is_some_and(|it| it.filling.is_some());
        if !frame.coats.iter().any(is_filled) {
            return Cow::Borrowed(frame);
        }
        let mut frame = frame.clone();
        let (fills, coats) = std::mem::take(&mut frame.coats).into_iter().partition(is_filled);
        frame.fills.extend::<Vec<_>>(fills);
        frame.coats = coats;
        Cow::Owned(frame)
    }

    /// What draws the cloth that is at `place` among those drawn. `None` without a material that can.
    pub(crate) fn of_cloth(
        &self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        frame: &Frame,
        cloth: &PlacedCloth,
        place: u32,
    ) -> Option<Coated<'_>> {
        let coat = cloth.coat.as_ref()?;
        let loaded = self.loaded.get(&coat.name)?;
        let pipelines = loaded.cloth.as_ref()?;
        // What the sheet measures, with its folds.
        let [width, height, depth] = cloth.item.size;
        let item = Item { size: [width * cloth.cloth.fullness, height, depth], ..cloth.item };
        let numbers = (&loaded.numbers, None);
        let bytes = coat_bytes((coat, &item), numbers, (seconds_of(frame), NO_EYE));
        let mark = if loaded.has_holes { mark_of(&bytes) } else { 0 };
        let coats = create_coats(gpu.0, (place, (0.0, Bends::WHOLE), wind_of(frame, 0.0)), &bytes);
        Some(Coated { pipelines, coats: self.bind(gpu, &coats, loaded, None), mark })
    }

    /// Lights and draws them.
    pub(crate) fn fills(&self) -> &Fills {
        &self.fills
    }

    /// Draws them.
    pub(crate) fn through(&self) -> &Through {
        &self.through
    }

    /// `placed` has the boxes first.
    fn group<'a>(
        &self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        loaded: &'a Loaded,
        placed: &[&PlacedCoat],
        (frame, past): (&Frame, Option<&Past>),
    ) -> Group<'a> {
        let (seconds, eye) = (seconds_of(frame), eye_of(&frame.camera));
        let wind = wind_of(frame, 0.0);
        let boxes = placed.iter().filter(|it| it.item.shape == Shape::Box).count();
        let corners = loaded.corners.as_ref();
        let changes = loaded.has_holes || corners.is_some();
        let grid = placed.first().and_then(|it| it.grid.as_ref()).filter(|_| loaded.reads_grid);
        let of_grid = grid.filter(|_| changes).map(grids::mark);
        let mark = |bytes: &[u8]| {
            if changes { mark_of((bytes, &of_grid, wind.map(f32::to_bits))) } else { 0 }
        };
        let numbers = (&loaded.numbers, corners);
        let bytes: Vec<_> = placed
            .iter()
            .map(|it| coat_bytes((&it.coat, &it.item), numbers, (seconds, eye)))
            .collect();
        let things = placed.iter().zip(&bytes).map(|(it, bytes)| (&it.item, mark(bytes)));
        let coats =
            create_coats(gpu.0, (0, (ago_of(past, seconds), Bends::WHOLE), wind), &bytes.concat());
        let coats = self.bind(gpu, &coats, loaded, grid);
        let items = items::Prepared::new(
            gpu.0,
            things,
            (boxes, corners.map(|it| (it, &self.orders)), seconds),
            past,
        );
        Group { loaded, items, coats }
    }

    fn bind(
        &self,
        gpu: (&wgpu::Device, &wgpu::Queue),
        coats: &wgpu::Buffer,
        loaded: &Loaded,
        grid: Option<&PlacedGrid>,
    ) -> wgpu::BindGroup {
        let own = grid.map(|it| grids::upload(gpu, Some(it)));
        let grid =
            own.as_ref().unwrap_or_else(|| self.no_grid.get_or_init(|| grids::upload(gpu, None)));
        let resources = [coats.as_entire_binding()].into_iter().chain(loaded.images.resources());
        let grid = [wgpu::BindingResource::TextureView(grid)];
        bind(gpu.0, &self.layout, resources.chain(grid))
    }
}

impl Film<'_> {
    /// All but the group of the material is already there.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(self.pipeline);
        pass.set_bind_group(1, &self.coats, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn create_film(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("film"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex_film"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fragment_film"),
            compilation_options: Default::default(),
            targets: &[Some(LIGHT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Behind<'_> {
    /// All but the group of the material is already there.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, stage: Stage) {
        let Group { loaded, items, coats } = &self.group;
        let Some(pipeline) = loaded.pipelines.get(&stage) else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, coats, &[]);
        items.draw_all(pass);
    }
}

impl Prepared<'_> {
    /// What is in each of its groups.
    pub(crate) fn things(&self) -> impl Iterator<Item = &Places> {
        self.0.iter().map(|group| &group.items.things)
    }

    /// Whether light goes into something in `sight`.
    pub(crate) fn are_soft(&self, sight: &Sight) -> bool {
        let mut soft = self.0.iter().filter(|it| it.loaded.is_soft).map(|it| &it.items.things);
        soft.any(|it| !it.seen(0..it.count(), sight).is_empty())
    }

    pub(crate) fn have_moved(&self) -> bool {
        self.0.iter().any(|group| group.items.moves.is_some())
    }

    /// The first group of bindings is already there. Only what is in `sight`.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, stage: Stage, sight: &Sight) {
        for Group { loaded, items, coats } in
            self.0.iter().filter(|it| !stage.leaves(it.loaded.is_soft))
        {
            let Some(pipeline) = loaded.pipelines.get(&stage).filter(|_| !items.is_empty(stage))
            else {
                continue;
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, coats, &[]);
            items.draw(pass, stage, sight);
        }
    }
}

/// A group with `resources` from the binding 0 on.
pub(crate) fn bind<'a>(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: impl Iterator<Item = wgpu::BindingResource<'a>>,
) -> wgpu::BindGroup {
    let entries = (0..).zip(resources);
    let entries = entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("coats"),
        layout,
        entries: &entries.collect::<Vec<_>>(),
    })
}

/// Since the game began.
pub(crate) fn seconds_of(frame: &Frame) -> f32 {
    (frame.tick as f64 * f64::from(frame.tick_seconds)) as f32
}

/// Seconds since the last picture.
pub(crate) fn ago_of(past: Option<&Past>, seconds: f32) -> f32 {
    past.map_or(0.0, |past| seconds - past.seconds)
}

/// The wind of the scene as `at.wgsl` reads it, with `seconds` for things whose bytes have none.
pub(crate) fn wind_of(frame: &Frame, seconds: f32) -> [f32; 4] {
    let wind = frame.wind.as_ref();
    let wind = wind.map(|it| glam::Vec3::from(it.direction).normalize_or_zero() * it.speed);
    wind.unwrap_or_default().extend(seconds).to_array()
}

/// How much of what a material of the game bends is drawn.
#[derive(Clone, Copy)]
pub(crate) struct Bends {
    /// The share of their way that the corners go.
    pub(crate) share: f32,
    /// Whether the surface looks another way too, which needs three times as many corners.
    pub(crate) turns: bool,
}

impl Bends {
    pub(crate) const WHOLE: Self = Self { share: 1.0, turns: true };

    /// For things whose corners go up to `far`. The largest has that `radius`, and its corners go up to
    /// `far_there`. All are in pixels. It ends little by little where nobody sees it.
    pub(crate) fn seen_as(far: f32, (far_there, radius): (f32, f32)) -> Self {
        // The surface turns as much as the way is long beside the thing.
        let turned = far_there * far_there / (2.0 * radius);
        Self { share: ((far - 2.0) / 2.0).clamp(0.0, 1.0), turns: turned > 1.0 }
    }
}

/// The `Coats` of `at.wgsl`, from the thing with the number `first`.
pub(crate) fn create_coats(
    device: &wgpu::Device,
    (first, (ago, bends), wind): (u32, (f32, Bends), [f32; 4]),
    coats: &[u8],
) -> wgpu::Buffer {
    let [x, y, z, seconds] = wind.map(f32::to_bits);
    // The list begins where eight numbers end.
    let start = [first, ago.to_bits(), bends.share.to_bits(), bends.turns.into(), x, y, z, seconds];
    let start = start.into_iter().flat_map(u32::to_le_bytes);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("coats"),
        contents: &start.chain(coats.iter().copied()).collect::<Vec<u8>>(),
        usage: wgpu::BufferUsages::STORAGE,
    })
}

/// The `Coat` of `at.wgsl`. A number that the material does not have, or with more or fewer parts,
/// changes nothing that it should not.
pub(crate) fn coat_bytes(
    (coat, item): (&Coat, &Item),
    (numbers, corners): (&BTreeMap<String, MaterialNumber>, Option<&MaterialCorners>),
    (seconds, eye): (f32, [f32; 4]),
) -> Vec<u8> {
    let [x, y, z] = item.position;
    let [width, height, depth] = item.size;
    let mut all: Vec<f32> = item.rotation.into();
    all.extend([x, y, z, seconds, width, height, depth, 0.0]);
    all.extend(bends::cells_of(corners, item));
    all.extend(bends::near_of(corners, item, eye));
    let [red, green, blue] = item.color;
    all.extend([red, green, blue, 0.0]);
    for (name, usual) in numbers {
        let own = coat.numbers.get(name).filter(|it| it.parts().len() == usual.parts().len());
        all.extend(own.unwrap_or(usual).parts());
        all.resize(all.len().next_multiple_of(4), 0.0);
    }
    if numbers.is_empty() {
        all.extend([0.0; 4]);
    }
    to_bytes(&all)
}
