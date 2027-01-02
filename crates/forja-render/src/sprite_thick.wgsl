// Drawings with thickness: the drawing in front, the same behind, and a side that follows its edge. It goes
// after `sprite_place.wgsl` and one of `sprite_thick_pixels.wgsl` and `sprite_thick_smooth.wgsl`.

struct Body {
    // Shares of the cell to the right and down, and of the thickness to the front, from -0.5 to 0.5.
    @location(10) at: vec3f,
    // Where the drawing has its colour.
    @location(14) color_at: vec2f,
    // Where a side looks, to the right and down. 0 in front and behind.
    @location(15) side: vec2f,
}

// Whether light may be on the side that looks away from it.
const LIGHTS_BEHIND = true;

// Softer than on a real surface, so that a drawing keeps its lines and its colours.
fn lit_share(facing: f32, clear: f32) -> f32 {
    return smoothstep(-0.35, 0.9, facing) * clear;
}

fn point_of(place: Place, body: Body) -> Corner {
    let is_flipped = place.flip > 0;
    let corner = vec2f(select(body.at.x, 1 - body.at.x, is_flipped), body.at.y);
    let front = normalize(cross(place.across, place.up));
    var out = corner_at(corner, front * place.thickness * body.at.z, place);
    out.tile = body.color_at;
    if any(body.side != vec2f(0)) {
        // `across` already looks to the right of the drawing.
        out.front = normalize(out.across * body.side.x - out.up * body.side.y);
    } else {
        out.front = front * sign(body.at.z);
    }
    return out;
}

@vertex
fn vertex(place: Place, body: Body) -> Corner {
    return point_of(place, body);
}

@vertex
fn vertex_moved(place: Place, body: Body, step: Step) -> Moved {
    let corner = point_of(place, body);
    return moved_from(corner.clip, corner.world, step);
}

fn is_side(in: Corner) -> bool {
    return abs(dot(in.front, cross(in.across, in.up))) < 0.5;
}

fn seen(in: Corner) -> Seen {
    let drawn = drawn_at(in);
    let on_side = is_side(in);
    if drawn.color.a < 0.5 && !on_side { discard; }
    let base = drawn.color.rgb * in.tint;
    if sheet.light == 0 { return Seen(vec4f(through_fog(base, in.world), 1), vec4f(0)); }
    own_blocker = in.blocks;
    var normal = in.front;
    if sheet.light != 2 && !on_side {
        normal = normalize(in.across * drawn.bump.x + in.up * drawn.bump.y + in.front * drawn.bump.z);
    }
    let light = light_around(in.world, normal) * contact_at(in.clip) + sun_on(in.world, normal)
        + lamps_on(in.clip, in.world, normal);
    return seen_in_room(vec4f(through_fog(base * light, in.world), 1), base, in.world);
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    return seen(in).light;
}

@fragment
fn fragment_in_room(in: Corner) -> Seen {
    return seen(in);
}

@fragment
fn shadow(in: Corner) {
    if drawn_at(in).color.a < 0.5 && !is_side(in) { discard; }
}
