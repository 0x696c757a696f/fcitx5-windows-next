#![forbid(unsafe_code)]

//! The soft shadow under the candidate panel.
//!
//! The panel is a layered window whose bitmap carries its own alpha, so the shadow is part of
//! that bitmap: the window grows by a margin on every side and the margin fades from a faint
//! black to nothing. It is computed from the distance to the panel's rounded outline, so there
//! is no blur pass and nothing to cache, and only pixels the panel does not cover are touched.

/// Blur reach of the shadow in DIP.
const BLUR_DIP: f32 = 12.0;
/// How far the shadow sits below the panel in DIP, as if lit from above.
const OFFSET_Y_DIP: f32 = 3.0;
/// Opacity of the shadow where the panel fully covers it.
const PEAK_ALPHA: f32 = 0.28;

/// Shadow geometry in device pixels for one DPI scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelShadow {
    /// Transparent border added on every side of the panel to hold the shadow.
    pub margin: i32,
    blur: f32,
    offset_y: f32,
}

impl PanelShadow {
    /// The shadow for a panel drawn at `scale` (1.0 at 96 DPI).
    #[must_use]
    pub fn for_scale(scale: f32) -> Self {
        let scale = scale.clamp(0.25, 8.0);
        let blur = BLUR_DIP * scale;
        let offset_y = (OFFSET_Y_DIP * scale).round();
        Self {
            margin: (blur + offset_y).ceil() as i32,
            blur,
            offset_y,
        }
    }

    /// Returns the panel's straight-alpha BGRA `pixels` (`width` by `height`, rounded by
    /// `radius`) centered in a bitmap larger by the margin on every side, with the shadow
    /// behind it. The result's stride is `(width + 2 * margin) * 4`.
    #[must_use]
    pub fn surround(&self, pixels: &[u8], width: u32, height: u32, radius: f32) -> Vec<u8> {
        let margin = self.margin.max(0) as usize;
        let (width, height) = (width as usize, height as usize);
        let outer_width = width + margin * 2;
        let outer_height = height + margin * 2;
        let mut output = vec![0_u8; outer_width * outer_height * 4];
        if pixels.len() != width * height * 4 || width == 0 || height == 0 {
            return output;
        }
        let half_width = width as f32 * 0.5;
        let half_height = height as f32 * 0.5;
        let radius = radius.clamp(0.0, half_width.min(half_height));
        let center_x = margin as f32 + half_width;
        let center_y = margin as f32 + half_height + self.offset_y;
        // Distance from a pixel center to the outline of the panel's shadow-casting shape.
        let outside = |x: usize, y: usize| {
            let dx = ((x as f32 + 0.5 - center_x).abs() - (half_width - radius)).max(0.0);
            let dy = ((y as f32 + 0.5 - center_y).abs() - (half_height - radius)).max(0.0);
            if dx > 0.0 && dy > 0.0 {
                dx.hypot(dy) - radius
            } else {
                dx.max(dy) - radius
            }
        };
        let blur = self.blur.max(1.0);
        for (y, row) in output.chunks_exact_mut(outer_width * 4).enumerate() {
            let panel_row = y
                .checked_sub(margin)
                .filter(|panel_y| *panel_y < height)
                .map(|panel_y| &pixels[panel_y * width * 4..(panel_y + 1) * width * 4]);
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let panel = panel_row.and_then(|panel_row| {
                    let panel_x = x.checked_sub(margin).filter(|panel_x| *panel_x < width)?;
                    panel_row.get(panel_x * 4..panel_x * 4 + 4)
                });
                let panel_alpha = panel.map_or(0, |panel| panel[3]);
                if panel_alpha == u8::MAX {
                    if let Some(panel) = panel {
                        pixel.copy_from_slice(panel);
                    }
                    continue;
                }
                // A blurred edge is half as dense at the outline as deep inside it, and it
                // eases out on both sides.
                let reach = ((outside(x, y) + blur) / (blur * 2.0)).clamp(0.0, 1.0);
                let shadow = PEAK_ALPHA * (1.0 - reach * reach * (3.0 - 2.0 * reach));
                let cover = f32::from(panel_alpha) / 255.0;
                let alpha = cover + shadow * (1.0 - cover);
                if alpha <= 0.0 {
                    continue;
                }
                // The panel over a black shadow: the colors keep the panel's share.
                if let Some(panel) = panel {
                    for channel in 0..3 {
                        pixel[channel] = (f32::from(panel[channel]) * cover / alpha).round() as u8;
                    }
                }
                pixel[3] = (alpha * 255.0).round() as u8;
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(width: u32, height: u32) -> Vec<u8> {
        [200_u8, 210, 220, 255].repeat((width * height) as usize)
    }

    fn pixel(output: &[u8], outer_width: usize, x: usize, y: usize) -> [u8; 4] {
        let start = (y * outer_width + x) * 4;
        [
            output[start],
            output[start + 1],
            output[start + 2],
            output[start + 3],
        ]
    }

    #[test]
    fn the_margin_follows_the_scale() {
        assert_eq!(PanelShadow::for_scale(1.0).margin, 15);
        assert_eq!(PanelShadow::for_scale(2.0).margin, 30);
    }

    #[test]
    fn the_panel_is_kept_and_the_shadow_fades_outward() {
        let shadow = PanelShadow::for_scale(1.0);
        let (width, height) = (60_u32, 30_u32);
        let output = shadow.surround(&panel(width, height), width, height, 0.0);
        let margin = shadow.margin as usize;
        let outer_width = width as usize + margin * 2;
        assert_eq!(
            output.len(),
            outer_width * (height as usize + margin * 2) * 4
        );
        // The panel's own pixels are untouched.
        assert_eq!(
            pixel(&output, outer_width, margin + 5, margin + 5),
            [200, 210, 220, 255]
        );
        // Below the panel the shadow is black and gets fainter with distance.
        let x = margin + 30;
        let near = pixel(&output, outer_width, x, margin + height as usize);
        let far = pixel(&output, outer_width, x, margin + height as usize + 8);
        assert_eq!(&near[..3], &[0, 0, 0]);
        assert!(near[3] > far[3] && far[3] > 0, "near {near:?}, far {far:?}");
        // It sits lower than the panel: more of it shows below than above.
        let above = pixel(&output, outer_width, x, margin - 4);
        let below = pixel(&output, outer_width, x, margin + height as usize + 3);
        assert!(below[3] > above[3], "below {below:?}, above {above:?}");
        // The outermost corner is clear.
        assert_eq!(pixel(&output, outer_width, 0, 0)[3], 0);
    }

    #[test]
    fn a_rounded_corner_blends_the_panel_over_the_shadow() {
        let shadow = PanelShadow::for_scale(1.0);
        let (width, height) = (40_u32, 40_u32);
        let mut pixels = panel(width, height);
        // A half-covered pixel, as the panel's rounded corner has along its edge.
        let corner = ((height as usize - 1) * width as usize) * 4;
        pixels[corner + 3] = 128;
        let output = shadow.surround(&pixels, width, height, 8.0);
        let margin = shadow.margin as usize;
        let outer_width = width as usize + margin * 2;
        let blended = pixel(&output, outer_width, margin, margin + height as usize - 1);
        assert!(
            blended[3] > 128,
            "the shadow adds to the coverage: {blended:?}"
        );
        assert!(
            blended[1] > 150 && blended[1] <= 210,
            "the panel's color stays, darkened by the shadow's share: {blended:?}"
        );
    }
}
