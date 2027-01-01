use std::collections::BTreeMap;

use crate::Quality;
use forja_pieces::Piece;
use forja_schema::{
    Actor, Camera, Cloth, Coat, Emitter, FAR_METRES, Fog, Hair, Label, Lamp, Look, ModelAnimation,
    NEAR_METRES, Paint, Projection, Shape, Sky, Sprite, Sun, Text, TileChanges, Water, Wind,
};
use glam::camera::rh::{proj::directx, view};
use glam::{Mat4, Vec3};

/// What one picture shows.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Colour behind everything, linear RGB.
    pub background: [f32; 3],
    /// Point of view.
    pub camera: Camera,
    /// The light.
    pub sun: Sun,
    /// What surrounds everything, instead of `background`.
    pub sky: Option<Sky>,
    /// The air.
    pub fog: Option<Fog>,
    /// How the light becomes a picture.
    pub look: Option<Look>,
    /// What the engine decides about it.
    pub quality: Quality,
    /// The box of each thing that the `focus` of its look names.
    pub focused: Vec<Item>,
    /// Everything to draw as a shape.
    pub items: Vec<Item>,
    /// Everything to draw as a shape with a material of the game.
    pub coats: Vec<PlacedCoat>,
    /// Those whose material fills them. The renderer looks for them in `coats` and brings them here.
    pub fills: Vec<PlacedCoat>,
    /// Everything to draw as a model.
    pub models: Vec<PlacedModel>,
    /// Models that are in many places at once.
    pub groups: Vec<PlacedGroup>,
    /// Everything to draw as a piece of something that broke.
    pub pieces: Vec<PlacedPiece>,
    /// Everything to draw as a sprite.
    pub sprites: Vec<PlacedSprite>,
    /// Everything to draw as a puppet.
    pub puppets: Vec<PlacedPuppet>,
    /// Every tile map to draw.
    pub maps: Vec<PlacedMap>,
    /// Every light besides the sun.
    pub lamps: Vec<PlacedLamp>,
    /// The boxes inside which light bounces, and what shines reflects what is seen from their
    /// middle.
    pub rooms: Vec<Item>,
    /// All the water to draw.
    pub waters: Vec<PlacedWater>,
    /// What flows or piles up in the pools.
    pub pools: Vec<PlacedPool>,
    /// The rings on the water, from what moves in it.
    pub ripples: Vec<PlacedRipple>,
    /// All the particles to draw.
    pub effects: Vec<PlacedEffect>,
    /// The air that moves, for the particles that follow it.
    pub wind: Option<Wind>,
    /// The smoke that fills rooms.
    pub smokes: Vec<PlacedSmoke>,
    /// The holes in it. Only the last [`MAX_PICTURE_HOLES`] are seen.
    pub smoke_holes: Vec<PlacedHole>,
    /// The cloth.
    pub cloths: Vec<PlacedCloth>,
    /// The hair.
    pub hairs: Vec<PlacedHair>,
    /// The letters on things or above them.
    pub labels: Vec<PlacedLabel>,
    /// The letters over the picture, from the lowest to the one on top.
    pub texts: Vec<Text>,
    /// Tick of the game, which says the cell of each animation and where each particle is.
    pub tick: u64,
    /// Seconds that a tick lasts.
    pub tick_seconds: f32,
}

/// A shape with a material of the game.
#[derive(Clone, Debug)]
pub struct PlacedCoat {
    /// Its material. When it was not loaded the item is drawn.
    pub coat: Coat,
    /// Its shape, its place and the colour that the material reads.
    pub item: Item,
    /// What a material with `reads_grid` reads. Without it, all is 0.
    pub grid: Option<PlacedGrid>,
}

/// Four numbers in each cell of a shape.
#[derive(Clone, Debug)]
pub struct PlacedGrid {
    /// How many cells it has along x, y and z of the shape.
    pub size: [u32; 3],
    /// All of them, first along x, then y and then z. Those that are missing are 0.
    pub cells: Vec<[f32; 4]>,
}

/// A sprite to draw, as wide and high as an item.
#[derive(Clone, Debug)]
pub struct PlacedSprite {
    /// Its sheet and animation. When one of them was not loaded the item is drawn.
    pub sprite: Sprite,
    /// Where it goes. White leaves its colours as they are.
    pub item: Item,
    /// How it goes over what is behind.
    pub paint: Paint,
    /// Whether it stops the light of the lamps with `flat_shadows`.
    pub blocks_light: bool,
}

/// A drawn character with bones, as high as an item and standing at its bottom.
#[derive(Clone, Debug)]
pub struct PlacedPuppet {
    /// Its name when it was loaded and to where it looks. Without a puppet of that name the item is
    /// drawn.
    pub actor: Actor,
    /// What it plays. Without it, or when the puppet has no animation of that name, it is at rest.
    pub animation: Option<ModelAnimation>,
    /// Where it goes. White leaves its colours as they are.
    pub item: Item,
    /// How it goes over what is behind.
    pub paint: Paint,
}

/// A tile map to draw, as wide and high as an item.
#[derive(Clone, Debug)]
pub struct PlacedMap {
    /// Its name when it was loaded. Without a map of that name the item is drawn.
    pub map: String,
    /// Its tiles that are not the ones of the scene.
    pub changes: TileChanges,
    /// Where it goes. White leaves its colours as they are.
    pub item: Item,
    /// How it goes over what is behind.
    pub paint: Paint,
    /// Whether its tiles stop the light of the lamps with `flat_shadows`.
    pub blocks_light: bool,
}

/// Water that fills an item up to its top.
#[derive(Clone, Debug)]
pub struct PlacedWater {
    /// Its waves and what is seen through it.
    pub water: Water,
    /// Its box, and its colour where it is deep.
    pub item: Item,
}

/// Substances in a box that looks at the camera.
#[derive(Clone, Debug)]
pub struct PlacedPool {
    /// Its box. Its colour and shape say nothing here.
    pub item: Item,
    /// Metres of the side of a cell.
    pub cell: f32,
    /// How many cells it has to the right and up.
    pub cells: [usize; 2],
    /// What it may have, by name.
    pub substances: std::sync::Arc<BTreeMap<String, forja_schema::Substance>>,
    /// Of each point: metres to the right and up from the lower left corner, the place of its substance
    /// in `substances`, its metres per second, and a number from 0 to 1 that tells it from the others.
    pub points: Vec<[f32; 5]>,
    /// How many cells each corner of a cell is from the nearest wall, less than 0 inside, row by row from
    /// the bottom, with one more cell on each side.
    pub walls: Vec<f32>,
}

/// A ring that spreads over the water around the place where something moved it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedRipple {
    /// Its middle, at the surface of the water, in metres.
    pub position: [f32; 3],
    /// Radius of what made it, in metres.
    pub radius: f32,
    /// How high it was at the start, in metres.
    pub height: f32,
    /// Seconds since then.
    pub age: f32,
}

/// A light, in the middle of an item.
#[derive(Clone, Debug)]
pub struct PlacedLamp {
    /// Its light.
    pub lamp: Lamp,
    /// Where it is. Nothing inside its box casts a shadow of this light.
    pub item: Item,
}

impl PlacedLamp {
    /// How wide its box is seen, in metres, as a mean of its sides.
    #[must_use]
    pub fn width(&self) -> f32 {
        let [x, y, z] = self.item.size.map(|side| side.abs().min(self.lamp.reach));
        ((x * y + y * z + z * x) / 3.0).sqrt()
    }
}

/// Letters on the box of an item or above it.
#[derive(Clone, Debug)]
pub struct PlacedLabel {
    /// What it says and how. Without its font, the first one takes its place.
    pub label: Label,
    /// What has them. Its shape and colour say nothing here.
    pub item: Item,
    /// Higher layers go over lower ones. Things that are not mixed with what is behind are in 0.
    pub layer: i32,
}

/// Particles to draw, born in the box of an item.
#[derive(Clone, Debug)]
pub struct PlacedEffect {
    /// Its effect and when it starts. Nothing is drawn for one that was not loaded.
    pub emitter: Emitter,
    /// Where they come from. White leaves their colours as they are.
    pub item: Item,
    /// Higher layers go over lower ones. Things that are not mixed with what is behind are in 0.
    pub layer: i32,
    /// Makes the same effect look different in each place.
    pub seed: u64,
    /// Where the item was, oldest first, for particles that stay behind. It went straight from
    /// each place to the next. Without any, it was always where it is.
    pub trail: Vec<PastPlace>,
}

/// Where an item was after a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PastPlace {
    /// The tick that left it there.
    pub tick: u64,
    /// Its centre, in metres.
    pub position: [f32; 3],
    /// How it was turned: a unit quaternion.
    pub rotation: [f32; 4],
}

/// Most holes in the smoke that one picture shows.
pub const MAX_PICTURE_HOLES: usize = 64;

/// Smoke to draw, as a block of places that do not turn.
#[derive(Clone, Debug)]
pub struct PlacedSmoke {
    /// The lowest corner of the block, in metres.
    pub corner: [f32; 3],
    /// Metres of a side of each place.
    pub side: f32,
    /// How many places there are along x, y and z.
    pub size: [u32; 3],
    /// How full each one is, from 0 to 255, first along x, then y and then z. Nothing is drawn if
    /// there are more or less than `size` says.
    pub amounts: Vec<u8>,
    /// Multiplies the amounts: less than 1 while it fades.
    pub strength: f32,
    /// Metres of it behind which almost nothing is seen.
    pub visibility: f32,
    /// Linear RGB.
    pub color: [f32; 3],
}

/// A hole in the smoke, around a line.
#[derive(Clone, Copy, Debug)]
pub struct PlacedHole {
    /// Where it starts.
    pub from: [f32; 3],
    /// Where it ends.
    pub to: [f32; 3],
    /// Metres from the line to its edge.
    pub radius: f32,
}

/// Cloth to draw.
#[derive(Clone, Debug)]
pub struct PlacedCloth {
    /// What it is made of.
    pub cloth: Cloth,
    /// Its material, instead of what `cloth` says of its looks.
    pub coat: Option<Coat>,
    /// Which thing it is, and its colour. Its place says nothing here.
    pub item: Item,
    /// Its points in metres, row by row from the upper left corner seen from the front. Nothing is
    /// drawn with fewer than two rows of two.
    pub points: Vec<[f32; 3]>,
    /// Points in each row.
    pub row: usize,
    /// What carries it.
    pub on: Option<OnBone>,
}

/// Hair to draw.
#[derive(Clone, Debug)]
pub struct PlacedHair {
    /// How it is.
    pub hair: Hair,
    /// The box around the ball where it grows, and its colour.
    pub item: Item,
    /// The points in metres of the locks that it follows, each one from the root to the end. They
    /// grow where [`Hair::roots`](forja_schema::Hair::roots) says. Nothing is drawn if there are more or less.
    pub points: Vec<[f32; 3]>,
    /// Points in each lock.
    pub row: usize,
    /// What carries it.
    pub on: Option<OnBone>,
}

/// A bone of a model that moves something else with it. Its points are where they would be with the
/// model at rest.
#[derive(Clone, Debug)]
pub struct OnBone {
    /// The `id` of the item of the model. Without that model nothing moves it.
    pub model: u64,
    /// The name of the bone.
    pub bone: String,
}

/// A model to draw, as large as fits in the size of an item without changing its proportions. One
/// with bones or animations takes the height of the item instead.
#[derive(Clone, Debug)]
pub struct PlacedModel {
    /// Its name when it was loaded. Without a model of that name the item is drawn.
    pub model: String,
    /// What it plays. Without it, or when the model has no animation of that name, it is at rest.
    pub animation: Option<ModelAnimation>,
    /// How much of each of its shapes is seen, from 0 to 1, whatever the animation says.
    pub expression: BTreeMap<String, f32>,
    /// The material of the game that changes how it looks. Without one of that name it looks as its
    /// file says.
    pub coat: Option<Coat>,
    /// Where it goes. White leaves the colours of the model as they are.
    pub item: Item,
}

/// Many copies of a model that do not move by themselves.
#[derive(Clone, Debug)]
pub struct PlacedGroup {
    /// The model, where the whole group is and as large as a copy whose size is 1.
    pub model: PlacedModel,
    /// Of each copy, from the middle of the group: `x`, `y` and `z` of the middle of its bottom,
    /// degrees that it is turned around y and its size.
    pub copies: std::sync::Arc<Vec<[f32; 5]>>,
}

/// A piece of something that broke.
#[derive(Clone, Copy, Debug)]
pub struct PlacedPiece {
    /// Its shape.
    pub piece: Piece,
    /// Where the centre of the piece goes. Its size is the box around the piece, and its shape says
    /// nothing here.
    pub item: Item,
}

/// One thing to draw.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// Which thing it is, the same in every picture, to know how it moved. 0 when nobody says.
    pub id: u64,
    /// What it looks like.
    pub shape: Shape,
    /// Centre, in metres.
    pub position: [f32; 3],
    /// Unit quaternion `x, y, z, w` that turns it.
    pub rotation: [f32; 4],
    /// Full width, height and depth before it turns, in metres.
    pub size: [f32; 3],
    /// Linear RGB.
    pub color: [f32; 3],
}

/// A finished picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Rows from top to bottom, 4 bytes per pixel, sRGB.
    pub rgba: Vec<u8>,
}

impl Frame {
    /// Whether it has drawings without depth of their own.
    pub(crate) fn has_flat(&self) -> bool {
        !(self.sprites.is_empty() && self.puppets.is_empty() && self.maps.is_empty())
    }

    /// A picture with nothing in it.
    pub fn new(camera: Camera, background: [f32; 3]) -> Self {
        Self {
            background,
            camera,
            sun: Sun::default(),
            sky: None,
            fog: None,
            look: None,
            quality: Quality::default(),
            focused: Vec::new(),
            items: Vec::new(),
            coats: Vec::new(),
            fills: Vec::new(),
            models: Vec::new(),
            groups: Vec::new(),
            pieces: Vec::new(),
            sprites: Vec::new(),
            puppets: Vec::new(),
            maps: Vec::new(),
            lamps: Vec::new(),
            rooms: Vec::new(),
            waters: Vec::new(),
            pools: Vec::new(),
            ripples: Vec::new(),
            effects: Vec::new(),
            wind: None,
            smokes: Vec::new(),
            smoke_holes: Vec::new(),
            cloths: Vec::new(),
            hairs: Vec::new(),
            labels: Vec::new(),
            texts: Vec::new(),
            tick: 0,
            tick_seconds: 0.0,
        }
    }

    /// The box around each thing, whatever it is drawn as. `models` has those of the models.
    pub(crate) fn boxes(&self, models: impl Iterator<Item = Item>) -> Vec<Item> {
        let sprites = self.sprites.iter().map(|it| it.item);
        let maps = self.maps.iter().map(|it| it.item);
        let cloths = self.cloths.iter().map(|it| box_around(&it.points, it.on.is_some()));
        let hairs = self.hairs.iter().map(|it| box_around(&it.points, it.on.is_some()));
        let things = self
            .items
            .iter()
            .copied()
            .chain(self.coats.iter().map(|it| it.item))
            .chain(self.boxes_of_pieces())
            .chain(models)
            .chain(sprites)
            .chain(maps);
        things.chain(cloths).chain(hairs).collect()
    }

    /// How far in front of the camera a point is.
    pub(crate) fn distance(&self, point: [f32; 3]) -> f32 {
        let eye = Vec3::from(self.camera.position);
        (Vec3::from(point) - eye).dot(Vec3::from(self.camera.target) - eye)
    }
}

impl Item {
    /// Position, rotation, size, colour and shape.
    fn fields(&self) -> impl Iterator<Item = f32> {
        let shape = match self.shape {
            Shape::Box => 0.0,
            Shape::Ball => 1.0,
            Shape::Capsule => 2.0,
        };
        let fields = self.position.into_iter().chain(self.rotation).chain(self.size);
        fields.chain(self.color).chain([shape])
    }
}

/// The box around some points. What a bone carries may be farther, but hardly more than a metre.
fn box_around(points: &[[f32; 3]], is_carried: bool) -> Item {
    let points = || points.iter().copied().map(Vec3::from);
    let first = points().next().unwrap_or_default();
    let (low, high) = (points().fold(first, Vec3::min), points().fold(first, Vec3::max));
    let more = if is_carried { 2.0 } else { 0.0 };
    Item {
        id: 0,
        shape: Shape::Box,
        position: low.midpoint(high).into(),
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: (high - low + more).into(),
        color: [1.0; 3],
    }
}

/// Where the camera is, then 1; or the direction towards it, then 0, when it has no place.
pub fn eye_of(camera: &Camera) -> [f32; 4] {
    let position = Vec3::from(camera.position);
    match camera.projection {
        Projection::Perspective { .. } => position.extend(1.0),
        Projection::Orthographic { .. } => {
            (position - Vec3::from(camera.target)).normalize_or_zero().extend(0.0)
        }
    }
    .to_array()
}

/// An item as the shader's vertex attributes expect it.
pub(crate) fn item_bytes(item: &Item) -> Vec<u8> {
    to_bytes(&item.fields().collect::<Vec<_>>())
}

/// wgpu shares DirectX's clip space: Y up and depth from 0 to 1.
pub(crate) fn view_projection(camera: &Camera, aspect: f32) -> Mat4 {
    let view = view::look_at_mat4(Vec3::from(camera.position), Vec3::from(camera.target), Vec3::Y);
    let projection = match camera.projection {
        Projection::Perspective { fov_degrees } => {
            directx::perspective(fov_degrees.to_radians(), aspect, NEAR_METRES, FAR_METRES)
        }
        Projection::Orthographic { height } => {
            let (half_width, half_height) = (height * aspect / 2.0, height / 2.0);
            directx::orthographic(
                -half_width,
                half_width,
                -half_height,
                half_height,
                NEAR_METRES,
                FAR_METRES,
            )
        }
    };
    projection.mul_mat4(&view)
}

pub(crate) fn to_bytes(values: &[f32]) -> Vec<u8> {
    // Its size is known before, so it never grows.
    values.iter().map(|value| value.to_le_bytes()).collect::<Vec<_>>().into_flattened()
}
