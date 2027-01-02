// Light of any number of lamps for the same work: each pixel looks at a few of those that reach its
// cell, and at the shadow of fewer, chosen by chance. What they bring counts for those left out, so
// the mean of several pictures is right. It is the idea of idTech 8 and of HypeHype, but each pixel
// chooses for itself, because `steady.wgsl` compares it with its neighbours.

struct Cells {
    // Metres in front of the camera where the cells begin and end.
    start: f32,
    end: f32,
    // Counts the pictures that are joined.
    picture: u32,
    // 0 when the lamps of each tile of the picture are used instead.
    is_on: u32,
    // The first of the lamps of each cell in `list`, times 256, and how many they are.
    lamps: array<u32, 3456>,
    // Places in `many_lamps`, those of each cell together. When there are more than `LOOKED`, those
    // that light it most go first.
    list: array<u32>,
}
@group(0) @binding(14) var<storage, read> many_lamps: array<Lamp>;
@group(0) @binding(15) var<storage, read> cells_of_lamps: Cells;

// Cells across, down and away from the camera, as in `many.rs`.
const CELL_GRID = vec3u(16, 9, 24);
// Lamps that each pixel looks at, as in `many.rs`, and how many of them are always the first.
const LOOKED = 16u;
const ALWAYS = 8u;
// Lamps whose shadow each pixel looks at.
const CHOSEN = 4.0;

fn are_many() -> bool {
    return HAS_LAMPS && cells_of_lamps.is_on > 0;
}

// The first lamp of the cell where a place is, and how many there are.
fn lamps_of_cell(place: vec3f) -> vec2u {
    let clip = view.view_projection * vec4f(place, 1);
    let away = select(metres_away(clip.z), clip.w, view.eye.w > 0);
    let deep = (away - cells_of_lamps.start) / (cells_of_lamps.end - cells_of_lamps.start);
    if !(deep >= 0 && deep < 1) { return vec2u(0); }
    let across = clip.xy / select(1.0, clip.w, view.eye.w > 0) * vec2f(0.5, -0.5) + 0.5;
    let at = vec3f(across, sqrt(deep)) * vec3f(CELL_GRID);
    let cell = vec3u(clamp(at, vec3f(0), vec3f(CELL_GRID) - 1));
    let found = cells_of_lamps.lamps[(cell.z * CELL_GRID.y + cell.y) * CELL_GRID.x + cell.x];
    return vec2u(found >> 8, found & 255);
}

// How many lamps of a cell are looked at.
fn looked_at(cell: vec2u) -> u32 {
    return min(cell.y, LOOKED);
}

// For how many lamps each one after the first `ALWAYS` counts.
fn counts_for(cell: vec2u) -> f32 {
    return max(f32(cell.y - min(cell.y, ALWAYS)) / f32(LOOKED - ALWAYS), 1.0);
}

// The place in `many_lamps` of one of the lamps to look at. `chance` goes from 0 to 1.
fn lamp_of_cell(cell: vec2u, index: u32, chance: f32) -> u32 {
    var at = index;
    if cell.y > LOOKED && index >= ALWAYS {
        at = ALWAYS + u32((f32(index - ALWAYS) + chance) * counts_for(cell));
    }
    return cells_of_lamps.list[cell.x + min(at, cell.y - 1)];
}

// Two numbers from 0 to 1 that are far from those of the pixels around and of the pictures before:
// the noise of Jorge Jimenez, moved in each picture as Martin Roberts says.
fn chances_at(pixel: vec2f) -> vec2f {
    let at = floor(pixel);
    let ways = vec2f(0.06711056, 0.00583715);
    let noise = fract(52.9829189 * fract(vec2f(dot(at, ways), dot(at.yx + 47, ways))));
    return fract(noise + f32(cells_of_lamps.picture % 1024) * vec2f(0.7548777, 0.5698403));
}

// What the light of a lamp needs to know of what it falls on.
struct LitSide {
    normal: vec3f,
    // The direction towards the camera.
    eye: vec3f,
    // The share of the light that it sends to every side.
    matt: vec3f,
    // The share of the light on its other side that comes out of this one.
    through: vec3f,
    // For its highlight, which it has with a roughness above 0.
    reflection: vec3f,
    roughness: f32,
}

fn matt_side(normal: vec3f) -> LitSide {
    return LitSide(normal, normal, vec3f(1), vec3f(0), vec3f(0), 0);
}

// Light of a lamp that a surface sends to the camera if `clear` of it is not in the shadow.
fn sent_by(surface: LitSide, lamp: Lamp, place: vec3f, clear: f32) -> vec3f {
    let away = lamp.place - place;
    let distance = length(away);
    let toward = away / max(distance, 0.0001);
    let light = lamp.color.rgb * lamp_share(lamp, distance, 0.1);
    let facing = dot(surface.normal, toward);
    let behind = surface.through * light * lit_share(-facing, clear);
    if facing <= 0 && !LIGHTS_BEHIND { return behind; }
    var share = surface.matt;
    if surface.roughness > 0 {
        let width = seen_width(lamp, distance);
        share += wide_highlight(surface.normal, surface.eye, toward, surface.roughness, width, surface.reflection);
    }
    let front = share * light * lit_share(facing, clear);
    return front + select(vec3f(0), behind, LIGHTS_BEHIND);
}

// The share of a lamp that no thing stops before it reaches a surface, on the side that it lights.
fn arrives(surface: LitSide, lamp: Lamp, place: vec3f) -> f32 {
    let away = lamp.place - place;
    let side = select(-surface.normal, surface.normal, dot(surface.normal, away) > 0);
    return lamp_shadow(lamp, -away, side);
}

// Light of all the lamps that a surface in a pixel sends to the camera.
fn many_lamps_on(surface: LitSide, place: vec3f, pixel: vec4f) -> vec3f {
    let cell = lamps_of_cell(place);
    let looked = looked_at(cell);
    let others = counts_for(cell);
    let chances = chances_at(pixel.xy);
    var sum = vec3f(0);
    var brights: array<f32, 16>;
    var all = 0.0;
    var found = 0.0;
    for (var index = 0u; index < looked; index++) {
        let lamp = many_lamps[lamp_of_cell(cell, index, chances.x)];
        let light = sent_by(surface, lamp, place, 1) * select(1.0, others, index >= ALWAYS);
        // Without shadows there is nothing more to look at.
        let has_shadows = lamp.color.w > 0;
        sum += select(light, vec3f(0), has_shadows);
        let bright = select(0.0, dot(light, vec3f(0.3, 0.5, 0.2)), has_shadows);
        brights[index] = bright;
        all += bright;
        found += select(0.0, 1.0, bright > 0);
    }
    // Marks at the same distance along the light of all of them, one after another: each lamp is
    // chosen as many times as marks fall on it, so more when it is brighter.
    let step = all / CHOSEN;
    var walked = -chances.y;
    for (var index = 0u; index < looked; index++) {
        let bright = brights[index];
        if bright <= 0 { continue; }
        var counts = 1.0;
        if found > CHOSEN {
            let part = bright / step;
            let marks = floor(walked + part) - floor(walked);
            walked += part;
            if marks <= 0 { continue; }
            counts = marks / part;
        }
        let lamp = many_lamps[lamp_of_cell(cell, index, chances.x)];
        let light = sent_by(surface, lamp, place, arrives(surface, lamp, place));
        sum += light * counts * select(1.0, others, index >= ALWAYS);
    }
    return sum;
}
