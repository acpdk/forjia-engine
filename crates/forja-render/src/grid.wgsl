// What the rules keep in each place of a thing. It goes with a material that `reads_grid`, after `coat.wgsl`.

@group(1) @binding(5) var cells_of_grid: texture_3d<f32>;

// The four numbers at a place of the thing, from 0 to 1 along each of its axes: `at.own / at.size + 0.5`.
// They change little by little from the middle of a cell to that of the next one.
fn grid_at(place: vec3f) -> vec4f {
    // `soft` would mix one side with the other.
    let half_cell = 0.5 / grid_size();
    return textureSampleLevel(cells_of_grid, soft, clamp(place, half_cell, 1 - half_cell), 0);
}

// Those of one cell, and those of the nearest one outside: the end of a side is already there.
fn cell_at(cell: vec3i) -> vec4f {
    return textureLoad(cells_of_grid, clamp(cell, vec3i(0), vec3i(grid_size()) - 1), 0);
}

// How many cells there are along x, y and z.
fn grid_size() -> vec3f {
    return vec3f(textureDimensions(cells_of_grid));
}
