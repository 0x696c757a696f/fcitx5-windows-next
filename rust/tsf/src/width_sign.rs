//! Half and full width drawn as a half moon and a full moon. The engine
//! names the two with ○ and ●, which a tooltip can show as they are; the
//! hint beside the caret draws them itself, so the two are one size
//! whatever fonts the system has.

#![forbid(unsafe_code)]

/// The engine's sign for half width.
pub(crate) const HALF: char = '\u{25CB}';
/// The engine's sign for full width.
pub(crate) const FULL: char = '\u{25CF}';

/// A piece of a hint: text for the font to draw, or a width sign.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Text(Vec<u16>),
    /// `true` is full width.
    Sign(bool),
}

/// Splits a hint at its width signs.
pub(crate) fn pieces(text: &str) -> Vec<Piece> {
    let mut output = Vec::new();
    let mut run = String::new();
    for character in text.chars() {
        if character == HALF || character == FULL {
            if !run.is_empty() {
                output.push(Piece::Text(run.encode_utf16().collect()));
                run.clear();
            }
            output.push(Piece::Sign(character == FULL));
        } else {
            run.push(character);
        }
    }
    if !run.is_empty() {
        output.push(Piece::Text(run.encode_utf16().collect()));
    }
    output
}

/// How much of the pixel centred at (`x`, `y`) the sign covers, in a square
/// of `side` pixels: a whole disc for full width, and for half width its
/// outline with the left half filled.
pub(crate) fn coverage(x: f32, y: f32, side: f32, full: bool) -> f32 {
    let center = side / 2.0;
    let radius = center - 0.5;
    let distance = ((x - center).powi(2) + (y - center).powi(2)).sqrt();
    let disc = (radius - distance + 0.5).clamp(0.0, 1.0);
    if full {
        return disc;
    }
    let stroke = (side / 10.0).max(1.0);
    let ring = (distance - (radius - stroke) + 0.5).clamp(0.0, 1.0);
    let left = (center - x + 0.5).clamp(0.0, 1.0);
    disc * ring.max(left)
}

/// Draws the sign in white, as GDI draws the text around it, into the square
/// of `side` pixels at (`left`, `top`) of a picture `stride` pixels wide.
/// Pixels outside the picture are left out.
pub(crate) fn paint(
    pixels: &mut [u32],
    stride: usize,
    left: usize,
    top: usize,
    side: usize,
    full: bool,
) {
    for row in 0..side {
        for column in 0..side {
            if left + column >= stride {
                continue;
            }
            let Some(pixel) = pixels.get_mut((top + row) * stride + left + column) else {
                continue;
            };
            let amount = coverage(column as f32 + 0.5, row as f32 + 0.5, side as f32, full);
            let value = ((amount * 255.0).round() as u32).max(*pixel & 0xff);
            *pixel = (value << 16) | (value << 8) | value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hint_splits_at_its_width_signs() {
        let text = |text: &str| Piece::Text(text.encode_utf16().collect());
        assert_eq!(pieces("晨星"), vec![text("晨星")]);
        assert_eq!(pieces("●"), vec![Piece::Sign(true)]);
        assert_eq!(
            pieces("繁体 · ○ · 。，"),
            vec![text("繁体 · "), Piece::Sign(false), text(" · 。，")]
        );
    }

    #[test]
    fn half_width_fills_the_left_half_and_full_width_the_disc() {
        let side = 16.0;
        assert_eq!(coverage(4.5, 8.5, side, true), 1.0);
        assert_eq!(coverage(11.5, 8.5, side, true), 1.0);
        assert_eq!(coverage(4.5, 8.5, side, false), 1.0);
        assert_eq!(coverage(11.5, 8.5, side, false), 0.0);
        // The outline closes the right half.
        assert!(coverage(15.0, 8.0, side, false) > 0.9);
        for full in [false, true] {
            assert_eq!(coverage(0.5, 0.5, side, full), 0.0);
        }
    }

    #[test]
    fn both_signs_take_the_same_square() {
        let side = 12;
        let extent = |full: bool| {
            let mut pixels = vec![0_u32; 20 * 20];
            paint(&mut pixels, 20, 4, 4, side, full);
            let inked: Vec<usize> = (0..pixels.len()).filter(|&i| pixels[i] != 0).collect();
            let columns = inked.iter().map(|i| i % 20);
            let rows = inked.iter().map(|i| i / 20);
            (
                columns.clone().min(),
                columns.max(),
                rows.clone().min(),
                rows.max(),
            )
        };
        assert_eq!(extent(false), extent(true));
        assert_eq!(extent(true), (Some(4), Some(15), Some(4), Some(15)));
    }

    #[test]
    fn painting_past_the_picture_is_left_out() {
        let mut pixels = vec![0_u32; 8 * 8];
        paint(&mut pixels, 8, 4, 4, 12, true);
        assert!(pixels.iter().any(|&pixel| pixel != 0));
    }
}
