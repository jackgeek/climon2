//! Colour arithmetic on RGB values, the one place the monitor mixes
//! colours (#1469; docs/tui/colours.md): a colour moved a share of the way
//! toward another, WCAG's contrast ratio, and black or white by contrast.
//! Pure: callers bring the host's reported colours.
use crate::palette::Rgb;

/// `from` moved `share` (0 to 1) of the way toward `to`, each channel
/// rounded: 0 is `from`, 1 is `to`.
pub(crate) fn mix(from: Rgb, to: Rgb, share: f64) -> Rgb {
    let channel = |at: usize| {
        let (from, to) = (f64::from(from[at]), f64::from(to[at]));
        (from + (to - from) * share).round() as u8
    };
    [channel(0), channel(1), channel(2)]
}

/// Black or white, whichever has the better contrast on `background`;
/// black when they tie: the collapsed drawer's status letters (#1455).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "drawn first by the collapsed drawer (#1455)")
)]
pub(crate) fn ink(background: Rgb) -> Rgb {
    let (black, white): (Rgb, Rgb) = ([0; 3], [0xff; 3]);
    let reads = |ink: &Rgb| contrast(*ink, background);
    let better = |one: &Rgb, other: &Rgb| reads(one).total_cmp(&reads(other));
    // `max_by` keeps the last of equals: black. It always finds one.
    [white, black]
        .into_iter()
        .max_by(better)
        .unwrap_or_default()
}

/// WCAG's contrast ratio of two colours: the lighter's relative luminance
/// plus 0.05 over the darker's plus 0.05.
pub(crate) fn contrast(one: Rgb, other: Rgb) -> f64 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// WCAG's relative luminance of an sRGB colour.
fn luminance(rgb: Rgb) -> f64 {
    // A channel of 10 is 0.0392 and one of 11 is 0.0431, either side of
    // WCAG's 0.04045.
    let linear = |channel: u8| {
        let scaled = f64::from(channel) / 255.0;
        if channel <= 10 {
            scaled / 12.92
        } else {
            ((scaled + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Rgb = [0, 0, 0];
    const WHITE: Rgb = [0xff, 0xff, 0xff];

    /// #1455 colour arithmetic (pure): each channel moves its own share of
    /// the way, up or down, and rounds half away from zero; 0 and 1 are
    /// the ends.
    #[test]
    fn a_mix_moves_each_channel_its_share_toward_the_other() {
        assert_eq!(mix([0, 0, 0], [0xff, 0xc8, 0x64], 0.08), [20, 16, 8]);
        assert_eq!(mix([0xff; 3], [0, 0x64, 0xff], 0.08), [235, 243, 255]);
        assert_eq!(mix([10, 200, 0], [20, 100, 255], 0.5), [15, 150, 128]);
        assert_eq!(mix([0, 0, 0], [0xff; 3], 0.22), [56, 56, 56]);
        assert_eq!(mix([1, 2, 3], [4, 5, 6], 0.0), [1, 2, 3]);
        assert_eq!(mix([1, 2, 3], [4, 5, 6], 1.0), [4, 5, 6]);
        assert_eq!(mix([100, 0, 0], [0, 100, 0], 0.3), [70, 30, 0]);
    }

    /// #1455 colour arithmetic (pure): white on dark colours, black on
    /// light ones, by WCAG contrast rather than by channel sums.
    #[test]
    fn ink_is_black_or_white_whichever_reads_better() {
        assert_eq!(ink([0, 0, 0]), WHITE);
        assert_eq!(ink([0xff; 3]), BLACK);
        assert_eq!(ink([0, 0, 0xff]), WHITE, "blue");
        assert_eq!(ink([0xff, 0, 0]), BLACK, "red, 5.25 on black, 4.0 on white");
        assert_eq!(ink([0, 0x80, 0]), WHITE, "green, 5.13 on white");
        assert_eq!(ink([0, 0xff, 0]), BLACK, "bright green");
        assert_eq!(
            ink([0x75; 3]),
            WHITE,
            "#757575: 4.6 on white, 4.56 on black"
        );
        assert_eq!(
            ink([0x76; 3]),
            BLACK,
            "#767676: 4.54 on white, 4.62 on black"
        );
    }

    /// WCAG's ratio: 21 for black on white, 1 for a colour on itself, and
    /// the threshold between #767676 (4.54) and #777777 (4.48) on white.
    #[test]
    fn the_contrast_ratio_is_wcags() {
        let ratio = |one, other| (contrast(one, other) * 100.0).round() / 100.0;
        assert_eq!(ratio([0, 0, 0], [0xff; 3]), 21.0);
        assert_eq!(ratio([0xff; 3], [0, 0, 0]), 21.0);
        assert_eq!(ratio([0x12, 0x34, 0x56], [0x12, 0x34, 0x56]), 1.0);
        assert_eq!(ratio([0x76; 3], [0xff; 3]), 4.54);
        assert_eq!(ratio([0x77; 3], [0xff; 3]), 4.48);
        assert_eq!(ratio([0xff, 0, 0], [0xff; 3]), 4.0);
        assert_eq!(ratio([0, 0xff, 0], [0, 0, 0]), 15.3);
        assert_eq!(ratio([0, 0, 0xff], [0, 0, 0]), 2.44);
        assert_eq!(ratio([0x0a; 3], [0, 0, 0]), 1.06);
        let near = |rgb, expected: f64| (luminance(rgb) - expected).abs() < 1e-12;
        assert!(near([10; 3], 10.0 / 255.0 / 12.92));
        assert!(near(
            [11; 3],
            ((11.0 / 255.0 + 0.055) / 1.055_f64).powf(2.4)
        ));
    }
}
