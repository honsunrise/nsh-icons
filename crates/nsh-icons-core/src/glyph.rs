//! `Glyph`: a compile-time tree-shakeable icon backed by an SVG `data:` URI.
//!
//! Inspired by `nsh-icon`'s zero-overhead constant pattern: each icon in a typed
//! set can be exposed as a `pub const` `Glyph` holding its upstream name and
//! compact `data:image/svg+xml,...` URI. Constants no code references are left
//! out of the compiled binary by dead-code elimination.

#[cfg(feature = "nsh")]
use nsh_core::element::{ImageSrc, IntoReactive, Reactive, SharedString};

/// A compile-time icon value holding its upstream name and SVG `data:` URI.
///
/// ```
/// use nsh_icons_core::Glyph;
///
/// const DOT: Glyph = Glyph::new(
///     "dot",
///     "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='currentColor'%3E%3Ccircle cx='12' cy='12' r='4'/%3E%3C/svg%3E",
/// );
/// assert_eq!(DOT.name(), "dot");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Glyph {
    name: &'static str,
    data_uri: &'static str,
}

impl Glyph {
    /// Creates a compile-time icon from its upstream name and `data:image/svg+xml` URI.
    pub const fn new(name: &'static str, data_uri: &'static str) -> Self {
        Self { name, data_uri }
    }

    /// The icon's upstream kebab-case name (for example `"chevron-down"`).
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The icon's SVG document as a compact `data:image/svg+xml` URI.
    pub const fn data_uri(self) -> &'static str {
        self.data_uri
    }

    /// Its borrowed NSH [`ImageSrc`], without copying the URI string.
    #[cfg(feature = "nsh")]
    pub fn src(self) -> ImageSrc {
        ImageSrc::from(self.data_uri)
    }

    /// Its NSH [`ImageSrc`] with every `stroke-width` replaced by `width`.
    ///
    /// Returns the original [`Self::src`] when `width` is not a positive finite
    /// number, matches the existing width, or the SVG has no `stroke-width`.
    #[cfg(feature = "nsh")]
    pub fn src_with_stroke_width(self, width: f32) -> ImageSrc {
        match with_stroke_width(self.data_uri, width) {
            Some(uri) => ImageSrc::from(uri),
            None => self.src(),
        }
    }
}

/// Replaces every `stroke-width='...'`, `stroke-width="..."` or URL-encoded
/// `stroke-width=%22...%22` attribute in `uri` with `width`.
///
/// Only rewrites genuine `stroke-width` attributes inside SVG start tags
/// (ignoring prefixed attributes like `data-stroke-width`, text content, and
/// other attribute values), and allows optional ASCII whitespace around `=`.
///
/// Returns `None` when `width` is not positive/finite, no attribute exists, or
/// every occurrence already has that value.
pub fn with_stroke_width(uri: &str, width: f32) -> Option<String> {
    if !(width.is_finite() && width > 0.0) {
        return None;
    }
    let is_data_uri = uri.trim_start().starts_with("data:");
    let bytes = uri.as_bytes();
    let mut i = 0;
    let mut copied = 0;
    let mut out = None;
    let mut formatted = None;

    while i < bytes.len() {
        let Some((tag_open_end, encoded_tag)) = find_next_tag_open(bytes, i, is_data_uri) else {
            break;
        };
        i = tag_open_end;
        if i >= bytes.len() {
            break;
        }
        // Skip closing tags (`</...`), comments (`<!--...-->`), CDATA (`<![CDATA[...]]>`),
        // declarations (`<!...>`), and PIs (`<?...?>`) in full so pseudo-tags inside them
        // are never rewritten.
        if bytes[i] == b'/' || (encoded_tag && starts_pct(bytes, i, b'2', b'F')) {
            i = skip_until_tag_end(bytes, i, is_data_uri);
            continue;
        }
        if bytes[i] == b'?' || (encoded_tag && starts_pct(bytes, i, b'3', b'F')) {
            i = skip_until_pi_end(bytes, i + if bytes[i] == b'?' { 1 } else { 3 }, is_data_uri);
            continue;
        }
        if bytes[i] == b'!' || (encoded_tag && starts_pct(bytes, i, b'2', b'1')) {
            let after_bang = i + if bytes[i] == b'!' { 1 } else { 3 };
            i = skip_bang_construct(bytes, after_bang, is_data_uri);
            continue;
        }
        // Skip tag name.
        while i < bytes.len()
            && !is_attr_ws(bytes, i, is_data_uri)
            && !is_tag_end(bytes, i, is_data_uri)
            && bytes[i] != b'/'
        {
            i += 1;
        }
        // Scan attributes inside the start tag.
        while i < bytes.len() {
            i = skip_attr_ws(bytes, i, is_data_uri);
            if i >= bytes.len() {
                break;
            }
            if let Some(end) = match_tag_end(bytes, i, is_data_uri) {
                i = end;
                break;
            }
            if bytes[i] == b'/' || (encoded_tag && starts_pct(bytes, i, b'2', b'F')) {
                i += if bytes[i] == b'/' { 1 } else { 3 };
                continue;
            }
            let name_start = i;
            while i < bytes.len()
                && !is_attr_ws(bytes, i, is_data_uri)
                && !is_tag_end(bytes, i, is_data_uri)
                && bytes[i] != b'='
                && !(encoded_tag && starts_pct(bytes, i, b'3', b'D'))
                && bytes[i] != b'/'
            {
                i += 1;
            }
            let attr_name = &uri[name_start..i];
            if attr_name.is_empty() {
                i += 1;
                continue;
            }
            i = skip_attr_ws(bytes, i, is_data_uri);
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
            } else if encoded_tag && starts_pct(bytes, i, b'3', b'D') {
                i += 3;
            } else {
                continue;
            }
            i = skip_attr_ws(bytes, i, is_data_uri);
            let Some(quote) = match_quote(bytes, i, is_data_uri) else {
                // Skip unquoted attribute value.
                while i < bytes.len()
                    && !is_attr_ws(bytes, i, is_data_uri)
                    && !is_tag_end(bytes, i, is_data_uri)
                {
                    i += 1;
                }
                continue;
            };
            let val_start = i + quote.len();
            let (val_end, close_len) = find_closing_quote(bytes, val_start, quote, is_data_uri)?;
            let value = &uri[val_start..val_end];
            if attr_name == "stroke-width" {
                let replacement = formatted.get_or_insert_with(|| width.to_string());
                if value != replacement.as_str() {
                    let buf = out.get_or_insert_with(|| String::with_capacity(uri.len()));
                    buf.push_str(&uri[copied..val_start]);
                    buf.push_str(replacement);
                    copied = val_end;
                }
            }
            i = val_end + close_len;
        }
    }

    let mut out = out?;
    out.push_str(&uri[copied..]);
    Some(out)
}

fn starts_pct(bytes: &[u8], i: usize, hi: u8, lo: u8) -> bool {
    i + 2 < bytes.len()
        && bytes[i] == b'%'
        && bytes[i + 1].eq_ignore_ascii_case(&hi)
        && bytes[i + 2].eq_ignore_ascii_case(&lo)
}

fn find_next_tag_open(bytes: &[u8], mut i: usize, allow_pct: bool) -> Option<(usize, bool)> {
    while i < bytes.len() {
        if bytes[i] == b'<' {
            return Some((i + 1, false));
        }
        if allow_pct && starts_pct(bytes, i, b'3', b'C') {
            return Some((i + 3, true));
        }
        i += 1;
    }
    None
}

fn match_tag_end(bytes: &[u8], i: usize, allow_pct: bool) -> Option<usize> {
    if i < bytes.len() && bytes[i] == b'>' {
        return Some(i + 1);
    }
    if allow_pct && starts_pct(bytes, i, b'3', b'E') {
        return Some(i + 3);
    }
    None
}

fn match_char_or_pct(
    bytes: &[u8],
    i: usize,
    ch: u8,
    hi: u8,
    lo: u8,
    allow_pct: bool,
) -> Option<usize> {
    if i < bytes.len() && bytes[i] == ch {
        return Some(i + 1);
    }
    if allow_pct && starts_pct(bytes, i, hi, lo) {
        return Some(i + 3);
    }
    None
}

fn skip_until_tag_end(bytes: &[u8], mut i: usize, allow_pct: bool) -> usize {
    while i < bytes.len() {
        if let Some(end) = match_tag_end(bytes, i, allow_pct) {
            return end;
        }
        i += 1;
    }
    bytes.len()
}

fn skip_until_pi_end(bytes: &[u8], mut i: usize, allow_pct: bool) -> usize {
    while i < bytes.len() {
        if let Some(after_q) = match_char_or_pct(bytes, i, b'?', b'3', b'F', allow_pct)
            && let Some(end) = match_tag_end(bytes, after_q, allow_pct)
        {
            return end;
        }
        i += 1;
    }
    bytes.len()
}

fn skip_bang_construct(bytes: &[u8], i: usize, allow_pct: bool) -> usize {
    // Comment: `<!-- ... -->`
    if let Some(a) = match_char_or_pct(bytes, i, b'-', b'2', b'D', allow_pct)
        && let Some(mut cur) = match_char_or_pct(bytes, a, b'-', b'2', b'D', allow_pct)
    {
        while cur < bytes.len() {
            if let Some(b1) = match_char_or_pct(bytes, cur, b'-', b'2', b'D', allow_pct)
                && let Some(b2) = match_char_or_pct(bytes, b1, b'-', b'2', b'D', allow_pct)
                && let Some(end) = match_tag_end(bytes, b2, allow_pct)
            {
                return end;
            }
            cur += 1;
        }
        return bytes.len();
    }
    // CDATA: `<![CDATA[ ... ]]>`
    if let Some(a) = match_char_or_pct(bytes, i, b'[', b'5', b'B', allow_pct)
        && bytes.get(a..a + 5).is_some_and(|s| s == b"CDATA")
        && let Some(mut cur) = match_char_or_pct(bytes, a + 5, b'[', b'5', b'B', allow_pct)
    {
        while cur < bytes.len() {
            if let Some(b1) = match_char_or_pct(bytes, cur, b']', b'5', b'D', allow_pct)
                && let Some(b2) = match_char_or_pct(bytes, b1, b']', b'5', b'D', allow_pct)
                && let Some(end) = match_tag_end(bytes, b2, allow_pct)
            {
                return end;
            }
            cur += 1;
        }
        return bytes.len();
    }
    skip_until_tag_end(bytes, i, allow_pct)
}

fn is_tag_end(bytes: &[u8], i: usize, allow_pct: bool) -> bool {
    match_tag_end(bytes, i, allow_pct).is_some()
}

fn match_attr_ws(bytes: &[u8], i: usize, allow_pct: bool) -> Option<usize> {
    if i < bytes.len() && bytes[i].is_ascii_whitespace() {
        return Some(i + 1);
    }
    if allow_pct
        && (starts_pct(bytes, i, b'2', b'0')
            || starts_pct(bytes, i, b'0', b'9')
            || starts_pct(bytes, i, b'0', b'A')
            || starts_pct(bytes, i, b'0', b'D'))
    {
        return Some(i + 3);
    }
    None
}

fn is_attr_ws(bytes: &[u8], i: usize, allow_pct: bool) -> bool {
    match_attr_ws(bytes, i, allow_pct).is_some()
}

fn skip_attr_ws(bytes: &[u8], mut i: usize, allow_pct: bool) -> usize {
    while let Some(next) = match_attr_ws(bytes, i, allow_pct) {
        i = next;
    }
    i
}

#[derive(Clone, Copy)]
enum QuoteKind {
    Single,
    Double,
    PctDouble,
    PctSingle,
}

impl QuoteKind {
    fn len(self) -> usize {
        match self {
            Self::Single | Self::Double => 1,
            Self::PctDouble | Self::PctSingle => 3,
        }
    }

    fn closing_len_at(self, bytes: &[u8], i: usize, allow_pct: bool) -> Option<usize> {
        match self {
            Self::Single | Self::PctSingle => {
                if i < bytes.len() && bytes[i] == b'\'' {
                    Some(1)
                } else if allow_pct && starts_pct(bytes, i, b'2', b'7') {
                    Some(3)
                } else {
                    None
                }
            }
            Self::Double | Self::PctDouble => {
                if i < bytes.len() && bytes[i] == b'"' {
                    Some(1)
                } else if allow_pct && starts_pct(bytes, i, b'2', b'2') {
                    Some(3)
                } else {
                    None
                }
            }
        }
    }
}

fn match_quote(bytes: &[u8], i: usize, allow_pct: bool) -> Option<QuoteKind> {
    if i >= bytes.len() {
        return None;
    }
    match bytes[i] {
        b'\'' => Some(QuoteKind::Single),
        b'"' => Some(QuoteKind::Double),
        b'%' if allow_pct && starts_pct(bytes, i, b'2', b'2') => Some(QuoteKind::PctDouble),
        b'%' if allow_pct && starts_pct(bytes, i, b'2', b'7') => Some(QuoteKind::PctSingle),
        _ => None,
    }
}

fn find_closing_quote(
    bytes: &[u8],
    mut i: usize,
    quote: QuoteKind,
    allow_pct: bool,
) -> Option<(usize, usize)> {
    while i < bytes.len() {
        if let Some(len) = quote.closing_len_at(bytes, i, allow_pct) {
            return Some((i, len));
        }
        i += 1;
    }
    None
}

#[cfg(feature = "nsh")]
impl From<Glyph> for SharedString {
    fn from(glyph: Glyph) -> Self {
        SharedString::from(glyph.data_uri)
    }
}

#[cfg(feature = "nsh")]
impl IntoReactive<ImageSrc> for Glyph {
    fn into_reactive(self) -> Reactive<ImageSrc> {
        Reactive::Static(self.src())
    }
}

#[cfg(test)]
mod tests {
    use super::with_stroke_width;

    #[test]
    fn stroke_width_replaces_single_and_double_quoted_attributes() {
        let single =
            "data:image/svg+xml,%3Csvg stroke-width='2'%3E%3Cpath stroke-width='2'/%3E%3C/svg%3E";
        assert_eq!(
            with_stroke_width(single, 1.5).as_deref(),
            Some(
                "data:image/svg+xml,%3Csvg stroke-width='1.5'%3E%3Cpath stroke-width='1.5'/%3E%3C/svg%3E"
            ),
        );
        assert_eq!(with_stroke_width(single, 2.0), None);
        assert_eq!(with_stroke_width(single, f32::NAN), None);
        assert_eq!(with_stroke_width(single, 0.0), None);

        let encoded = "data:image/svg+xml,%3Csvg stroke-width=%222%22%3E%3C/svg%3E";
        assert_eq!(
            with_stroke_width(encoded, 1.75).as_deref(),
            Some("data:image/svg+xml,%3Csvg stroke-width=%221.75%22%3E%3C/svg%3E"),
        );

        let mixed = "data:image/svg+xml,<svg stroke-width='2'><g stroke-width=\"1\"><path stroke-width=%222%22/><path stroke-width=%273%27/></g></svg>";
        assert_eq!(
            with_stroke_width(mixed, 2.0).as_deref(),
            Some(
                "data:image/svg+xml,<svg stroke-width='2'><g stroke-width=\"2\"><path stroke-width=%222%22/><path stroke-width=%272%27/></g></svg>"
            )
        );
    }

    #[test]
    fn stroke_width_checks_attribute_boundary_and_equals_whitespace() {
        let prefixed = "<svg data-stroke-width=\"9\" stroke-width = \"2\"><text>stroke-width=\"4\"</text><path aria-label=\"stroke-width='5'\" stroke-width\t=\n'1'/></svg>";
        assert_eq!(
            with_stroke_width(prefixed, 1.5).as_deref(),
            Some(
                "<svg data-stroke-width=\"9\" stroke-width = \"1.5\"><text>stroke-width=\"4\"</text><path aria-label=\"stroke-width='5'\" stroke-width\t=\n'1.5'/></svg>"
            ),
        );
        assert_eq!(
            with_stroke_width("<svg data-stroke-width=\"9\"/>", 1.5),
            None,
        );
        let pct_ws = "data:image/svg+xml,%3Csvg%20data-stroke-width=%229%22%20stroke-width%20=%20%222%22%3E%3C/svg%3E";
        assert_eq!(
            with_stroke_width(pct_ws, 1.25).as_deref(),
            Some(
                "data:image/svg+xml,%3Csvg%20data-stroke-width=%229%22%20stroke-width%20=%20%221.25%22%3E%3C/svg%3E"
            ),
        );

        let comment_only = "<svg><!-- <path stroke-width=\"2\"/> --></svg>";
        assert_eq!(with_stroke_width(comment_only, 1.5), None);

        let cdata_only = "<svg><desc><![CDATA[<path stroke-width=\"2\"/>]]></desc></svg>";
        assert_eq!(with_stroke_width(cdata_only, 1.5), None);

        let mixed_comment =
            "<svg><!-- <path stroke-width=\"2\"/> --><path stroke-width=\"2\"/></svg>";
        assert_eq!(
            with_stroke_width(mixed_comment, 1.5).as_deref(),
            Some("<svg><!-- <path stroke-width=\"2\"/> --><path stroke-width=\"1.5\"/></svg>"),
        );

        let pct_comment =
            "data:image/svg+xml,%3Csvg%3E%3C!--%3Cpath%20stroke-width=%222%22/%3E--%3E%3C/svg%3E";
        assert_eq!(with_stroke_width(pct_comment, 1.5), None);

        let raw_xml_pct_text = r#"<svg><text>%3Cpath stroke-width="2"%3E</text></svg>"#;
        assert_eq!(with_stroke_width(raw_xml_pct_text, 1.5), None);

        // R20 F-15: Mixed percent-encoded and raw quotes on the same attribute must still rewrite.
        let mixed_delims = "data:image/svg+xml,%3Csvg%20stroke-width=%272'%3E%3Cpath%20stroke-width=\"3%22/%3E%3C/svg%3E";
        assert_eq!(
            with_stroke_width(mixed_delims, 1.5).as_deref(),
            Some(
                "data:image/svg+xml,%3Csvg%20stroke-width=%271.5'%3E%3Cpath%20stroke-width=\"1.5%22/%3E%3C/svg%3E"
            ),
        );
    }
}
