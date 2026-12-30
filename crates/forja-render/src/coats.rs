use std::collections::BTreeMap;

use forja_assets::Texture;
use forja_schema::{Coat, MaterialCorners, MaterialNumber, Shape};
use wgpu::util::DeviceExt;

use crate::coat_images::CoatImages;
use crate::frame::to_bytes;
use crate::items::{self, create_pipeline};
use crate::models::MAX_PICTURE_TRIANGLES;
use crate::past::Past;
use crate::sight::{Places, Sight, mark_of};
use crate::view::{LatePipeline, Stage, Views};
use crate::{Art, Frame, Item, RenderError, bends};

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
    include_str!("surface.wgsl"),
    include_str!("at.wgsl"),
    include_str!("coat.wgsl")
);
/// The same for models.
const BEFORE_OF_MODELS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("noise.wgsl"),
    include_str!("place.wgsl"),
    include_str!("surface.wgsl"),
    include_str!("model.wgsl"),
    include_str!("at.wgsl"),
    include_str!("coat_model.wgsl")
);
/// How a function that says how a surface takes light begins.
const LIGHT: &str = "fn light(";
/// In place of `share.wgsl` for a material that has it.
const OWN_SHARE: &str = "const LIGHTS_BEHIND = true;\n\
    fn lit_share(facing: f32, clear: f32) -> vec3f {\n    \
        return max(light(lit_place, facing, clear), vec3f(0));\n}\n";
/// Where a material finds its numbers in the third group of bindings of a model, after the bones.
pub(crate) const BINDING_OF_MODELS: u32 = 2;

/// Draws the shapes that have a material of the game.
pub(crate) struct Coats {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    loaded: BTreeMap<String, Loaded>,
}

struct Loaded {
    pipelines: BTreeMap<Stage, LatePipeline>,
    numbers: BTreeMap<String, MaterialNumber>,
    /// Whether its shadow may change without the thing.
    has_holes: bool,
    images: CoatImages,
    corners: Option<MaterialCorners>,
}

/// The things of one material in a picture.
struct Group<'a> {
    loaded: &'a Loaded,
    items: items::Prepared,
    coats: wgpu::BindGroup,
}

/// All of them.
pub(crate) struct Prepared<'a>(Vec<Group<'a>>);

impl MaterialArt {
    /// What the graphics card runs for shapes.
    fn shader(&self) -> String {
        self.after(BEFORE, (1, 0))
    }

    /// The same for models.
    pub(crate) fn shader_of_models(&self) -> String {
        self.after(BEFORE_OF_MODELS, (2, BINDING_OF_MODELS))
    }

    /// Whether its shadow may change without the thing.
    pub(crate) fn has_holes(&self) -> bool {
        ["opacity", "cutoff"].iter().any(|it| self.source.contains(it))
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
        if self.has_light() { Stage::source_with(OWN_SHARE, &own) } else { Stage::source(&own) }
    }

    /// Whether the file says how the surface takes light.
    fn has_light(&self) -> bool {
        self.source.lines().any(|line| line.trim_start().starts_with(LIGHT))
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
        self.check_in(&self.shader())?;
        self.check_in(&self.shader_of_models())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn check_in(&self, whole: &str) -> Result<(), MaterialMistake> {
        use wgpu::naga::front::wgsl;
        use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};

        let before = whole.len().saturating_sub(self.source.len());
        let first = whole.get(..before).unwrap_or_default().matches('\n').count();
        let mistake = |at: Option<wgpu::naga::SourceLocation>, message: String| {
            let line = at.and_then(|at| at.line_number.checked_sub(u32::try_from(first).ok()?));
            MaterialMistake { line: line.filter(|line| *line > 0), message }
        };
        let module = wgsl::parse_str(whole)
            .map_err(|error| mistake(error.location(whole), error.message().to_string()))?;
        let is_light = |it: &wgpu::naga::Function| it.name.as_deref() == Some("light");
        if !self.has_light() && module.functions.iter().any(|(_, it)| is_light(it)) {
            let message = format!("the function `light` must begin its line with `{LIGHT}`");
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
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("coats"),
            entries: &[numbers].into_iter().chain(CoatImages::layout(1)).collect::<Vec<_>>(),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("coats"),
            bind_group_layouts: &[Some(&views.layout), Some(&layout)],
            immediate_size: 0,
        });
        Self { layout, pipeline_layout, loaded: BTreeMap::new() }
    }

    pub(crate) fn load(
        &mut self,
        device: &wgpu::Device,
        art: &Art,
        images: &BTreeMap<String, CoatImages>,
    ) {
        let bounces = art.looks.iter().any(|look| look.bounced_light);
        let load = |(material, images): (&MaterialArt, &CoatImages)| {
            let shader = Stage::compile_whole(device, "material of the game", material.shader());
            let has_holes = material.has_holes();
            let pipelines = Stage::ALL.map(|stage| {
                let (device, layout, shader) =
                    (device.clone(), self.pipeline_layout.clone(), shader.clone());
                let pipeline = LatePipeline::new(Box::new(move || {
                    create_pipeline(&device, &layout, &shader, stage, has_holes)
                }));
                // The others are for some games, and wait until they are used.
                let is_common = matches!(stage, Stage::Picture | Stage::Depth | Stage::Shadows);
                if is_common || (stage == Stage::Around && bounces) {
                    LatePipeline::force(&pipeline);
                }
                (stage, pipeline)
            });
            Loaded {
                pipelines: pipelines.into(),
                numbers: material.numbers.clone(),
                has_holes,
                images: images.clone(),
                corners: material.corners,
            }
        };
        let loaded = art.materials.iter().filter_map(|(name, material)| {
            Some((name.clone(), load((material, images.get(name)?))))
        });
        self.loaded = loaded.collect();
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

    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        frame: &Frame,
        past: Option<&Past>,
    ) -> Prepared<'_> {
        let seconds = seconds_of(frame);
        let groups = self.loaded.iter().filter_map(|(name, loaded)| {
            let mut placed: Vec<_> =
                frame.coats.iter().filter(|it| it.coat.name == *name).collect();
            if placed.is_empty() {
                return None;
            }
            placed.sort_by_key(|it| it.item.shape != Shape::Box);
            let boxes = placed.iter().filter(|it| it.item.shape == Shape::Box).count();
            let changes = loaded.has_holes || loaded.corners.is_some();
            let mark = |bytes: &[u8]| if changes { mark_of(bytes) } else { 0 };
            let bytes: Vec<_> = placed
                .iter()
                .map(|it| {
                    coat_bytes(
                        (&it.coat, &it.item),
                        (&loaded.numbers, loaded.corners.as_ref()),
                        seconds,
                    )
                })
                .collect();
            let things = placed.iter().zip(&bytes).map(|(it, bytes)| (&it.item, mark(bytes)));
            let coats = create_coats(device, (0, ago_of(past, seconds)), &bytes.concat());
            let resources =
                [coats.as_entire_binding()].into_iter().chain(loaded.images.resources());
            let coats = bind(device, &self.layout, resources);
            let items = items::Prepared::new(
                device,
                things,
                (boxes, loaded.corners.as_ref(), seconds),
                past,
            );
            Some(Group { loaded, items, coats })
        });
        Prepared(groups.collect())
    }
}

impl Prepared<'_> {
    /// What is in each of its groups.
    pub(crate) fn things(&self) -> impl Iterator<Item = &Places> {
        self.0.iter().map(|group| &group.items.things)
    }

    pub(crate) fn have_moved(&self) -> bool {
        self.0.iter().any(|group| group.items.moves.is_some())
    }

    /// The first group of bindings is already there. Only what is in `sight`.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, stage: Stage, sight: &Sight) {
        for Group { loaded, items, coats } in &self.0 {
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

/// The `Coats` of `at.wgsl`, from the thing with the number `first`.
pub(crate) fn create_coats(
    device: &wgpu::Device,
    (first, ago): (u32, f32),
    coats: &[u8],
) -> wgpu::Buffer {
    // The list begins where four numbers end.
    let start = [first, ago.to_bits(), 0, 0].into_iter().flat_map(u32::to_le_bytes);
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
    seconds: f32,
) -> Vec<u8> {
    let [x, y, z] = item.position;
    let [width, height, depth] = item.size;
    let mut all: Vec<f32> = item.rotation.into();
    all.extend([x, y, z, seconds, width, height, depth, 0.0]);
    all.extend(bends::cells_of(corners, item));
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
