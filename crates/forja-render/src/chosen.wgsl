// Draws the clusters that `cull.wgsl` chose. It goes after `model.wgsl`, which gives them their light.
// The file of a game goes after it, and cannot use the names of what is here.

@group(2) @binding(0) var<uniform> drawn_batch: Batch;
@group(2) @binding(1) var<storage, read> chosen_pairs: array<u32>;
@group(2) @binding(2) var<storage, read> all_places: array<u32>;
// How each place moved, as `Step`.
@group(2) @binding(3) var<storage, read> all_steps: array<vec4f>;
@group(3) @binding(0) var<storage, read> all_clusters: array<Cluster>;
@group(3) @binding(1) var<storage, read> all_indices: array<u32>;
@group(3) @binding(2) var<storage, read> all_vertices: array<u32>;

// Numbers of a corner in the buffer.
const VERTEX_NUMBERS = 10u;

fn row_in_list(at: u32) -> vec4f {
    return bitcast<vec4f>(
        vec4u(all_places[at], all_places[at + 1], all_places[at + 2], all_places[at + 3]));
}

fn place_in_list(place: u32) -> Place {
    let at = place * PLACE_NUMBERS;
    return Place(
        row_in_list(at), row_in_list(at + 4), row_in_list(at + 8), row_in_list(at + 12),
        all_places[at + 16]);
}

fn vertex_in_list(index: u32, place: u32) -> Vertex {
    let at = index * VERTEX_NUMBERS;
    let position = vec3u(all_vertices[at], all_vertices[at + 1], all_vertices[at + 2]);
    let normal = vec3u(all_vertices[at + 3], all_vertices[at + 4], all_vertices[at + 5]);
    let uv = vec2u(all_vertices[at + 6], all_vertices[at + 7]);
    let color =
        vec4f(unpack2x16unorm(all_vertices[at + 8]), unpack2x16unorm(all_vertices[at + 9]));
    return Vertex(
        index, place, bitcast<vec3f>(position), bitcast<vec3f>(normal), bitcast<vec2f>(uv), color);
}

// Every cluster is drawn with the corners of the largest one. Those that it does not have are all in
// its last corner, where their triangles have no size.
fn chosen_corner(corner: u32, instance: u32) -> Vertex {
    let batch = drawn_batch;
    let last = batch.first_pair + batch.pairs - 1;
    let pair = chosen_pairs[select(batch.first_pair + instance, last - instance, batch.is_second > 0)];
    let cluster = all_clusters[pair % batch.clusters];
    let index = all_indices[cluster.first + min(corner, cluster.corners - 1)];
    return vertex_in_list(index, batch.first_place + pair / batch.clusters);
}

@vertex
fn chosen_vertex(
    @builtin(vertex_index) corner: u32, @builtin(instance_index) instance: u32,
) -> Corner {
    let found = chosen_corner(corner, instance);
    return corner_of(found, place_in_list(found.place));
}

@vertex
fn chosen_moved(
    @builtin(vertex_index) corner: u32, @builtin(instance_index) instance: u32,
) -> Moved {
    let found = chosen_corner(corner, instance);
    let at = found.place * 3;
    let step = Step(all_steps[at], all_steps[at + 1], all_steps[at + 2]);
    let is_still = all(step.row_x == vec4f(1, 0, 0, 0)) && all(step.row_y == vec4f(0, 1, 0, 0))
        && all(step.row_z == vec4f(0, 0, 1, 0));
    // Only what moved is drawn.
    if is_still && !is_bending() { return Moved(vec4f(0), vec4f(0), vec4f(0)); }
    let place = place_in_list(found.place);
    let now = corner_of(found, place);
    let last = last_corner(found, place, found.position, found.normal, now.world);
    return moved_from(now.clip, last, step);
}
