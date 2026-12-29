// The highest and the lowest of each block of pixels of the maps of the sun, with its neighbours. So
// one number says that nothing shades a place, or how soft the edge of its shadow may be.

@group(0) @binding(0) var maps: texture_depth_2d;
@group(0) @binding(1) var depth_sampler: sampler;
@group(0) @binding(2) var blocks: texture_2d<f32>;
@group(0) @binding(3) var result: texture_storage_2d<rgba32float, write>;

// Pixels of a side of a block, as in `light.wgsl` and `shadows.rs`.
const BLOCK = 8u;
// Blocks of a side of a map.
const BLOCKS = 1024 / BLOCK;
// Neighbours that count to each side: as many as the softest edge reaches.
const AROUND = 2;

@compute @workgroup_size(8, 8)
fn of_blocks(@builtin(global_invocation_id) id: vec3u) {
    let size = vec2f(textureDimensions(maps));
    var range = vec2f(1, 0);
    for (var y = 1u; y < BLOCK; y += 2) {
        for (var x = 1u; x < BLOCK; x += 2) {
            let four = textureGather(maps, depth_sampler, vec2f(id.xy * BLOCK + vec2u(x, y)) / size);
            range.x = min(range.x, min(min(four.x, four.y), min(four.z, four.w)));
            range.y = max(range.y, max(max(four.x, four.y), max(four.z, four.w)));
        }
    }
    textureStore(result, id.xy, vec4f(range, 0, 0));
}

@compute @workgroup_size(8, 8)
fn of_neighbours(@builtin(global_invocation_id) id: vec3u) {
    // Another map says nothing about this one.
    let first = vec2i(id.xy / BLOCKS * BLOCKS);
    let last = first + i32(BLOCKS) - 1;
    var range = vec2f(1, 0);
    for (var y = -AROUND; y <= AROUND; y++) {
        for (var x = -AROUND; x <= AROUND; x++) {
            let of_block = textureLoad(blocks, clamp(vec2i(id.xy) + vec2i(x, y), first, last), 0).xy;
            range = vec2f(min(range.x, of_block.x), max(range.y, of_block.y));
        }
    }
    textureStore(result, id.xy, vec4f(range, 0, 0));
}
