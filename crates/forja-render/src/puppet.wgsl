// The corners of the drawings of a puppet. Goes after `sprite_place.wgsl` and what draws the pixels of a
// sprite, which draws these too.

struct PuppetCorner {
    @location(0) position: vec3f,
    // Its place in the cell, to the right and down.
    @location(1) tile: vec2f,
    @location(2) across: vec3f,
    @location(3) up: vec3f,
    @location(4) tint: vec3f,
    @location(5) cell: f32,
    @location(6) offset: vec2f,
    // How many parts are behind this one, and then 1, or -1 when left and right change places.
    @location(7) rank: vec2f,
    @location(8) paint: vec2f,
}

// How much nearer each part is than the one behind it, so little that nothing else fits between them. It
// is of the depth of the picture and not of the scene, so that a far puppet keeps its order.
const RANK = 0.0000005;

fn puppet_clip(position: vec3f, offset: vec2f, rank: f32) -> vec4f {
    var clip = view.view_projection * vec4f(position, 1);
    clip += vec4f(offset * view.sun.w, -rank * RANK, 0) * clip.w;
    return clip;
}

@vertex
fn puppet(in: PuppetCorner) -> Corner {
    var out: Corner;
    out.clip = puppet_clip(in.position, in.offset, in.rank.x);
    out.tile = in.tile;
    out.tint = in.tint;
    out.cell = in.cell;
    out.across = in.across;
    out.up = in.up;
    out.front = in.rank.y * normalize(cross(in.across, in.up));
    out.world = in.position;
    out.paint = in.paint;
    // It stops no light, so none of the shadows is its own.
    out.blocks = vec2f(0);
    return out;
}

@vertex
fn puppet_moved(in: PuppetCorner, @location(9) last: vec3f) -> Moved {
    let clip = puppet_clip(in.position, in.offset, in.rank.x);
    return Moved(clip, clip, view.last * vec4f(last, 1));
}
