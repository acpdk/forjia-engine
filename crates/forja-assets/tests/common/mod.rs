//! Builds GLB files byte by byte. Tests of other crates use it too.
#![allow(
    dead_code,
    missing_docs,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use serde_json::{Value, json};

pub fn glb(document: &Value, data: &[u8]) -> Vec<u8> {
    let mut text = document.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut data = data.to_vec();
    data.resize(data.len().next_multiple_of(4), 0);
    let size = |bytes: usize| (bytes as u32).to_le_bytes();
    let total = size(28 + text.len() + data.len());
    let parts: [&[u8]; 9] = [
        b"glTF",
        &size(2),
        &total,
        &size(text.len()),
        b"JSON",
        &text,
        &size(data.len()),
        b"BIN\0",
        &data,
    ];
    parts.concat()
}

/// Numbers that always come out the same, so that a failure can be repeated.
pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// The place of every value in a description.
pub fn pointers(value: &Value, at: &str, found: &mut Vec<String>) {
    found.push(at.to_string());
    let children: Vec<(String, &Value)> = match value {
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(items) => items.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
        _ => Vec::new(),
    };
    for (key, child) in children {
        pointers(child, &format!("{at}/{key}"), found);
    }
}
/// What no value of a description should be.
pub fn absurd() -> Vec<Value> {
    vec![
        json!(0),
        json!(-1),
        json!(1),
        json!(7),
        json!(5121),
        json!(5125),
        json!(u32::MAX),
        json!(u64::MAX),
        json!(1e38),
        json!(null),
        json!([]),
        json!({}),
        json!(""),
        json!("MAT4"),
        json!("VEC4"),
        json!("BLEND"),
    ]
}

/// A GLB file while it is written.
pub struct Glb {
    pub document: Value,
    pub data: Vec<u8>,
}

impl Glb {
    /// `rest` has everything but the lists of numbers.
    pub fn new(rest: Value) -> Self {
        let mut document = rest;
        document["asset"] = json!({"version": "2.0"});
        document["accessors"] = json!([]);
        document["bufferViews"] = json!([]);
        Self { document, data: Vec::new() }
    }

    /// Adds a list of `f32` whose elements are of `kind`, and gives its number.
    pub fn floats(&mut self, kind: &str, values: &[f32]) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|it| it.to_le_bytes()).collect();
        self.list(kind, 5126, &bytes, 4)
    }

    /// Adds a list of `count` elements of `kind`, 0 but for `values` in the elements at `places`.
    pub fn sparse(&mut self, kind: &str, count: usize, places: &[u8], values: &[f32]) -> usize {
        let places = self.bytes("SCALAR", places);
        let values = self.floats(kind, values);
        // The new list names the data of both. Each list has a view of the same number, so it takes
        // one too.
        let few = self.document["accessors"][places]["count"].clone();
        let list = json!({"componentType": 5126, "count": count, "type": kind, "sparse": {
            "count": few, "indices": {"bufferView": places, "componentType": 5121},
            "values": {"bufferView": values}}});
        self.document["bufferViews"].as_array_mut().unwrap().push(json!({
            "buffer": 0, "byteLength": 4}));
        let lists = self.document["accessors"].as_array_mut().unwrap();
        lists.push(list);
        lists.len() - 1
    }

    /// Adds a list of bytes, such as the bones of each corner.
    pub fn bytes(&mut self, kind: &str, values: &[u8]) -> usize {
        self.list(kind, 5121, values, 1)
    }

    fn list(&mut self, kind: &str, number: u32, bytes: &[u8], size: usize) -> usize {
        let each = match kind {
            "SCALAR" => 1,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => 16,
        };
        let list = json!({"bufferView": self.document["accessors"].as_array().unwrap().len(),
            "componentType": number, "count": bytes.len() / size / each, "type": kind,
            "min": vec![0; each], "max": vec![0; each]});
        let view = json!({"buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len()});
        self.data.extend(bytes);
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        self.document["bufferViews"].as_array_mut().unwrap().push(view);
        self.document["buffers"] = json!([{"byteLength": self.data.len()}]);
        let lists = self.document["accessors"].as_array_mut().unwrap();
        lists.push(list);
        lists.len() - 1
    }

    pub fn finish(&self) -> Vec<u8> {
        glb(&self.document, &self.data)
    }
}

/// A sheet from x = -0.5 to 0.5 and from y = 0 to 2 that looks at +z. One bone at y = 0 carries it,
/// and another at y = 1, which hangs from the first, moves the corners at y = 2. Nothing else
/// changes with the bones at rest. Its animations last a second:
/// `Arm|Bend` turns the second bone 90 degrees to -x, and `Arm|Slide` takes the first to x = 4.
pub fn arm() -> Glb {
    let mut arm = Glb::new(json!({
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [
            {"mesh": 0, "skin": 0, "translation": [50, 0, 0]},
            {"children": [2]},
            {"translation": [0, 1, 0]}],
        "materials": [{"extensions": {"KHR_materials_unlit": {}}}],
        "extensionsUsed": ["KHR_materials_unlit"],
    }));
    let corners = [[-0.5, 0.0], [0.5, 0.0], [-0.5, 1.0], [0.5, 1.0], [-0.5, 2.0], [0.5, 2.0]];
    let triangles = [0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4];
    let corners = triangles.map(|index: usize| corners[index]);
    let positions = arm.floats("VEC3", corners.map(|[x, y]| [x, y, 0.0]).as_flattened());
    let normals = arm.floats("VEC3", [[0.0, 0.0, 1.0]; 12].as_flattened());
    let bones =
        arm.bytes("VEC4", corners.map(|[_, y]| [u8::from(y > 1.5), 0, 0, 0]).as_flattened());
    let weights = arm.floats("VEC4", [[1.0, 0.0, 0.0, 0.0]; 12].as_flattened());
    let still = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
    let mut lowered = still;
    lowered[13] = -1.0;
    let to_bones = arm.floats("MAT4", &[still, lowered].concat());
    let times = arm.floats("SCALAR", &[0.0, 1.0]);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let turns = arm.floats("VEC4", &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, half, half]);
    let moves = arm.floats("VEC3", &[0.0, 0.0, 0.0, 4.0, 0.0, 0.0]);
    arm.document["meshes"] = json!([{"primitives": [{"material": 0, "attributes": {
        "POSITION": positions, "NORMAL": normals, "JOINTS_0": bones, "WEIGHTS_0": weights}}]}]);
    arm.document["skins"] = json!([{"joints": [1, 2], "inverseBindMatrices": to_bones}]);
    let animation = |name: &str, node: usize, path: &str, output: usize| {
        json!({"name": name, "samplers": [{"input": times, "output": output}],
            "channels": [{"sampler": 0, "target": {"node": node, "path": path}}]})
    };
    arm.document["animations"] = json!([
        animation("Arm|Bend", 2, "rotation", turns),
        animation("Arm|Slide", 1, "translation", moves)
    ]);
    arm
}

/// The arm with two shapes on its mesh: `mouthOpen` takes the two corners at the bottom left of the
/// sheet to -x, and an unnamed one takes the whole sheet to +y. Both are of 1 metre.
/// `Arm|Talk` lasts a second and opens the mouth while the other shape goes from half to nothing.
pub fn face() -> Glb {
    let mut face = arm();
    let open = face.sparse("VEC3", 12, &[0, 3], &[[-1.0, 0.0, 0.0]; 2].concat());
    let up = face.floats("VEC3", &[0.0, 1.0, 0.0].repeat(12));
    let primitive = &mut face.document["meshes"][0]["primitives"][0];
    primitive["targets"] = json!([{"POSITION": open}, {"POSITION": up}]);
    face.document["meshes"][0]["extras"] = json!({"targetNames": ["mouthOpen"], "other": [1]});
    let times = face.floats("SCALAR", &[0.0, 1.0]);
    let weights = face.floats("SCALAR", &[0.0, 0.5, 1.0, 0.0]);
    let talk = json!({"name": "Arm|Talk", "samplers": [{"input": times, "output": weights}],
        "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]});
    face.document["animations"].as_array_mut().unwrap().push(talk);
    face
}
