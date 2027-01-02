//! Colour derivation for the Kubai icon set.
//!
//! Every colour in an icon template is written against the reference blue
//! `#5393FF` and moved to the chosen accent by its relative lightness. The
//! arithmetic here is a direct port of the upstream `color.js` and
//! `template.js` helpers so a rendered document matches the reference
//! renderer for any accent.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;

/// The reference accent every icon colour is authored against: `#5393FF`.
const REF: [u8; 3] = [83, 147, 255];

/// The reference colour used by the soft variant's white marks.
const SOFT_WHITE_SOURCE: Rgb = Rgb::new(0x2F, 0x6F, 0xE0);

/// The reference colour a drop shadow is derived from.
const SHADOW_SOURCE: Rgb = Rgb::new(0x8A, 0xB6, 0xFF);

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// An opaque 8-bit sRGB colour.
///
/// Build one with [`Rgb::new`] or [`Rgb::from_hex`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}

impl Rgb {
    /// Creates a colour from its red, green and blue channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses a six-digit hexadecimal colour.
    ///
    /// The value may carry a leading `#` (`"#5393FF"`) or omit it
    /// (`"5393FF"`). Both digit cases are accepted. Any other form is an
    /// error.
    ///
    /// ```no_run
    /// # use nsh_icons_kubai::Rgb;
    /// let blue = Rgb::from_hex("#5393FF").unwrap();
    /// assert_eq!(blue, Rgb::new(83, 147, 255));
    /// ```
    pub fn from_hex(value: &str) -> Result<Self, ColorError> {
        let bytes = value.as_bytes();
        let digits = if bytes.first() == Some(&b'#') {
            &bytes[1..]
        } else {
            bytes
        };
        if digits.len() != 6 {
            return Err(ColorError::InvalidLength);
        }
        let mut channels = [0u8; 3];
        for (index, pair) in digits.chunks_exact(2).enumerate() {
            let high = hex_nibble(pair[0]).ok_or(ColorError::InvalidDigit)?;
            let low = hex_nibble(pair[1]).ok_or(ColorError::InvalidDigit)?;
            channels[index] = (high << 4) | low;
        }
        Ok(Self::new(channels[0], channels[1], channels[2]))
    }

    const fn channels(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }
}

/// Why [`Rgb::from_hex`] could not parse a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColorError {
    /// The input did not contain exactly six hexadecimal digits.
    InvalidLength,
    /// The input contained a character that is not a hexadecimal digit.
    InvalidDigit,
}

impl fmt::Display for ColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength => f.write_str("expected six hexadecimal digits"),
            Self::InvalidDigit => f.write_str("invalid hexadecimal digit"),
        }
    }
}

impl std::error::Error for ColorError {}

/// The visual treatment applied to an icon's colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Variant {
    /// The default look: fills and edges follow the accent directly.
    #[default]
    Color,
    /// The soft look: fills lifted toward white, edges deepened, white marks
    /// turned deep, and pure gradients softened.
    Soft,
}

/// The ink used by an icon's corner badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BadgeColor {
    /// Leave the badge ink exactly as the icon template authored it.
    #[default]
    Default,
    /// Force every badge to the icon's own semantic colour, when it has one.
    Semantic,
    /// Force every badge to a specific colour.
    Custom(Rgb),
}

/// The colours and treatment used to render one icon.
///
/// [`IconStyle::default`] reproduces the upstream reference look: the
/// `#5393FF` accent, the [`Variant::Color`] treatment, and the badge ink
/// baked into each icon template.
///
/// ```
/// # use nsh_icons_kubai::{BadgeColor, IconStyle, Rgb, Variant};
/// let style = IconStyle {
///     accent: Rgb::new(236, 72, 153),
///     variant: Variant::Soft,
///     badge: BadgeColor::Semantic,
/// };
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IconStyle {
    /// The accent colour every icon colour is derived from.
    pub accent: Rgb,
    /// The visual treatment.
    pub variant: Variant,
    /// The badge ink override.
    pub badge: BadgeColor,
}

impl Default for IconStyle {
    fn default() -> Self {
        Self {
            accent: Rgb::new(REF[0], REF[1], REF[2]),
            variant: Variant::Color,
            badge: BadgeColor::Default,
        }
    }
}

/// Resolved, reusable colours for one icon and one style.
///
/// Frame sets resolve this once and reuse it for every frame, so palette and
/// shadow arithmetic is not repeated 61 times.
#[derive(Clone)]
pub(crate) struct Palette {
    /// The fill colour.
    pub(crate) c: Rgb,
    /// The edge colour.
    pub(crate) e: Rgb,
    /// Whether pure gradients and white marks use the soft treatment.
    pub(crate) deep: bool,
    /// The resolved white mark colour.
    pub(crate) white: Rgb,
    /// The resolved portable drop-shadow filter body.
    pub(crate) shadow: Arc<str>,
}

thread_local! {
    static LAST_PALETTE: RefCell<Option<(Rgb, Variant, Palette)>> = const { RefCell::new(None) };
}

impl Palette {
    /// Resolves the palette for an accent and variant, reusing the most recent
    /// `(accent, variant)` palette on this thread so grid-wide switches avoid
    /// re-formatting the drop-shadow filter body on every icon.
    pub(crate) fn new(accent: Rgb, variant: Variant) -> Self {
        if let Some(hit) = LAST_PALETTE.with(|slot| {
            let guard = slot.borrow();
            guard
                .as_ref()
                .filter(|(a, v, _)| *a == accent && *v == variant)
                .map(|(_, _, pal)| pal.clone())
        }) {
            return hit;
        }
        let (c, e, deep) = match variant {
            Variant::Soft => (soften(accent, 0.1), mute(accent, 0.0, 0.16), true),
            Variant::Color => (accent, accent, false),
        };
        let white = if deep {
            tint(SOFT_WHITE_SOURCE, e)
        } else {
            Rgb::new(255, 255, 255)
        };
        let shadow: Arc<str> = Arc::from(portable_shadow(tint(SHADOW_SOURCE, c), 0.21));
        let pal = Self {
            c,
            e,
            deep,
            white,
            shadow,
        };
        LAST_PALETTE.with(|slot| {
            *slot.borrow_mut() = Some((accent, variant, pal.clone()));
        });
        pal
    }

    /// Resolves a `{p...}` token.
    pub(crate) fn pure(&self, base: Rgb) -> Rgb {
        if self.deep { soften(base, 0.72) } else { base }
    }
}

/// Exact tint: moves the reference colour `src` to the accent `sel`.
///
/// Each channel follows the source colour's relative lightness against the
/// reference blue. Blue is measured from red, matching the upstream
/// renderer.
pub(crate) fn tint(src: Rgb, sel: Rgb) -> Rgb {
    let s = src.channels();
    let target = sel.channels();
    let mut out = [0u8; 3];
    for (index, channel) in out.iter_mut().enumerate() {
        let amount = if index == 2 {
            (s[0] as f64 - REF[0] as f64) / (255.0 - REF[0] as f64)
        } else {
            (s[index] as f64 - REF[index] as f64) / (255.0 - REF[index] as f64)
        };
        let value = if amount >= 0.0 {
            target[index] as f64 + (255.0 - target[index] as f64) * amount
        } else {
            target[index] as f64 * (1.0 + amount)
        };
        *channel = round_channel(value);
    }
    Rgb::new(out[0], out[1], out[2])
}

/// Lifts a colour toward white by `k`.
fn soften(colour: Rgb, k: f64) -> Rgb {
    let channels = colour.channels();
    Rgb::new(
        round_channel(channels[0] as f64 + (255.0 - channels[0] as f64) * k),
        round_channel(channels[1] as f64 + (255.0 - channels[1] as f64) * k),
        round_channel(channels[2] as f64 + (255.0 - channels[2] as f64) * k),
    )
}

/// Blends `fg` over `bg` in sRGB (`fg * share + bg * (1 - share)`).
pub(crate) fn mix(fg: Rgb, share: f64, bg: Rgb) -> Rgb {
    let f = fg.channels();
    let b = bg.channels();
    let inv = 1.0 - share;
    Rgb::new(
        round_channel(f[0] as f64 * share + b[0] as f64 * inv),
        round_channel(f[1] as f64 * share + b[1] as f64 * inv),
        round_channel(f[2] as f64 * share + b[2] as f64 * inv),
    )
}

/// Formats `colour` as `#RRGGBB` in upper case.
pub(crate) fn to_hex(colour: Rgb) -> String {
    let mut out = String::with_capacity(7);
    push_hex(&mut out, colour);
    out
}

/// Pulls a colour toward its own grey by `saturation`, then darkens it by
/// `darken`.
fn mute(colour: Rgb, saturation: f64, darken: f64) -> Rgb {
    let channels = colour.channels();
    let grey = 0.3 * channels[0] as f64 + 0.59 * channels[1] as f64 + 0.11 * channels[2] as f64;
    Rgb::new(
        round_channel(
            (channels[0] as f64 + (grey - channels[0] as f64) * saturation) * (1.0 - darken),
        ),
        round_channel(
            (channels[1] as f64 + (grey - channels[1] as f64) * saturation) * (1.0 - darken),
        ),
        round_channel(
            (channels[2] as f64 + (grey - channels[2] as f64) * saturation) * (1.0 - darken),
        ),
    )
}

/// Matches JavaScript's `Math.round` followed by the `hex()` clamp.
fn round_channel(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Parses the `#RRGGBB` body of a template token.
pub(crate) fn parse_token_hex(bytes: &[u8]) -> Option<Rgb> {
    if bytes.len() != 7 || bytes[0] != b'#' {
        return None;
    }
    let mut channels = [0u8; 3];
    for (index, pair) in bytes[1..].chunks_exact(2).enumerate() {
        let high = hex_nibble(pair[0])?;
        let low = hex_nibble(pair[1])?;
        channels[index] = (high << 4) | low;
    }
    Some(Rgb::new(channels[0], channels[1], channels[2]))
}

/// Appends `#RRGGBB` in upper case, the form the upstream renderer emits.
pub(crate) fn push_hex(out: &mut String, colour: Rgb) {
    let channels = colour.channels();
    out.push('#');
    for value in channels {
        out.push(HEX_DIGITS[(value >> 4) as usize] as char);
        out.push(HEX_DIGITS[(value & 0x0F) as usize] as char);
    }
}

/// A drop shadow's filter primitives as a portable, CSS-free filter body.
///
/// `opacity` is written the way JavaScript's number formatting writes it, so
/// `0.21` stays `0.21`.
fn portable_shadow(colour: Rgb, opacity: f64) -> String {
    let channels = colour.channels();
    let r = shadow_channel(channels[0]);
    let g = shadow_channel(channels[1]);
    let b = shadow_channel(channels[2]);
    format!(
        "<feFlood flood-opacity=\"0\" result=\"BackgroundImageFix\"/>\
         <feColorMatrix in=\"SourceAlpha\" type=\"matrix\" values=\"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0\" result=\"hardAlpha\"/>\
         <feOffset dy=\"2\"/><feGaussianBlur stdDeviation=\"2\"/>\
         <feComposite in2=\"hardAlpha\" operator=\"out\"/>\
         <feColorMatrix type=\"matrix\" values=\"0 0 0 0 {r} 0 0 0 0 {g} 0 0 0 0 {b} 0 0 0 {opacity} 0\"/>\
         <feBlend in2=\"BackgroundImageFix\" mode=\"normal\" result=\"shadow\"/>\
         <feBlend in=\"SourceGraphic\" in2=\"shadow\" mode=\"normal\"/>"
    )
}

/// Rounds a channel to four decimals, like `+(v / 255).toFixed(4)`.
fn shadow_channel(value: u8) -> f64 {
    (value as f64 / 255.0 * 10_000.0).round() / 10_000.0
}
