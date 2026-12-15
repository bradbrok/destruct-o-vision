// XY display pass 1: the beam. One invocation per stretch between two
// points: the beam spends one sample period on it, so its energy spreads
// along it, and a fast jump leaves only a faint trace.

@group(0) @binding(32) var<storage, read> points: array<vec2<f32>>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = u32(u.extra[0].x);
    let i = gid.x;
    if (i + 1u >= count) {
        return;
    }
    let a = to_field(points[i]);
    let b = to_field(points[i + 1u]);
    let steps = u32(clamp(ceil(length(b - a)), 1.0, 512.0));
    let e = 1.0 / f32(steps);
    for (var k = 0u; k < steps; k = k + 1u) {
        splat(mix(a, b, (f32(k) + 0.5) / f32(steps)), e);
    }
}
