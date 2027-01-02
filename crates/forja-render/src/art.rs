use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use forja_assets::{Field, Font, Model, Patches, Texture, in_parallel};
use forja_schema::{
    Blend, Effect, Look, Matter, Pixels, Puppet, Screen, Sheet, SlowThing, TileMap,
};

use crate::{MaterialArt, PreparedLight, flames};

/// Everything a level needs to be drawn, by the names that its frames use.
#[derive(Clone, Debug, Default)]
pub struct Art {
    /// The 3D models.
    pub models: BTreeMap<String, Model>,
    /// The heights of those models that are a ground, whose meshes only have a material.
    pub lands: BTreeMap<String, Arc<forja_schema::Heights>>,
    /// The materials of the game.
    pub materials: BTreeMap<String, MaterialArt>,
    /// Models that will have a material, each with the name of the material, to be ready before
    /// they are seen.
    pub coated_models: BTreeSet<(String, String)>,
    /// Materials that a cloth will have, to be ready before it is seen.
    pub coated_cloths: BTreeSet<String>,
    /// Whether things may break into pieces, to be ready before the first one does.
    pub breaks: bool,
    /// The images of sprites and tiles.
    pub sheets: BTreeMap<String, SheetArt>,
    /// The drawn characters with bones.
    pub puppets: BTreeMap<String, Puppet>,
    /// The tile maps.
    pub maps: BTreeMap<String, TileMap>,
    /// The ways to mix images with what is behind that the level uses at first. One that comes later
    /// is prepared when it is first drawn, which takes a moment.
    pub blends: Vec<Blend>,
    /// The particles.
    pub effects: BTreeMap<String, Effect>,
    /// The fonts of the texts.
    pub fonts: BTreeMap<String, Font>,
    /// The small picture of a pixel art level.
    pub pixels: Option<Pixels>,
    /// The shapes that the picture may have. Without it, that of the window or file.
    pub screen: Option<Screen>,
    /// The looks that its frames may have. The first frame prepares all of them, and models send
    /// light back only if one has `bounced_light`. Nothing gets wet unless one has `rain`.
    pub looks: Vec<Look>,
    /// The light computed before the game is played, by the names that its looks use.
    pub prepared_light: BTreeMap<String, Arc<PreparedLight>>,
    /// Whether some of its frames may be drawn with fewer pixels, which the first one prepares too.
    pub enlarges: bool,
    /// What may come while the level is played. The first picture draws one of each where nobody sees it, and
    /// of everything else that is here, so that none stops a later one. Without it each is prepared when it
    /// is first drawn, for whoever draws a few pictures and may wait.
    pub may_show: Option<BTreeSet<SlowThing>>,
    /// The folder where what takes long to find out of its models is kept for the next time. Without it,
    /// it is found out each time.
    pub kept_in: Option<PathBuf>,
    /// What [`Art::prepare`] did, to draw sooner. Nothing leaves that work to whoever draws.
    pub shapes: Shapes,
}

/// What the processor finds out of the models before the graphics card has them.
#[derive(Clone, Debug, Default)]
pub struct Shapes {
    of_models: BTreeMap<String, (Vec<Patches>, Option<Field>)>,
    bounce: bool,
    /// The pictures of flames, if something shows them.
    pub(crate) flames: Option<Arc<[Vec<u8>]>>,
}

impl Art {
    /// Does here what takes a while and needs no graphics card, such as in another thread than the
    /// one that draws. The rest must already be there.
    pub fn prepare(&mut self) {
        self.shapes = self.shapes();
        let shows_flames = self.effects.values().any(|it| it.made_of == Matter::Flames);
        if shows_flames && self.shapes.flames.is_none() {
            self.shapes.flames = Some(flames::pictures().into());
        }
    }

    /// The shapes, that may be prepared already.
    pub(crate) fn shapes(&self) -> Shapes {
        let bounce = self.looks.iter().any(|look| look.bounced_light);
        let are_ready = self.models.keys().all(|name| self.shapes.of_models.contains_key(name));
        if are_ready && (self.shapes.bounce || !bounce) {
            return self.shapes.clone();
        }
        // The largest first, so that no core is left alone with it at the end.
        let mut order: Vec<_> = self.models.iter().collect();
        order.sort_by_key(|(_, model)| Reverse(model.triangles()));
        let shapes = in_parallel(&order, |(_, model)| {
            // One that bends has no shape that lasts.
            let has_field = bounce && model.rig.is_none();
            #[cfg(not(target_arch = "wasm32"))]
            let found = model.found(has_field, self.kept_in.as_deref());
            // A page has no disk.
            #[cfg(target_arch = "wasm32")]
            let found = (model.patches(), has_field.then(|| model.field()).flatten());
            found
        });
        let names = order.into_iter().map(|(name, _)| name.clone());
        Shapes {
            of_models: names.zip(shapes).collect(),
            bounce,
            flames: self.shapes.flames.clone(),
        }
    }

    /// About how much memory it takes before the graphics card has it.
    pub fn bytes(&self) -> usize {
        let models = self.models.values();
        let meshes = models.clone().flat_map(|it| &it.meshes);
        let meshes = meshes.map(|mesh| size_of_val(&mesh.vertices[..]));
        let sheets = self.sheets.values().flat_map(|it| [Some(&it.image), it.relief.as_ref()]);
        // Models may share theirs.
        let shared = models.flat_map(|it| &it.textures).map(|it| (Arc::as_ptr(it).addr(), &**it));
        let shared: BTreeMap<_, _> = shared.collect();
        let images = shared.into_values().chain(sheets.flatten());
        images.map(|it| it.rgba.len()).chain(meshes).fold(0, usize::saturating_add)
    }
}

impl Shapes {
    /// Those of a model, which nobody asks for twice.
    pub(crate) fn take(&mut self, model: &str) -> (Vec<Patches>, Option<Field>) {
        self.of_models.remove(model).unwrap_or_default()
    }
}

/// A sheet with its images.
#[derive(Clone, Debug)]
pub struct SheetArt {
    /// Its cells and animations.
    pub sheet: Sheet,
    /// Its colours.
    pub image: Texture,
    /// The direction each pixel looks at, with the size of `image`.
    pub relief: Option<Texture>,
}
