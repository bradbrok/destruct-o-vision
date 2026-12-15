// A moving beam leaves a fixed-point charge on the current field.
@group(0) @binding(20) var<storage, read_write> beam: array<atomic<u32>>;

fn deposit(x: i32, line: i32, e: f32) {
    if (x < 0 || line < 0 || x >= i32(u.info.width) || line >= i32(u.info.lines) || e <= 0.0) {
        return;
    }
    atomicAdd(&beam[u32(line) * u.info.width + u32(x)], u32(e * energy_scale()));
}

// Energy `e` at `q`, shared among the four nearest samples.
fn splat(q: vec2<f32>, e: f32) {
    let p = q - vec2<f32>(0.5);
    let f = floor(p);
    let t = p - f;
    let x = i32(f.x);
    let y = i32(f.y);
    deposit(x, y, e * (1.0 - t.x) * (1.0 - t.y));
    deposit(x + 1, y, e * t.x * (1.0 - t.y));
    deposit(x, y + 1, e * (1.0 - t.x) * t.y);
    deposit(x + 1, y + 1, e * t.x * t.y);
}
