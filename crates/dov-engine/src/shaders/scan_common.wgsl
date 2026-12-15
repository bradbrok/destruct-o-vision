// Keep precision in the shadows at SD. Leave a bit of headroom in the
// u32 accumulator even if an entire 4096² raster collapses onto one dot.
// Every sample has at most one unit of charge, divided across its path.
fn energy_scale() -> f32 {
    return min(4096.0, floor(2147483648.0 / f32(u.info.width * u.info.lines)));
}
