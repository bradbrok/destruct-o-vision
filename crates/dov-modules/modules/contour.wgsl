/* dov-module
format = 1
id = "dov.contour"
name = "Contour"
category = "process"
description = "Seven comparators slice luma into eight shades. Center sets the middle threshold and Spacing spreads the others out around it. Steps gives the staircase, Bands keys alternate shades and Solar reverses the slope at each crossing. Lines marks the crossings with stripes. Width sets their thickness as a fraction of the spacing. Knee softens all four outputs."
kernel = "pointwise"

[[input]]
id = "sig"
name = "In"
kind = "mono"

[[output]]
id = "steps"
name = "Steps"
kind = "mono"

[[output]]
id = "lines"
name = "Lines"
kind = "mono"

[[output]]
id = "bands"
name = "Bands"
kind = "mono"

[[output]]
id = "solar"
name = "Solar"
kind = "mono"

[[param]]
id = "center"
name = "Center"
range = [0.0, 1.0]
default = 0.5
cv = "video"

[[param]]
id = "spacing"
name = "Spacing"
range = [0.01, 0.5]
curve = "exp"
default = 0.125
cv = "video"

[[param]]
id = "width"
name = "Width"
range = [0.0, 1.0]
default = 0.16
cv = "video"

[[param]]
id = "knee"
name = "Knee"
range = [0.0, 0.5]
default = 0.035
cv = "video"
*/

fn process(ctx: Ctx, inp: Inputs, p: Params) -> Outputs {
    // Measure in ladder steps. Split the taps between the two buses of a
    // differential summing amp: -3, -1, +1, +3 on one and -2, 0, +2 on the other.
    let x = clamp((inp.sig - p.center) / max(p.spacing, 0.01), -4.0, 4.0);
    let a = vec4<f32>(x) - vec4<f32>(-3.0, -1.0, 1.0, 3.0);
    let b = vec3<f32>(x) - vec3<f32>(-2.0, 0.0, 2.0);
    let k = vec4<f32>(clamp(p.knee, 1e-4, 0.5));
    let ga = smoothstep(-k, k, a);
    let gb = smoothstep(-k.xyz, k.xyz, b);
    let sa = dot(ga, vec4<f32>(1.0));
    let sb = dot(gb, vec3<f32>(1.0));
    var o: Outputs;
    o.steps = (sa + sb) / 7.0;
    o.bands = sa - sb;

    // A window comparator per tap. Subtracting the two soft transitions
    // lets narrow lines fade away and wide ones meet without a seam.
    let w = vec4<f32>(0.5 * saturate(p.width));
    let wa = smoothstep(-k, k, a + w) - smoothstep(-k, k, a - w);
    let wb = smoothstep(-k.xyz, k.xyz, b + w.xyz) - smoothstep(-k.xyz, k.xyz, b - w.xyz);
    o.lines = dot(wa, vec4<f32>(1.0)) + dot(wb, vec3<f32>(1.0));

    // Each open gate feeds back twice the distance past its tap, with
    // alternating polarity. The slope flips at each tap without a jump.
    o.solar = saturate(x + 4.0 - 2.0 * (dot(a, ga) - dot(b, gb)));
    return o;
}
