// XY display pass 2: the phosphor. It glows with the energy the beam left
// this field, spread by the spot's focus, and fades as Persist lets it.
// Knobs (see `library::VECTOR`): 6 focus, 7 brightness, 8 persistence,
// 9 phosphor.

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= u.info.width || gid.y >= u.info.lines) {
        return;
    }
    let ctx = make_ctx(gid.x, gid.y);
    let x = i32(gid.x);
    let l = i32(gid.y);
    // Focus: a soft spot spreads the energy over its neighbors.
    let f = clamp(knob(6u), 0.0, 1.0);
    let edge = 0.6 * f;
    let corner = 0.35 * f;
    let e = (energy(x, l)
        + edge * (energy(x - 1, l) + energy(x + 1, l) + energy(x, l - 1) + energy(x, l + 1))
        + corner * (energy(x - 1, l - 1) + energy(x + 1, l - 1) + energy(x - 1, l + 1) + energy(x + 1, l + 1)))
        / (1.0 + 4.0 * edge + 4.0 * corner);
    // Persist: from gone by the next field to a long fade over seconds.
    let p = clamp(knob(8u), 0.0, 1.0);
    let decay = exp(-1.0 / (0.5 + p * p * 90.0));
    let i = ctx.row * u.info.width + ctx.x;
    let g = glow[i] * decay + e * max(knob(7u), 0.0);
    glow[i] = g;
    let level = 1.0 - exp(-g);
    // Where the beam lingers the phosphor saturates toward white.
    let color = mix(phosphor(u32(round(knob(9u)))) * level, vec3<f32>(level), smoothstep(0.6, 1.0, level) * 0.6);
    textureStore(out_0, vec2<u32>(ctx.x, ctx.row), vec4<f32>(color, 1.0));
}
