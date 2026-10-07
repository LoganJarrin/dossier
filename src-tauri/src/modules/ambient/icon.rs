//! The menu bar glyph, rasterised at startup so no image asset ships: a
//! rounded "dossier" page with three lines, black with alpha. macOS treats it
//! as a template image and recolours it for light and dark menu bars.

/// Pixels per side of the rendered image (macOS shows it at 18 pt, so 44 px
/// stays crisp on 2× displays).
pub const SIZE: u32 = 44;

/// RGBA bytes, row-major, `SIZE × SIZE`.
pub fn render() -> Vec<u8> {
    render_sized(SIZE)
}

pub fn render_sized(size: u32) -> Vec<u8> {
    let s = size as f64;
    // Page outline: centred, slightly taller than wide; stroke scales with size.
    let (cx, cy) = (s / 2.0, s / 2.0);
    let (hw, hh) = (s * 0.30, s * 0.36);
    let radius = s * 0.11;
    let stroke = s * 0.07;
    // Three text lines inside the page.
    let line_half = s * 0.16;
    let line_r = s * 0.028;
    let line_ys = [cy - s * 0.14, cy, cy + s * 0.14];

    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let outline = (rounded_rect_sdf(px, py, cx, cy, hw, hh, radius).abs() - stroke / 2.0).min(0.5);
            let mut coverage = (0.5 - outline).clamp(0.0, 1.0);
            for ly in line_ys {
                let d = capsule_sdf(px, py, cx - line_half, ly, cx + line_half, ly, line_r);
                coverage = coverage.max((0.5 - d).clamp(0.0, 1.0));
            }
            out.extend_from_slice(&[0, 0, 0, (coverage * 255.0).round() as u8]);
        }
    }
    out
}

/// Signed distance to a rounded rectangle centred at (cx, cy).
fn rounded_rect_sdf(px: f64, py: f64, cx: f64, cy: f64, hw: f64, hh: f64, r: f64) -> f64 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Signed distance to a line segment with round caps of radius `r`.
fn capsule_sdf(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64, r: f64) -> f64 {
    let (pax, pay) = (px - ax, py - ay);
    let (bax, bay) = (bx - ax, by - ay);
    let len2 = bax * bax + bay * bay;
    let h = if len2 == 0.0 { 0.0 } else { ((pax * bax + pay * bay) / len2).clamp(0.0, 1.0) };
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt() - r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(img: &[u8], size: u32, x: u32, y: u32) -> u8 {
        img[((y * size + x) * 4 + 3) as usize]
    }

    #[test]
    fn draws_a_template_glyph() {
        let img = render();
        assert_eq!(img.len(), (SIZE * SIZE * 4) as usize);
        // Black only; the shape lives in the alpha channel.
        assert!(img.chunks(4).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0));
        let opaque = img.chunks(4).filter(|p| p[3] > 200).count();
        assert!(opaque > 100, "glyph is too faint: {opaque} opaque pixels");
        // Corners stay clear; the outline and the middle text line are solid.
        assert_eq!(alpha(&img, SIZE, 0, 0), 0);
        assert_eq!(alpha(&img, SIZE, SIZE - 1, SIZE - 1), 0);
        assert!(alpha(&img, SIZE, SIZE / 2, SIZE / 2) > 200, "middle line missing");
        assert!(alpha(&img, SIZE, (SIZE as f64 * 0.20) as u32, SIZE / 2) > 200, "left edge missing");
    }

    #[test]
    fn is_horizontally_symmetric() {
        let img = render();
        for y in 0..SIZE {
            for x in 0..SIZE / 2 {
                let l = alpha(&img, SIZE, x, y) as i32;
                let r = alpha(&img, SIZE, SIZE - 1 - x, y) as i32;
                assert!((l - r).abs() <= 1, "asymmetric at ({x},{y}): {l} vs {r}");
            }
        }
    }
}
