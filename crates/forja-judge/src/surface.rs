use std::f32::consts::{PI, TAU};

use forja_assets::{Alpha, Texture, TextureUse, Wrap};
use forja_render::Frame;
use glam::{Vec2, Vec3, Vec4, Vec4Swizzles};

use crate::chance::Chance;

// The numbers of `model.wgsl`.
const PLAIN_REFLECTION: f32 = 0.04;
const GOES_THROUGH: f32 = 0.5;
const MIN_ROUGHNESS: f32 = 0.05;
/// The one of `sheen.wgsl`.
const FUZZ_WIDTH: f32 = 0.3;

/// What a surface does with light, at one point of it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Surface {
    /// Where it looks, with its relief.
    pub(crate) normal: Vec3,
    /// The share of the light that it sends to every side.
    pub(crate) matt: Vec3,
    /// The share that it reflects seen from the front, or 0 for the shapes, which do not shine.
    pub(crate) reflection: Vec3,
    pub(crate) roughness: f32,
    /// The share of the light on its other side that comes out of this one.
    pub(crate) through: Vec3,
    pub(crate) glow: Vec3,
    pub(crate) opacity: f32,
    pub(crate) is_unlit: bool,
    /// The light that its short hairs send where they are seen from their side.
    sheen: Vec3,
    /// The share of the light from all sides that arrives.
    open: f32,
    /// The share of what is around that it reflects, if it is not as `reflection` says, or 0.
    reflectivity: f32,
}

/// What a surface is before any light: the `Surface` of `surface.wgsl`, which the materials of a game fill.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Looks {
    pub(crate) color: Vec3,
    pub(crate) opacity: f32,
    pub(crate) cutoff: f32,
    pub(crate) normal: Vec3,
    pub(crate) metallic: f32,
    pub(crate) roughness: f32,
    pub(crate) shine: f32,
    pub(crate) reflectivity: f32,
    pub(crate) glow: Vec3,
    pub(crate) open: f32,
    pub(crate) is_thin: bool,
    pub(crate) sheen: Vec3,
    pub(crate) transmission: f32,
    pub(crate) is_unlit: bool,
}

impl Looks {
    pub(crate) const NUMBERS: usize = 26;

    /// A shape, as `coat.wgsl` gives it to a material.
    pub(crate) fn plain(color: Vec3, normal: Vec3) -> Self {
        Self {
            color,
            opacity: 1.0,
            cutoff: 0.5,
            normal,
            metallic: 0.0,
            roughness: 1.0,
            shine: PLAIN_REFLECTION,
            reflectivity: 0.0,
            glow: Vec3::ZERO,
            open: 1.0,
            is_thin: false,
            sheen: Vec3::ZERO,
            transmission: 0.0,
            is_unlit: false,
        }
    }

    /// A cloth, as `sheet.wgsl` has it.
    pub(crate) fn cloth(color: Vec3, normal: Vec3) -> Self {
        Self { roughness: 0.85, shine: 0.02, ..Self::plain(color, normal) }
    }

    /// In the order of the shader, where what is true is another whole number than 0.
    pub(crate) fn numbers(&self) -> [f32; Self::NUMBERS] {
        let ([r, g, b], [x, y, z]) = (self.color.to_array(), self.normal.to_array());
        let ([red, green, blue], [s, h, e]) = (self.glow.to_array(), self.sheen.to_array());
        let [is_thin, is_unlit] = [self.is_thin, self.is_unlit].map(|it| f32::from_bits(it.into()));
        [
            [
                r,
                g,
                b,
                self.opacity,
                self.cutoff,
                x,
                y,
                z,
                self.metallic,
                self.roughness,
                self.shine,
                self.reflectivity,
                red,
            ],
            [
                green,
                blue,
                self.open,
                is_thin,
                s,
                h,
                e,
                self.transmission,
                // The light that goes inside and the oil, which only the engine draws.
                0.0,
                0.0,
                0.0,
                0.0,
                is_unlit,
            ],
        ]
        .concat()
        .try_into()
        .unwrap_or([0.0; Self::NUMBERS])
    }

    pub(crate) fn of(it: &[f32; Self::NUMBERS]) -> Self {
        let three = |first: usize| Vec3::new(it[first], it[first + 1], it[first + 2]);
        Self {
            color: three(0),
            opacity: it[3],
            cutoff: it[4],
            normal: three(5),
            metallic: it[8],
            roughness: it[9],
            shine: it[10],
            reflectivity: it[11],
            glow: three(12),
            open: it[15],
            is_thin: it[16].to_bits() != 0,
            sheen: three(17),
            transmission: it[20],
            is_unlit: it[25].to_bits() != 0,
        }
    }

    /// What it does with light, as `seen` of `surface.wgsl` says.
    pub(crate) fn surface(&self) -> Surface {
        let Self { color, opacity, .. } = *self;
        let metallic = self.metallic.clamp(0.0, 1.0);
        let matt = color * (1.0 - metallic);
        let whole = if self.is_thin { opacity.clamp(0.0, 1.0) } else { 1.0 };
        let through = color * self.transmission.max(0.0);
        Surface {
            normal: self.normal,
            matt,
            reflection: Vec3::splat(self.shine).lerp(color, metallic),
            roughness: self.roughness.clamp(MIN_ROUGHNESS, 1.0),
            through: if self.is_thin { matt * GOES_THROUGH } else { through },
            glow: if self.is_unlit { color } else { self.glow },
            opacity: if opacity < self.cutoff { 0.0 } else { whole },
            is_unlit: self.is_unlit,
            sheen: self.sheen,
            open: self.open.clamp(0.0, 1.0),
            reflectivity: self.reflectivity.max(0.0),
        }
    }
}

pub(crate) fn plain(color: Vec3, normal: Vec3) -> Surface {
    Surface {
        normal,
        matt: color,
        reflection: Vec3::ZERO,
        roughness: 1.0,
        through: Vec3::ZERO,
        glow: Vec3::ZERO,
        opacity: 1.0,
        is_unlit: false,
        sheen: Vec3::ZERO,
        open: 1.0,
        reflectivity: 0.0,
    }
}

/// How the texture lies on a triangle: where its U and its V grow.
pub(crate) type Slopes = [Vec3; 2];

/// How a model looks. `normal` looks away from its front, and `is_front` says which side is seen.
pub(crate) fn of_material(
    (model, material): (&forja_assets::Model, &forja_assets::Material),
    (uv, color, tint): (Vec2, Vec4, Vec3),
    (normal, slopes, is_front): (Vec3, Slopes, bool),
) -> Looks {
    let read = |image: Option<TextureUse>, is_color: bool| {
        let found = image.and_then(|it| Some((model.textures.get(it.index)?, it)));
        found.map_or(Vec4::ONE, |(texture, image)| look_up(texture, image, uv, is_color))
    };
    let base = read(material.base_texture, true) * Vec4::from(material.base_color) * color;
    let metal_rough = read(material.metal_rough_texture, false);
    let mut looks = normal;
    if material.normal_texture.is_some() {
        let relief = read(material.normal_texture, false).xyz() * 2.0 - 1.0;
        let longest = slopes[0].length().max(slopes[1].length());
        if longest > 0.0 {
            // The green of glTF points up the image, and V goes down.
            let lean = (slopes[0] * relief.x - slopes[1] * relief.y) / longest;
            looks = (lean * material.normal_scale + normal * relief.z).normalize_or(normal);
        }
    }
    let (opacity, cutoff, is_thin) = match material.alpha {
        Alpha::Opaque => (1.0, 0.5, false),
        Alpha::Mask(cutoff) => (base.w, cutoff, false),
        Alpha::Blend => (base.w, 0.0, true),
    };
    Looks {
        opacity,
        cutoff,
        metallic: material.metallic * metal_rough.z,
        roughness: material.roughness * metal_rough.y,
        glow: read(material.emissive_texture, true).xyz() * Vec3::from(material.emissive) * tint,
        is_thin,
        is_unlit: material.unlit,
        ..Looks::plain(base.xyz(), if is_front { looks } else { -looks })
    }
}

/// The colour of a texture, smoothed between its pixels. Many rays in each pixel do the rest.
pub(crate) fn look_up(texture: &Texture, image: TextureUse, uv: Vec2, is_color: bool) -> Vec4 {
    let size = [texture.width as f32, texture.height as f32];
    let at = [uv.x * size[0] - 0.5, uv.y * size[1] - 0.5];
    let texel = |x: f32, y: f32| {
        let column = wrap(x, texture.width, image.wrap_u);
        let row = wrap(y, texture.height, image.wrap_v);
        let start = (row * texture.width as usize + column) * 4;
        let bytes: [u8; 4] = std::array::from_fn(|it| texture.rgba[start + it]);
        let [r, g, b, a] = bytes.map(|it| f32::from(it) / 255.0);
        if is_color { Vec4::new(linear(r), linear(g), linear(b), a) } else { Vec4::new(r, g, b, a) }
    };
    if image.is_pixelated {
        return texel(at[0].round(), at[1].round());
    }
    let [left, top] = at.map(f32::floor);
    let [across, down] = [at[0] - left, at[1] - top];
    let above = texel(left, top).lerp(texel(left + 1.0, top), across);
    let below = texel(left, top + 1.0).lerp(texel(left + 1.0, top + 1.0), across);
    above.lerp(below, down)
}

fn wrap(at: f32, size: u32, wrap: Wrap) -> usize {
    let (at, size) = (at as i64, i64::from(size));
    let at = match wrap {
        Wrap::Repeat => at.rem_euclid(size),
        Wrap::Clamp => at.clamp(0, size - 1),
        Wrap::Mirror => {
            let turn = at.rem_euclid(2 * size);
            turn.min(2 * size - 1 - turn)
        }
    };
    at as usize
}

/// From sRGB to light.
fn linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

/// The light that comes from a direction where there is nothing, as `sky_from` of `light.wgsl` says
/// for a direction alone. Without a sky it is the one from all sides.
pub fn environment(frame: &Frame, toward: Vec3) -> Vec3 {
    let Some(sky) = &frame.sky else { return frame.sun.ambient.into() };
    let [top, horizon, ground] = sky_shares(toward);
    Vec3::from(sky.top) * top + Vec3::from(sky.horizon) * horizon + Vec3::from(sky.ground) * ground
}

/// How much of the top, the horizon and the ground of a sky there is in a direction.
pub(crate) fn sky_shares(toward: Vec3) -> [f32; 3] {
    let height = toward.y.clamp(0.0, 1.0).sqrt();
    let above = (0.5 + toward.y / 0.02).clamp(0.0, 1.0);
    [above * height, above * (1.0 - height), 1.0 - above]
}

impl Surface {
    pub(crate) fn without_shine(self) -> Self {
        Self { reflection: Vec3::ZERO, sheen: Vec3::ZERO, reflectivity: 0.0, ..self }
    }

    /// The share of a light from `toward` that goes to `eye`, times how much the surface faces it.
    /// A white surface without shine that looks at the light sends all of it.
    pub(crate) fn sends(&self, toward: Vec3, eye: Vec3) -> Vec3 {
        self.sends_wide(toward, eye, 0.0)
    }

    /// The same for a light of a `width`, half of its size as a part of how far it is. It spreads the
    /// highlight as `wide_highlight` of `light.wgsl` says.
    pub(crate) fn sends_wide(&self, toward: Vec3, eye: Vec3, width: f32) -> Vec3 {
        let facing = self.normal.dot(toward);
        if facing <= 0.0 {
            return self.through * -facing;
        }
        (self.matt + self.highlight(toward, eye, width) + self.fuzz(toward, eye)) * facing
    }

    /// The same before [`Self::sends_wide`] counts how much it faces the light, and what comes through it from its
    /// other side.
    pub(crate) fn parts(&self, toward: Vec3, eye: Vec3, width: f32) -> (Vec3, Vec3) {
        (self.matt + self.highlight(toward, eye, width) + self.fuzz(toward, eye), self.through)
    }

    /// The sheen of Estevez and Kulla, times pi, as in `sheen.wgsl`.
    fn fuzz(&self, toward: Vec3, eye: Vec3) -> Vec3 {
        if self.sheen == Vec3::ZERO {
            return Vec3::ZERO;
        }
        let share = |it: Vec3| self.normal.dot(it).clamp(0.0, 1.0);
        let (to_half, to_light, to_eye) =
            (share((eye + toward).normalize_or(self.normal)), share(toward), share(eye));
        let sharp = 1.0 / FUZZ_WIDTH;
        let spread = (2.0 + sharp) * (1.0 - to_half * to_half).powf(sharp / 2.0) / 2.0;
        self.sheen * (spread / (4.0 * (to_light + to_eye - to_light * to_eye).max(0.05)))
    }

    /// The share of a light from all sides, instead of one from the sun or a lamp, that goes to `eye`.
    fn sends_of_all(&self, toward: Vec3, eye: Vec3) -> Vec3 {
        if self.reflectivity > 0.0 && self.normal.dot(toward) > 0.0 {
            let mirror = Self { reflection: Vec3::ONE, ..*self };
            let shine = mirror.highlight(toward, eye, 0.0) * self.reflectivity;
            let sent = self.matt + shine + self.fuzz(toward, eye);
            return sent * self.normal.dot(toward) * self.open;
        }
        self.sends(toward, eye) * self.open
    }

    /// The share that it sends back of a light from all sides, unless some comes through it.
    pub(crate) fn sent_of_all(&self) -> Option<Vec3> {
        (self.through == Vec3::ZERO)
            .then(|| (self.matt + self.reflection).min(Vec3::ONE) * self.open)
    }

    /// GGX with the height-correlated Smith term, times pi.
    fn highlight(&self, toward: Vec3, eye: Vec3, width: f32) -> Vec3 {
        if self.reflection == Vec3::ZERO {
            return Vec3::ZERO;
        }
        let half = (toward + eye).normalize_or(self.normal);
        let to_light = self.normal.dot(toward).max(0.0);
        let to_eye = self.normal.dot(eye).max(1e-4);
        let to_half = self.normal.dot(half).max(0.0);
        let a2 = (self.roughness.powi(2) + width / 2.0).min(1.0).powi(2);
        // The same as `to_half² (a2 - 1) + 1`, without its loss of precision near 1.
        let spread = a2 * to_half * to_half + self.normal.cross(half).length_squared();
        let hidden = to_light * (to_eye * to_eye * (1.0 - a2) + a2).sqrt()
            + to_eye * (to_light * to_light * (1.0 - a2) + a2).sqrt();
        let grazing = (1.0 - eye.dot(half).max(0.0)).powi(5);
        let fresnel = self.reflection + (1.0 - self.reflection) * grazing;
        fresnel * (a2 / (spread * spread) * 0.5 / hidden.max(1e-4))
    }

    /// A direction from which light may come, and by how much to multiply it. Nothing for light that
    /// is lost.
    pub(crate) fn choose(&self, eye: Vec3, chance: &mut Chance) -> Option<(Vec3, Vec3)> {
        let to_eye = self.normal.dot(eye).max(1e-4);
        let shine = self.reflection + (1.0 - self.reflection) * (1.0 - to_eye).powi(5);
        let has_shine = self.reflection != Vec3::ZERO || self.reflectivity > 0.0;
        let weights = [
            (self.matt + self.sheen).max_element(),
            if has_shine { shine.max_element().max(0.1) } else { 0.0 },
            self.through.max_element(),
        ];
        let all: f32 = weights.iter().sum();
        if all <= 0.0 {
            return None;
        }
        let shares = weights.map(|it| it / all);
        let pick = chance.part();
        let toward = if pick < shares[0] {
            chance.around(self.normal)
        } else if pick < shares[0] + shares[1] {
            let half = self.facet(eye, chance);
            half * (2.0 * eye.dot(half)) - eye
        } else {
            chance.around(-self.normal)
        };
        let facing = self.normal.dot(toward);
        let likely = if facing > 0.0 {
            shares[0] * facing / PI + shares[1] * self.likely_facet(toward, eye)
        } else {
            shares[2] * -facing / PI
        };
        let sent = self.sends_of_all(toward, eye) / PI;
        (likely > 0.0 && sent.max_element() > 0.0).then(|| (toward, sent / likely))
    }

    /// One of the tiny mirrors that `eye` sees, as Eric Heitz chooses it (JCGT 2018).
    fn facet(&self, eye: Vec3, chance: &mut Chance) -> Vec3 {
        let a = self.roughness * self.roughness;
        let (across, up) = self.normal.any_orthonormal_pair();
        let to_eye = eye.dot(self.normal).max(1e-4);
        let view = Vec3::new(eye.dot(across) * a, eye.dot(up) * a, to_eye).normalize();
        let first = Vec3::new(-view.y, view.x, 0.0).normalize_or(Vec3::X);
        let second = view.cross(first);
        let (radius, angle) = (chance.part().sqrt(), chance.part() * TAU);
        let x = radius * angle.cos();
        let part = 0.5 * (1.0 + view.z);
        let y = (1.0 - part) * (1.0 - x * x).max(0.0).sqrt() + part * radius * angle.sin();
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        let found = first * x + second * y + view * z;
        let half = Vec3::new(found.x * a, found.y * a, found.z.max(1e-6)).normalize();
        across * half.x + up * half.y + self.normal * half.z
    }

    /// How likely [`Self::facet`] sends a ray to `toward`.
    fn likely_facet(&self, toward: Vec3, eye: Vec3) -> f32 {
        let half = (toward + eye).normalize_or(self.normal);
        let to_eye = self.normal.dot(eye).max(1e-4);
        let to_half = self.normal.dot(half).max(0.0);
        let a2 = self.roughness.powi(4);
        let spread = a2 * to_half * to_half + self.normal.cross(half).length_squared();
        let seen = 2.0 / (to_eye + (a2 + (1.0 - a2) * to_eye * to_eye).sqrt());
        seen * a2 / (PI * spread * spread) / 4.0
    }
}
