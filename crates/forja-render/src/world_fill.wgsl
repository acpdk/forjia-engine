// Writes in the cells of each box how far the things of the scene are, one thing in one block of
// cells at a time. The nearest stays, whatever the order.
@group(1) @binding(0) var<storage, read_write> cells: array<atomic<u32>>;
// The place of a thing, and the block with the box in its last 8 bits.
@group(1) @binding(3) var<storage, read> jobs: array<vec2u>;

// Jobs beside each other, as in `world.rs`.
const JOBS_ACROSS = 256u;

// Half of the least thickness of a thing, in cells.
const THIN = 0.25;

@compute @workgroup_size(8, 8, 4)
fn fill(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_id) inside: vec3u) {
    let index = group.x + group.y * JOBS_ACROSS;
    if index >= arrayLength(&jobs) { return; }
    let job = jobs[index];
    let level = i32(job.y & 255);
    let block = vec3u(job.y >> 8, job.y >> 11, job.y >> 13) & vec3u(7, 3, 7);
    let cell = vec3i(block * 8 + inside + vec3u(0, 0, group.z * 4));
    let side = levels[level].w;
    // A thin wall is as thick as its own cells, so that it is not lost between two finer ones.
    let half = things[job.x].half;
    var thicker = max(own_cell(job.x) - side, 0) / 2;
    // And a wall that is thinner than its cells is thick enough for no ray to go between two of them.
    let least = min(half.x, min(half.y, half.z));
    let middle = half.x + half.y + half.z - least - max(half.x, max(half.y, half.z));
    if half.w < 3 && middle > side { thicker = max(side * THIN - least, 0); }
    let distance = (distance_to(job.x, cell_middle(cell, level)) - thicker) / side;
    if distance >= BAND { return; }
    let near = u32((BAND - max(distance, -DEEP)) / (BAND + DEEP) * 65534) + 1;
    atomicMax(&cells[cell_index(cell, level)], (near << 16) | (65535 - job.x));
}

// Empties the blocks that changed, before they are written again.
@compute @workgroup_size(8, 8, 4)
fn wipe(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_id) inside: vec3u) {
    let index = group.x + group.y * JOBS_ACROSS;
    if index >= arrayLength(&jobs) { return; }
    let job = jobs[index];
    let block = vec3u(job.y >> 8, job.y >> 11, job.y >> 13) & vec3u(7, 3, 7);
    let cell = vec3i(block * 8 + inside + vec3u(0, 0, group.z * 4));
    atomicStore(&cells[cell_index(cell, i32(job.y & 255))], 0u);
}
