use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use forja_assets::{AssetError, Model, Rig, in_parallel};
use forja_core::{Form, Forms};
use forja_made::{Made, MadeError, Solid};
use forja_schema::{Diagnostic, Motion, Scene, limit};
use serde_json::{Value, json};

use crate::envelope::Envelope;

/// Most memory all the models of a scene take: animations in the computer, the rest in the graphics
/// card.
const MAX_SCENE_BYTES: usize = 1024 * 1024 * 1024;
/// Most materials, and most textures, of all the models of a scene. Drivers fail with too many.
const MAX_SCENE_PIECES: usize = 1024;
/// Models with mistakes reported at once. Reading each may take a second.
const MAX_BAD_MODELS: usize = 5;

/// Most animations, shapes or bones of a model that a message names.
const MAX_NAMED: usize = 20;

/// What the models read so far take.
#[derive(Default)]
struct Total {
    bytes: usize,
    materials: usize,
    textures: usize,
}

/// Most triangles of what a program describes, unless its name asks for others.
const MADE_TRIANGLES: f32 = 500_000.0;

/// Reads a model, or makes it when its file is a program. `rock.made?seed=3&triangles=100000` is
/// another rock of the same kind, with fewer triangles.
fn load(folder: &Path, file: &str) -> Result<Model, AssetError> {
    if !is_made(file) {
        return Model::load(folder, file);
    }
    read_made(folder, file)?.model(triangles_of(file)).map_err(mistake)
}

/// How many triangles draw what a program describes.
fn triangles_of(file: &str) -> usize {
    wanted_in(file, "triangles", MADE_TRIANGLES).clamp(0.0, 2_000_000.0) as usize
}

fn is_made(file: &str) -> bool {
    file.split('?').next().is_some_and(|name| name.ends_with(".made"))
}

/// The number that the name of a file asks for after its `?`.
fn wanted_in(file: &str, key: &str, usual: f32) -> f32 {
    let (_, wanted) = file.split_once('?').unwrap_or_default();
    let found = wanted.split('&').find_map(|it| it.strip_prefix(key)?.strip_prefix('='));
    found.and_then(|it| it.parse().ok()).unwrap_or(usual)
}

fn read_made(folder: &Path, file: &str) -> Result<Made, AssetError> {
    let name = file.split('?').next().unwrap_or_default();
    let bytes = forja_files::read(&folder.join(name), 1024 * 1024)
        .map_err(|it| AssetError { message: it.to_string(), fix: "Write the file." })?;
    let text = String::from_utf8_lossy(&bytes);
    Made::read(&text, wanted_in(file, "seed", 0.0)).map_err(mistake)
}

fn mistake(found: MadeError) -> AssetError {
    let line = found.line.map(|line| format!("line {line}: ")).unwrap_or_default();
    AssetError {
        message: format!("{line}{}. {}", found.message, found.fix),
        fix: "Read docs/made.md.",
    }
}

/// What the models of `scenes`, beside `path`, collide with. Each one is made when something needs it.
pub(crate) fn forms_of<'a>(path: &str, scenes: impl Iterator<Item = &'a Scene>) -> Forms {
    let folder = Path::new(path).parent().unwrap_or(Path::new("")).to_path_buf();
    let mut forms = Forms::default();
    let files: BTreeSet<_> = scenes.flat_map(|scene| scene.models.values()).collect();
    for file in files.into_iter().filter(|file| is_made(file)) {
        let (folder, name) = (folder.clone(), file.clone());
        forms.insert(file.clone(), move || form_of(&folder, &name).map_err(|it| it.message));
    }
    forms
}

fn form_of(folder: &Path, file: &str) -> Result<Form, AssetError> {
    /// What is smaller than this share of its longest side makes no solid.
    const DETAIL: f32 = 0.005;
    let made = read_made(folder, file)?;
    let Solid { bounds, corners, triangles } = made.solid(triangles_of(file)).map_err(mistake)?;
    let [low, high] = bounds;
    let width = (high - low).max_element() * DETAIL;
    Ok(Form::new(bounds, (corners, triangles), move |places| made.distances(places, width)))
}

/// Makes what the entities of the scene at `path` collide with, so that the game does not wait for it.
pub(crate) fn make_forms(path: &str, scene: &Scene, forms: &Forms) -> Result<(), Envelope> {
    let solid = scene.entities.iter().filter_map(|entity| {
        let physics = entity.physics.as_ref().filter(|it| it.as_model)?;
        Some((entity.model.as_ref()?, physics.motion == Motion::Dynamic))
    });
    let solid: Vec<_> = solid.collect::<BTreeSet<_>>().into_iter().collect();
    let mut found: Vec<_> = in_parallel(&solid, |(name, falls)| {
        let why = match forms.get(scene.models.get(*name)?)? {
            Ok(form) if !falls || !form.parts().is_empty() => return None,
            Ok(_) => "it is too thin for something dynamic",
            Err(why) => why,
        };
        let fix = "Read docs/made.md.";
        Some(Diagnostic::new("bad_model", format!("models.{name}"), why, fix))
    })
    .into_iter()
    .flatten()
    .collect();
    limit(&mut found);
    if found.is_empty() { Ok(()) } else { Err(Envelope::bad_file(path, &found)) }
}

/// Reads every model of the scene at `path`.
pub(crate) fn load_models(path: &str, scene: &Scene) -> Result<BTreeMap<String, Model>, Envelope> {
    let folder = Path::new(path).parent().unwrap_or(Path::new(""));
    let mut models = BTreeMap::new();
    let mut found = Vec::new();
    let mut total = Total::default();
    let files: Vec<_> = scene.models.iter().collect();
    // One that no longer fits is read again below, where its mistake is told.
    let (bytes, bad) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let read = in_parallel(&files, |(_, file)| {
        let is_over = bytes.load(Ordering::Relaxed) > MAX_SCENE_BYTES
            || bad.load(Ordering::Relaxed) >= MAX_BAD_MODELS;
        (!is_over).then(|| {
            let model = load(folder, file);
            match &model {
                Ok(model) => drop(bytes.fetch_add(model.graphics_bytes(), Ordering::Relaxed)),
                Err(_) => drop(bad.fetch_add(1, Ordering::Relaxed)),
            }
            model
        })
    });
    for ((name, file), model) in files.into_iter().zip(read) {
        let at = format!("models.{name}");
        match model.unwrap_or_else(|| load(folder, file)) {
            Ok(model) => {
                if let Some(limit) = total.add(&model) {
                    let fix = "Use fewer models, or simpler ones with smaller textures.";
                    found.push(Diagnostic::new("models_too_large", at, limit, fix));
                    break;
                }
                models.insert(name.clone(), model);
            }
            Err(error) => {
                found.push(Diagnostic::new("bad_model", at, error.message, error.fix));
                if found.len() >= MAX_BAD_MODELS {
                    break;
                }
            }
        }
    }
    if found.is_empty() {
        check_animations(scene, &models, &mut found);
        check_expressions(scene, &models, &mut found);
        check_bones(scene, &models, &mut found);
        limit(&mut found);
    }
    if found.is_empty() { Ok(models) } else { Err(Envelope::bad_file(path, &found)) }
}

/// Finds the entities that start with an animation that their model does not have.
fn check_animations(scene: &Scene, models: &BTreeMap<String, Model>, found: &mut Vec<Diagnostic>) {
    for (index, entity) in scene.entities.iter().enumerate() {
        let Some((animation, name)) = entity.animation.as_ref().zip(entity.model.as_ref()) else {
            continue;
        };
        let rig = models.get(name).and_then(|model| model.rig.as_ref());
        if rig.is_some_and(|rig| rig.has_animation(&animation.name)) {
            continue;
        }
        let names = rig.iter().flat_map(|rig| rig.animations()).map(|(name, _)| name);
        let names: Vec<_> = names.take(MAX_NAMED).collect();
        let has = if names.is_empty() { "no animations".to_string() } else { names.join(", ") };
        found.push(Diagnostic::new(
            "unknown_animation",
            format!("entities[{index}].animation.name"),
            format!("the model `{name}` has {has}, and not `{}`", animation.name),
            "Use a name that `check` shows for the model, or remove `animation`.",
        ));
    }
}

/// Finds the entities whose expression names a shape that their model does not have.
fn check_expressions(scene: &Scene, models: &BTreeMap<String, Model>, found: &mut Vec<Diagnostic>) {
    for (index, entity) in scene.entities.iter().enumerate() {
        let Some(name) = entity.model.as_ref().filter(|_| !entity.expression.is_empty()) else {
            continue;
        };
        let rig = models.get(name).and_then(|model| model.rig.as_ref());
        let shapes = rig.map(Rig::shapes).unwrap_or_default();
        let unknown = entity.expression.keys().find(|shape| !shapes.contains(shape.as_str()));
        let Some(unknown) = unknown else { continue };
        let names: Vec<_> = shapes.into_iter().take(MAX_NAMED).collect();
        let has = if names.is_empty() { "no shapes".to_string() } else { names.join(", ") };
        found.push(Diagnostic::new(
            "unknown_shape",
            format!("entities[{index}].expression.{unknown}"),
            format!("the model `{name}` has {has}, and not `{unknown}`"),
            "Use a name that `check` shows for the model, or remove it.",
        ));
    }
}

/// Finds the cloth and hair worn on a bone that the model of who wears them does not have.
fn check_bones(scene: &Scene, models: &BTreeMap<String, Model>, found: &mut Vec<Diagnostic>) {
    for (index, entity) in scene.entities.iter().enumerate() {
        let worn = entity.worn.as_ref();
        let Some((worn, bone)) = worn.and_then(|worn| Some((worn, worn.bone.as_ref()?))) else {
            continue;
        };
        let wearer = scene.entities.iter().find(|it| it.id == worn.by);
        let Some(name) = wearer.and_then(|it| it.model.as_ref()) else { continue };
        let rig = models.get(name).and_then(|model| model.rig.as_ref());
        let bones = rig.map(Rig::bone_names).unwrap_or_default();
        if bones.contains(bone.as_str()) {
            continue;
        }
        let names: Vec<_> = bones.into_iter().take(MAX_NAMED).collect();
        let has = if names.is_empty() { "no bones".to_string() } else { names.join(", ") };
        found.push(Diagnostic::new(
            "unknown_bone",
            format!("entities[{index}].worn.bone"),
            format!("the model `{name}` has {has}, and not `{bone}`"),
            "Use a name that `check` shows for the model, or remove `bone`.",
        ));
    }
}

impl Total {
    /// Counts a model and says which limit it goes above.
    fn add(&mut self, model: &Model) -> Option<String> {
        let animations = model.rig.as_ref().map_or(0, Rig::animation_bytes);
        self.bytes = self.bytes.saturating_add(model.graphics_bytes()).saturating_add(animations);
        self.materials = self.materials.saturating_add(model.meshes.len());
        self.textures = self.textures.saturating_add(model.textures.len());
        if self.bytes > MAX_SCENE_BYTES {
            return Some(format!(
                "up to this one, the models take more than {MAX_SCENE_BYTES} bytes once loaded"
            ));
        }
        (self.materials.max(self.textures) > MAX_SCENE_PIECES).then(|| {
            format!(
                "up to this one, the models have more than {MAX_SCENE_PIECES} materials or textures"
            )
        })
    }
}

/// What helps to choose the size of the entities that use each model.
pub(crate) fn describe_models(models: &BTreeMap<String, Model>) -> Value {
    let describe = |model: &Model| {
        let [low, high] = model.bounds;
        let sides = model.textures.iter().flat_map(|it| [it.width, it.height]);
        json!({
            "size": (high - low).to_array(),
            "triangles": model.triangles(),
            "materials": model.meshes.len(),
            "textures": model.textures.len(),
            "largest_texture_side": sides.max(),
            "animations": model.rig.iter().flat_map(Rig::animations).collect::<BTreeMap<_, _>>(),
            "shapes": model.rig.as_ref().map(Rig::shapes).unwrap_or_default(),
            "bones": model.rig.as_ref().map(Rig::bone_names).unwrap_or_default(),
            "ignored": model.ignored,
        })
    };
    models.iter().map(|(name, model)| (name.clone(), describe(model))).collect()
}

#[cfg(test)]
mod tests {
    use forja_assets::{Material, Mesh, Texture};

    use super::*;

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn says_what_is_wrong_in_a_model_that_collides() {
        let folder = std::env::temp_dir().join(format!("forja-forms-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let skin = "fn skin(p: vec3f, n: vec3f, open: f32) -> Skin { return Skin(p, 0.5, 0.0); }";
        for (file, shape) in [("good", "ball(p, 1.0)"), ("bad", "bal(p, 1.0)")] {
            let text = format!("fn shape(p: vec3f) -> f32 {{ return {shape}; }}\n{skin}");
            std::fs::write(folder.join(format!("{file}.made")), text).unwrap();
        }
        let path = folder.join("scene.json").display().to_string();
        let answers = ["good.made", "good.made?seed=2", "bad.made", "none.made"].map(|file| {
            let scene = json!({"format": 1, "seed": 1, "background": [0, 0, 0],
                "camera": {"position": [0, 1, 1], "target": [0, 0, 0],
                    "projection": {"kind": "orthographic", "height": 1}},
                "physics": {"space": "3d"}, "models": {"it": file},
                "entities": [{"id": "a", "position": [0, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1],
                    "model": "it", "physics": {"motion": "dynamic", "as_model": true}}]});
            let scene = forja_schema::parse_scene(&scene.to_string()).unwrap();
            let forms = forms_of(&path, std::iter::once(&scene));
            let answer = make_forms(&path, &scene, &forms).err()?.to_json();
            let answer: Value = serde_json::from_str(&answer).unwrap();
            let found = &answer["data"]["diagnostics"][0];
            Some((found["code"].clone(), found["path"].clone()))
        });
        std::fs::remove_dir_all(&folder).unwrap();
        let wrong = Some((json!("bad_model"), json!("models.it")));
        assert_eq!(answers, [None, None, wrong.clone(), wrong]);
    }

    #[test]
    fn all_the_models_of_a_scene_share_the_limits() {
        let mesh = Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
            material: Material::default(),
            shifts: Vec::new(),
        };
        let mut model = Model {
            meshes: vec![mesh; 256],
            textures: Vec::new(),
            rig: None,
            bounds: Default::default(),
            ignored: Vec::new(),
        };
        let mut total = Total::default();
        assert!((0..4).all(|_| total.add(&model).is_none()));
        assert!(total.add(&model).unwrap().contains("1024 materials"));

        let texture = Texture { width: 1, height: 1, rgba: vec![0; MAX_SCENE_BYTES / 4] };
        (model.meshes, model.textures) = (Vec::new(), vec![texture]);
        let mut total = Total::default();
        assert!((0..3).all(|_| total.add(&model).is_none()));
        assert!(total.add(&model).unwrap().contains("bytes"));
    }
}
