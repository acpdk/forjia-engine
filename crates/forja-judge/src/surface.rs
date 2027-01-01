use std::f32::consts::{PI, TAU};

use forja_assets::{Alpha, Texture, TextureUse, Wrap};
use forja_render::Frame;
use glam::{Vec2, Vec3, Vec4, Vec4Swizzles};

use crate::chance::Chance;

// The numbers of `model.wgsl`.
const PLAIN_REFLECTION: f32 = 0.04;
const GOES_THROUGH: f32 = 0.5;
const MIN_ROUGHNESS: f32 = 0.05;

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
    }
}

/// How the texture lies on a triangle: where its U and its V grow.
pub(crate) type Slopes = [Vec3; 2];

/// The surface of a model. `normal` looks away from its front, and `is_front` says which side is seen.
pub(crate) fn of_material(
    (model, material): (&forja_assets::Model, &forja_assets::Material),
    (uv, color, tint): (Vec2, Vec4, Vec3),
    (normal, slopes, is_front): (Vec3, Slopes, bool),
) -> Surface {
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
    let (opacity, is_thin) = match material.alpha {
        Alpha::Opaque => (1.0, false),
        Alpha::Mask(cutoff) => (if base.w < cutoff { 0.0 } else { 1.0 }, false),
        Alpha::Blend => (base.w.clamp(0.0, 1.0), true),
    };
    let base = base.xyz();
    let metallic = (material.metallic * metal_rough.z).clamp(0.0, 1.0);
    let matt = base * (1.0 - metallic);
    let glow = read(material.emissive_texture, true).xyz() * Vec3::from(material.emissive) * tint;
    Surface {
        normal: if is_front { looks } else { -looks },
        matt,
        reflection: Vec3::splat(PLAIN_REFLECTION).lerp(base, metallic),
        roughness: (material.roughness * metal_rough.y).clamp(MIN_ROUGHNESS, 1.0),
        through: if is_thin { matt * GOES_THROUGH } else { Vec3::ZERO },
        glow: if material.unlit { base } else { glow },
        opacity,
        is_unlit: material.unlit,
    }
}

/// The colour of a texture, smoothed between its pixels. Many rays in each pixel do the rest.
fn look_up(texture: &Texture, image: TextureUse, uv: Vec2, is_color: bool) -> Vec4 {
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
        (self.matt + self.highlight(toward, eye, width)) * facing
    }

    /// The share that it sends back of a light from all sides, unless some comes through it.
    pub(crate) fn sent_of_all(&self) -> Option<Vec3> {
        (self.through == Vec3::ZERO).then(|| (self.matt + self.reflection).min(Vec3::ONE))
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
        let has_shine = self.reflection != Vec3::ZERO;
        let weights = [
            self.matt.max_element(),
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
        let sent = self.sends(toward, eye) / PI;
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
