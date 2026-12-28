/// Generates the application / tray icon as straight-alpha RGBA pixels.
pub fn rgba(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let w = width as f32;
    let h = height as f32;

    for y in 0..height {
        for x in 0..width {
            let fx = x as f32;
            let fy = y as f32;
            let nx = (fx + 0.5) / w * 2.0 - 1.0;
            let ny = (fy + 0.5) / h * 2.0 - 1.0;

            let ax = nx.abs();
            let ay = ny.abs();
            let r = 0.38f32;
            let qx = (ax - (1.0 - r)).max(0.0);
            let qy = (ay - (1.0 - r)).max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() - r;
            if dist >= 0.0 {
                continue;
            }

            let alpha_edge = (-dist * w * 0.35).clamp(0.0, 1.0);
            let t = (nx + 1.0) * 0.5;
            let u = (ny + 1.0) * 0.5;
            let mut cr = 28.0 + 18.0 * t;
            let mut cg = 126.0 + 42.0 * u;
            let mut cb = 196.0 + 38.0 * (1.0 - u);

            if fx >= w * 0.60 {
                let rail = ((fx - w * 0.60) * 0.35).clamp(0.0, 1.0);
                cr += (245.0 - cr) * rail;
                cg += (248.0 - cg) * rail;
                cb += (252.0 - cb) * rail;

                let cx = w * 0.80;
                let dot_radius = (w * 0.035).max(1.0);
                for k in [-0.16f32, 0.0, 0.16] {
                    let cy = h * (0.5 + k);
                    let dx = fx + 0.5 - cx;
                    let dy = fy + 0.5 - cy;
                    if (dx * dx + dy * dy).sqrt() < dot_radius {
                        cr = 36.0;
                        cg = 132.0;
                        cb = 198.0;
                    }
                }
            }

            let accent_width = (w * 0.035).max(1.0);
            if (fx - w * 0.28).abs() < accent_width && fy > h * 0.30 && fy < h * 0.70 {
                cr = 240.0;
                cg = 248.0;
                cb = 255.0;
            }

            let index = ((y * width + x) * 4) as usize;
            pixels[index] = cr.clamp(0.0, 255.0) as u8;
            pixels[index + 1] = cg.clamp(0.0, 255.0) as u8;
            pixels[index + 2] = cb.clamp(0.0, 255.0) as u8;
            pixels[index + 3] = (alpha_edge * 255.0) as u8;
        }
    }

    pixels
}
