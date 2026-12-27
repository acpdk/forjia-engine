use std::collections::BTreeMap;
use std::path::Path;

use forja_assets::Model;
use forja_schema::{Diagnostic, Scene, limit};
use serde_json::{Value, json};

use crate::envelope::Envelope;

/// Most memory all the models of a scene take together.
const MAX_TOTAL_BYTES: usize = 2 * 1024 * 1024 * 1024;

/// Reads every model of the scene at `path`.
pub(crate) fn load_models(path: &str, scene: &Scene) -> Result<BTreeMap<String, Model>, Envelope> {
    let folder = Path::new(path).parent().unwrap_or(Path::new(""));
    let mut models = BTreeMap::new();
    let mut found = Vec::new();
    let mut total = 0_usize;
    for (name, file) in &scene.models {
        let at = || format!("models.{name}");
        match Model::load(folder, file) {
            Ok(model) => {
                total = total.saturating_add(model.bytes());
                models.insert(name.clone(), model);
            }
            Err(error) => {
                found.push(Diagnostic::new("bad_model", at(), error.message, error.fix));
            }
        }
        if total > MAX_TOTAL_BYTES {
            let message = format!("the models take more than {MAX_TOTAL_BYTES} bytes together");
            let fix = "Use fewer models, or smaller textures.";
            found.push(Diagnostic::new("models_too_large", at(), message, fix));
            break;
        }
    }
    limit(&mut found);
    if found.is_empty() { Ok(models) } else { Err(Envelope::bad_file(path, &found)) }
}

/// What helps to choose the size of the entities that use each model.
pub(crate) fn describe_models(models: &BTreeMap<String, Model>) -> Value {
    let describe = |model: &Model| {
        let [low, high] = model.bounds;
        json!({
            "size": (high - low).to_array(),
            "triangles": model.triangles(),
            "materials": model.meshes.len(),
            "textures": model.textures.iter().map(|it| [it.width, it.height]).collect::<Vec<_>>(),
            "ignored": model.ignored,
        })
    };
    models.iter().map(|(name, model)| (name.clone(), describe(model))).collect()
}
