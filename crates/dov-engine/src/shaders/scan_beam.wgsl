// Scan Processor, pass 1. Trace the source in scan order. Each invocation
// owns the path from one sample to the next, including its first endpoint.
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var bend_x: texture_2d<f32>;
@group(0) @binding(3) var bend_y: texture_2d<f32>;
@group(0) @binding(4) var intensity: texture_2d<f32>;

fn voltage(source: texture_2d<f32>, jack: u32, p: vec2<i32>) -> f32 {
    if (u.inputs[jack].w > 0.5) {
        return luma(textureLoad(source, p, 0).rgb);
    }
    return u.inputs[jack].x;
}

fn project(x: u32, line: u32, sweep: u32, count: u32) -> vec3<f32> {
    let ctx = make_ctx(x, line);
    let p = vec2<i32>(i32(x), i32(ctx.row));
    let v = clamp(voltage(picture, 0u, p), 0.0, 1.0);
    let drive = vec2<f32>(voltage(bend_x, 1u, p), voltage(bend_y, 2u, p));
    let gate = clamp(voltage(intensity, 3u, p), 0.0, 1.0);

    // Rotate in physical image units before tipping the plane. In sparse
    // mode place sweeps at equal intervals, independent of source rounding.
    let y = select((f32(sweep) + 0.5) / f32(count), ctx.uv.y, count == u.info.lines);
    let plane = vec2<f32>((ctx.uv.x - 0.5) * ctx.aspect, y - 0.5);
    let turn = radians(knob(3u));
    let tilt = radians(clamp(knob(2u), -90.0, 90.0));
    let along = dot(plane, vec2<f32>(cos(turn), -sin(turn)));
    let across = dot(plane, vec2<f32>(sin(turn), cos(turn)));
    let relief = clamp(knob(0u), -1.5, 1.5) * (v - knob(1u));
    let tipped = across * cos(tilt) - relief * sin(tilt);
    let uv = vec2<f32>(0.5) + knob(4u) * vec2<f32>(along / ctx.aspect, tipped)
        + vec2<f32>(knob(5u), -knob(6u)) * clamp(drive, vec2<f32>(-4.0), vec2<f32>(4.0));

    // The beam buffer holds only this field. Convert woven pixel centers
    // back into field coordinates, keeping odd and even scans independent.
    let q = vec2<f32>(uv.x * f32(u.info.width),
        (uv.y * f32(u.info.height) - f32(u.info.parity) - 0.5) / f32(ctx.stride) + 0.5);
    return vec3<f32>(q, gate * mix(v, 1.0, knob(11u)));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let density = array<u32, 8>(u.info.lines, 192u, 128u, 96u, 64u, 48u, 32u, 16u);
    let count = min(u.info.lines, density[min(7u, u32(round(knob(7u))))]);
    if (gid.x >= u.info.width || gid.y >= count) {
        return;
    }
    let line = ((2u * gid.y + 1u) * u.info.lines) / (2u * count);
    let a = project(gid.x, line, gid.y, count);
    // Blank the horizontal retrace. Never draw back to the next line.
    let b = project(min(gid.x + 1u, u.info.width - 1u), line, gid.y, count);
    let span = abs(b.xy - a.xy);
    let distance_px = max(span.x, span.y);
    // The faster the spot moves, the less charge per pixel. Limit work
    // across sharp cuts and noise, which move too fast to leave much light.
    let steps = u32(clamp(ceil(distance_px - 0.001), 1.0, 32.0));
    let charge = a.z / max(f32(steps), distance_px);
    for (var k = 0u; k < steps; k++) {
        splat(mix(a.xy, b.xy, f32(k) / f32(steps)), charge);
    }
}
