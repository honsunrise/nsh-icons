//! Colours used by [`crate::Icon::svg_with`].

use std::fmt;

/// An opaque sRGB colour.
///
/// Build one with [`Rgb::new`], or parse `#rrggbb` with [`Rgb::from_hex`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    /// Parses `#rrggbb` (the `#` is optional).
    ///
    /// ```
    /// use nsh_icons_core::Rgb;
    ///
    /// assert_eq!(Rgb::from_hex("#2563eb").unwrap(), Rgb::new(0x25, 0x63, 0xeb));
    /// assert_eq!(Rgb::from_hex("2563EB").unwrap(), Rgb::new(0x25, 0x63, 0xeb));
    /// ```
    pub fn from_hex(value: &str) -> Result<Self, ColorError> {
        let digits = value.strip_prefix('#').unwrap_or(value);
        if digits.len() != 6 || !digits.is_ascii() {
            return Err(ColorError);
        }
        let mut channels = [0_u8; 3];
        for (index, pair) in digits.as_bytes().chunks_exact(2).enumerate() {
            let high = hex_nibble(pair[0]).ok_or(ColorError)?;
            let low = hex_nibble(pair[1]).ok_or(ColorError)?;
            channels[index] = (high << 4) | low;
        }
        Ok(Self::new(channels[0], channels[1], channels[2]))
    }

    /// The three colour channels, red first.
    pub const fn channels(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }

    /// The lowercase `#rrggbb` form.
    pub fn hex(self) -> String {
        let mut out = String::with_capacity(7);
        self.push_hex(&mut out);
        out
    }

    /// Appends the lowercase `#rrggbb` form to `out`.
    pub fn push_hex(self, out: &mut String) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        out.push('#');
        for channel in self.channels() {
            out.push(HEX[usize::from(channel >> 4)] as char);
            out.push(HEX[usize::from(channel & 0x0f)] as char);
        }
    }
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Returned by [`Rgb::from_hex`] for input that is not six hexadecimal digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorError;

impl fmt::Display for ColorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected an RGB colour as six hexadecimal digits")
    }
}

impl std::error::Error for ColorError {}
