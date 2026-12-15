// A diode folder turns a ramp into triangles. Round both knees so a
// ridge has zero slope at its crest and at the foot of the next ridge.
fn ridge(cycles: f32) -> f32 {
    return smoothstep(0.0, 1.0, fold(1.0 + 2.0 * cycles));
}

fn process(ctx: Ctx, inp: Inputs, p: Params) -> Outputs {
    // Center the two raster ramps and give the hill a slightly wider base.
    // Invert the sum of their parabolas, half-wave rectify, then square
    // again to meet the black pedestal with no corner in the scan line.
    let center = vec2<f32>(0.5) + 0.5 * vec2<f32>(p.x, p.y);
    let q = (ctx.uv - center) * vec2<f32>(0.84 * ctx.aspect, 1.0) / max(p.size, 0.001);
    let cap = max(1.0 - dot(q, q), 0.0);
    var o: Outputs;
    o.dome = cap * cap;

    // Cross-modulate the ramps before feeding the folders. Opposite drift
    // gives the two slopes different profiles. A whole turn always loops.
    let t = fract(p.phase + u.extra[0].x);
    let h = q.x + 0.28 * (ridge(0.67 * q.y - 0.21 * q.x + t + 0.18) - 0.5);
    let v = q.y + 0.24 * (ridge(0.50 * q.x + 0.66 * q.y - t - 0.12) - 0.5);

    // The broad crest bends the next set of ridges, and those in turn
    // bend the fine ones. The dome controls the gain of the entire stack.
    let crest = ridge(1.52 * h + 0.36 * v + t - 0.09);
    let spur = ridge(2.79 * h - 0.78 * v + 0.28 * crest - t - 0.33);
    let ripple = ridge(4.84 * h + 0.66 * v + 0.17 * spur + 2.0 * t + 0.12);
    let gain = 0.11 + 0.53 * crest + 0.26 * spur + 0.10 * ripple;
    o.terrain = o.dome * mix(1.0, gain, clamp(p.ridges, 0.0, 1.0));
    return o;
}
