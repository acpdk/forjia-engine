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
        let fine = fine_point(index, item, instance);
        let rest = Bent(
            item.position + turn(item.rotation, fine.point.point), turn(item.rotation, fine.point.normal));
        let bent = bend(rest, fine.point.uv, fine.across, fine.down, fine.apart, instance, ago);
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

// A point of a shape with many corners, how its `uv` changes in a metre along each axis, and how far the next
// ones are.
struct FinePoint {
    point: Point,
    across: vec3f,
    down: vec3f,
    apart: f32,
}

// Two sides of a box, whose ends are at -1 and 1.
struct Sides {
    cells: vec2u,
    near: vec2f,
    spread: vec2f,
    size: vec2f,
}

fn fine_point(index: u32, item: Item, instance: u32) -> FinePoint {
    let near = coats.all[instance].near;
    if item.shape != BOX {
        let point = round_of(index, item.size, item.shape, FINE_BANDS, FINE_SLICES);
        let radius = max(length(point.point.xz), 0.001);
        let east = vec3f(point.point.z, 0, -point.point.x) / radius;
        let north = cross(point.normal, east);
        return FinePoint(point, east / (2 * PI * radius), -north * 2 / (PI * max(item.size.y, 0.001)), near.w);
    }
    // The sides that look along x, y and z have the cells of the other two, twice.
    var square = index / 6;
    var face = 0u;
    var right = vec3f(1, 0, 0);
    var up = vec3f(0, -1, 0);
    let cells = vec3u(coats.all[instance].cells.xyz);
    let spread = coats.all[instance].spread.xyz;
    var along = Sides(cells.xy, near.xy, spread.xy, item.size.xy);
    if square >= 2 * along.cells.x * along.cells.y {
        square -= 2 * along.cells.x * along.cells.y;
        face = 4;
        along = Sides(cells.zx, near.zx, spread.zx, item.size.zx);
        right = right.yzx;
        up = up.yzx;
        if square >= 2 * along.cells.x * along.cells.y {
            square -= 2 * along.cells.x * along.cells.y;
            face = 2;
            along = Sides(cells.yz, near.yz, spread.yz, item.size.yz);
            right = right.yzx;
            up = up.yzx;
        }
    }
    let is_back = square / (along.cells.x * along.cells.y);
    square = square % (along.cells.x * along.cells.y);
    var patch_corners = PATCH;
    let corner = vec2u((patch_corners[index % 6] + 1) / 2);
    let at = vec2u(square % along.cells.x, square / along.cells.x) + corner;
    // Both ends of a side get the same numbers, so that no light comes through its edges.
    let place = vec2f(2 * vec2i(at) - vec2i(along.cells)) / vec2f(along.cells);
    // The first side goes the other way on a face that looks back.
    let way = vec2f(select(1.0, -1.0, is_back == 1), 1);
    let found = nearer(place * way, along);
    let point = on_side(face + is_back, found.place * way, item.size);
    right *= way.x;
    let size = max(item.size, vec3f(0.001));
    return FinePoint(point, right / size, up / size, found.apart);
}

// Where a corner goes along two sides, and how far the next one is.
struct Nearer {
    place: vec2f,
    apart: f32,
}

// Brings corners that are evenly apart to where they have to be closest. The ends stay.
fn nearer(even: vec2f, along: Sides) -> Nearer {
    let gaps = along.size / vec2f(along.cells);
    if all(along.spread == vec2f(0)) { return Nearer(even, max(gaps.x, gaps.y)); }
    let most = sinh(along.spread);
    let room = 1 + abs(along.near);
    let place = clamp(along.near + sinh(along.spread * even) / most * room, vec2f(-1), vec2f(1));
    let wide = gaps * along.spread * cosh(along.spread * even) / most * room;
    return Nearer(select(place, even, abs(even) >= vec2f(1)), max(wide.x, wide.y));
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
