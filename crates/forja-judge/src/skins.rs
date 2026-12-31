use std::collections::{BTreeMap, BTreeSet};

use forja_assets::{Texture, TextureUse, Wrap};
use forja_render::naga::valid::{Capabilities, ValidationFlags, Validator};
use forja_render::naga::{Module, TypeInner, front::wgsl};
use forja_render::{Frame, ImageArt, Item, MaterialArt};
use forja_schema::Coat;
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::compile::{Compiler, Refused};
use crate::machine::Formula;
use crate::surface::{Looks, look_up};

/// The numbers of the `At` of `at.wgsl` before those of the material.
const AT: [&str; 9] =
    ["world", "own", "size", "normal", "uv", "to_eye", "seconds", "apart", "numbers"];
/// The parts of the `Surface` of `surface.wgsl`, as [`Looks::numbers`] has them.
const SURFACE: [&str; 14] = [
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
    "is_unlit",
];

/// The materials of the game that the judge can follow, by their names.
#[derive(Default)]
pub(crate) struct Skins<'a>(BTreeMap<String, Skin<'a>>);

/// A material of the game, ready for the processor.
pub(crate) struct Skin<'a> {
    art: &'a MaterialArt,
    surface: Formula,
    /// Its function that says how it takes light, if it has one.
    light: Option<Formula>,
    /// In the order that the shader gives them.
    images: [Vec<&'a Texture>; 2],
}

/// Where a thing with a material is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stand {
    turn: Quat,
    middle: Vec3,
    size: Vec3,
}

/// What a thing gives to its material.
pub(crate) struct Worn {
    pub(crate) name: String,
    /// Those of the material, with the ones of the thing.
    numbers: Vec<f32>,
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

impl Stand {
    pub(crate) fn of(item: &Item) -> Self {
        Self {
            turn: Quat::from_array(item.rotation),
            middle: item.position.into(),
            size: item.size.into(),
        }
    }
}

impl<'a> Skins<'a> {
    /// Those that `frame` has, but for those that cannot be followed.
    pub(crate) fn of(frame: &Frame, materials: &'a BTreeMap<String, MaterialArt>) -> Self {
        let coats = frame.coats.iter().map(|it| &it.coat);
        let models = frame.models.iter().chain(frame.groups.iter().map(|it| &it.model));
        let coats = coats.chain(models.filter_map(|it| it.coat.as_ref()));
        let names: BTreeSet<&String> = coats.map(|it| &it.name).collect();
        let skins = names.into_iter().filter_map(|name| {
            let skin = Skin::new(materials.get(name)?).ok()?;
            Some((name.clone(), skin))
        });
        Self(skins.collect())
    }

    pub(crate) fn has(&self, coat: &Coat) -> bool {
        self.0.contains_key(&coat.name)
    }

    pub(crate) fn worn(&self, coat: &Coat) -> Option<Worn> {
        let skin = self.0.get(&coat.name)?;
        // The first number is the one that keeps `Numbers` from being empty.
        let mut numbers = vec![0.0];
        for (name, usual) in &skin.art.numbers {
            let own = coat.numbers.get(name).filter(|it| it.parts().len() == usual.parts().len());
            numbers.extend(own.unwrap_or(usual).parts());
        }
        Some(Worn { name: coat.name.clone(), numbers })
    }

    pub(crate) fn skin(&self, worn: &Worn) -> &Skin<'a> {
        &self.0[&worn.name]
    }

    pub(crate) fn sources(&self) -> impl Iterator<Item = (&String, &MaterialArt)> {
        self.0.iter().map(|(name, skin)| (name, skin.art))
    }
}

impl<'a> Skin<'a> {
    fn new(art: &'a MaterialArt) -> Result<Self, Refused> {
        if art.sees_behind || art.fills || art.corners.is_some() {
            return Err("more than a surface".to_string());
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
        Ok(Self {
            art,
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

impl Spot {
    /// The numbers of an `At`, for this pixel, for the one on its right or for the one below.
    fn at(&self, pixel: usize, normal: Vec3, worn: &Worn) -> Vec<f32> {
        let step = if pixel == 0 { Vec3::ZERO } else { self.beside[pixel - 1] };
        let world = self.world + step;
        let own = self.stand.turn.inverse() * (world - self.stand.middle);
        let uv = self.uv + Vec2::from(self.slopes.map(|it| it.dot(step)));
        let mut all = Vec::with_capacity(19 + worn.numbers.len());
        [world, own, self.stand.size, normal].iter().for_each(|it| all.extend(it.to_array()));
        all.extend(uv.to_array());
        all.extend(self.to_eye.to_array());
        all.extend([self.seconds, 0.0]);
        all.extend(&worn.numbers);
        all
    }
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
