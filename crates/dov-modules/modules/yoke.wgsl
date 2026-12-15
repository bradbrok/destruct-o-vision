/* dov-module
format = 1
id = "dov.yoke"
name = "Yoke"
category = "analog"
tags = ["deflection", "wobbulator", "coil", "scan"]
description = "A pair of coupled deflection coils. Patch the signed X and Y outputs to Scan Processor. Video puts middle gray at rest. Bipolar takes signed video directly. Control signals always use zero as rest. Turn up Drive to saturate the cores, lower Slew to turn steps into ramps, or raise Ringing to make each edge vibrate at the coil frequency. Couple leaks motion into the other axis. Each scan line starts from rest."
kernel = "linescan"

[[input]]
id = "x"
name = "X in"
kind = "mono"

[[input]]
id = "y"
name = "Y in"
kind = "mono"

[[output]]
id = "x_out"
name = "X out"
kind = "mono"

[[output]]
id = "y_out"
name = "Y out"
kind = "mono"

[[param]]
id = "mode"
name = "Input"
choices = ["Video", "Bipolar"]

[[param]]
id = "x_drive"
name = "X drive"
range = [-4.0, 4.0]
default = 1.0
cv = "video"

[[param]]
id = "y_drive"
name = "Y drive"
range = [-4.0, 4.0]
default = 1.0
cv = "video"

[[param]]
id = "bandwidth"
name = "Coil freq"
range = [5.0, 4000.0]
default = 220.0
unit = "kHz"
curve = "exp"
cv = "control"

[[param]]
id = "ringing"
name = "Ringing"
range = [0.0, 1.0]
default = 0.3
cv = "control"

[[param]]
id = "slew"
name = "Slew"
range = [0.01, 20.0]
default = 2.0
unit = "FS/µs"
curve = "exp"

[[param]]
id = "cross"
name = "Couple"
range = [-1.0, 1.0]
default = 0.0
cv = "control"
*/

struct State {
    amp: vec2<f32>,
    current: vec2<f32>,
    velocity: vec2<f32>,
    a: vec2<f32>,
    b: vec2<f32>,
    c: vec2<f32>,
}

fn init_state() -> State {
    return State();
}

// The sum and difference of the coil currents see L + M and L - M.
// Each mode obeys i'' + 2*zeta*w*i' + w²*i = w²*drive. Integrate exactly
// for a held sample, storing velocity as i'/w. The coefficients are
// constant along a line, even when the controls follow a field-rate CV.
fn tune(p: Params, s: ptr<function, State>) {
    let k = 0.85 * clamp(p.cross, -1.0, 1.0);
    let omega = TAU * 1000.0 * clamp(p.bandwidth, 5.0, 4000.0);
    let h = (omega / u.info.sample_rate) * inverseSqrt(vec2<f32>(1.0 + k, 1.0 - k));
    let zeta = 1.0 - 0.93 * clamp(p.ringing, 0.0, 1.0);
    let d = sqrt(max(1.0 - zeta * zeta, 1e-6));
    let decay = exp(-zeta * h);
    let cosine = decay * cos(d * h);
    let b = decay * sin(d * h) / d;
    // At high pixel clocks, subtracting nearly equal floats loses the
    // small current increment. Use its series through the cubic term.
    let small = h * h * (vec2<f32>(0.5) - (zeta / 3.0) * h);
    (*s).a = select(vec2<f32>(1.0) - cosine - zeta * b, small, h < vec2<f32>(0.01));
    (*s).b = b;
    (*s).c = cosine - zeta * b;
}

fn process(ctx: Ctx, inp: Inputs, p: Params, s: ptr<function, State>) -> Outputs {
    if (ctx.x == 0u) {
        tune(p, s);
    }

    // Only texture-backed video needs centering. Controls and empty jacks
    // arrive as scalar values, with zero already at the electrical origin.
    var drive = vec2<f32>(inp.x, inp.y);
    if (p.mode == 0u) {
        drive = select(drive, 2.0 * drive - vec2<f32>(1.0), vec2<bool>(patched_x(), patched_y()));
    }
    let volts = clamp(drive * vec2<f32>(p.x_drive, p.y_drive), vec2<f32>(-4.0), vec2<f32>(4.0));
    let step_limit = vec2<f32>(p.slew * 1e6 / u.info.sample_rate);
    let amp = (*s).amp + clamp(volts - (*s).amp, -step_limit, step_limit);
    (*s).amp = amp;

    let error = 0.5 * vec2<f32>(amp.x + amp.y, amp.x - amp.y) - (*s).current;
    let i = (*s).current + (*s).a * error + (*s).b * (*s).velocity;
    (*s).velocity = (*s).b * error + (*s).c * (*s).velocity;
    (*s).current = i;

    // Soft magnetic saturation: unity slope at zero, asymptotes at ±1.
    let xy = vec2<f32>(i.x + i.y, i.x - i.y);
    let square = xy * xy;
    let flux = xy * inverseSqrt(sqrt(vec2<f32>(1.0) + square * square));
    return Outputs(flux.x, flux.y);
}
