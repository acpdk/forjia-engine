use std::collections::{BTreeMap, BTreeSet};

use forja_assets::{Texture, TextureUse, Wrap};
use forja_render::naga::valid::{Capabilities, ValidationFlags, Validator};
use forja_render::naga::{Module, TypeInner, front::wgsl};
use forja_render::{Art, Frame, ImageArt, Item, MaterialArt, PlacedGroup};
use forja_schema::{Coat, MaterialCorners};
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::bent::Place;
use crate::compile::{Compiler, Refused};
use crate::machine::Formula;
use crate::surface::{Looks, look_up};

/// The triangles of models in many places whose corners move, which are kept one by one. More of them do not
/// fit in the memory of a usual computer.
const MOST_BENT: usize = 5_000_000;
/// The numbers of the `At` of `at.wgsl` before those of the material.
const AT: [&str; 14] = [
    "world",
    "own",
    "size",
    "normal",
    "uv",
    "to_eye",
    "seconds",
    "apart",
    "wind",
    "rest",
    "pressed_along",
    "pressed_at_rest",
    "pressed",
    "numbers",
];
/// The numbers of those from `rest` to `pressed`, which are 0 here: a material that reads them is refused.
const OF_MODELS: [f32; 10] = [0.0; 10];
/// The parts of the `Surface` of `surface.wgsl`, as [`Looks::numbers`] has them.
const SURFACE: [&str; 16] = [
    "color",
    "opacity",
    "cutoff",
    "normal",
    "metallic",
    "roughness",
    "shine",
    "reflectivity",
    "glow",
    "open",
    "is_thin",
    "sheen",
    "transmission",
    "softness",
    "oil",
    "is_unlit",
];

/// The materials of the game that the judge can follow, by their names.
#[derive(Default)]
pub(crate) struct Skins<'a> {
    all: BTreeMap<String, Skin<'a>>,
    /// Of the scene, in metres per second.
    wind: Vec3,
}

/// A material of the game, ready for the processor.
pub(crate) struct Skin<'a> {
    art: &'a MaterialArt,
    surface: Formula,
    /// Its function that says how it takes light, if it has one.
    light: Option<Formula>,
    /// Where a corner goes, if it moves them.
    corner: Option<(Formula, MaterialCorners)>,
    /// In the order that the shader gives them.
    images: [Vec<&'a Texture>; 2],
}

/// Where a thing with a material is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stand {
    pub(crate) turn: Quat,
    pub(crate) middle: Vec3,
    pub(crate) size: Vec3,
}

/// What a thing gives to its material.
pub(crate) struct Worn {
    pub(crate) name: String,
    /// Those of the material, with the ones of the thing.
    numbers: Vec<f32>,
    pub(crate) wind: Vec3,
}

/// The place that a material is asked about.
pub(crate) struct Spot {
    pub(crate) stand: Stand,
    pub(crate) world: Vec3,
    pub(crate) uv: Vec2,
    pub(crate) to_eye: Vec3,
    pub(crate) seconds: f32,
    /// Where the U and the V of the image grow, for each metre.
    pub(crate) slopes: [Vec3; 2],
    /// The places of the two pixels beside, from this one.
    pub(crate) beside: [Vec3; 2],
}

/// A thing with a material that moves its corners.
pub(crate) struct Bend<'a> {
    skin: &'a Skin<'a>,
    formula: &'a Formula,
    corners: &'a MaterialCorners,
    worn: &'a Worn,
}

impl Stand {
    pub(crate) fn of(item: &Item) -> Self {
        Self {
            turn: Quat::from_array(item.rotation),
            middle: item.position.into(),
            size: item.size.into(),
        }
    }
}

/// Every material of the game that `frame` names.
pub(crate) fn coats_of(frame: &Frame) -> impl Iterator<Item = &Coat> {
    let models = frame.models.iter().chain(frame.groups.iter().map(|it| &it.model));
    let of_models = models.filter_map(|it| it.coat.as_ref());
    let of_cloths = frame.cloths.iter().filter_map(|it| it.coat.as_ref());
    frame.coats.iter().map(|it| &it.coat).chain(of_models).chain(of_cloths)
}

impl<'a> Skins<'a> {
    /// Those that `frame` has, but for those that cannot be followed.
    pub(crate) fn of(frame: &Frame, art: &'a Art) -> Self {
        let names: BTreeSet<&String> = coats_of(frame).map(|it| &it.name).collect();
        let skins = names.into_iter().filter_map(|name| {
            let skin = Skin::new(art.materials.get(name)?).ok()?;
            if skin.corner.is_some() && triangles_with(name, frame, art) > MOST_BENT {
                return None;
            }
            Some((name.clone(), skin))
        });
        let wind = frame.wind.as_ref();
        let wind = wind.map(|it| Vec3::from(it.direction).normalize_or_zero() * it.speed);
        Self { all: skins.collect(), wind: wind.unwrap_or_default() }
    }

    pub(crate) fn has(&self, coat: &Coat) -> bool {
        self.all.contains_key(&coat.name)
    }

    pub(crate) fn worn(&self, coat: &Coat) -> Option<Worn> {
        let skin = self.all.get(&coat.name)?;
        // The first number is the one that keeps `Numbers` from being empty.
        let mut numbers = vec![0.0];
        for (name, usual) in &skin.art.numbers {
            let own = coat.numbers.get(name).filter(|it| it.parts().len() == usual.parts().len());
            numbers.extend(own.unwrap_or(usual).parts());
        }
        Some(Worn { name: coat.name.clone(), numbers, wind: self.wind })
    }

    pub(crate) fn skin(&self, worn: &Worn) -> &Skin<'a> {
        &self.all[&worn.name]
    }

    /// How a thing moves its corners, if it does.
    pub(crate) fn bend<'b>(&'b self, worn: &'b Worn) -> Option<Bend<'b>> {
        let skin = self.skin(worn);
        let (formula, corners) = skin.corner.as_ref()?;
        Some(Bend { skin, formula, corners, worn })
    }

    pub(crate) fn sources(&self) -> impl Iterator<Item = (&String, &MaterialArt)> {
        self.all.iter().map(|(name, skin)| (name, skin.art))
    }
}

impl<'a> Skin<'a> {
    fn new(art: &'a MaterialArt) -> Result<Self, Refused> {
        if art.sees_behind || art.fills {
            return Err("more than a surface".to_string());
        }
        if art.knows_pictures() {
            return Err("what only a picture knows".to_string());
        }
        let module = wgsl::parse_str(&art.shader()).map_err(|it| it.to_string())?;
        for (name, parts) in [("At", &AT[..]), ("Surface", &SURFACE[..])] {
            check_parts(&module, name, parts)?;
        }
        let mut validator = Validator::new(ValidationFlags::empty(), Capabilities::all());
        let info = validator.validate(&module).map_err(|it| it.to_string())?;
        let formula = |name| Compiler::formula((&module, &info), name);
        let images = |is_color: bool| {
            let those = art.images.values().filter(|it: &&ImageArt| it.is_color == is_color);
            those.map(|it| &it.image).collect()
        };
        let corner = match art.corners {
            Some(corners) => Some((formula("moved_corner")?.ok_or("no `corner`")?, corners)),
            None => None,
        };
        Ok(Self {
            art,
            corner,
            surface: formula("surface")?.ok_or("no `surface`")?,
            light: formula("light")?,
            images: [images(true), images(false)],
        })
    }

    pub(crate) fn has_holes(&self) -> bool {
        self.art.has_holes()
    }

    pub(crate) fn has_light(&self) -> bool {
        self.light.is_some()
    }

    /// What the material makes of how a thing looks.
    pub(crate) fn surface(&self, worn: &Worn, spot: &Spot, plain: &Looks) -> Looks {
        let mut found = [0.0; Looks::NUMBERS];
        let plain_numbers = plain.numbers();
        let arguments = |pixel| vec![spot.at(pixel, plain.normal, worn), plain_numbers.to_vec()];
        self.surface.run(arguments, &|a, b, c, d| self.image(a, b, c, d), &mut found);
        let mut found = Looks::of(&found);
        found.normal = found.normal.normalize_or(plain.normal);
        found
    }

    /// The share of a light that a surface which looks at `normal` takes, when it faces it so much and
    /// `clear` of it arrives.
    pub(crate) fn light(
        &self,
        (worn, spot, normal): (&Worn, &Spot, Vec3),
        facing: f32,
        clear: f32,
    ) -> Vec3 {
        let Some(light) = &self.light else { return Vec3::splat(facing.max(0.0) * clear) };
        let mut found = [0.0; 3];
        let arguments = |pixel| vec![spot.at(pixel, normal, worn), vec![facing], vec![clear]];
        light.run(arguments, &|a, b, c, d| self.image(a, b, c, d), &mut found);
        Vec3::from(found).max(Vec3::ZERO)
    }

    fn image(&self, is_color: bool, image: u32, is_pixelated: bool, at: [f32; 2]) -> [f32; 4] {
        let images = &self.images[usize::from(!is_color)];
        let Some(texture) = images.get(image as usize) else { return [1.0; 4] };
        let (wrap_u, wrap_v) = (Wrap::Repeat, Wrap::Repeat);
        let image = TextureUse { index: 0, wrap_u, wrap_v, is_pixelated };
        let found: Vec4 = look_up(texture, image, at.into(), is_color);
        found.to_array()
    }
}

impl Bend<'_> {
    pub(crate) fn corners(&self) -> &MaterialCorners {
        self.corners
    }

    /// The one of the scene.
    pub(crate) fn wind(&self) -> Vec3 {
        self.worn.wind
    }

    /// Where a corner goes, in the axes of the thing.
    pub(crate) fn moved(&self, place: &Place) -> Vec3 {
        let mut found = [0.0; 3];
        let images = |a, b, c, d| self.skin.image(a, b, c, d);
        self.formula.run(|_| vec![place.at(self.worn)], &images, &mut found);
        // Not further than the material says, as `moved_to` of `at.wgsl`.
        place.own + (Vec3::from(found) - place.own).clamp_length_max(self.corners.reach)
    }
}

impl Place {
    /// The numbers of an `At`.
    fn at(&self, worn: &Worn) -> Vec<f32> {
        let mut all = Vec::with_capacity(32 + worn.numbers.len());
        [self.world, self.own, self.size, self.normal]
            .iter()
            .for_each(|it| all.extend(it.to_array()));
        all.extend(self.uv.to_array());
        all.extend(self.to_eye.to_array());
        all.extend([self.seconds, self.apart]);
        all.extend(self.wind.to_array());
        all.extend(OF_MODELS);
        all.extend(&worn.numbers);
        all
    }
}

impl Spot {
    /// The numbers of an `At`, for this pixel, for the one on its right or for the one below.
    fn at(&self, pixel: usize, normal: Vec3, worn: &Worn) -> Vec<f32> {
        let step = if pixel == 0 { Vec3::ZERO } else { self.beside[pixel - 1] };
        let world = self.world + step;
        let back = self.stand.turn.inverse();
        let place = Place {
            world,
            own: back * (world - self.stand.middle),
            size: self.stand.size,
            normal,
            uv: self.uv + Vec2::from(self.slopes.map(|it| it.dot(step))),
            to_eye: self.to_eye,
            seconds: self.seconds,
            apart: 0.0,
            wind: back * worn.wind,
        };
        place.at(worn)
    }
}

/// How many triangles the models in many places that have a material would be, each one apart.
fn triangles_with(name: &str, frame: &Frame, art: &Art) -> usize {
    let has_it = |it: &&PlacedGroup| it.model.coat.as_ref().is_some_and(|it| it.name == name);
    let of = |group: &PlacedGroup| {
        let model = art.models.get(&group.model.model)?;
        let triangles = model.meshes.iter().map(|it| it.indices.len() / 3).sum::<usize>();
        Some(triangles.saturating_mul(group.copies.len()))
    };
    frame.groups.iter().filter(has_it).filter_map(of).fold(0, usize::saturating_add)
}

/// Refuses a shader whose structure is not the one that this file knows.
fn check_parts(module: &Module, name: &str, parts: &[&str]) -> Result<(), Refused> {
    let found = module.types.iter().find(|(_, it)| it.name.as_deref() == Some(name));
    let Some((_, TypeInner::Struct { members, .. })) = found.map(|(it, ty)| (it, &ty.inner)) else {
        return Err(name.to_string());
    };
    let names = members.iter().filter_map(|it| it.name.as_deref());
    if names.eq(parts.iter().copied()) { Ok(()) } else { Err(format!("another {name}")) }
}
