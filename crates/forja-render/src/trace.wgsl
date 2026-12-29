// Rays that go through the cells of `world.wgsl`. Put after it before the shaders that need them.
@group(1) @binding(0) var<storage, read> cells: array<u32>;
const MOST_STEPS = 96;

// What a ray meets.
struct Hit {
    away: f32,
    // Its place in `cells`, or -1 for the sky.
    cell: i32,
}

// Goes from `start` until a cell with a surface or until `reach` metres.
fn trace(start: vec3f, toward: vec3f, first: i32, reach: f32) -> Hit {
    var away = 0.0;
    var level = first;
    var last = -1;
    for (var step = 0; step < MOST_STEPS; step++) {
        if away >= reach { return Hit(reach, -1); }
        let place = start + toward * away;
        level = level_with(place, level);
        if level < 0 { return Hit(reach, -1); }
        let side = levels[level].w;
        let cell = vec3i((place - levels[level].xyz) / side);
        last = cell_index(cell, level);
        remember(last);
        let distance = cells_to_surface(cells[last]);
        if distance < TOUCHES { return Hit(away, last); }
        // The nearest surface may be on this side of the middle of the cell.
        let aside = length(place - cell_middle(cell, level)) / side;
        away += max(distance - aside, 0.5) * side;
    }
    return Hit(away, last);
}
