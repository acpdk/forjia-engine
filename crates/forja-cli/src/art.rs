use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use forja_assets::{Font, Texture, read_file, read_text, volume_of};
use forja_render::{Art, ImageArt, MaterialArt, PreparedLight, Shapes, SheetArt};
use forja_schema::{Diagnostic, Entity, ImageContent, Projection, Scene, Sheet, limit};

use crate::envelope::Envelope;
use crate::models::load_models;

/// Most memory all the images of a scene take in the graphics card.
const MAX_IMAGE_BYTES: usize = 256 * 1024 * 1024;
/// Images with uneven pixels described at once.
const MAX_UNEVEN: usize = 5;
/// How far from a whole number of pixels an image may be, as a part of a pixel.
const NEARLY_WHOLE: f32 = 0.001;

/// Reads everything that the scene at `path` draws.
pub(crate) fn load_art(path: &str, scene: &Scene) -> Result<Art, Envelope> {
    let mut models = load_models(path, scene)?;
    let folder = Path::new(path).parent().unwrap_or(Path::new(""));
    let mut found = Vec::new();
    let mut sheets = BTreeMap::new();
    let mut bytes = 0_usize;
    for (name, sheet) in &scene.sheets {
        let at = format!("sheets.{name}");
        let Some(art) = load_sheet(folder, &at, sheet, &mut found) else { continue };
        let sizes = [Some(&art.image), art.relief.as_ref()].into_iter().flatten();
        bytes = sizes.map(|it| it.rgba.len()).fold(bytes, usize::saturating_add);
        if bytes > MAX_IMAGE_BYTES {
            found.push(too_large(at));
            break;
        }
        sheets.insert(name.clone(), art);
    }
    load_lands(folder, scene, &mut models, &mut found);
    let materials = load_materials(folder, scene, bytes, &mut found);
    let fonts = load_fonts(folder, scene, &mut found);
    let prepared_light = load_light(folder, scene, &mut found);
    limit(&mut found);
    if found.is_empty() {
        Ok(Art {
            enlarges: false,
            models,
            lands: scene
                .lands
                .iter()
                .filter_map(|(name, it)| Some((format!("land/{name}"), it.read.clone()?)))
                .collect(),
            materials,
            coated_models: coated_models(scene),
            coated_cloths: coated_cloths(scene),
            breaks: scene.entities.iter().any(|entity| entity.breaks.is_some()),
            sheets,
            puppets: scene.puppets.clone(),
            maps: scene.maps.clone(),
            blends: scene
                .entities
                .iter()
                .map(|entity| entity.paint.blend)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            effects: scene.effects.clone(),
            fonts,
            pixels: scene.pixels.clone(),
            screen: scene.screen.clone(),
            looks: scene.look.iter().chain(&scene.other_looks).cloned().collect(),
            prepared_light,
            shows: shows(scene),
            shapes: Shapes::default(),
        })
    } else {
        Err(Envelope::bad_file(path, &found))
    }
}

/// What the entities of a scene are, besides what its files say.
fn shows(scene: &Scene) -> forja_render::Shows {
    let any = |is: fn(&Entity) -> bool| scene.entities.iter().any(is);
    let lamp = |is: fn(&forja_schema::Lamp) -> bool| {
        scene.entities.iter().filter_map(|it| it.lamp.as_ref()).any(is)
    };
    forja_render::Shows {
        water: scene.entities.iter().find_map(|it| it.water.clone()),
        smoke: any(|it| it.smoke.is_some()),
        cloth: any(|it| it.cloth.is_some() && it.material.is_none()),
        hair: scene.entities.iter().find_map(|it| it.hair.clone()),
        lamps: lamp(|it| !it.shadows && !it.flat_shadows),
        lamp_shadows: lamp(|it| it.shadows),
        flat_shadows: lamp(|it| it.flat_shadows),
        rooms: any(|it| it.room),
    }
}

/// Makes a model of each ground, as large as the first entity that shows it.
fn load_lands(
    folder: &Path,
    scene: &Scene,
    models: &mut BTreeMap<String, forja_assets::Model>,
    found: &mut Vec<Diagnostic>,
) {
    for (name, land) in &scene.lands {
        let shown = scene.entities.iter().find(|it| it.land.as_ref() == Some(name));
        let Some(entity) = shown else { continue };
        let colors = land.colors.as_ref().map(|file| Texture::load_png_or_jpeg(folder, file));
        match colors.transpose() {
            Ok(colors) => {
                let model = forja_assets::Model::of_land(colors, entity.size.into());
                models.insert(format!("land/{name}"), model);
            }
            Err(error) => {
                let at = format!("lands.{name}.colors");
                found.push(Diagnostic::new("bad_image", at, error.message, error.fix));
            }
        }
    }
}

fn too_large(at: String) -> Diagnostic {
    Diagnostic::new(
        "images_too_large",
        at,
        format!("up to this one, the images take more than {MAX_IMAGE_BYTES} bytes"),
        "Use fewer or smaller images; each pixel takes 4 bytes.",
    )
}

/// Each model or ground with the material that an entity gives it.
fn coated_models(scene: &Scene) -> BTreeSet<(String, String)> {
    let pairs = scene.entities.iter().filter_map(|entity| {
        let land = || entity.land.as_ref().map(|name| format!("land/{name}"));
        let model = entity.model.clone().or_else(land)?;
        Some((model, entity.material.as_ref()?.name.clone()))
    });
    pairs.collect()
}

/// The materials that an entity with cloth has.
fn coated_cloths(scene: &Scene) -> BTreeSet<String> {
    let cloths = scene.entities.iter().filter(|entity| entity.cloth.is_some());
    cloths.filter_map(|entity| Some(entity.material.as_ref()?.name.clone())).collect()
}

/// Reads the materials and finds the mistakes in them, before anything is drawn.
fn load_materials(
    folder: &Path,
    scene: &Scene,
    mut bytes: usize,
    found: &mut Vec<Diagnostic>,
) -> BTreeMap<String, MaterialArt> {
    let mut materials = BTreeMap::new();
    for (name, material) in &scene.materials {
        let at = format!("materials.{name}");
        let source = match read_text(folder, &material.file) {
            Ok(source) => source,
            Err(error) => {
                found.push(Diagnostic::new("bad_material", at, error.message, error.fix));
                continue;
            }
        };
        let mut images = BTreeMap::new();
        for (name, image) in &material.images {
            let at = format!("{at}.images.{name}");
            let is_color = image.holds == ImageContent::Color;
            match Texture::load_png_or_jpeg(folder, &image.file) {
                Ok(image) => {
                    let first = images.values().next();
                    let size = first.map(|ImageArt { image, .. }| (image.width, image.height));
                    let other = size.filter(|size| *size != (image.width, image.height));
                    if let Some((width, height)) = other {
                        found.push(Diagnostic::new(
                            "images_of_other_sizes",
                            &at,
                            format!(
                                "another image of the material measures {width} x {height} pixels"
                            ),
                            "Give all the images of a material the same size.",
                        ));
                    }
                    bytes = bytes.saturating_add(image.rgba.len());
                    images.insert(name.clone(), ImageArt { image, is_color });
                }
                Err(error) => {
                    found.push(Diagnostic::new("bad_image", &at, error.message, error.fix));
                    // Without it, the file would seem wrong too.
                    let image = Texture { width: 1, height: 1, rgba: vec![u8::MAX; 4] };
                    images.insert(name.clone(), ImageArt { image, is_color });
                }
            }
            if bytes > MAX_IMAGE_BYTES {
                found.push(too_large(at));
                return materials;
            }
        }
        let (numbers, corners) = (material.numbers.clone(), material.corners);
        let (sees_behind, reads_grid) = (material.sees_behind, material.reads_grid);
        let fills = material.fills;
        let art = MaterialArt { source, numbers, images, corners, sees_behind, reads_grid, fills };
        // A browser has no reader of its own, and says the mistake when it draws.
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(mistake) = art.check() {
            let line = mistake.line.map(|line| format!(" line {line}:")).unwrap_or_default();
            found.push(Diagnostic::new(
                "bad_material",
                at,
                format!("{}:{line} {}", material.file, mistake.message),
                "Correct the file: WGSL with `fn surface(at: At, plain: Surface) -> Surface`.",
            ));
        }
        materials.insert(name.clone(), art);
    }
    materials
}

/// Reads the light that `prepare-light` wrote for each look.
fn load_light(
    folder: &Path,
    scene: &Scene,
    found: &mut Vec<Diagnostic>,
) -> BTreeMap<String, Arc<PreparedLight>> {
    let looks = scene.look.iter().map(|it| ("look".to_string(), it));
    let others = scene.other_looks.iter().enumerate();
    let looks = looks.chain(others.map(|(index, it)| (format!("other_looks[{index}]"), it)));
    let mut read = BTreeMap::new();
    for (at, look) in looks {
        let Some(file) = look.prepared_light.as_ref().filter(|it| !read.contains_key(*it)) else {
            continue;
        };
        let light = read_file(folder, file).map_err(|error| error.message);
        let light = light.and_then(|bytes| {
            PreparedLight::from_bytes(&bytes)
                .ok_or_else(|| format!("`{file}` is damaged or of another version of the engine"))
        });
        match light {
            Ok(light) => drop(read.insert(file.clone(), Arc::new(light))),
            Err(message) => found.push(Diagnostic::new(
                "bad_prepared_light",
                format!("{at}.prepared_light"),
                message,
                "Run `prepare-light` with some plays, which writes it.",
            )),
        }
    }
    read
}

/// Reads the fonts, and checks that they have the letters of the texts of the scene.
fn load_fonts(folder: &Path, scene: &Scene, found: &mut Vec<Diagnostic>) -> BTreeMap<String, Font> {
    let mut fonts = BTreeMap::new();
    for (name, file) in &scene.fonts {
        match Font::load(folder, file) {
            Ok(font) => drop(fonts.insert(name.clone(), font)),
            Err(error) => {
                let at = format!("fonts.{name}");
                found.push(Diagnostic::new("bad_font", at, error.message, error.fix));
            }
        }
    }
    let texts =
        scene.texts.iter().map(|(name, it)| (format!("texts.{name}.text"), &it.font, &it.text));
    let labels = scene.entities.iter().enumerate().filter_map(|(index, entity)| {
        let label = entity.label.as_ref()?;
        Some((format!("entities[{index}].label.text"), &label.font, &label.text))
    });
    let menus = scene.menus.iter().flat_map(|(name, menu)| {
        let texts = menu.texts();
        texts.map(move |(at, text)| (format!("menus.{name}.{at}"), &menu.font, text))
    });
    for (at, name, text) in texts.chain(labels).chain(menus) {
        let Some(font) = fonts.get(name) else { continue };
        found.extend(find_missing(font, (&at, name, text)));
    }
    fonts
}

/// The first letter of a text that its font does not have.
pub(crate) fn find_missing(
    font: &Font,
    (at, name, text): (&str, &str, &str),
) -> Option<Diagnostic> {
    let letter = text.chars().find(|it| *it != '\n' && !font.has(*it))?;
    Some(Diagnostic::new(
        "missing_letter",
        at,
        format!("the font `{name}` does not have {letter:?}"),
        "Use a font that has it, or write the text without it.",
    ))
}

/// Reads the images of a sheet and checks that its cells are there. Nothing after a mistake.
fn load_sheet(
    folder: &Path,
    at: &str,
    sheet: &Sheet,
    found: &mut Vec<Diagnostic>,
) -> Option<SheetArt> {
    let before = found.len();
    let mut load = |field: &str, file: &str| {
        let image = Texture::load(folder, file);
        let refuse = |error: forja_assets::AssetError| {
            Diagnostic::new("bad_image", format!("{at}.{field}"), error.message, error.fix)
        };
        image.map_err(|error| found.push(refuse(error))).ok()
    };
    let image = load("image", &sheet.image)?;
    let relief = match &sheet.relief {
        Some(file) => Some(load("relief", file)?),
        None => None,
    };
    if relief.as_ref().is_some_and(|it| (it.width, it.height) != (image.width, image.height)) {
        found.push(Diagnostic::new(
            "relief_of_another_size",
            format!("{at}.relief"),
            format!("`image` measures {} x {} pixels", image.width, image.height),
            "Give both images the same size.",
        ));
    }
    check_cells(at, sheet, &image, found);
    (found.len() == before).then(|| {
        let relief = relief.or_else(|| (sheet.volume > 0.0).then(|| volume_of(&image, sheet)));
        SheetArt { sheet: sheet.clone(), image, relief }
    })
}

fn check_cells(at: &str, sheet: &Sheet, image: &Texture, found: &mut Vec<Diagnostic>) {
    let [width, height] = sheet.cell;
    let count = |side: u32, cell| side.checked_div(cell).filter(|_| side.is_multiple_of(cell));
    let Some((columns, rows)) = count(image.width, width).zip(count(image.height, height)) else {
        found.push(Diagnostic::new(
            "uneven_cells",
            format!("{at}.cell"),
            format!(
                "cells of {width} x {height} do not fill an image of {} x {} pixels",
                image.width, image.height
            ),
            "Correct `cell`, or fill the image with whole cells.",
        ));
        return;
    };
    let cells = columns.saturating_mul(rows);
    for (name, animation) in &sheet.animations {
        if let Some(cell) = animation.cells.iter().find(|cell| **cell >= cells) {
            found.push(Diagnostic::new(
                "unknown_cell",
                format!("{at}.animations.{name}.cells"),
                format!("there is no cell {cell}: the image has {cells}, from 0"),
                "Use the number of a cell, left to right and then top to bottom.",
            ));
        }
    }
}

/// Which images of a pixel art scene start with a size that makes some of their pixels larger than
/// others, and the size that solves it.
pub(crate) fn uneven_images(scene: &Scene) -> Vec<String> {
    let Some(pixels) = &scene.pixels else { return Vec::new() };
    let Projection::Orthographic { height } = scene.camera.projection else { return Vec::new() };
    let pixels_per_metre = pixels.height as f32 / height;
    let uneven = scene.entities.iter().filter_map(|entity| {
        let image = image_size(scene, entity)?;
        let [width, height, _] = entity.size;
        let sides = [(width, image[0]), (height, image[1])];
        let scales = sides.map(|(metres, image)| metres * pixels_per_metre / image);
        let is_whole = |scale: f32| scale >= 0.5 && (scale - scale.round()).abs() < NEARLY_WHOLE;
        if scales.into_iter().all(is_whole) {
            return None;
        }
        let good = image.map(|side| side * scales[0].round().max(1.0) / pixels_per_metre);
        Some(format!(
            "`{}`: a pixel of its image takes {:.2} x {:.2} pixels of the picture, so some look \
             larger than others; a width and height of {} x {} in `size` solve it",
            entity.id, scales[0], scales[1], good[0], good[1]
        ))
    });
    uneven.take(MAX_UNEVEN).collect()
}

/// Width and height in pixels of what an entity shows of a sheet.
fn image_size(scene: &Scene, entity: &Entity) -> Option<[f32; 2]> {
    let (sheet, columns, rows) = match (&entity.sprite, &entity.map) {
        (Some(sprite), _) => (&sprite.sheet, 1, 1),
        (None, Some(map)) => {
            let map = scene.maps.get(map)?;
            let (columns, rows) = map.size();
            (&map.sheet, columns, rows)
        }
        (None, None) => return None,
    };
    let [width, height] = scene.sheets.get(sheet)?.cell;
    Some([width as f32 * columns as f32, height as f32 * rows as f32])
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::letters::letters;

    /// A black PNG.
    fn image(width: u8, height: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width.into(), height.into());
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        let row = [0, 0, 0].repeat(width.into());
        writer.write_image_data(&row.repeat(height.into())).unwrap();
        writer.finish().unwrap();
        bytes
    }

    fn scene() -> Value {
        json!({
            "format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 4}},
            "pixels": {"width": 64, "height": 32},
            "sheets": {"a": {"image": "a.png", "cell": [4, 4],
                             "animations": {"still": {"cells": [0, 1]}}}},
            "maps": {"m": {"sheet": "a", "legend": {"#": "still"}, "rows": ["#.", ".#", "##"]}},
            "entities": [
                {"id": "hero", "position": [0, 0, 0], "size": [0.5, 0.5, 1], "color": [1, 1, 1],
                 "sprite": {"sheet": "a", "animation": "still"}},
                {"id": "level", "position": [0, 0, -1], "size": [2, 3, 1], "color": [1, 1, 1],
                 "map": "m"}]
        })
    }

    fn with(pointer: &str, value: Value) -> Scene {
        let mut scene = scene();
        *scene.pointer_mut(pointer).unwrap() = value;
        forja_schema::parse_scene(&scene.to_string()).unwrap()
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn says_which_font_is_wrong_and_which_letter_it_does_not_have() {
        let folder = std::env::temp_dir().join(format!("forja-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("good.ttf"), letters()).unwrap();
        std::fs::write(folder.join("cut.ttf"), &letters()[..40]).unwrap();
        let path = folder.join("scene.json");
        let answers = [
            ("good.ttf", "oO\n+", "o"),
            ("cut.ttf", "o", "o"),
            ("good.ttf", "oh", "o"),
            ("good.ttf", "o", "o\nh"),
        ]
        .map(|it| {
            let mut scene = scene();
            for field in ["sheets", "maps", "entities"] {
                scene[field] = if field == "entities" { json!([]) } else { json!({}) };
            }
            scene["fonts"] = json!({"f": it.0});
            scene["texts"] = json!({"t": {"text": it.1, "font": "f", "place": "top", "size": 0.1}});
            scene["entities"] = json!([{"id": "a", "position": [0, 0, 0], "size": [1, 1, 1],
                "color": [1, 1, 1], "label": {"text": it.2, "font": "f", "size": 0.1}}]);
            let scene = forja_schema::parse_scene(&scene.to_string()).unwrap();
            let answer = load_art(path.to_str().unwrap(), &scene).err()?.to_json();
            let answer: Value = serde_json::from_str(&answer).unwrap();
            let found = &answer["data"]["diagnostics"][0];
            Some((found["code"].clone(), found["path"].clone()))
        });
        std::fs::remove_dir_all(&folder).unwrap();
        let wrong = |code: &str, path: &str| Some((json!(code), json!(path)));
        let expected = [
            None,
            wrong("bad_font", "fonts.f"),
            wrong("missing_letter", "texts.t.text"),
            wrong("missing_letter", "entities[0].label.text"),
        ];
        assert_eq!(answers, expected);
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn says_which_material_is_wrong_and_in_which_line() {
        let folder = std::env::temp_dir().join(format!("forja-materials-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let begin = "fn surface(at: At, plain: Surface) -> Surface {\n";
        std::fs::write(folder.join("good.wgsl"), format!("{begin}return plain; }}")).unwrap();
        std::fs::write(folder.join("bad.wgsl"), format!("{begin}return plane; }}")).unwrap();
        let path = folder.join("scene.json");
        let answers = ["good.wgsl", "bad.wgsl", "none.wgsl", "../good.wgsl"].map(|file| {
            let scene = with("/seed", json!(1));
            let materials = serde_json::from_value(json!({"m": {"file": file}})).unwrap();
            let scene = Scene {
                materials,
                sheets: BTreeMap::new(),
                maps: BTreeMap::new(),
                entities: Vec::new(),
                ..scene
            };
            let answer = load_art(path.to_str().unwrap(), &scene).err()?.to_json();
            let answer: Value = serde_json::from_str(&answer).unwrap();
            Some(answer["data"]["diagnostics"][0].clone())
        });
        std::fs::remove_dir_all(&folder).unwrap();
        let [good, bad, none, outside] = answers;
        assert_eq!(good, None);
        assert!(bad.unwrap()["message"].as_str().unwrap().starts_with("bad.wgsl: line 2: "));
        for found in [none, outside] {
            let found = found.unwrap();
            assert_eq!(
                (&found["code"], &found["path"]),
                (&json!("bad_material"), &json!("materials.m"))
            );
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn the_examples_have_no_mistakes() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut count = 0;
        for example in std::fs::read_dir(folder).unwrap() {
            let path = example.unwrap().path().join("scene.json");
            let Ok(scene) = std::fs::read_to_string(&path) else { continue };
            let scene = forja_schema::parse_scene(&scene).unwrap();
            let mistake = load_art(path.to_str().unwrap(), &scene).err();
            assert_eq!(mistake.map(|it| it.to_json()), None);
            count += 1;
        }
        assert!(count > 0);
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn says_which_image_of_a_material_is_wrong() {
        let folder =
            std::env::temp_dir().join(format!("forja-material-images-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (file, width) in [("a.png", 16), ("b.png", 16), ("wide.png", 32)] {
            std::fs::write(folder.join(file), image(width, 8)).unwrap();
        }
        let photo = include_bytes!("../../forja-assets/tests/images/red.jpg");
        std::fs::write(folder.join("photo.jpg"), photo).unwrap();
        let source = "fn surface(at: At, plain: Surface) -> Surface {
            var out = plain;
            out.color = image_at(one, soft, at.uv).rgb * numbers_at(two, soft, at.uv).r;
            return out; }";
        std::fs::write(folder.join("m.wgsl"), source).unwrap();
        let path = folder.join("scene.json");
        let answers = ["b.png", "photo.jpg", "wide.png", "none.png"].map(|file| {
            let two = json!({"file": file, "holds": "numbers"});
            let images = json!({"one": {"file": "a.png"}, "two": two});
            let materials = json!({"m": {"file": "m.wgsl", "images": images}});
            let scene = Scene {
                materials: serde_json::from_value(materials).unwrap(),
                sheets: BTreeMap::new(),
                maps: BTreeMap::new(),
                entities: Vec::new(),
                ..with("/seed", json!(1))
            };
            let answer = load_art(path.to_str().unwrap(), &scene).err()?.to_json();
            let answer: Value = serde_json::from_str(&answer).unwrap();
            let found = &answer["data"]["diagnostics"];
            assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
            assert_eq!(found[0]["path"], "materials.m.images.two");
            Some(found[0]["code"].clone())
        });
        std::fs::remove_dir_all(&folder).unwrap();
        let wrong = ["images_of_other_sizes", "bad_image"].map(|code| Some(json!(code)));
        assert_eq!(answers[..2], [None, None]);
        assert_eq!(answers[2..], wrong);
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn says_which_image_is_wrong_and_why() {
        let folder = std::env::temp_dir().join(format!("forja-art-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (file, width) in [("a.png", 8), ("odd.png", 9)] {
            std::fs::write(folder.join(file), image(width, 4)).unwrap();
        }
        std::fs::write(folder.join("a.jpg"), [0xFF, 0xD8, 0xFF]).unwrap();
        std::fs::write(folder.join("cut.png"), &image(8, 4)[..40]).unwrap();
        let path = folder.join("scene.json");
        let load = |scene: &Scene| load_art(path.to_str().unwrap(), scene);

        let sheet = |field: &str, value: Value| {
            let mut sheet = scene()["sheets"]["a"].clone();
            sheet[field] = value;
            with("/sheets/a", sheet)
        };
        let good = load(&sheet("relief", json!("a.png")));
        let swollen = load(&sheet("volume", json!(1)));
        let flat = load(&sheet("lit", json!(true)));
        let cases = [
            ("image", json!("none.png"), "bad_image", "sheets.a.image"),
            ("image", json!("../a.png"), "bad_image", "sheets.a.image"),
            ("image", json!("a.jpg"), "bad_image", "sheets.a.image"),
            ("image", json!("cut.png"), "bad_image", "sheets.a.image"),
            ("image", json!("odd.png"), "uneven_cells", "sheets.a.cell"),
            ("relief", json!("none.png"), "bad_image", "sheets.a.relief"),
            ("relief", json!("odd.png"), "relief_of_another_size", "sheets.a.relief"),
            ("cell", json!([8, 4]), "unknown_cell", "sheets.a.animations.still.cells"),
        ];
        let answers = cases.map(|(field, value, code, at)| {
            let answer = load(&sheet(field, value)).unwrap_err().to_json();
            (serde_json::from_str::<Value>(&answer).unwrap(), code, at)
        });
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(good.ok().unwrap().sheets["a"].relief.is_some());
        assert!(swollen.ok().unwrap().sheets["a"].relief.is_some(), "made from the drawing");
        assert!(flat.ok().unwrap().sheets["a"].relief.is_none());
        for (answer, code, at) in answers {
            let found = &answer["data"]["diagnostics"];
            assert_eq!((&found[0]["code"], &found[0]["path"]), (&json!(code), &json!(at)));
            assert_eq!(found.as_array().unwrap().len(), 1, "{answer}");
        }
    }

    #[test]
    fn warns_of_images_whose_pixels_do_not_fit_the_picture() {
        assert_eq!(uneven_images(&with("/seed", json!(2))), [""; 0]);
        assert_eq!(uneven_images(&with("/entities/0/size", json!([1, 1, 1]))), [""; 0], "doubled");
        for size in [json!([0.6, 0.5, 1]), json!([0.5, 0.7, 1]), json!([0.1, 0.1, 1])] {
            let warnings = uneven_images(&with("/entities/0/size", size));
            assert!(warnings[0].starts_with("`hero`") && warnings[0].contains("0.5 x 0.5"));
        }
        let warnings = uneven_images(&with("/entities/1/size", json!([2, 2, 1])));
        assert!(warnings[0].starts_with("`level`") && warnings[0].contains("2 x 3"));
    }
}
