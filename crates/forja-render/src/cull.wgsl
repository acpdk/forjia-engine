// Chooses the clusters of a picture. First come those that the picture before did not hide; once
// they are drawn, those that the depth of this one does not hide. So nothing that is seen is missing,
// whatever the picture before had.

struct Sight {
    // From the scene to the picture, and to the one that `depths` has.
    matrix: mat4x4f,
    seen_from: mat4x4f,
    // How far away a place is, as a direction and where the scene begins.
    away: vec4f,
    // The pixels of `depths` in the picture that it was made from.
    size: vec2f,
    // Pixels of one metre that is 1 away.
    pixels: f32,
    // 0 when `depths` has nothing.
    has_depths: f32,
}

@group(0) @binding(0) var<uniform> batch: Batch;
@group(0) @binding(1) var<uniform> sight: Sight;
@group(0) @binding(2) var<storage, read> places: array<u32>;
@group(0) @binding(3) var<storage, read_write> states: array<u32>;
@group(0) @binding(4) var<storage, read_write> chosen: array<u32>;
@group(0) @binding(5) var<storage, read_write> draws: array<atomic<u32>>;
@group(0) @binding(6) var depths: texture_2d<f32>;
@group(1) @binding(0) var<storage, read> clusters: array<Cluster>;

// How far from its place a surface may be drawn, in pixels: `UNSEEN` in `detail.rs`.
const UNSEEN = 0.5;
// Depth is rounded, so something may seem this much behind itself.
const ROUNDING = 0.0000003;
// Around a box, in pixels, for the same reason.
const MARGIN = 0.1;

const LEFT_OUT = 0u;
const DRAWN = 1u;
const HIDDEN = 2u;

fn rows_at(place: u32) -> mat3x4f {
    let at = place * PLACE_NUMBERS;
    var rows: mat3x4f;
    for (var row = 0u; row < 3; row++) {
        let start = at + row * 4;
        rows[row] = bitcast<vec4f>(
            vec4u(places[start], places[start + 1], places[start + 2], places[start + 3]));
    }
    return rows;
}

// Whether nobody sees that a step was made. The same as in `detail.rs`.
fn is_unseen(ball: vec4f, mistake: f32, rows: mat3x4f) -> bool {
    if mistake <= 0 { return true; }
    let scale = length(vec3f(rows[0].x, rows[1].x, rows[2].x));
    let middle = vec4f(ball.xyz, 1) * rows;
    let away = dot(sight.away.xyz, middle) + sight.away.w
        - ball.w * scale * length(sight.away.xyz);
    return away > 0 && mistake * scale * (sight.pixels / away) <= UNSEEN;
}

fn has_right_detail(cluster: Cluster, rows: mat3x4f) -> bool {
    let mistakes = cluster.mistakes;
    return is_unseen(cluster.made, mistakes.x, rows)
        && (mistakes.y < 0 || !is_unseen(cluster.replaced, mistakes.y, rows));
}

fn corner_of(cluster: Cluster, rows: mat3x4f, index: u32) -> vec4f {
    let side = vec3f(vec3u(index, index >> 1, index >> 2) & vec3u(1)) * 2 - 1;
    let scale = length(vec3f(rows[0].x, rows[1].x, rows[2].x));
    let half = cluster.half + batch.reach / max(scale, 0.000001);
    return vec4f(vec4f(cluster.middle + half * side, 1) * rows, 1);
}

fn is_in_sight(cluster: Cluster, rows: mat3x4f) -> bool {
    // How many corners are beyond each side of the picture.
    var low = vec3u(0);
    var high = vec3u(0);
    for (var index = 0u; index < 8; index++) {
        let clip = sight.matrix * corner_of(cluster, rows, index);
        low += vec3u(clip.xyz < vec3f(-clip.w, -clip.w, 0));
        high += vec3u(clip.xyz > vec3f(clip.w));
    }
    return all(low < vec3u(8)) && all(high < vec3u(8));
}

// Whether everything in the box is behind what `depths` has.
fn is_hidden(cluster: Cluster, rows: mat3x4f) -> bool {
    var low = vec3f(1e9);
    var high = vec2f(-1e9);
    for (var index = 0u; index < 8; index++) {
        let clip = sight.seen_from * corner_of(cluster, rows, index);
        // It goes behind the camera.
        if clip.w <= 0.000001 { return false; }
        let place = clip.xyz / clip.w;
        low = min(low, place);
        high = max(high, place.xy);
    }
    // Pixels go down.
    let left_top = (vec2f(low.x, -high.y) * 0.5 + 0.5) * sight.size - MARGIN;
    let right_bottom = (vec2f(high.x, -low.y) * 0.5 + 0.5) * sight.size + MARGIN;
    if any(right_bottom < vec2f(0)) || any(left_top >= sight.size) { return false; }
    // The first level has a number for each 2 x 2 pixels.
    let first = vec2u(max(left_top, vec2f(0))) / 2;
    let last = vec2u(min(right_bottom, sight.size - 1)) / 2;
    // The level in which it takes 2 x 2 numbers at most.
    let wide = max(last.x - first.x, last.y - first.y);
    let fitting = select(firstLeadingBit(wide * 2 - 1), 0, wide == 0);
    // It always exists where this is computed. The SwiftShader of the Android emulator also reads the
    // level of the clusters beside it that do not get here, and one that does not exist ends the emulator.
    let level = min(fitting, textureNumLevels(depths) - 1);
    let a = first >> vec2u(level);
    let b = last >> vec2u(level);
    let farthest = max(
        max(depth_at(a, level), depth_at(b, level)),
        max(depth_at(vec2u(a.x, b.y), level), depth_at(vec2u(b.x, a.y), level)));
    return low.z > farthest + ROUNDING;
}

fn depth_at(place: vec2u, level: u32) -> f32 {
    return textureLoad(depths, place, level).x;
}

@compute @workgroup_size(64)
fn first(@builtin(global_invocation_id) id: vec3u) {
    let pair = id.x;
    if pair >= batch.pairs { return; }
    let cluster = clusters[pair % batch.clusters];
    let rows = rows_at(batch.first_place + pair / batch.clusters);
    var state = LEFT_OUT;
    if has_right_detail(cluster, rows) && is_in_sight(cluster, rows) {
        state = DRAWN;
        if sight.has_depths > 0 && is_hidden(cluster, rows) { state = HIDDEN; }
    }
    states[batch.first_pair + pair] = state;
    if state == DRAWN {
        let at = atomicAdd(&draws[batch.draws + 1], 1u);
        chosen[batch.first_pair + at] = pair;
    }
}

@compute @workgroup_size(64)
fn second(@builtin(global_invocation_id) id: vec3u) {
    let pair = id.x;
    if pair >= batch.pairs || states[batch.first_pair + pair] != HIDDEN { return; }
    let rows = rows_at(batch.first_place + pair / batch.clusters);
    if is_hidden(clusters[pair % batch.clusters], rows) { return; }
    let at = atomicAdd(&draws[batch.draws + 5], 1u);
    chosen[batch.first_pair + batch.pairs - 1 - at] = pair;
}
