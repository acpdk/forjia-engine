// The scene around the camera as cells that know how far the nearest surface is, in boxes that are
// each twice as large as the one before. Put before the shaders that read it.

// A cell keeps the distance to at most so many cells from it, and to so many inside things.
const BAND = 4.0;
const DEEP = 2.0;
// A surface nearer than this to the middle of a cell, in cells, is in it.
const TOUCHES = 0.6;
const CELLS_OF_LEVEL = 131072;

// From a cell to the surface, in cells. What was never written is far.
fn cells_to_surface(word: u32) -> f32 {
    let near = f32(word >> 16);
    if near == 0 { return BAND; }
    return BAND - (near - 1) / 65534 * (BAND + DEEP);
}

fn cell_index(cell: vec3i, level: i32) -> i32 {
    return cell.x + WORLD_CELLS.x * (cell.y + WORLD_CELLS.y * cell.z) + level * CELLS_OF_LEVEL;
}

fn cell_middle(cell: vec3i, level: i32) -> vec3f {
    return levels[level].xyz + (vec3f(cell) + 0.5) * levels[level].w;
}

// The finest box from `first` that has a place, or -1.
fn level_with(place: vec3f, first: i32) -> i32 {
    for (var level = first; level < LEVELS; level++) {
        let at = (place - levels[level].xyz) / levels[level].w;
        if all(at >= vec3f(0)) && all(at < vec3f(WORLD_CELLS)) { return level; }
    }
    return -1;
}
