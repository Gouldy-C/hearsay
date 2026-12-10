//! Generate packaging/windows/hearsay.ico (the app/installer icon):
//! a blue rounded square with a white speaker and sound waves.
//!   cargo run --example make_icon
use std::io::Write;

/// Coverage (0..=1) of the speaker glyph at point (x, y) in a 32-unit square.
fn glyph(x: f32, y: f32) -> bool {
    let dy = (y - 16.0).abs();
    let body = (6.0..=11.0).contains(&x) && dy <= 4.0;
    let cone = (11.0..=17.0).contains(&x) && dy <= 4.0 + (x - 11.0) * 1.05;
    let (dx, r) = (x - 15.5, ((x - 15.5).powi(2) + (y - 16.0).powi(2)).sqrt());
    let in_arc = dx > 0.0 && (y - 16.0).abs() < dx * 1.25;
    body || cone || (in_arc && (r - 6.5).abs() <= 1.2) || (in_arc && (r - 10.5).abs() <= 1.2)
}

fn rounded_square(x: f32, y: f32) -> bool {
    let (r, lo, hi) = (7.0, 1.0, 31.0);
    let cx = x.clamp(lo + r, hi - r);
    let cy = y.clamp(lo + r, hi - r);
    (lo..=hi).contains(&x) && (lo..=hi).contains(&y) && (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// Top-down BGRA pixels.
fn render(size: u32) -> Vec<u8> {
    let s = 32.0 / size as f32;
    let n = 4;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut bg, mut fg) = (0, 0);
            for sy in 0..n {
                for sx in 0..n {
                    let x = (px as f32 + (sx as f32 + 0.5) / n as f32) * s;
                    let y = (py as f32 + (sy as f32 + 0.5) / n as f32) * s;
                    if rounded_square(x, y) {
                        bg += 1;
                        if glyph(x, y) {
                            fg += 1;
                        }
                    }
                }
            }
            let total = (n * n) as f32;
            let a = bg as f32 / total;
            let w = if bg > 0 { fg as f32 / bg as f32 } else { 0.0 };
            // Blend white glyph over #2563EB.
            let mix = |c: f32| (c + (255.0 - c) * w).round() as u8;
            out.extend_from_slice(&[mix(0xEB as f32), mix(0x63 as f32), mix(0x25 as f32), (a * 255.0).round() as u8]);
        }
    }
    out
}

fn bmp_entry(size: u32) -> Vec<u8> {
    let px = render(size);
    let mut d = Vec::new();
    // BITMAPINFOHEADER: height is doubled (XOR + AND masks).
    for v in [40u32, size, size * 2] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&32u16.to_le_bytes());
    d.extend_from_slice(&[0u8; 24]);
    for row in (0..size).rev() {
        let start = (row * size * 4) as usize;
        d.extend_from_slice(&px[start..start + (size * 4) as usize]);
    }
    let mask_row = size.div_ceil(32) * 4;
    d.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
    d
}

fn main() {
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| bmp_entry(s)).collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&s, img) in sizes.iter().zip(&images) {
        let b = if s >= 256 { 0 } else { s as u8 };
        ico.extend_from_slice(&[b, b, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        ico.extend_from_slice(img);
    }
    std::fs::create_dir_all("packaging/windows").unwrap();
    std::fs::File::create("packaging/windows/hearsay.ico").unwrap().write_all(&ico).unwrap();
    println!("wrote packaging/windows/hearsay.ico ({} bytes, sizes {:?})", ico.len(), sizes);
}
