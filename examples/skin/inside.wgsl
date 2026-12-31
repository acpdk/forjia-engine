// What light goes into and comes out beside: wax, marble, milk, jade. `goes` is how many millimetres red, green
// and blue go, `rough` how rough it is, and `veins` how dark those of a stone are.
fn surface(at: At, plain: Surface) -> Surface {
    var out = plain;
    out.softness = at.numbers.goes;
    out.roughness = at.numbers.rough;
    let place = at.own * 14;
    let bent = place + 2.5 * vec3f(smooth_chance(place), smooth_chance(place + 31), smooth_chance(place + 57));
    let vein = 1 - abs(2 * smooth_chance(bent) - 1);
    out.color *= 1 - at.numbers.veins * pow(vein, 8);
    return out;
}
