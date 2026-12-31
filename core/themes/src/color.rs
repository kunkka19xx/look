use serde::Serialize;

/// A final colour, every channel in `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_rgb(rgb: [f32; 3], a: f32) -> Self {
        Self::new(rgb[0], rgb[1], rgb[2], a)
    }

    pub fn rgb(self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }

    /// This colour painted on a solid `base`, itself solid.
    pub fn over(self, base: [f32; 3]) -> Self {
        let mix = |top: f32, under: f32| top * self.a + under * (1.0 - self.a);
        Self::new(
            mix(self.r, base[0]),
            mix(self.g, base[1]),
            mix(self.b, base[2]),
            1.0,
        )
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

/// A colour as a theme writes it. `#rrggbb` leaves the alpha to the slot's
/// own rule, `#rrggbbaa` states it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Paint {
    pub rgb: [f32; 3],
    pub alpha: Option<f32>,
}

const HEX_PREFIX: char = '#';
const RGB_DIGITS: usize = 6;
const RGBA_DIGITS: usize = 8;
const DIGITS_PER_CHANNEL: usize = 2;
const CHANNEL_MAX: f32 = 255.0;

impl Paint {
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.trim().strip_prefix(HEX_PREFIX)?;
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !matches!(digits.len(), RGB_DIGITS | RGBA_DIGITS)
        {
            return None;
        }
        let channels = (0..digits.len())
            .step_by(DIGITS_PER_CHANNEL)
            .map(|at| u8::from_str_radix(&digits[at..at + DIGITS_PER_CHANNEL], 16).ok())
            .map(|byte| byte.map(|byte| byte as f32 / CHANNEL_MAX))
            .collect::<Option<Vec<f32>>>()?;
        Some(Self {
            rgb: [channels[0], channels[1], channels[2]],
            alpha: channels.get(3).copied(),
        })
    }

    pub fn or_alpha(self, alpha: f32) -> Rgba {
        Rgba::from_rgb(self.rgb, self.alpha.unwrap_or(alpha))
    }
}

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// Above this the text is light, and dims towards black rather than white.
const LIGHT_TEXT_LUMA: f32 = 0.5;

fn luma(rgb: [f32; 3]) -> f32 {
    rgb.iter()
        .zip(LUMA)
        .map(|(channel, weight)| channel * weight)
        .sum()
}

/// The text colour moved `factor` of the way to the panel: towards black
/// for light text, towards white for dark.
pub(crate) fn dimmed(rgb: [f32; 3], factor: f32) -> [f32; 3] {
    if luma(rgb) > LIGHT_TEXT_LUMA {
        rgb.map(|channel| channel * factor)
    } else {
        rgb.map(|channel| channel + (1.0 - channel) * (1.0 - factor))
    }
}

const SRGB_LINEAR_CUTOFF: f32 = 0.04045;
const SRGB_LINEAR_SLOPE: f32 = 12.92;
const SRGB_OFFSET: f32 = 0.055;
const SRGB_GAMMA: f32 = 2.4;
/// Linear luminance where black ink starts to out-contrast white.
const BLACK_INK_LUMINANCE: f32 = 0.179;
const BLACK_INK: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.90);
const WHITE_INK: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);

fn luminance(rgb: [f32; 3]) -> f32 {
    let linear = |channel: f32| {
        if channel <= SRGB_LINEAR_CUTOFF {
            channel / SRGB_LINEAR_SLOPE
        } else {
            ((channel + SRGB_OFFSET) / (1.0 + SRGB_OFFSET)).powf(SRGB_GAMMA)
        }
    };
    luma(rgb.map(linear))
}

/// WCAG's contrast floor for body text, and the flare term in its ratio.
const READABLE_CONTRAST: f32 = 4.5;
const CONTRAST_FLARE: f32 = 0.05;

/// Whether `text` can be read on a solid `fill`.
pub(crate) fn reads_on(text: Rgba, fill: [f32; 3]) -> bool {
    let (a, b) = (luminance(text.over(fill).rgb()), luminance(fill));
    (a.max(b) + CONTRAST_FLARE) / (a.min(b) + CONTRAST_FLARE) >= READABLE_CONTRAST
}

/// Black or white, whichever reads on a solid `fill`.
pub(crate) fn ink_on(fill: [f32; 3]) -> Rgba {
    if luminance(fill) > BLACK_INK_LUMINANCE {
        BLACK_INK
    } else {
        WHITE_INK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_with_and_without_alpha() {
        let plain = Paint::parse("#ff8000").expect("six digits");
        assert_eq!(plain.rgb, [1.0, 128.0 / CHANNEL_MAX, 0.0]);
        assert_eq!(plain.alpha, None);
        assert_eq!(
            Paint::parse("#ff800080").and_then(|p| p.alpha),
            Some(128.0 / CHANNEL_MAX)
        );
        for bad in [
            "ff8000",
            "#ff80",
            "#gg8000",
            "#ff8000801",
            "#ÿÿÿ",
            "#+f+f+f",
        ] {
            assert_eq!(Paint::parse(bad), None, "{bad}");
        }
    }
}
