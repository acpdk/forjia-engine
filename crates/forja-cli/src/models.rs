use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use forja_assets::{HeldTextures, Model, Rig, SharedTextures, in_parallel};
use forja_schema::{Diagnostic, Scene, limit};
use serde_json::{Value, json};

use crate::colors::describe_surfaces;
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
    held: HeldTextures,
    materials: usize,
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
    let shared = Mutex::new((SharedTextures::default(), HeldTextures::default()));
    let read = in_parallel(&files, |(_, file)| {
        let is_over = bytes.load(Ordering::Relaxed) > MAX_SCENE_BYTES
            || bad.load(Ordering::Relaxed) >= MAX_BAD_MODELS;
        (!is_over).then(|| {
            let mut model = Model::load(folder, file);
            match &mut model {
                Ok(model) => {
                    let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    let (textures, held) = &mut *shared;
                    textures.share(model);
                    bytes.fetch_add(model.graphics_bytes(held), Ordering::Relaxed);
                }
                Err(_) => drop(bad.fetch_add(1, Ordering::Relaxed)),
            }
            model
        })
    });
    for ((name, file), model) in files.into_iter().zip(read) {
        let at = format!("models.{name}");
        match model.unwrap_or_else(|| Model::load(folder, file)) {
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
    for (at, entity) in scene.all_entities() {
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
            format!("{at}.animation.name"),
            format!("the model `{name}` has {has}, and not `{}`", animation.name),
            "Use a name that `check` shows for the model, or remove `animation`.",
        ));
    }
}

/// Finds the entities whose expression names a shape that their model does not have.
fn check_expressions(scene: &Scene, models: &BTreeMap<String, Model>, found: &mut Vec<Diagnostic>) {
    for (at, entity) in scene.all_entities() {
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
            format!("{at}.expression.{unknown}"),
            format!("the model `{name}` has {has}, and not `{unknown}`"),
            "Use a name that `check` shows for the model, or remove it.",
        ));
    }
}

/// Finds the cloth and hair worn on a bone that the model of who wears them does not have.
fn check_bones(scene: &Scene, models: &BTreeMap<String, Model>, found: &mut Vec<Diagnostic>) {
    // Who wears it is in the same file.
    let all: Vec<_> = scene.all_entities().collect();
    let file_of = |at: &str| at.split_once("entities[").map(|(file, _)| file.to_string());
    let by_id: BTreeMap<_, _> =
        all.iter().map(|(at, it)| ((file_of(at), it.id.as_str()), it)).collect();
    for (at, entity) in &all {
        let worn = entity.worn.as_ref();
        let Some((worn, bone)) = worn.and_then(|worn| Some((worn, worn.bone.as_ref()?))) else {
            continue;
        };
        let wearer = by_id.get(&(file_of(at), worn.by.as_str()));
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
            format!("{at}.worn.bone"),
            format!("the model `{name}` has {has}, and not `{bone}`"),
            "Use a name that `check` shows for the model, or remove `bone`.",
        ));
    }
}

impl Total {
    /// Counts a model and says which limit it goes above.
    fn add(&mut self, model: &Model) -> Option<String> {
        let animations = model.rig.as_ref().map_or(0, Rig::animation_bytes);
        self.bytes = self
            .bytes
            .saturating_add(model.graphics_bytes(&mut self.held))
            .saturating_add(animations);
        self.materials = self.materials.saturating_add(model.meshes.len());
        if self.bytes > MAX_SCENE_BYTES {
            return Some(format!(
                "up to this one, the models take more than {MAX_SCENE_BYTES} bytes once loaded"
            ));
        }
        (self.materials.max(self.held.count()) > MAX_SCENE_PIECES).then(|| {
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
            "colors": describe_surfaces(model),
            "ignored": model.ignored,
        })
    };
    models.iter().map(|(name, model)| (name.clone(), describe(model))).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use forja_assets::{Material, Mesh, Texture};

    use super::*;

    #[test]
    fn all_the_models_of_a_scene_share_the_limits() {
        let mesh = Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
            material: Material::default(),
            shifts: Vec::new(),
        };
        let model = Model {
            meshes: vec![mesh; 256],
            textures: Vec::new(),
            rig: None,
            bounds: Default::default(),
            ignored: Vec::new(),
        };
        let mut total = Total::default();
        assert!((0..4).all(|_| total.add(&model).is_none()));
        assert!(total.add(&model).unwrap().contains("1024 materials"));

        let texture = || Texture { width: 1, height: 1, rgba: vec![0; MAX_SCENE_BYTES / 4] };
        let with = |texture| Model { meshes: Vec::new(), textures: vec![texture], ..model.clone() };
        let models: Vec<_> = (0..4).map(|_| with(Arc::new(texture()))).collect();
        let mut total = Total::default();
        assert!(models[..3].iter().all(|it| total.add(it).is_none()));
        assert!(total.add(&models[3]).unwrap().contains("bytes"));

        // One texture in many models is there once.
        let model = with(Arc::new(texture()));
        let mut total = Total::default();
        assert!((0..9).all(|_| total.add(&model).is_none()));
    }
}
