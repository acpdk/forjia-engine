use std::cell::{Cell, OnceCell};
use std::collections::{BTreeMap, BTreeSet};
use std::hash::DefaultHasher;
use std::ops::Range;

use forja_assets::{Alpha, Field, Layer, Mesh, Model, Patch, Patches, Rig, in_parallel};
use forja_schema::{MaterialCorners, MaterialNumber, Shape};
use glam::{Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::broken::{Broken, Shards};
use crate::budget::MAX_PICTURE_TRIANGLES;
use crate::clusters::Clusters;
use crate::coat_images::CoatImages;
use crate::coats::Bends;
use crate::cull::{Choices, Cull, Cut, Seen};
use crate::detail::{Detail, Placed, Shows, UNSEEN};
use crate::device::Device;
use crate::frame::to_bytes;
use crate::groups::{Groups, Unseen};
use crate::lamp_shadows::{FACES, MAX_SHADOWS};
use crate::land::{self, Land, Lands, Nodes};
use crate::material::{Materials, SharedViews};
use crate::mistakes::wait_for;
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Eye, Places, Sight, mark_of, seen_ago};
use crate::small_world::{Placed as Copied, Pose, SHEET_TRIANGLES, SmallWorld, of_cloth, of_hair};
use crate::things::{FieldPlace, Fields, Thing};
use crate::view::{LatePipeline, Stage, Views, get_ready};
use crate::{
    Art, Frame, Item, MaterialArt, OnBone, PlacedLamp, PlacedModel, RenderError, coats, cull,
};

/// Triangles that take as long as to ask for one thing more. It is a guess: no card has measured it.
const TRIANGLES_OF_WORK: u64 = 1_000;
/// Most materials of the models in one picture, counting each entity.
pub(crate) const MAX_PICTURE_PARTS: u64 = 100_000;
/// Most bones of the models in one picture, counting each entity.
pub(crate) const MAX_PICTURE_BONES: u64 = 1_000_000;
const BYTES_PER_VERTEX: u64 = 40;
pub(crate) const BYTES_PER_PLACE: u64 = 68;
const BYTES_PER_HOLD: u64 = 16;
const BYTES_PER_BONE: usize = 48;
/// Numbers that a shift takes in `place.wgsl`.
const SHIFT_NUMBERS: usize = 5;

/// The metres that the camera goes before the light copy of the scene looks again for the copies of models
/// around it, how far these are, and how many there are at most.
const COPIES_STEP: f32 = 8.0;
const COPIES_REACH: f32 = 60.0;
const MOST_COPIES: usize = 4_096;

/// For what only its bones move.
const STILL: Item = Item {
    id: 0,
    shape: Shape::Box,
    position: [0.0; 3],
    rotation: [0.0, 0.0, 0.0, 1.0],
    size: [1.0; 3],
    color: [1.0; 3],
};

/// Draws models that were loaded before.
pub(crate) struct Models {
    /// How wrong they may be in the next picture, in pixels, so that they fit in it.
    mistake: Cell<f32>,
    materials: Materials,
    bones_layout: wgpu::BindGroupLayout,
    shifts_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    /// Nothing until the first model is loaded or something breaks: they take a while, and a game may
    /// have neither.
    /// The bindings of the bones with the numbers of a material of the game.
    coats_layout: wgpu::BindGroupLayout,
    layout_with_coats: wgpu::PipelineLayout,
    coats: BTreeMap<String, LoadedCoat>,
    pipelines: OnceCell<BTreeMap<(Stage, Look), LatePipeline>>,
    loaded: BTreeMap<String, Loaded>,
    shards: Shards<Loaded>,
    pub(crate) groups: Groups,
    lands: OnceCell<Lands>,
    /// From where the next picture is seen.
    pub(crate) eye: Cell<Eye>,
    /// How the shapes that break look.
    plain: OnceCell<wgpu::BindGroup>,
    /// What light needs to know of the models from afar, and the same in the graphics card.
    fields: Fields,
    field_buffer: OnceCell<wgpu::Buffer>,
    /// The light copy of the scene for what reflects, when some look has `mirrors`.
    small: SmallWorld,
    /// Where the camera was when the copies around it were looked for.
    copies_from: Cell<Vec3>,
}

/// A material of the game, as models use it.
struct LoadedCoat {
    pipelines: BTreeMap<(Stage, Look), LatePipeline>,
    numbers: BTreeMap<String, MaterialNumber>,
    has_holes: bool,
    images: CoatImages,
    corners: Option<MaterialCorners>,
    moves_with_time: bool,
    /// To draw the ground, when some of it has the material.
    on_lands: Option<land::Pipelines>,
    /// For when the graphics card chooses what to draw: its shader and, once it is used, the rest.
    shader_of_chosen: String,
    of_chosen: OnceCell<cull::Pipelines>,
}

/// The models of one kind and one material in a picture.
struct Group<'a> {
    loaded: &'a Loaded,
    /// Where they are in the buffer.
    places: Range<u32>,
    /// Largest mistake that is not seen in any of them, in metres of the model, if it is known, and
    /// how many times larger than the model they are at most.
    unseen: Option<(Unseen, f32)>,
    /// What is seen of the ground, for each place.
    nodes: Vec<Nodes>,
    coat: Option<PreparedCoat<'a>>,
}

/// Points of a shadow map that the shadow of what sways may be wrong.
const UNSEEN_IN_SWAY: f32 = 2.0;

#[derive(Clone)]
struct PreparedCoat<'a> {
    loaded: &'a LoadedCoat,
    /// The numbers of each model.
    numbers: wgpu::Buffer,
    /// The bones, with them.
    bones: wgpu::BindGroup,
    /// How much of what it bends is drawn.
    share: f32,
    /// Whether that goes on all the time.
    sways: bool,
}

/// What needs a pipeline of its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Look {
    is_see_through: bool,
    is_double_sided: bool,
    has_bones: bool,
}

impl Look {
    /// That of everything that broke.
    const OF_PIECES: Self = Self { is_see_through: false, is_double_sided: false, has_bones: true };
}

pub(crate) struct Loaded {
    bounds: [Vec3; 2],
    /// Middle and half the size of the box around what each bone moves, before it does.
    held: Vec<Option<[Vec3; 2]>>,
    /// How far each shape takes the corner that it moves most.
    reaches: Vec<f32>,
    triangles: u64,
    parts: Vec<Part>,
    rig: Option<Rig>,
    /// Nothing when light goes through it.
    field: Option<FieldPlace>,
    land: Option<Land>,
}

/// The triangles of one material.
struct Part {
    look: Look,
    material: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    /// The bones that each corner follows, in a model that has them.
    holds: Option<wgpu::Buffer>,
    /// What the shapes of the model do to its corners.
    shifts: wgpu::BindGroup,
    indices: wgpu::Buffer,
    detail: Detail,
    /// What the graphics card may choose from, in what has no bones and is not seen through.
    cut: Option<Cut>,
}

/// The models of one picture, ready to draw.
pub(crate) struct Prepared<'a> {
    places: wgpu::Buffer,
    bones: wgpu::BindGroup,
    solid: Vec<Group<'a>>,
    /// One by one from the farthest to the nearest, so that each shows what is behind.
    see_through: Vec<Group<'a>>,
    /// What `places` has.
    pub(crate) things: Places,
    /// What moves a point of each model to its place.
    matrices: Vec<Mat4>,
    /// Whether each model may not be as it is at rest.
    are_moving: Vec<bool>,
    pub(crate) moves: Option<Moves>,
    /// When the graphics card chooses what to draw.
    choices: Option<Choices<'a>>,
    /// How wrong they may be, in pixels.
    mistake: f32,
    /// The bones of each model that says which one it is.
    pub(crate) poses: Vec<(u64, Vec<u8>)>,
}

impl Models {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let materials = Materials::new(device);
        let list = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let of_coats = wgpu::BindGroupLayoutEntry {
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ..list(coats::BINDING_OF_MODELS)
        };
        let lists = [list(0), list(1)];
        let images = CoatImages::layout(coats::BINDING_OF_MODELS + 1);
        let with_coats: Vec<_> = lists.into_iter().chain([of_coats]).chain(images).collect();
        let [coats_layout, bones_layout, shifts_layout] =
            [("coats of models", &with_coats[..]), ("bones", &lists[..]), ("shifts", &lists[..1])]
                .map(|(label, entries)| {
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some(label),
                        entries,
                    })
                });
        let [layout, layout_with_coats] = [&bones_layout, &coats_layout].map(|bones| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("models"),
                bind_group_layouts: &[&views.layout, materials.layout(), bones, &shifts_layout]
                    .map(Some),
                immediate_size: 0,
            })
        });
        Self {
            mistake: Cell::new(UNSEEN),
            materials,
            bones_layout,
            shifts_layout,
            layout,
            coats_layout,
            layout_with_coats,
            coats: BTreeMap::new(),
            pipelines: OnceCell::new(),
            loaded: BTreeMap::new(),
            shards: Shards::default(),
            groups: Groups::default(),
            lands: OnceCell::new(),
            eye: Cell::default(),
            plain: OnceCell::new(),
            fields: Fields::default(),
            field_buffer: OnceCell::new(),
            small: SmallWorld::default(),
            copies_from: Cell::new(Vec3::INFINITY),
        }
    }

    /// What draws the loaded models in `stages`.
    pub(crate) fn late(&self, stages: &[Stage]) -> Vec<&LatePipeline> {
        let parts = self.loaded.values().flat_map(|it| &it.parts);
        let looks: BTreeSet<Look> = parts.map(|it| it.look).collect();
        let sets =
            self.pipelines.get().into_iter().chain(self.coats.values().map(|it| &it.pipelines));
        sets.flatten()
            .filter(|((stage, look), _)| stages.contains(stage) && looks.contains(look))
            .map(|(_, it)| it)
            .collect()
    }

    /// Some of the models of `art`, each with its material, that need everything that they all need.
    pub(crate) fn one_of_each(&self, art: &Art) -> Vec<(String, Option<String>)> {
        let plain = art.models.keys().map(|it| (it, None));
        let coated = art.coated_models.iter().map(|(model, it)| (model, Some(it)));
        let mut seen = BTreeSet::new();
        let is_new = |(model, coat): &(&String, Option<&String>)| {
            let Some(loaded) = self.loaded.get(*model) else { return false };
            let kind =
                |it: &Part| (it.look, it.cut.is_some(), loaded.land.is_some(), coat.cloned());
            let before = seen.len();
            seen.extend(loaded.parts.iter().map(kind));
            seen.len() > before || loaded.land.is_some()
        };
        let all = plain.chain(coated).filter(is_new);
        all.map(|(model, coat)| (model.clone(), coat.cloned())).collect()
    }

    /// Those of `looks` are ready at the end, and the others wait until they are used. With `bounces` the
    /// light bounces in every look of the game.
    fn prepare_pipelines(&self, device: &Device, looks: &BTreeSet<Look>, bounces: bool) {
        let source = concat!(
            include_str!("moved.wgsl"),
            include_str!("place.wgsl"),
            include_str!("sheen.wgsl"),
            include_str!("surface.wgsl"),
            include_str!("model.wgsl"),
            include_str!("plain.wgsl")
        );
        let pipelines = self.pipelines.get_or_init(|| {
            let shader = Stage::compile(device, "models", source);
            pipelines_of(device, &self.layout, &shader, |_, _| false)
        });
        let picture = if bounces { Stage::Around } else { Stage::Picture };
        let stages = [picture, Stage::Depth, Stage::Shadows, Stage::Moved];
        let wanted = stages.iter().flat_map(|stage| looks.iter().map(move |look| (*stage, *look)));
        get_ready(device, wanted.filter_map(|it| pipelines.get(&it)));
    }

    /// Prepares the materials of the game for the models that are already loaded.
    fn load_coats(&mut self, device: &Device, art: &Art, images: &BTreeMap<String, CoatImages>) {
        let bounces = art.looks.iter().any(|look| look.bounced_light);
        let load = |(name, material): (&String, &MaterialArt)| {
            let models = art.coated_models.iter().filter(|(_, it)| it == name);
            let parts = models.filter_map(|(model, _)| self.loaded.get(model));
            let looks: BTreeSet<Look> =
                parts.flat_map(|loaded| &loaded.parts).map(|part| part.look).collect();
            // A model that takes the material later waits for it then.
            let shader =
                Stage::compile_whole(device, "material of the game", material.shader_of_models());
            let pipelines =
                pipelines_of(device, &self.layout_with_coats, &shader, |stage, look| {
                    let is_common = matches!(stage, Stage::Picture | Stage::Depth | Stage::Shadows);
                    looks.contains(&look) && (is_common || (stage == Stage::Around && bounces))
                });
            let mut models = art.coated_models.iter().filter(|(_, it)| it == name);
            let is_on_land = models.any(|(model, _)| art.lands.contains_key(model));
            // Also for a ground that takes the material later.
            let on_lands =
                self.lands.get().map(|it| it.pipelines_with(device, material, is_on_land));
            let (numbers, has_holes) = (material.numbers.clone(), material.has_holes());
            let (images, corners) = (images.get(name)?.clone(), material.corners);
            let (shader_of_chosen, of_chosen) = (material.shader_of_chosen(), OnceCell::new());
            let loaded = LoadedCoat {
                pipelines,
                numbers,
                has_holes,
                images,
                corners,
                moves_with_time: material.moves_with_time(),
                on_lands,
                shader_of_chosen,
                of_chosen,
            };
            Some((name.clone(), loaded))
        };
        // A model already reads nearly all the textures that every graphics card allows.
        let materials = art.materials.iter().filter(|(_, it)| it.goes_on_models());
        self.coats = materials.filter_map(load).collect();
    }

    /// Uploads the images of the materials of the game, by the name of each material.
    pub(crate) fn load_coat_images(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        art: &Art,
    ) -> BTreeMap<String, CoatImages> {
        let load = |it| CoatImages::load(device, queue, &self.materials, it);
        art.materials.iter().map(|(name, it)| (name.clone(), load(it))).collect()
    }

    pub(crate) fn load(
        &mut self,
        device: &Device,
        queue: &wgpu::Queue,
        views: &Views,
        art: &Art,
        images: &BTreeMap<String, CoatImages>,
    ) -> Result<(), RenderError> {
        let mut shared = SharedViews::new();
        let mut fields = Fields::default();
        let mut shapes = art.shapes();
        let mut small = SmallWorld::default();
        let has_mirrors = art.looks.iter().any(|look| look.mirrors);
        let mut load = |(name, model): (&String, &Model),
                        (patches, field): (Vec<Patches>, Option<Field>)| {
            let mut materials = self.materials.upload(device, queue, model, &mut shared);
            let land = art.lands.get(name).and_then(|heights| {
                let new = || Lands::new(device, views, self.materials.layout());
                let [low, high] = model.bounds;
                let lands = self.lands.get_or_init(new);
                Some(lands.load(device, heights, high - low, materials.pop()?))
            });
            if has_mirrors {
                small.add(name, model, &patches, art.lands.get(name).map(|it| &**it));
            }
            let parts = model.meshes.iter().zip(patches).zip(materials);
            let bones = model.rig.as_ref().map(Rig::bones);
            let at_rest = model.rig.as_ref().map(|rig| rig.weights(&[], &BTreeMap::new()));
            let at_rest = at_rest.unwrap_or_default();
            let part = |((mesh, patches), material)| {
                let gpu = (&**device, queue, &self.shifts_layout);
                Part::new(gpu, (mesh, patches), material, (bones, &at_rest))
            };
            let parts = parts.map(part).collect();
            // Frees the copies of the textures that were made on the way to the graphics card.
            wait_for(device, None)?;
            Ok(Loaded {
                bounds: model.bounds,
                reaches: reaches(&model.meshes),
                held: held_by(model.rig.as_ref().map_or(0, Rig::size), &model.meshes),
                triangles: model.triangles() as u64,
                parts,
                rig: model.rig.clone(),
                field: field.and_then(|it| fields.add(&it)),
                land,
            })
        };
        let loaded = art
            .models
            .iter()
            .map(|(name, model)| Ok((name.clone(), load((name, model), shapes.take(name))?)));
        self.loaded = loaded.collect::<Result<_, RenderError>>()?;
        if !art.models.is_empty() || art.breaks {
            let parts = self.loaded.values().flat_map(|loaded| &loaded.parts);
            let looks = parts.map(|part| part.look).chain(art.breaks.then_some(Look::OF_PIECES));
            let bounces = !art.looks.is_empty() && art.looks.iter().all(|look| look.bounced_light);
            self.prepare_pipelines(device, &looks.collect(), bounces);
        }
        if has_mirrors {
            small.finish(device, queue);
        }
        self.small = small;
        self.load_coats(device, art, images);
        self.fields = fields;
        self.field_buffer = OnceCell::new();
        Ok(())
    }

    /// What broke in `frame`, with its triangles in the graphics card.
    pub(crate) fn broken_in(
        &self,
        device: &Device,
        queue: &wgpu::Queue,
        frame: &Frame,
    ) -> Vec<Broken<Loaded>> {
        if !frame.pieces.is_empty() {
            self.prepare_pipelines(device, &BTreeSet::new(), false);
        }
        self.shards.take(frame, |mesh| {
            let material = self.plain.get_or_init(|| self.materials.plain(device, queue));
            let indices = mesh.indices.clone();
            let whole = Patch { indices, made_by: None, replaced_by: None };
            let patches = Patches { patches: vec![whole], ..Patches::default() };
            let gpu = (&**device, queue, &self.shifts_layout);
            // Each piece has a bone, but only whoever draws them knows how many there are.
            let part = Part::new(gpu, (mesh, patches), material.clone(), (Some(0), &[]));
            Loaded {
                bounds: [Vec3::ZERO; 2],
                reaches: Vec::new(),
                held: Vec::new(),
                triangles: (mesh.indices.len() / 3) as u64,
                parts: vec![part],
                rig: None,
                field: None,
                land: None,
            }
        })
    }

    /// Keeps the triangles of what broke for the next picture.
    pub(crate) fn keep_broken(&self, broken: Vec<Broken<Loaded>>) {
        self.shards.keep(broken);
    }

    /// The models that stop light and send it back.
    pub(crate) fn things<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Thing> + 'a {
        frame.models.iter().filter_map(|placed| {
            let loaded = self.loaded.get(&placed.model)?;
            let place = place_of(placed, loaded);
            Some(Thing::of_model(place, placed.item.color, loaded.bounds, loaded.field?))
        })
    }

    /// The light copy of what `frame` has, with its `shapes`, for `mirrors.wgsl`. A picture that is alone
    /// needs all of it now.
    pub(crate) fn small_world(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        frame: &Frame,
        (shapes, is_alone): (impl Iterator<Item = Item>, bool),
    ) -> wgpu::BindGroup {
        let eye = Vec3::from(frame.camera.position);
        let far = |item: &Item| Vec3::from(item.position).distance(eye);
        let mut models: Vec<&PlacedModel> = frame.models.iter().collect();
        models.sort_by(|a, b| far(&a.item).total_cmp(&far(&b.item)));
        let models = models.into_iter().filter_map(|placed| {
            let loaded = self.loaded.get(&placed.model)?;
            let pose = loaded
                .rig
                .as_ref()
                .map(|rig| -> Pose<'_> { Box::new(move || rig.pose(&layers_of(placed, frame))) })
                .map(|pose| (placed.item.id, pose));
            Some(Copied::Model(&placed.model, place_of(placed, loaded), placed.item.color, pose))
        });
        // They are looked for again only when the camera went some metres away.
        let mut middle = self.copies_from.get();
        if middle.distance(eye) >= COPIES_STEP {
            middle = eye;
            self.copies_from.set(eye);
        }
        let groups = frame
            .groups
            .iter()
            .filter_map(|group| Some((group, self.groups.of(group, self.loaded(&group.model)?))));
        let groups: Vec<_> = groups.collect();
        let marks: Vec<u64> = groups.iter().map(|it| it.1.mark).collect();
        let mark = mark_of((marks, middle.to_array().map(f32::to_bits)));
        let copies = Box::new(move || {
            let copies = groups.iter().flat_map(|(group, ready)| {
                let color = group.model.item.color;
                let near = ready.near(middle, COPIES_REACH);
                near.into_iter().map(move |(seen, it)| (seen, (&group.model.model[..], it, color)))
            });
            let mut copies: Vec<_> = copies.collect();
            // The trees matter more than so many blades of grass.
            copies.sort_by(|a, b| b.0.total_cmp(&a.0));
            copies.into_iter().map(|it| it.1).take(MOST_COPIES).collect()
        });
        let count = frame.cloths.len().saturating_add(frame.hairs.len());
        let most = SHEET_TRIANGLES.checked_div(count).unwrap_or(0);
        let cloths = frame.cloths.iter().filter_map(|cloth| {
            let sheet = of_cloth(cloth, &self.carry(frame, cloth.on.as_ref()))?;
            Some((far(&cloth.item), Copied::Sheet(sheet)))
        });
        let hairs = frame.hairs.iter().filter_map(|hair| {
            let sheet = of_hair(hair, &self.carry(frame, hair.on.as_ref()), most)?;
            Some((far(&hair.item), Copied::Sheet(sheet)))
        });
        let mut sheets: Vec<_> = cloths.chain(hairs).collect();
        sheets.sort_by(|a, b| a.0.total_cmp(&b.0));
        let sheets = sheets.into_iter().map(|it| it.1);
        let things = shapes.map(Copied::Shape).chain(models).chain(sheets);
        let lamps = u32::try_from(frame.lamps.len().min(128)).unwrap_or(0);
        self.small.prepare((device, queue), things, (mark, copies), (lamps, is_alone))
    }

    /// The cells of all the models, for `things.wgsl`.
    pub(crate) fn fields(&self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.field_buffer.get_or_init(|| {
            let bytes = &self.fields.bytes;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fields"),
                // An empty buffer cannot be bound.
                contents: if bytes.is_empty() { &[0; 8] } else { bytes },
                usage: wgpu::BufferUsages::STORAGE,
            })
        })
    }

    /// Refuses a picture with too many triangles, materials or bones, and finds how much detail the
    /// next one has. The camera sees with `sight`.
    pub(crate) fn check_work(&self, frame: &Frame, sight: &Sight) -> Result<(), RenderError> {
        let (mut parts, mut bones) = (0_u64, frame.pieces.len() as u64);
        for loaded in frame.models.iter().filter_map(|it| self.loaded(it)) {
            parts = parts.saturating_add(loaded.parts.len() as u64);
            bones = bones.saturating_add(loaded.rig.as_ref().map_or(0, Rig::size) as u64);
        }
        // Each lamp with shadows draws again what is near it, for each of its sides.
        let lamps = frame.lamps.iter().filter(|it| it.lamp.shadows);
        let mut of_lamps: Vec<u64> = lamps.map(|it| self.parts_near(frame, it)).collect();
        of_lamps.sort_unstable_by(|a, b| b.cmp(a));
        for more in of_lamps.into_iter().take(MAX_SHADOWS) {
            parts = parts.saturating_add(more.saturating_mul(FACES as u64));
        }
        let is_too_much = parts > MAX_PICTURE_PARTS || bones > MAX_PICTURE_BONES;
        if is_too_much {
            return Err(RenderError::TooMuch);
        }
        let (away, pixels) = sight.scale();
        self.eye.set(Eye {
            position: frame.camera.position.into(),
            pixels,
            has_perspective: away.truncate() != Vec3::ZERO,
        });
        self.mistake.set(self.mistake_within(MAX_PICTURE_TRIANGLES, frame, sight)?);
        Ok(())
    }

    /// Materials of what a lamp reaches.
    fn parts_near(&self, frame: &Frame, PlacedLamp { lamp, item }: &PlacedLamp) -> u64 {
        let ball = Ball { middle: item.position.into(), radius: lamp.reach };
        let loaded = frame.models.iter().filter_map(|it| Some((it, self.loaded(it)?)));
        let near = loaded.filter(|(placed, loaded)| loaded.ball_at_rest(placed).touches(ball));
        near.map(|(_, loaded)| loaded.parts.len() as u64).fold(0, u64::saturating_add)
    }

    pub(crate) fn loaded(&self, placed: &PlacedModel) -> Option<&Loaded> {
        self.loaded.get(&placed.model)
    }

    /// The models that are not loaded.
    pub(crate) fn missing<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let missing = frame.models.iter().filter(|it| !self.loaded.contains_key(&it.model));
        missing.map(|it| it.item)
    }

    /// The box around each model and each square of a group. One that moves may leave its own, but hardly the ball with the
    /// diagonal of its shape at rest as radius, so its box is as large as that ball.
    pub(crate) fn boxes<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let groups = frame.groups.iter().filter_map(|group| {
            Some(self.groups.of(group, self.loaded(&group.model)?).boxes().collect::<Vec<_>>())
        });
        let models = frame.models.iter().map(|placed| {
            let loaded = self.loaded.get(&placed.model).filter(|it| it.moves(placed));
            let Some(loaded) = loaded else { return placed.item };
            let [low, high] = loaded.bounds;
            let side = 2.0 * low.distance(high) * loaded.scale_in(placed.item.size);
            Item { size: [side; 3], ..placed.item }
        });
        models.chain(groups.flatten())
    }

    pub(crate) fn prepare<'a>(
        &'a self,
        device: &Device,
        (frame, broken): (&Frame, &'a [Broken<Loaded>]),
        past: Option<&Past>,
        cull: Option<&Cull>,
    ) -> Prepared<'a> {
        let mistake = self.mistake.get();
        let mut by_model: BTreeMap<_, Vec<&PlacedModel>> = BTreeMap::new();
        for placed in &frame.models {
            let coat = placed.coat.as_ref().filter(|it| self.coats.contains_key(&it.name));
            let coat = coat.map(|it| it.name.as_str());
            by_model.entry((placed.model.as_str(), coat)).or_default().push(placed);
        }
        let seconds = coats::seconds_of(frame);
        let ago = coats::ago_of(past, seconds);
        let wind = coats::wind_of(frame, 0.0);
        let (mut things, mut steps) = (Places::default(), Steps::default());
        let mut poses = Vec::new();
        let (mut matrices, mut are_moving) = (Vec::new(), Vec::new());
        // An empty buffer cannot be bound, so there is always one bone.
        let mut bones = pose_bytes(&[Mat4::IDENTITY], &[]);
        let mut last_bones = bones.clone();
        let mut bone_count = 1_u32;
        let (mut solid, mut see_through) = (Vec::new(), Vec::new());
        let mut next = 0_u32;
        for ((name, coat), places) in by_model {
            let Some(loaded) = self.loaded.get(name) else { continue };
            let mut posed = loaded.posed(name, &places, frame).into_iter();
            let first = next;
            let loaded_coat = coat.and_then(|it| self.coats.get(it));
            let mut numbers = Vec::new();
            for placed in places {
                let mut bytes = place_bytes(placed, loaded);
                bytes.extend(bone_count.to_le_bytes());
                let mut ball = loaded.ball_at_rest(placed);
                let mut mark = mark_of(name);
                let mut bends = false;
                if let Some(Posed { bytes: pose_bytes, bounds, mark: of_bytes }) = posed.next() {
                    let count = u32::try_from(pose_bytes.len() / BYTES_PER_BONE);
                    bone_count = bone_count.saturating_add(count.unwrap_or(u32::MAX));
                    (ball, mark) = (loaded.ball_around(placed, bounds), of_bytes);
                    let id = placed.item.id;
                    let last = past.and_then(|past| past.pose(id, &pose_bytes));
                    let last = last.unwrap_or(&pose_bytes);
                    bends = last != pose_bytes;
                    last_bones.extend(last);
                    bones.extend(&pose_bytes);
                    if id != 0 {
                        poses.push((id, pose_bytes));
                    }
                }
                if let (Some(of_coat), Some(coat)) = (loaded_coat, &placed.coat) {
                    let corners = of_coat.corners.as_ref();
                    let numbers_of = (&of_coat.numbers, corners);
                    let own = coats::coat_bytes(
                        (coat, &placed.item),
                        numbers_of,
                        (seconds, coats::NO_EYE),
                    );
                    ball.radius += corners.map_or(0.0, |it| it.reach);
                    bends |= corners.is_some() && ago != 0.0;
                    if of_coat.has_holes || corners.is_some() {
                        mark = mark_of((mark, &own));
                    }
                    numbers.extend(own);
                }
                things.push(&bytes, ball, mark);
                things.set_work(loaded.work());
                steps.push(past, &placed.item, bends);
                matrices.push(place_of(placed, loaded));
                are_moving.push(loaded.moves(placed));
                let after = next.saturating_add(1);
                if loaded.parts.iter().any(|part| part.look.is_see_through) {
                    let group = (loaded, next..after, loaded_coat.map(|it| (it, solid.len())));
                    see_through.push((frame.distance(placed.item.position), group));
                }
                next = after;
            }
            let coat = loaded_coat.map(|it| {
                (
                    it,
                    coats::create_coats(device, (first, (ago, Bends::WHOLE), wind), &numbers),
                    (1.0, false),
                )
            });
            solid.push((loaded, first..next, None, coat));
        }
        for group in &frame.groups {
            let Some(loaded) = self.loaded(&group.model) else { continue };
            let ready = self.groups.of(group, loaded);
            let coat = group.model.coat.as_ref();
            let coat = coat.and_then(|it| Some((it, self.coats.get(&it.name)?)));
            let reach = coat.map_or(0.0, |(_, it)| reach_of(it));
            let coat_mark = coat.map_or(0, |(it, of)| mark_of(format!("{it:?}{:?}", of.numbers)));
            for seen in ready.seen_from(self.eye.get()) {
                let first = next;
                let mut numbers = Vec::new();
                // What nobody sees move does not count as something that moves.
                let pixels = reach * seen.nearest;
                let bends = Bends::seen_as(pixels, (reach * seen.pixels / seen.scale, seen.radius));
                let share = bends.share;
                let sways = share > 0.0 && coat.is_some_and(|(_, it)| it.moves_with_time);
                let ago = if sways { seen_ago(ago, share * pixels) } else { 0.0 };
                for (range, (rows, copies, places)) in
                    seen.copies.iter().filter_map(|it| Some((it, ready.part(it)?)))
                {
                    things.extend(rows, copies, (loaded.work(), reach * share));
                    steps.push_all(copies.len(), ago != 0.0);
                    matrices.extend(places);
                    are_moving.resize(matrices.len(), false);
                    next = next.saturating_add(copies.len() as u32);
                    if let Some((coat, of_coat)) = coat {
                        let numbers_of = (&of_coat.numbers, of_coat.corners.as_ref());
                        let when = (0.0, coats::NO_EYE);
                        let own = |it: &Item| coats::coat_bytes((coat, it), numbers_of, when);
                        ready.add_coats(range, coat_mark, own, &mut numbers);
                    }
                }
                if sways {
                    things.sway(
                        first as usize,
                        reach * share,
                        (seconds / frame.quality.spread.max(1) as f32, ago),
                    );
                }
                let wind = coats::wind_of(frame, seconds);
                let coat = coat.map(|(_, it)| {
                    let numbers =
                        coats::create_coats(device, (first, (ago, bends), wind), &numbers);
                    (it, numbers, (share, sways))
                });
                // The same scale for all, so that shadows do not change when the camera goes to others.
                let unseen = (seen.unseen(loaded, mistake), ready.scale());
                solid.push((loaded, first..next, Some(unseen), coat));
            }
        }
        for Broken { id, color, pose, ball, shard } in broken {
            let mut bytes = row_bytes(Mat4::IDENTITY, *color);
            bytes.extend(bone_count.to_le_bytes());
            bone_count = bone_count.saturating_add(u32::try_from(pose.len()).unwrap_or(u32::MAX));
            let pose = pose_bytes(pose, &[]);
            let last = past.and_then(|past| past.pose(*id, &pose)).unwrap_or(&pose);
            let bends = last != pose;
            last_bones.extend(last);
            bones.extend(&pose);
            things.push(&bytes, *ball, mark_of((id, &pose)));
            things.set_work(shard.loaded.work());
            steps.push(None, &STILL, bends);
            matrices.push(Mat4::IDENTITY);
            are_moving.push(true);
            poses.push((*id, pose));
            let after = next.saturating_add(1);
            solid.push((&shard.loaded, next..after, None, None));
            next = after;
        }
        see_through.sort_by(|a, b| b.0.total_cmp(&a.0));
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("places of the models"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE,
        });
        let [bones, last_bones] = [bones, last_bones].map(|contents| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("bones"),
                contents: &contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        });
        let both = [&bones, &last_bones].map(|it| it.as_entire_binding());
        let solid = solid.into_iter().map(|(model, places, unseen, coat)| {
            let coat = coat.map(|(loaded, numbers, (share, sways))| {
                let of_land = model.land.as_ref().zip(self.lands.get());
                let bones = if let Some((land, lands)) = of_land {
                    lands.bind_coat(device, land, (&numbers, &loaded.images))
                } else {
                    let resources = both.iter().cloned().chain([numbers.as_entire_binding()]);
                    let resources = resources.chain(loaded.images.resources());
                    coats::bind(device, &self.coats_layout, resources)
                };
                PreparedCoat { loaded, numbers, bones, share, sways }
            });
            let rows = |place: u32| {
                let (all, _) = things.bytes.as_chunks::<{ BYTES_PER_PLACE as usize }>();
                all.get(place as usize).map(|it| &it[..]).unwrap_or_default()
            };
            let nodes = model.land.iter().flat_map(|land| {
                let place = |it: u32| Some((it, *matrices.get(it as usize)?, rows(it)));
                let places = places.clone().filter_map(place);
                places.map(|place| land.nodes(device, self.eye.get(), place))
            });
            let nodes = nodes.collect();
            Group { loaded: model, places, unseen, nodes, coat }
        });
        let solid: Vec<_> = solid.collect();
        let moves = steps.finish(device);
        let choices = cull.and_then(|cull| {
            let groups =
                solid.iter().filter(|it| it.loaded.parts.iter().any(|it| it.cut.is_some()));
            let groups = groups.map(|it| cull::Group {
                meshes: it.loaded.meshes_in(&it.places, it.unseen.map(|(it, _)| it.mistake)),
                coated: it.coat.as_ref().map(|coat| coat.for_choice(device, cull)),
            });
            cull.prepare(device, (groups, mistake), (&places, moves.as_ref().map(|it| &it.buffer)))
        });
        let see_through = see_through.into_iter().map(|(_, (loaded, places, coat))| {
            let coat = coat.and_then(|(_, group)| solid.get(group)?.coat.clone());
            Group { loaded, places, unseen: None, nodes: Vec::new(), coat }
        });
        let see_through = see_through.collect();
        Prepared {
            places,
            bones: coats::bind(device, &self.bones_layout, both.into_iter()),
            solid,
            see_through,
            things,
            matrices,
            are_moving,
            moves,
            choices,
            mistake,
            poses,
        }
    }

    /// What a bone does to what it carries, from where that is with the model at rest. Nothing
    /// without a bone.
    pub(crate) fn carry(&self, frame: &Frame, on: Option<&OnBone>) -> Mat4 {
        on.and_then(|on| self.step_of(frame, on)).unwrap_or(Mat4::IDENTITY)
    }

    fn step_of(&self, frame: &Frame, on: &OnBone) -> Option<Mat4> {
        let placed = frame.models.iter().find(|it| it.item.id == on.model)?;
        let loaded = self.loaded.get(&placed.model)?;
        let step = loaded.rig.as_ref()?.carry(&on.bone, &layers_of(placed, frame))?;
        let place = place_of(placed, loaded);
        Some(place.mul_mat4(&step).mul_mat4(&place.inverse()))
    }

    pub(crate) fn materials(&self) -> &wgpu::BindGroupLayout {
        self.materials.layout()
    }

    /// The first group of bindings is already there. Only what is in `sight`, and nothing that the
    /// graphics card chooses. See-through parts go apart, because what is behind them has to be there;
    /// they cast no shadow.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
        sight: &Sight,
        is_see_through: bool,
    ) {
        let moves = prepared.moves.as_ref().filter(|_| stage == Stage::Moved);
        if prepared.solid.is_empty() || (stage == Stage::Moved && moves.is_none()) {
            return;
        }
        pass.set_vertex_buffer(1, prepared.places.slice(..));
        if let Some(moves) = moves {
            pass.set_vertex_buffer(3, moves.buffer.slice(..));
        }
        let is_chosen = |part: &Part| {
            part.cut.is_some() && prepared.choices.is_some() && Cull::STAGES.contains(&stage)
        };
        let shown = if stage == Stage::Shadows { Shows::Shape } else { Shows::All };
        let list = if is_see_through { &prepared.see_through } else { &prepared.solid };
        for Group { loaded, places, nodes, unseen, coat } in list {
            if let Some((land, lands)) = loaded.land.as_ref().zip(self.lands.get()) {
                let coat = coat.as_ref();
                let coat = coat.and_then(|it| Some((it.loaded.on_lands.as_ref()?, &it.bones)));
                nodes.iter().for_each(|it| lands.draw(pass, stage, (land, it, coat), sight));
                pass.set_vertex_buffer(1, prepared.places.slice(..));
                continue;
            }
            if loaded.parts.iter().all(&is_chosen) {
                continue;
            }
            let mut seen = prepared.things.seen(places.clone(), sight);
            if let Some(moves) = moves {
                seen = moves.among(seen);
                seen = prepared.things.gone_on(seen, sight);
            }
            if seen.is_empty() {
                continue;
            }
            // The copies of a group are so many that each distance has one detail.
            let sways = coat.as_ref().is_some_and(|it| it.sways);
            let of_all = unseen.map(|(unseen, scale)| {
                move |is_thin| {
                    let unseen = unseen.of_part(is_thin);
                    let (_, pixels) = sight.scale();
                    let point = 1.0 / (pixels * scale);
                    match (stage == Stage::Shadows, sight.is_flat()) {
                        // The map alone says it, because this shadow is always being drawn, and is seen to
                        // change if the camera says it too.
                        (true, true) if sways => UNSEEN_IN_SWAY * point,
                        // Half a point of the map, when the map has less detail than the picture.
                        (true, true) => unseen.max(UNSEEN * point),
                        _ => unseen,
                    }
                }
            });
            let (seen, together): (Vec<_>, _) = match of_all {
                Some(_) => (Vec::new(), seen),
                None => {
                    let each = seen.into_iter().flatten().filter_map(|it| prepared.whole(it));
                    (each.collect(), Vec::new())
                }
            };
            let (pipelines, bones) = match coat {
                Some(coat) => (Some(&coat.loaded.pipelines), &coat.bones),
                None => (self.pipelines.get(), &prepared.bones),
            };
            pass.set_bind_group(2, bones, &[]);
            let parts = loaded.parts.iter().filter(|part| !is_chosen(part));
            for part in parts.filter(|part| part.look.is_see_through == is_see_through) {
                let pipeline = pipelines.and_then(|it| it.get(&(stage, part.look)));
                let Some(pipeline) = pipeline else { continue };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, &part.material, &[]);
                pass.set_bind_group(3, &part.shifts, &[]);
                pass.set_vertex_buffer(0, part.vertices.slice(..));
                if let Some(holds) = &part.holds {
                    pass.set_vertex_buffer(2, holds.slice(..));
                }
                pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
                if let Some(mistake) = of_all.map(|it| it(part.look.is_double_sided)) {
                    for indices in part.detail.choose_all(mistake, shown) {
                        for places in &together {
                            pass.draw_indexed(indices.clone(), 0, places.clone());
                        }
                    }
                }
                for (indices, places) in part.detail.choose(&seen, sight, (prepared.mistake, shown))
                {
                    for indices in indices {
                        pass.draw_indexed(indices, 0, places.clone());
                    }
                }
            }
        }
    }
}

/// Metres that it may take a corner from its place.
fn reach_of(coat: &LoadedCoat) -> f32 {
    coat.corners.as_ref().map_or(0.0, |it| it.reach)
}

impl<'a> PreparedCoat<'a> {
    fn for_choice(&self, device: &Device, cull: &Cull) -> cull::Coated<'a> {
        let LoadedCoat { images, shader_of_chosen, of_chosen, .. } = self.loaded;
        cull::Coated {
            pipelines: of_chosen.get_or_init(|| cull.pipelines_of_coat(device, shader_of_chosen)),
            numbers: self.numbers.clone(),
            images,
            reach: reach_of(self.loaded) * self.share,
        }
    }
}

impl Prepared<'_> {
    /// What the graphics card may choose from in `sight`, when it does.
    pub(crate) fn choices(&self, sight: &Sight) -> Option<Seen<'_>> {
        let are_seen = |places| !self.things.seen(places, sight).is_empty();
        self.choices.as_ref().map(|choices| choices.seen(are_seen))
    }

    fn whole(&self, place: u32) -> Option<Placed> {
        let matrix = *self.matrices.get(place as usize)?;
        let moves = *self.are_moving.get(place as usize)?;
        Some(Placed { place, matrix, ball: self.things.ball(place)?, moves })
    }

    /// Adds to `hasher` every model in sight.
    pub(crate) fn mark(&self, sight: &Sight, hasher: &mut DefaultHasher) {
        self.things.mark(sight, hasher);
    }
}

impl Loaded {
    /// How much work it is to draw it, where a box is 1.
    fn work(&self) -> u32 {
        u32::try_from(self.triangles / TRIANGLES_OF_WORK).unwrap_or(u32::MAX).saturating_add(1)
    }

    /// The same in the shadows of what `sight` sees, counting only the parts of it that are there.
    pub(crate) fn triangles_of_shadow(&self, placed: &Placed, sight: &Sight, mistake: f32) -> u64 {
        let of_parts =
            self.parts.iter().map(|it| it.detail.triangles_of_shadow(placed, sight, mistake));
        of_parts.fold(0, u64::saturating_add)
    }

    /// Its triangles when each may be that wrong, or a few more.
    pub(crate) fn triangles_with(&self, unseen: Unseen) -> u64 {
        let of_part = |it: &Part| it.detail.triangles_with(unseen.of_part(it.look.is_double_sided));
        self.parts.iter().map(of_part).fold(0, u64::saturating_add)
    }

    /// Whether its bones or its shapes may take it from where it is at rest.
    fn moves(&self, placed: &PlacedModel) -> bool {
        let changes = placed.animation.is_some() || !placed.expression.is_empty();
        self.rig.as_ref().is_some_and(|rig| rig.has_bones() || changes)
    }

    /// The meshes that the graphics card may choose from.
    fn meshes_in(
        &self,
        places: &Range<u32>,
        unseen: Option<f32>,
    ) -> impl Iterator<Item = cull::Mesh<'_>> {
        self.parts.iter().filter_map(move |part| {
            let cut = part.cut.as_ref()?;
            Some(cull::Mesh {
                count: unseen.map_or(cut.count(), |it| cut.count_with(it)),
                cut,
                vertices: &part.vertices,
                indices: &part.indices,
                material: &part.material,
                is_double_sided: part.look.is_double_sided,
                places: places.clone(),
            })
        })
    }

    /// The ball around the model. One that moves may leave its shape at rest, but hardly the ball
    /// with its whole diagonal as radius.
    /// Where all of it is, before anything moves its parts.
    pub(crate) fn placed(&self, placed: &PlacedModel) -> Placed {
        let (matrix, moves) = (place_of(placed, self), self.moves(placed));
        Placed { place: 0, matrix, ball: self.ball_at_rest(placed), moves }
    }

    pub(crate) fn ball_at_rest(&self, placed: &PlacedModel) -> Ball {
        let [low, high] = self.bounds;
        let across = low.distance(high) * self.scale_in(placed.item.size);
        let radius = if self.moves(placed) { across } else { across / 2.0 };
        Ball { middle: placed.item.position.into(), radius }
    }

    /// How each of `places` is posed, in their order. Nothing for a model without bones or shapes.
    fn posed(&self, name: &str, places: &[&PlacedModel], frame: &Frame) -> Vec<Posed> {
        let Some(rig) = &self.rig else { return Vec::new() };
        let (reaches, held) = (&self.reaches, &self.held);
        let posed = |placed: &&PlacedModel| {
            let (pose, weights) = pose_of(rig, placed, frame);
            let bytes = pose_bytes(&pose, &weights);
            let mark = mark_of((name, &bytes));
            Posed { bounds: bounds_of_pose((reaches, held), &pose, &weights), bytes, mark }
        };
        if places.len() <= POSED_TOGETHER {
            return places.iter().map(posed).collect();
        }
        let groups: Vec<_> = places.chunks(POSED_TOGETHER).collect();
        let found = in_parallel(&groups, |group| group.iter().map(posed).collect::<Vec<_>>());
        found.into_iter().flatten().collect()
    }

    /// The one around `placed`, whose pose has these bounds.
    fn ball_around(&self, placed: &PlacedModel, [low, high]: [Vec3; 2]) -> Ball {
        let radius = low.distance(high) / 2.0 * self.scale_in(placed.item.size);
        Ball { middle: place_of(placed, self).transform_point3(low.midpoint(high)), radius }
    }

    /// What the model is multiplied by to fit in `room`.
    pub(crate) fn scale_in(&self, room: [f32; 3]) -> f32 {
        let [low, high] = self.bounds;
        let (room, extent) = (Vec3::from(room), high - low);
        if self.rig.as_ref().is_some_and(Rig::has_bones) && extent.y > 0.0 {
            // The width of what moves changes with its pose, and arms held out would make it tiny.
            return room.y / extent.y;
        }
        // A flat model has no thickness to fit.
        let fits = room.to_array().into_iter().zip(extent.to_array());
        let fits = fits.filter(|(_, extent)| *extent > 0.0).map(|(room, extent)| room / extent);
        fits.fold(f32::INFINITY, f32::min)
    }
}

impl Part {
    fn new(
        (device, queue, layout): (&wgpu::Device, &wgpu::Queue, &wgpu::BindGroupLayout),
        (mesh, patches): (&Mesh, Patches),
        material: wgpu::BindGroup,
        (bones, at_rest): (Option<usize>, &[f32]),
    ) -> Self {
        // Its parts are looked for where its shapes at rest have them.
        let added = &patches.added[..];
        let corners = mesh.vertices.iter().chain(added);
        let shaped = if !mesh.shifts.is_empty() {
            Some(mesh.shaped(at_rest))
        } else {
            (!added.is_empty()).then(|| corners.clone().copied().collect())
        };
        let shaped = shaped.map(|vertices| Mesh { vertices, ..Mesh::default() });
        let is_see_through = mesh.material.alpha == Alpha::Blend;
        let is_still = bones.is_none() && mesh.shifts.is_empty();
        let mut clusters = (is_still && !is_see_through).then(Clusters::default);
        let of_parts = shaped.as_ref().unwrap_or(mesh);
        let mut vertices = Vec::new();
        for vertex in corners.clone() {
            let numbers = vertex.position.to_array().into_iter().chain(vertex.normal.to_array());
            vertices.extend(numbers.chain(vertex.uv).flat_map(f32::to_le_bytes));
            vertices.extend(vertex.color.iter().flat_map(|channel| channel.to_le_bytes()));
        }
        let buffer = |contents: &[u8], usage| {
            // `create_buffer_init` stops the program when there is no memory left.
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("model"),
                size: contents.len() as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, contents);
            buffer
        };
        let holds = corners.flat_map(|it| it.bones.into_iter().chain(it.weights));
        let holds = bones.map(|_| holds.flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
        let (detail, indices) = Detail::new(of_parts, patches, clusters.as_mut());
        clusters.iter_mut().for_each(Clusters::sort);
        let look = Look {
            is_see_through,
            is_double_sided: mesh.material.double_sided,
            has_bones: bones.is_some(),
        };
        let shifts =
            buffer(&shift_bytes(mesh, bones.unwrap_or_default()), wgpu::BufferUsages::STORAGE);
        let shifts = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shifts"),
            layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: shifts.as_entire_binding() }],
        });
        // Shaders read no more than this of a buffer, but it can still be drawn the other way.
        let most = device.limits().max_storage_buffer_binding_size;
        let fits = |bytes: &[u8]| bytes.len() as u64 <= most;
        let clusters = clusters.filter(|it| fits(&vertices) && fits(&indices) && fits(&it.bytes));
        let storage = wgpu::BufferUsages::STORAGE;
        Self {
            shifts,
            look,
            material,
            vertices: buffer(&vertices, wgpu::BufferUsages::VERTEX | storage),
            holds: holds.map(|holds| buffer(&holds, wgpu::BufferUsages::VERTEX)),
            indices: buffer(&indices, wgpu::BufferUsages::INDEX | storage),
            detail,
            cut: clusters.map(|it| Cut::new(&it, buffer(&it.bytes, storage))),
        }
    }
}

/// The three rows that move a point of the model to its place, and the colour that multiplies it.
pub(crate) fn place_bytes(placed: &PlacedModel, loaded: &Loaded) -> Vec<u8> {
    row_bytes(place_of(placed, loaded), placed.item.color)
}

fn row_bytes(place: Mat4, [r, g, b]: [f32; 3]) -> Vec<u8> {
    let rows = [place.row(0), place.row(1), place.row(2)].map(|row| row.to_array());
    to_bytes(&[rows.as_flattened(), &[r, g, b, 1.0]].concat())
}

/// A model in the pose of one picture.
struct Posed {
    /// Its bones and the weights of its shapes as the shader reads them.
    bytes: Vec<u8>,
    /// The lowest and highest corner of the box around it, as in its file.
    bounds: [Vec3; 2],
    /// Changes with its pose.
    mark: u64,
}

/// The box around everything that the bones of a pose move, as far as its shapes reach. A corner that follows
/// several bones is between the places where each one alone would put it.
fn bounds_of_pose(
    (reaches, held): (&[f32], &[Option<[Vec3; 2]>]),
    pose: &[Mat4],
    weights: &[f32],
) -> [Vec3; 2] {
    let reach: f32 = reaches.iter().zip(weights).map(|(reach, weight)| reach * weight.abs()).sum();
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for (bone, held) in pose.iter().zip(held) {
        let Some([middle, half]) = held else { continue };
        let middle = bone.transform_point3(*middle);
        let half = [0, 1, 2].map(|row| bone.row(row).truncate().abs().dot(*half + reach));
        (low, high) = (low.min(middle - Vec3::from(half)), high.max(middle + Vec3::from(half)));
    }
    [low, high]
}

/// Models that one thread poses at a time. To share out fewer takes longer than to pose them.
const POSED_TOGETHER: usize = 24;

/// Moves a point of the model to its place.
pub(crate) fn place_of(placed: &PlacedModel, loaded: &Loaded) -> Mat4 {
    let [low, high] = loaded.bounds;
    let scale = Vec3::splat(loaded.scale_in(placed.item.size));
    let turn = Quat::from_array(placed.item.rotation);
    let place = Mat4::from_scale_rotation_translation(scale, turn, placed.item.position.into());
    place.mul_mat4(&Mat4::from_translation(-low.midpoint(high)))
}

/// What each of the `count` bones of a model holds, as [`Loaded::held`].
fn held_by(count: usize, meshes: &[Mesh]) -> Vec<Option<[Vec3; 2]>> {
    let mut boxes = vec![[Vec3::INFINITY, Vec3::NEG_INFINITY]; count];
    for vertex in meshes.iter().flat_map(|mesh| &mesh.vertices) {
        for (bone, _) in vertex.bones.iter().zip(vertex.weights).filter(|(_, weight)| *weight > 0) {
            if let Some([low, high]) = boxes.get_mut(usize::from(*bone)) {
                (*low, *high) = (low.min(vertex.position), high.max(vertex.position));
            }
        }
    }
    let held = |[low, high]: [Vec3; 2]| {
        low.cmple(high).all().then_some([low.midpoint(high), (high - low) / 2.0])
    };
    boxes.into_iter().map(held).collect()
}

/// How far each shape takes the corner that it moves most, by the order of the shapes.
fn reaches(meshes: &[Mesh]) -> Vec<f32> {
    let mut reaches: Vec<f32> = Vec::new();
    for shift in meshes.iter().flat_map(|mesh| &mesh.shifts) {
        let shape = usize::from(shift.shape);
        if shape >= reaches.len() {
            reaches.resize(shape.saturating_add(1), 0.0);
        }
        if let Some(reach) = reaches.get_mut(shape) {
            *reach = reach.max(shift.position.length());
        }
    }
    reaches
}

/// What the shapes do to the corners of `mesh`, as `place.wgsl` reads it.
fn shift_bytes(mesh: &Mesh, bones: usize) -> Vec<u8> {
    if mesh.shifts.is_empty() {
        return 0_u32.to_le_bytes().to_vec();
    }
    let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    // One start for each corner and the end of the last one, after the number of bones.
    let mut at = mesh.vertices.len().saturating_add(2);
    let mut numbers = vec![number(bones), number(at)];
    let mut shifts = mesh.shifts.iter().peekable();
    let mut list = Vec::with_capacity(mesh.shifts.len().saturating_mul(SHIFT_NUMBERS));
    for (corner, _) in (0_u32..).zip(&mesh.vertices) {
        while let Some(shift) = shifts.next_if(|shift| shift.corner == corner) {
            list.extend(shift.position.to_array().map(f32::to_bits));
            // The change of a normal is not longer than 2.
            let [x, y, z] = (shift.normal / 2.0).to_array().map(|it| {
                let [low, high] = ((it * f32::from(i16::MAX)).round() as i16).to_le_bytes();
                [low, high]
            });
            let shape = shift.shape.to_le_bytes();
            list.extend([[x, y], [z, shape]].map(|it| u32::from_le_bytes(join(it))));
            at = at.saturating_add(SHIFT_NUMBERS);
        }
        numbers.push(number(at));
    }
    numbers.iter().chain(&list).flat_map(|number| number.to_le_bytes()).collect()
}

fn join([[a, b], [c, d]]: [[u8; 2]; 2]) -> [u8; 4] {
    [a, b, c, d]
}

/// The matrices of a model at the moment of `frame`, and how much of each shape is seen.
fn pose_of(rig: &Rig, placed: &PlacedModel, frame: &Frame) -> (Vec<Mat4>, Vec<f32>) {
    let layers = layers_of(placed, frame);
    (rig.pose(&layers), rig.weights(&layers, &placed.expression))
}

/// The animations of a model at the moment of `frame`.
fn layers_of<'a>(placed: &'a PlacedModel, frame: &Frame) -> Vec<Layer<'a>> {
    let moments = placed.animation.as_ref().map(|it| it.moments(frame.tick)).unwrap_or_default();
    let layers = moments.iter().map(|moment| Layer {
        animation: moment.name,
        seconds: moment.ticks * f64::from(frame.tick_seconds),
        repeats: !moment.once,
        weight: moment.weight,
    });
    layers.collect()
}

/// The three rows of each bone and then the weights of the shapes, in as many rows as they need.
fn pose_bytes(bones: &[Mat4], weights: &[f32]) -> Vec<u8> {
    let rows = bones.iter().flat_map(|bone| [bone.row(0), bone.row(1), bone.row(2)]);
    let mut numbers = rows.map(|row| row.to_array()).collect::<Vec<_>>().as_flattened().to_vec();
    numbers.extend(weights);
    let mut bytes = to_bytes(&numbers);
    bytes.resize(bytes.len().next_multiple_of(BYTES_PER_BONE), 0);
    bytes
}

/// Those of `shader` for every stage and look. Those that are not `common` wait until they are used.
fn pipelines_of(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    is_common: impl Fn(Stage, Look) -> bool,
) -> BTreeMap<(Stage, Look), LatePipeline> {
    let mut pipelines = BTreeMap::new();
    for stage in Stage::ALL {
        for number in 0..8 {
            let is_set = |bit| number & bit != 0;
            let (is_see_through, is_double_sided) = (is_set(1), is_set(2));
            let look = Look { is_see_through, is_double_sided, has_bones: is_set(4) };
            let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
            let pipeline = LatePipeline::new(Box::new(move || {
                create_pipeline(&device, &layout, &shader, (stage, look))
            }));
            pipelines.insert((stage, look), pipeline);
        }
    }
    let common = pipelines.iter().filter(|((stage, look), _)| is_common(*stage, *look));
    get_ready(device, common.map(|(_, it)| it));
    pipelines
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    (stage, look): (Stage, Look),
) -> wgpu::RenderPipeline {
    let vertex =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm16x4];
    let place = wgpu::vertex_attr_array![
        4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Uint32];
    let hold = wgpu::vertex_attr_array![9 => Uint16x4, 10 => Unorm16x4];
    let buffer = |array_stride, step_mode, attributes| {
        Some(wgpu::VertexBufferLayout { array_stride, step_mode, attributes })
    };
    let mut constants = stage.options().constants.to_vec();
    if look.is_see_through {
        constants.push(("IS_WAITING", 0.0));
    }
    let targets = stage.targets(look.is_see_through.then_some(wgpu::BlendState::ALPHA_BLENDING));
    let mut buffers = vec![
        buffer(BYTES_PER_VERTEX, wgpu::VertexStepMode::Vertex, &vertex[..]),
        buffer(BYTES_PER_PLACE, wgpu::VertexStepMode::Instance, &place),
    ];
    if look.has_bones {
        buffers.push(buffer(BYTES_PER_HOLD, wgpu::VertexStepMode::Vertex, &hold));
    }
    if stage == Stage::Moved {
        buffers.resize(3, None);
        buffers.push(Some(Moves::LAYOUT));
    }
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("models"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(match (look.has_bones, stage) {
                (true, Stage::Moved) => "vertex_with_bones_moved",
                (true, _) => "vertex_with_bones",
                (false, _) => stage.vertex_entry_point(),
            }),
            compilation_options: stage.options(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: (!look.is_double_sided).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: stage.depth(!look.is_see_through),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
