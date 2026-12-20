//! Renders the tray icon: a sun whose disc fills from the bottom with the
//! current brightness level. Drawn with 4×4 supersampling for anti-aliasing.

use ksni::Icon;

use crate::brightness::Brightness;

const SUN: [u8; 3] = [0xF5, 0xB7, 0x2E];
const DIM: [u8; 3] = [0x80, 0x80, 0x80];

pub fn render(level: Brightness, sizes: &[i32]) -> Vec<Icon> {
    sizes.iter().map(|&s| render_one(level, s)).collect()
}

fn render_one(level: Brightness, size: i32) -> Icon {
    const SS: i32 = 4;
    let n = size as f32;
    let c = n / 2.0;
    let disc_r = n * 0.25;
    let ring_w = (n * 0.06).max(1.0);
    let ray_in = n * 0.34;
    let ray_out = n * 0.48;
    let ray_w = (n * 0.07).max(1.0);
    let frac = f32::from(level.percent()) / 100.0;
    // Fill line: y below which (screen coords, larger y = lower) the disc is filled.
    let fill_y = c + disc_r - 2.0 * disc_r * frac;
    // Number of lit rays grows with brightness (at least 2 so the shape reads as a sun).
    let lit_rays = ((frac * 8.0).round() as usize).max(2);

    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut a_sum, mut rgb_sum) = (0.0f32, [0.0f32; 3]);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32 - c;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32 - c;
                    if let Some(col) = sample(x, y, c, disc_r, ring_w, ray_in, ray_out, ray_w, fill_y, lit_rays) {
                        a_sum += 1.0;
                        for i in 0..3 {
                            rgb_sum[i] += f32::from(col[i]);
                        }
                    }
                }
            }
            let samples = (SS * SS) as f32;
            let alpha = a_sum / samples;
            let rgb = if a_sum > 0.0 { rgb_sum.map(|v| (v / a_sum) as u8) } else { [0; 3] };
            // ARGB32, network byte order.
            data.extend_from_slice(&[(alpha * 255.0) as u8, rgb[0], rgb[1], rgb[2]]);
        }
    }
    Icon { width: size, height: size, data }
}

#[allow(clippy::too_many_arguments)]
fn sample(
    x: f32,
    y: f32,
    c: f32,
    disc_r: f32,
    ring_w: f32,
    ray_in: f32,
    ray_out: f32,
    ray_w: f32,
    fill_y: f32,
    lit_rays: usize,
) -> Option<[u8; 3]> {
    let d = (x * x + y * y).sqrt();
    // Disc outline.
    if d <= disc_r && d >= disc_r - ring_w {
        return Some(SUN);
    }
    // Disc interior: filled part below the level line.
    if d < disc_r - ring_w {
        return (y + c >= fill_y).then_some(SUN);
    }
    // Rays: 8 rounded line segments, starting at the top, clockwise.
    if d >= ray_in - ray_w && d <= ray_out {
        for i in 0..8 {
            let ang = std::f32::consts::FRAC_PI_4 * i as f32 - std::f32::consts::FRAC_PI_2;
            let (dx, dy) = (ang.cos(), ang.sin());
            let t = (x * dx + y * dy).clamp(ray_in, ray_out - ray_w / 2.0);
            let (qx, qy) = (x - t * dx, y - t * dy);
            if qx * qx + qy * qy <= (ray_w / 2.0).powi(2) {
                return Some(if i < lit_rays { SUN } else { DIM });
            }
        }
    }
    None
}
