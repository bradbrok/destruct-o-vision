// Shared display buffers, field-local point spread and phosphor colors.
@group(0) @binding(20) var<storage, read_write> beam: array<u32>;
@group(0) @binding(21) var<storage, read_write> glow: array<f32>;
@group(0) @binding(16) var out_0: texture_storage_2d<rgba16float, write>;

fn energy(x: i32, line: i32) -> f32 {
    let w = i32(u.info.width);
    let l = clamp(line, 0, i32(u.info.lines) - 1);
    return f32(beam[u32(l * w + clamp(x, 0, w - 1))]) / energy_scale();
}

fn phosphor(kind: u32) -> vec3<f32> {
    switch kind {
        // P7: blue-white.
        case 1u: {
            return vec3<f32>(0.45, 0.65, 1.0);
        }
        // P134: amber.
        case 2u: {
            return vec3<f32>(1.0, 0.62, 0.12);
        }
        // P4: white.
        case 3u: {
            return vec3<f32>(0.92, 0.94, 1.0);
        }
        // P31: green.
        default: {
            return vec3<f32>(0.3, 1.0, 0.4);
        }
    }
}
