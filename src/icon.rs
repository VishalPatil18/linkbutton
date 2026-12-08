//! Procedurally drawn "chain link" glyph, used for the menu bar icon and the app icon.

/// Renders the link glyph as RGBA pixels. With `template`, the glyph is black
/// with alpha (macOS tints template images for light and dark menu bars).
/// Otherwise it is drawn white on a rounded-square brand background.
pub fn link_glyph_rgba(size: u32, template: bool) -> Vec<u8> {
    let n = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    // Glyph geometry in normalized units, where [-1, 1] spans the image.
    let scale = if template { 1.0 } else { 0.62 };
    let axis = (std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2);
    let (offset, half_len, radius, thickness) = (0.34 * scale, 0.26 * scale, 0.27 * scale, 0.15 * scale);
    let px_per_unit = n / 2.0;

    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / n * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / n * 2.0 - 1.0;

            let mut ring = 0.0f32;
            for sign in [-1.0f32, 1.0] {
                let c = (axis.0 * offset * sign, axis.1 * offset * sign);
                let d = dist_to_segment(
                    (u, v),
                    (c.0 - axis.0 * half_len, c.1 - axis.1 * half_len),
                    (c.0 + axis.0 * half_len, c.1 + axis.1 * half_len),
                );
                let edge = (d - radius).abs() - thickness / 2.0;
                ring = ring.max((0.5 - edge * px_per_unit).clamp(0.0, 1.0));
            }

            let i = ((y * size + x) * 4) as usize;
            if template {
                out[i..i + 4].copy_from_slice(&[0, 0, 0, (ring * 255.0) as u8]);
            } else {
                // Rounded-square background (macOS icon grid: ~80% of canvas).
                let bg = rounded_square_coverage(u, v, 0.8, 0.36, px_per_unit);
                // Brand blue gradient, top to bottom.
                let t = (v + 1.0) / 2.0;
                let base = [lerp(47.0, 29.0, t), lerp(107.0, 78.0, t), lerp(246.0, 216.0, t)];
                let rgb = [
                    lerp(base[0], 255.0, ring),
                    lerp(base[1], 255.0, ring),
                    lerp(base[2], 255.0, ring),
                ];
                out[i..i + 4].copy_from_slice(&[
                    rgb[0] as u8,
                    rgb[1] as u8,
                    rgb[2] as u8,
                    (bg * 255.0) as u8,
                ]);
            }
        }
    }
    out
}

/// Writes the macOS app icon sizes into `dir` (an `.iconset` folder) for `iconutil`.
pub fn write_iconset(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for base in [16u32, 32, 128, 256, 512] {
        for scale in [1u32, 2] {
            let px = base * scale;
            let name = if scale == 1 { format!("icon_{base}x{base}.png") } else { format!("icon_{base}x{base}@2x.png") };
            std::fs::write(dir.join(name), encode_png(px, px, &link_glyph_rgba(px, false)))?;
        }
    }
    Ok(())
}

/// Minimal PNG encoder: 8-bit RGBA, stored (uncompressed) deflate blocks.
fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0); // filter: none
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65_535).peekable();
    while let Some(block) = blocks.next() {
        zlib.push(u8::from(blocks.peek().is_none()));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit, RGBA

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &ihdr), (b"IDAT", &zlib), (b"IEND", &Vec::new())] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    }
    png
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let ap = (p.0 - a.0, p.1 - a.1);
    let t = ((ap.0 * ab.0 + ap.1 * ab.1) / (ab.0 * ab.0 + ab.1 * ab.1)).clamp(0.0, 1.0);
    let q = (a.0 + ab.0 * t, a.1 + ab.1 * t);
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

fn rounded_square_coverage(u: f32, v: f32, half: f32, radius: f32, px_per_unit: f32) -> f32 {
    let qx = u.abs() - (half - radius);
    let qy = v.abs() - (half - radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
    (0.5 - outside * px_per_unit).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_has_ink_and_transparent_corners() {
        let px = link_glyph_rgba(36, true);
        assert_eq!(px.len(), 36 * 36 * 4);
        assert_eq!(px[3], 0, "top-left corner is transparent");
        assert!(px.chunks(4).any(|p| p[3] == 255), "glyph has solid pixels");
    }

    #[test]
    fn crc32_matches_reference() {
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }

    #[test]
    fn png_has_signature_and_end_chunk() {
        let png = encode_png(2, 2, &[255; 16]);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }
}
