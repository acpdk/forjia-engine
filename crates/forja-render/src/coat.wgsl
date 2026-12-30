// A shape with a material of the game. It goes beside `at.wgsl`.

struct Corner {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec3f,
    @location(4) @interpolate(flat) thing: u32,
}

fn corner_of(index: u32, instance: u32, item: Item, ago: f32) -> Corner {
    var world: vec3f;
    var normal: vec3f;
    var uv: vec2f;
    if BENDS {
        let fine = fine_point(index, item, vec3u(coats.all[instance].cells.xyz));
        let rest = Bent(
            item.position + turn(item.rotation, fine.point.point), turn(item.rotation, fine.point.normal));
        let bent = bend(rest, fine.point.uv, fine.across, fine.down, instance, ago);
        world = bent.world;
        normal = bent.normal;
        uv = fine.point.uv;
    } else {
        let placed = place_corner(index, item);
        world = placed.world;
        normal = placed.normal;
        uv = placed.uv;
    }
    return Corner(view.view_projection * vec4f(world, 1), world, normal, uv, item.color, instance);
}

// A point of a shape with many corners, and how its `uv` changes in a metre along each axis.
struct FinePoint {
    point: Point,
    across: vec3f,
    down: vec3f,
}

fn fine_point(index: u32, item: Item, cells: vec3u) -> FinePoint {
    if item.shape != BOX {
        let point = round_of(index, item.size, item.shape, FINE_BANDS, FINE_SLICES);
        let radius = max(length(point.point.xz), 0.001);
        let east = vec3f(point.point.z, 0, -point.point.x) / radius;
        let north = cross(point.normal, east);
        return FinePoint(point, east / (2 * PI * radius), -north * 2 / (PI * max(item.size.y, 0.001)));
    }
    // The sides that look along x, y and z have the cells of the other two, twice.
    var square = index / 6;
    var face = 0u;
    var right = vec3f(1, 0, 0);
    var up = vec3f(0, -1, 0);
    var along = cells.xy;
    if square >= 2 * along.x * along.y {
        square -= 2 * along.x * along.y;
        face = 4;
        along = cells.zx;
        right = right.yzx;
        up = up.yzx;
        if square >= 2 * along.x * along.y {
            square -= 2 * along.x * along.y;
            face = 2;
            along = cells.yz;
            right = right.yzx;
            up = up.yzx;
        }
    }
    let is_back = square / (along.x * along.y);
    square = square % (along.x * along.y);
    var patch_corners = PATCH;
    let corner = vec2u((patch_corners[index % 6] + 1) / 2);
    let at = vec2u(square % along.x, square / along.x) + corner;
    // Both ends of a side get the same numbers, so that no light comes through its edges.
    let place = vec2f(2 * vec2i(at) - vec2i(along)) / vec2f(along);
    let point = on_side(face + is_back, place, item.size);
    right *= select(1.0, -1.0, is_back == 1);
    let size = max(item.size, vec3f(0.001));
    return FinePoint(point, right / size, up / size);
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32, item: Item,
) -> Corner {
    return corner_of(index, instance, item, 0);
}

@vertex
fn vertex_moved(
    @builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32, item: Item, step: Step,
) -> Moved {
    let corner = corner_of(index, instance, item, 0);
    var last = corner.world;
    if BENDS { last = corner_of(index, instance, item, coats.ago).world; }
    return moved_from(corner.clip, last, step);
}

fn surface_of(in: Corner, is_front: bool) -> Surface {
    var plain: Surface;
    plain.color = in.color;
    plain.opacity = 1;
    plain.cutoff = 0.5;
    plain.normal = normalize(in.normal);
    plain.roughness = 1;
    plain.shine = PLAIN_SHINE;
    plain.open = 1;
    return coated(plain, in.world, in.uv, in.thing);
}
