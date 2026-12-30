use forja_assets::{Mesh, Model};
use forja_core::Vec3;
#[cfg(not(target_arch = "wasm32"))]
use forja_render::Image;
#[cfg(not(target_arch = "wasm32"))]
use serde_json::{Value, json};

/// Most pixels of a texture that count for its mean colour.
const MAX_COUNTED: usize = 1 << 16;
/// Weight of red, green and blue in how bright a colour looks.
#[cfg(not(target_arch = "wasm32"))]
const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// The light of a colour in sRGB bytes.
#[allow(clippy::disallowed_methods, reason = "the simulation never reads it")]
fn light_of([red, green, blue, _]: &[u8; 4]) -> Vec3 {
    let light = |byte: &u8| {
        let part = f32::from(*byte) / 255.0;
        if part < 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
    };
    Vec3::new(light(red), light(green), light(blue))
}

fn mean(colors: impl Iterator<Item = Vec3>) -> Vec3 {
    let (sum, count) = colors.fold((Vec3::ZERO, 0.0), |(sum, count), it| (sum + it, count + 1.0));
    sum / f32::max(count, 1.0)
}

/// With three decimals, which is more than an eye tells.
fn rounded(color: Vec3) -> [f64; 3] {
    color.to_array().map(|it| (f64::from(it) * 1000.0).round() / 1000.0)
}

/// The share of the light of each colour that a surface sends back, without its holes.
fn surface_color(model: &Model, mesh: &Mesh) -> Vec3 {
    let [red, green, blue, _] = mesh.material.base_color;
    let corners = mesh.vertices.iter().map(|it| {
        let [red, green, blue, _] = it.color.map(|part| f32::from(part) / f32::from(u16::MAX));
        Vec3::new(red, green, blue)
    });
    let texture = mesh.material.base_texture.as_ref().and_then(|it| model.textures.get(it.index));
    let texture = texture.map_or(Vec3::ONE, |texture| {
        let step = (texture.rgba.len() / 4).div_ceil(MAX_COUNTED).max(1);
        let (pixels, _) = texture.rgba.as_chunks::<4>();
        mean(pixels.iter().step_by(step).filter(|it| it[3] > 127).map(light_of))
    });
    Vec3::new(red, green, blue) * mean(corners) * texture
}

/// The mean colour of each material of a model.
pub(crate) fn describe_surfaces(model: &Model) -> Vec<[f64; 3]> {
    model.meshes.iter().map(|mesh| rounded(surface_color(model, mesh))).collect()
}

/// What an agent needs to judge the light of a picture without looking at it: the share of pixels that
/// lost their shape because they are white or black, and the mean light of the darkest quarter, of the
/// half in the middle and of the brightest quarter.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn describe_picture(image: &Image) -> Value {
    let (pixels, _) = image.rgba.as_chunks::<4>();
    let share = |is_one: fn(&u8) -> bool| {
        let found = pixels.iter().filter(|it| it.iter().take(3).all(is_one)).count();
        (found as f64 / pixels.len().max(1) as f64 * 1000.0).round() / 1000.0
    };
    let mut lights: Vec<Vec3> = pixels.iter().map(light_of).collect();
    lights.sort_by(|a, b| a.dot(LUMINANCE).total_cmp(&b.dot(LUMINANCE)));
    let (dark, rest) = lights.split_at(lights.len() / 4);
    let (middle, bright) = rest.split_at(rest.len().saturating_sub(dark.len()));
    let part = |some: &[Vec3]| rounded(mean(some.iter().copied()));
    json!({
        "white": share(|it| *it >= 254),
        "black": share(|it| *it <= 1),
        "dark": part(dark),
        "middle": part(middle),
        "bright": part(bright),
    })
}

#[cfg(test)]
mod tests {
    use forja_assets::{Material, Texture, TextureUse, Vertex, Wrap};

    use super::*;

    #[test]
    fn a_surface_has_the_mean_colour_of_its_texture_without_the_holes() {
        let corner = Vertex {
            position: Vec3::ZERO,
            normal: Vec3::Y,
            uv: [0.0; 2],
            color: [u16::MAX, u16::MAX / 2, u16::MAX, u16::MAX],
            bones: [0; 4],
            weights: [0; 4],
        };
        let (wrap_u, wrap_v) = (Wrap::Repeat, Wrap::Repeat);
        let base_texture = Some(TextureUse { index: 0, wrap_u, wrap_v, is_pixelated: false });
        let material =
            Material { base_color: [0.5, 1.0, 1.0, 1.0], base_texture, ..Material::default() };
        let mesh =
            Mesh { vertices: vec![corner], indices: vec![0; 3], material, shifts: Vec::new() };
        let rgba = vec![255, 255, 0, 255, 255, 255, 255, 255, 0, 0, 0, 0];
        let model = Model {
            meshes: vec![mesh],
            textures: vec![std::sync::Arc::new(Texture { width: 3, height: 1, rgba })],
            bounds: [Vec3::ZERO; 2],
            rig: None,
            ignored: Vec::new(),
        };
        assert_eq!(describe_surfaces(&model), [[0.5, 0.5, 0.5]]);
    }

    #[test]
    fn a_picture_says_what_it_lost_and_the_colour_of_its_shadows_and_lights() {
        let [black, dark, middle, white] =
            [[0, 0, 0, 255], [0, 0, 188, 255], [188, 188, 188, 255], [255; 4]];
        let rgba = [white, middle, black, dark].concat();
        let found = describe_picture(&Image { width: 2, height: 2, rgba });
        assert_eq!((&found["white"], &found["black"]), (&json!(0.25), &json!(0.25)));
        assert_eq!(found["dark"], json!([0.0, 0.0, 0.0]));
        assert_eq!(found["bright"], json!([1.0, 1.0, 1.0]));
        assert_eq!(found["middle"], json!([0.251, 0.251, 0.503]));
    }
}
