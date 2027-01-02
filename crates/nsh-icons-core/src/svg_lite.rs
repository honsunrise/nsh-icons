//! Zero-dependency lightweight SVG string helpers for `Glyph` URIs, `BakedFrames`, and custom SVG markup.

#[cfg(feature = "nsh")]
use std::borrow::Cow;

#[cfg(feature = "nsh")]
use vecanim_ir::Rgb;

/// Returns `true` when `markup` contains `<filter>`, `<mask>`, `<pattern>`, `<image>`, or `<text>`
/// elements that require rasterization rather than inline vector canvas drawing.
pub fn needs_raster_supersample(markup: &str) -> bool {
    let bytes = markup.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        i += 1;
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'!' {
            if bytes[i..].starts_with(b"!--") {
                if let Some(end) = find_bytes(&bytes[i + 3..], b"-->") {
                    i += 3 + end + 3;
                } else {
                    break;
                }
            } else if bytes[i..].starts_with(b"![CDATA[") {
                if let Some(end) = find_bytes(&bytes[i + 8..], b"]]>") {
                    i += 8 + end + 3;
                } else {
                    break;
                }
            } else if let Some(end) = bytes[i..].iter().position(|&b| b == b'>') {
                i += end + 1;
            } else {
                break;
            }
            continue;
        }
        if bytes[i] == b'?' {
            if let Some(end) = find_bytes(&bytes[i + 1..], b"?>") {
                i += 1 + end + 2;
            } else {
                break;
            }
            continue;
        }
        if bytes[i] == b'/' {
            while i < bytes.len() && bytes[i] != b'>' {
                i += 1;
            }
            continue;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let full_name = &bytes[name_start..i];
        let local = full_name
            .iter()
            .rposition(|&b| b == b':')
            .map_or(full_name, |p| &full_name[p + 1..]);
        if local.eq_ignore_ascii_case(b"filter")
            || local.eq_ignore_ascii_case(b"mask")
            || local.eq_ignore_ascii_case(b"pattern")
            || local.eq_ignore_ascii_case(b"image")
            || local.eq_ignore_ascii_case(b"text")
        {
            return true;
        }
        // Skip to closing `>`, respecting quoted attributes.
        let mut quote: u8 = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if quote != 0 {
                if b == quote {
                    quote = 0;
                }
            } else if b == b'"' || b == b'\'' {
                quote = b;
            } else if b == b'>' {
                i += 1;
                break;
            }
            i += 1;
        }
    }
    false
}

/// Ensures the root `<svg>` element declares `xmlns="http://www.w3.org/2000/svg"`.
#[cfg(feature = "nsh")]
pub(crate) fn ensure_svg_xmlns(markup: &str) -> Cow<'_, str> {
    let Some((tag_start, tag_end)) = find_svg_open_tag(markup) else {
        return Cow::Borrowed(markup);
    };
    let tag = &markup[tag_start..tag_end];
    if find_attr_value(tag, "xmlns").is_some() {
        return Cow::Borrowed(markup);
    }
    let insert_at = tag_start + 4;
    let mut out = String::with_capacity(markup.len() + 35);
    out.push_str(&markup[..insert_at]);
    out.push_str(r#" xmlns="http://www.w3.org/2000/svg""#);
    out.push_str(&markup[insert_at..]);
    Cow::Owned(out)
}

/// Ensures the root `<svg>` tag declares a `viewBox` attribute when numeric `width`/`height`
/// are present without one, borrowing `markup` unchanged when no rewrite is needed.
#[cfg(feature = "nsh")]
pub(crate) fn ensure_view_box_cow(markup: &str) -> Cow<'_, str> {
    let Some((tag_start, tag_end)) = find_svg_open_tag(markup) else {
        return Cow::Borrowed(markup);
    };
    let tag = &markup[tag_start..tag_end];
    if find_attr_value(tag, "viewBox").is_some() {
        return Cow::Borrowed(markup);
    }
    let Some(w) = find_attr_value(tag, "width").and_then(parse_positive_px) else {
        return Cow::Borrowed(markup);
    };
    let Some(h) = find_attr_value(tag, "height").and_then(parse_positive_px) else {
        return Cow::Borrowed(markup);
    };
    let insert_at = if tag.ends_with("/>") {
        tag_end - 2
    } else {
        tag_end - 1
    };
    let mut out = String::with_capacity(markup.len() + 32);
    out.push_str(&markup[..insert_at]);
    out.push_str(&format!(r#" viewBox="0 0 {w} {h}""#));
    out.push_str(&markup[insert_at..]);
    Cow::Owned(out)
}

/// Ensures the root `<svg>` tag declares a `viewBox` attribute when numeric `width`/`height`
/// are present without one, so vector renderers scale cleanly to arbitrary display sizes.
pub fn ensure_view_box(markup: &str) -> String {
    #[cfg(feature = "nsh")]
    {
        ensure_view_box_cow(markup).into_owned()
    }
    #[cfg(not(feature = "nsh"))]
    {
        let Some((tag_start, tag_end)) = find_svg_open_tag(markup) else {
            return markup.to_owned();
        };
        let tag = &markup[tag_start..tag_end];
        if find_attr_value(tag, "viewBox").is_some() {
            return markup.to_owned();
        }
        let Some(w) = find_attr_value(tag, "width").and_then(parse_positive_px) else {
            return markup.to_owned();
        };
        let Some(h) = find_attr_value(tag, "height").and_then(parse_positive_px) else {
            return markup.to_owned();
        };
        let insert_at = if tag.ends_with("/>") {
            tag_end - 2
        } else {
            tag_end - 1
        };
        let mut out = String::with_capacity(markup.len() + 32);
        out.push_str(&markup[..insert_at]);
        out.push_str(&format!(r#" viewBox="0 0 {w} {h}""#));
        out.push_str(&markup[insert_at..]);
        out
    }
}

/// Replaces `currentColor` inside a `data:image/svg+xml,...` URI with percent-encoded `#rrggbb`.
#[cfg(feature = "nsh")]
pub(crate) fn recolor_data_uri(uri: &str, color: Rgb) -> String {
    const PREFIX: &str = "data:image/svg+xml,";
    let Some(payload) = uri.strip_prefix(PREFIX) else {
        return uri.to_owned();
    };
    const NEEDLE: &[u8] = b"currentcolor";
    let bytes = payload.as_bytes();
    if bytes.len() < NEEDLE.len() {
        return uri.to_owned();
    }
    let hex = color.hex();
    let encoded = format!("%23{}", &hex[1..]);
    let mut out = String::with_capacity(uri.len() + 8);
    out.push_str(PREFIX);
    let mut i = 0;
    let mut copied = 0;
    while i + NEEDLE.len() <= bytes.len() {
        if bytes[i..i + NEEDLE.len()].eq_ignore_ascii_case(NEEDLE) {
            let before_ok = i == 0 || !is_ident_byte(decoded_prev_byte(bytes, i));
            let after_idx = i + NEEDLE.len();
            let after_ok =
                after_idx == bytes.len() || !is_ident_byte(decoded_next_byte(bytes, after_idx));
            if before_ok && after_ok {
                out.push_str(&payload[copied..i]);
                out.push_str(&encoded);
                i = after_idx;
                copied = after_idx;
                continue;
            }
        }
        i += 1;
    }
    if copied == 0 {
        return uri.to_owned();
    }
    out.push_str(&payload[copied..]);
    out
}

#[cfg(feature = "nsh")]
fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

#[cfg(feature = "nsh")]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(feature = "nsh")]
fn decode_pct_at(bytes: &[u8], pct_idx: usize) -> Option<u8> {
    if pct_idx + 2 >= bytes.len() || bytes[pct_idx] != b'%' {
        return None;
    }
    Some((hex_nibble(bytes[pct_idx + 1])? << 4) | hex_nibble(bytes[pct_idx + 2])?)
}

#[cfg(feature = "nsh")]
fn decoded_prev_byte(bytes: &[u8], idx: usize) -> u8 {
    if idx >= 3 {
        if let Some(decoded) = decode_pct_at(bytes, idx - 3) {
            return decoded;
        }
    }
    bytes[idx - 1]
}

#[cfg(feature = "nsh")]
fn decoded_next_byte(bytes: &[u8], idx: usize) -> u8 {
    decode_pct_at(bytes, idx).unwrap_or(bytes[idx])
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn find_svg_open_tag(markup: &str) -> Option<(usize, usize)> {
    let bytes = markup.as_bytes();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1..i + 4].eq_ignore_ascii_case(b"svg")
            && (i + 4 == bytes.len()
                || bytes[i + 4].is_ascii_whitespace()
                || bytes[i + 4] == b'>'
                || bytes[i + 4] == b'/')
        {
            let mut j = i + 4;
            let mut quote: u8 = 0;
            while j < bytes.len() {
                let b = bytes[j];
                if quote != 0 {
                    if b == quote {
                        quote = 0;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = b;
                } else if b == b'>' {
                    return Some((i, j + 1));
                }
                j += 1;
            }
            return None;
        }
        i += 1;
    }
    None
}

fn find_attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let mut i = 4.min(bytes.len());
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' {
            break;
        }
        let n_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let attr_name = &tag[n_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                i += 1;
            }
            continue;
        }
        i += 1;
        let v_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let val = &tag[v_start..i];
        if i < bytes.len() {
            i += 1;
        }
        if attr_name.eq_ignore_ascii_case(name) {
            return Some(val);
        }
    }
    None
}

fn parse_positive_px(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    let num = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("PX"))
        .unwrap_or(trimmed)
        .trim();
    let v: f32 = num.parse().ok()?;
    (v.is_finite() && v > 0.0).then_some(v)
}

#[cfg(all(test, feature = "nsh"))]
mod tests {
    use super::*;

    #[test]
    fn recolor_data_uri_handles_percent_encoded_quotes_and_preserves_identifiers() {
        let uri = "data:image/svg+xml,%3Csvg%20fill=%22currentColor%22%20id=%22my%2DcurrentColor%22%3E%3C/svg%3E";
        let out = recolor_data_uri(uri, Rgb::new(0x12, 0x34, 0x56));
        assert_eq!(
            out,
            "data:image/svg+xml,%3Csvg%20fill=%22%23123456%22%20id=%22my%2DcurrentColor%22%3E%3C/svg%3E"
        );
    }
}
