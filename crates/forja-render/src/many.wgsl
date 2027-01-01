// Light of any number of lamps: each pixel looks only at those that reach its cell, and at the shadow
// of those that bring enough of its light to tell. Nothing is left to chance, so one picture is right
// alone and has no noise.

struct Cells {
    // Metres in front of the camera where the cells begin and end.
    start: f32,
    end: f32,
    // 0 when the lamps of each tile of the picture are used instead.
    is_on: u32,
    // The first of the lamps of each cell in `list`, times 256, and how many they are.
    lamps: array<u32, 3456>,
    // Places in `many_lamps`, those of each cell together.
    list: array<u32>,
}
@group(0) @binding(14) var<storage, read> many_lamps: array<Lamp>;
@group(0) @binding(15) var<storage, read> cells_of_lamps: Cells;

// Cells across, down and away from the camera, as in `many.rs`.
const CELL_GRID = vec3u(16, 9, 24);
// The shadow of a lamp that brings less than this share of the light of a surface is not looked at
// there. It takes the mean of the others.
const FAINT = 0.02;
// Most of the light that all those together may bring.
const MOST_FAINT = 0.5;

fn are_many() -> bool {
    return cells_of_lamps.is_on > 0;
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

// One of the lamps of a cell.
fn lamp_of_cell(cell: vec2u, index: u32) -> Lamp {
    return many_lamps[cells_of_lamps.list[cell.x + index]];
}

// Whether one of them reaches a place. A cell is larger than what a lamp at its edge reaches, and this
// reads only where the lamp is.
fn reaches(cell: vec2u, index: u32, place: vec3f) -> bool {
    let lamp = cells_of_lamps.list[cell.x + index];
    let away = many_lamps[lamp].place - place;
    let reach = many_lamps[lamp].reach;
    return dot(away, away) < reach * reach;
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

fn lamp_brightness(light: vec3f) -> f32 {
    return dot(light, vec3f(0.3, 0.5, 0.2));
}

// Light of all the lamps that a surface sends to the camera.
fn many_lamps_on(surface: LitSide, place: vec3f) -> vec3f {
    let cell = lamps_of_cell(place);
    var sum = vec3f(0);
    var all = 0.0;
    var found = 0.0;
    // One bit for each lamp with shadows that lights the surface: `MAX_IN_CELL` in `many.rs` is 64.
    var low = 0u;
    var high = 0u;
    for (var index = 0u; index < cell.y; index++) {
        if !reaches(cell, index, place) { continue; }
        let lamp = lamp_of_cell(cell, index);
        let light = sent_by(surface, lamp, place, 1);
        // Without shadows there is nothing more to look at.
        if lamp.color.w <= 0 { sum += light; continue; }
        let bright = lamp_brightness(light);
        if bright <= 0 { continue; }
        all += bright;
        found += 1;
        if index < 32 { low |= 1u << index; } else { high |= 1u << (index - 32); }
    }
    let faint = all * min(FAINT, MOST_FAINT / max(found, 1) / 2);
    var others = vec3f(0);
    var looked = 0.0;
    var clear = 0.0;
    while (low | high) != 0 {
        var index = 0u;
        if low != 0 {
            index = firstTrailingBit(low);
            low &= low - 1;
        } else {
            index = 32 + firstTrailingBit(high);
            high &= high - 1;
        }
        let lamp = lamp_of_cell(cell, index);
        let light = sent_by(surface, lamp, place, 1);
        let bright = lamp_brightness(light);
        // One way gives place to the other little by little, so that no edge is seen.
        let worth = smoothstep(faint, 2 * faint, bright);
        if worth > 0 {
            let arrived = arrives(surface, lamp, place);
            // Only a material of the game may not send half of it with half of the light.
            if LIGHTS_BEHIND { sum += worth * sent_by(surface, lamp, place, arrived); }
            else { sum += worth * arrived * light; }
            looked += worth * bright;
            clear += worth * bright * arrived;
        }
        others += (1 - worth) * light;
    }
    // The brightest one is always looked at.
    return sum + others * clear / max(looked, 1e-20);
}
