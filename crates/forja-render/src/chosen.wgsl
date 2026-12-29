// Draws the clusters that `cull.wgsl` chose. It goes after `model.wgsl`, which gives them their light.

@group(2) @binding(0) var<uniform> batch: Batch;
@group(2) @binding(1) var<storage, read> chosen: array<u32>;
@group(2) @binding(2) var<storage, read> places: array<u32>;
// How each place moved, as `Step`.
@group(2) @binding(3) var<storage, read> steps: array<vec4f>;
@group(3) @binding(0) var<storage, read> clusters: array<Cluster>;
@group(3) @binding(1) var<storage, read> indices: array<u32>;
@group(3) @binding(2) var<storage, read> vertices: array<u32>;

// Numbers of a corner in the buffer.
const VERTEX = 10u;

fn numbers_at(at: u32) -> vec4f {
    return bitcast<vec4f>(vec4u(places[at], places[at + 1], places[at + 2], places[at + 3]));
}

fn place_at(place: u32) -> Place {
    let at = place * PLACE;
    return Place(
        numbers_at(at), numbers_at(at + 4), numbers_at(at + 8), numbers_at(at + 12), places[at + 16]);
}

fn vertex_at(index: u32) -> Vertex {
    let at = index * VERTEX;
    let position = vec3u(vertices[at], vertices[at + 1], vertices[at + 2]);
    let normal = vec3u(vertices[at + 3], vertices[at + 4], vertices[at + 5]);
    let uv = vec2u(vertices[at + 6], vertices[at + 7]);
    let color = vec4f(unpack2x16unorm(vertices[at + 8]), unpack2x16unorm(vertices[at + 9]));
    return Vertex(index, 0, bitcast<vec3f>(position), bitcast<vec3f>(normal), bitcast<vec2f>(uv), color);
}

fn pair_at(instance: u32) -> u32 {
    let end = batch.first_pair + batch.pairs;
    return chosen[select(batch.first_pair + instance, end - 1 - instance, batch.is_second > 0)];
}

// Every cluster is drawn with the corners of the largest one. Those that it does not have are all in
// its last corner, where their triangles have no size.
fn chosen_corner(corner: u32, pair: u32) -> Corner {
    let cluster = clusters[pair % batch.clusters];
    let index = indices[cluster.first + min(corner, cluster.corners - 1)];
    return corner_of(vertex_at(index), place_at(batch.first_place + pair / batch.clusters));
}

@vertex
fn chosen_vertex(
    @builtin(vertex_index) corner: u32, @builtin(instance_index) instance: u32,
) -> Corner {
    return chosen_corner(corner, pair_at(instance));
}

@vertex
fn chosen_moved(
    @builtin(vertex_index) corner: u32, @builtin(instance_index) instance: u32,
) -> Moved {
    let pair = pair_at(instance);
    let at = (batch.first_place + pair / batch.clusters) * 3;
    let step = Step(steps[at], steps[at + 1], steps[at + 2]);
    let is_still = all(step.row_x == vec4f(1, 0, 0, 0)) && all(step.row_y == vec4f(0, 1, 0, 0))
        && all(step.row_z == vec4f(0, 0, 1, 0));
    // Only what moved is drawn.
    if is_still { return Moved(vec4f(0), vec4f(0), vec4f(0)); }
    let found = chosen_corner(corner, pair);
    return moved_from(found.clip, found.world, step);
}
