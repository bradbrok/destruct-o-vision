// Scan Processor, pass 2. A tight luminous core, softer shoulders and a
// faint skirt. Keep the spot integral constant as the focus changes.
fn footprint(x: i32, l: i32, r: i32) -> f32 {
    return energy(x - r, l) + energy(x + r, l) + energy(x, l - r) + energy(x, l + r);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= u.info.width || gid.y >= u.info.lines) {
        return;
    }
    let ctx = make_ctx(gid.x, gid.y);
    let x = i32(gid.x);
    let l = i32(gid.y);
    // The same physical spot covers more pixels on a higher line count.
    let spot = min(1.0, knob(9u) * max(1.0, f32(u.info.lines) / 480.0));
    let shoulder = 0.8 * spot * spot;
    let skirt = 0.12 * shoulder;
    let corners = energy(x - 1, l - 1) + energy(x + 1, l - 1)
        + energy(x - 1, l + 1) + energy(x + 1, l + 1);
    let light = (energy(x, l) + shoulder * footprint(x, l, 1)
        + shoulder * shoulder * corners + skirt * footprint(x, l, 2))
        / (1.0 + 4.0 * (shoulder + shoulder * shoulder + skirt));

    // Persist is the time to decay to 1/e in milliseconds. A woven row
    // is refreshed every other field. Excite only unlit phosphor.
    let dt = 1000.0 * f32(ctx.stride) / u.info.field_rate;
    let decay = exp(-dt / max(knob(10u), 0.001));
    let i = ctx.row * u.info.width + ctx.x;
    let level = 1.0 - (1.0 - glow[i] * decay) * exp(-light * knob(8u));
    glow[i] = level;
    let tint = phosphor(u32(round(knob(12u))));
    let color = level * mix(tint, vec3<f32>(1.0), smoothstep(0.65, 1.0, level) * 0.85);
    textureStore(out_0, vec2<u32>(ctx.x, ctx.row), vec4<f32>(color, 1.0));
}
