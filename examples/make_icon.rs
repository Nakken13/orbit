//! Regenerates `assets/orbit.ico` from the vector definition used by the window icon.
fn main() {
    let sizes = [16u32, 24, 32, 48, 64, 256];
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let mut out = Vec::new();
            let mut e = png::Encoder::new(&mut out, s, s);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&orbit::icons::app_icon(s).rgba).unwrap();
            out
        })
        .collect();
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, png) in sizes.iter().zip(&images) {
        let side = u8::try_from(*s).unwrap_or(0);
        ico.extend([side, side, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    images.iter().for_each(|i| ico.extend(i));
    std::fs::write("assets/orbit.ico", ico).unwrap();
}
