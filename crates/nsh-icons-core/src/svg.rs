//! Colour substitution in generated SVG markup.

use crate::Rgb;

const CURRENT_COLOR: &[u8] = b"currentcolor";

pub(crate) fn has_current_color(markup: &str) -> bool {
    markup
        .as_bytes()
        .windows(CURRENT_COLOR.len())
        .any(|value| value.eq_ignore_ascii_case(CURRENT_COLOR))
}

/// Resolves CSS custom-property fallback expressions (`var(--name, fallback)`)
/// to their trimmed fallback value so SVG engines without CSS variable support
/// (such as `usvg`) preserve the intended paint color.
pub(crate) fn resolve_css_var_fallbacks(markup: &str) -> std::borrow::Cow<'_, str> {
    const PREFIX: &[u8] = b"var(--";
    let bytes = markup.as_bytes();
    if !bytes
        .windows(PREFIX.len())
        .any(|window| window.eq_ignore_ascii_case(PREFIX))
    {
        return std::borrow::Cow::Borrowed(markup);
    }

    let mut out = String::with_capacity(markup.len());
    let mut copied = 0;
    let mut index = 0;
    let mut replaced = false;

    while index + PREFIX.len() <= bytes.len() {
        if !bytes[index..index + PREFIX.len()].eq_ignore_ascii_case(PREFIX) {
            index += 1;
            continue;
        }
        let mut cursor = index + 4; // after `var(`
        let mut depth = 1usize;
        let mut comma_pos = None;
        while cursor < bytes.len() && depth > 0 {
            match bytes[cursor] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b',' if depth == 1 && comma_pos.is_none() => {
                    comma_pos = Some(cursor);
                }
                _ => {}
            }
            cursor += 1;
        }
        if depth == 0
            && let Some(comma) = comma_pos
        {
            let fallback = markup[comma + 1..cursor].trim();
            if !fallback.is_empty() {
                out.push_str(&markup[copied..index]);
                out.push_str(fallback);
                index = cursor + 1;
                copied = index;
                replaced = true;
                continue;
            }
        }
        index += PREFIX.len();
    }

    if !replaced {
        return std::borrow::Cow::Borrowed(markup);
    }
    out.push_str(&markup[copied..]);
    std::borrow::Cow::Owned(out)
}

/// Replaces every ASCII case-insensitive `currentColor` keyword with `color`,
/// first unwrapping any CSS `var(--..., fallback)` paint fallbacks.
///
/// Everything else is copied byte for byte, so intrinsic `fill`/`stroke`
/// colours, gradients, dimensions and `preserveAspectRatio` are preserved.
pub(crate) fn recolor(markup: &str, color: Rgb) -> String {
    let resolved = resolve_css_var_fallbacks(markup);
    let src = resolved.as_ref();
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut index = 0;
    let mut replaced = false;

    while index + CURRENT_COLOR.len() <= bytes.len() {
        if bytes[index..index + CURRENT_COLOR.len()].eq_ignore_ascii_case(CURRENT_COLOR) {
            out.push_str(&src[copied..index]);
            color.push_hex(&mut out);
            index += CURRENT_COLOR.len();
            copied = index;
            replaced = true;
        } else {
            index += 1;
        }
    }

    if !replaced {
        return resolved.into_owned();
    }

    out.push_str(&src[copied..]);
    out
}

/// Replaces every ASCII case-insensitive `currentColor` keyword inside a
/// `data:image/svg+xml,...` URI with its percent-encoded `#rrggbb` (`%23rrggbb`).
#[cfg(feature = "nsh")]
pub(crate) fn recolor_data_uri(uri: &str, color: Rgb) -> String {
    let bytes = uri.as_bytes();
    let mut out = String::with_capacity(uri.len() + 8);
    let mut copied = 0;
    let mut index = 0;
    let mut replaced = false;

    while index + CURRENT_COLOR.len() <= bytes.len() {
        if bytes[index..index + CURRENT_COLOR.len()].eq_ignore_ascii_case(CURRENT_COLOR) {
            out.push_str(&uri[copied..index]);
            let hex = color.hex();
            out.push_str("%23");
            out.push_str(&hex[1..]);
            index += CURRENT_COLOR.len();
            copied = index;
            replaced = true;
        } else {
            index += 1;
        }
    }

    if !replaced {
        return uri.to_owned();
    }

    out.push_str(&uri[copied..]);
    out
}

/// Ensures the root `<svg>` element has a `viewBox` attribute when numeric
/// `width` and `height` are present, so renderers scale the artwork cleanly to
/// arbitrary icon sizes instead of cropping to the top-left corner.
pub fn ensure_view_box(markup: &str) -> String {
    let Some((tag_start, tag_end)) = find_svg_open_tag(markup) else {
        return markup.to_owned();
    };
    let tag = &markup[tag_start..tag_end];
    if find_attr_value(tag, "viewBox").is_some() {
        return markup.to_owned();
    }
    let Some(w_raw) = find_attr_value(tag, "width") else {
        return markup.to_owned();
    };
    let Some(h_raw) = find_attr_value(tag, "height") else {
        return markup.to_owned();
    };
    let Some(w) = parse_px_dimension(w_raw) else {
        return markup.to_owned();
    };
    let Some(h) = parse_px_dimension(h_raw) else {
        return markup.to_owned();
    };
    let insert_at = if markup[..tag_end].ends_with("/>") {
        tag_end - 2
    } else {
        tag_end - 1
    };
    let mut out = String::with_capacity(markup.len() + 28);
    out.push_str(&markup[..insert_at]);
    out.push_str(" viewBox=\"0 0 ");
    out.push_str(w);
    out.push(' ');
    out.push_str(h);
    out.push('"');
    out.push_str(&markup[insert_at..]);
    out
}

/// SVG features that require the full `resvg` raster backend on native NSH targets
/// because `nsh_core::svg`'s inline Canvas drawing omits them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SvgCapabilities {
    /// Document declares an SVG `<mask>` element.
    pub has_mask: bool,
    /// Document declares an SVG `<filter>` element.
    pub has_filter: bool,
    /// Document declares an SVG `<pattern>` paint server.
    pub has_pattern: bool,
    /// Document embeds a raster `<image>` element (for example PNG-backed emoji).
    pub has_embedded_image: bool,
    /// Document renders an SVG `<text>` element.
    pub has_text: bool,
}

impl SvgCapabilities {
    /// Returns `true` when any feature requires `resvg`-backed `image(...)` rendering
    /// on native NSH targets instead of inline Canvas vector drawing.
    pub const fn needs_raster_backend(self) -> bool {
        self.has_mask
            || self.has_filter
            || self.has_pattern
            || self.has_embedded_image
            || self.has_text
    }
}

/// Scans SVG markup for elements that native `nsh_core::svg` Canvas drawing cannot
/// render directly (`<mask>`, `<filter>`, `<pattern>`, `<image>`, `<text>`),
/// skipping XML comments and processing instructions.
pub fn analyze_svg_capabilities(markup: &str) -> SvgCapabilities {
    let mut caps = SvgCapabilities::default();
    let bytes = markup.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(rel) = markup[i..].find('<') else {
            break;
        };
        let pos = i + rel;
        let rest_str = &markup[pos..];
        if rest_str.starts_with("<!--") {
            let Some(end) = rest_str.find("-->") else {
                break;
            };
            i = pos + end + 3;
            continue;
        }
        if rest_str.starts_with("<?") {
            let Some(end) = rest_str.find("?>") else {
                break;
            };
            i = pos + end + 2;
            continue;
        }
        let rest = &bytes[pos + 1..];
        if starts_with_svg_tag(rest, b"mask") {
            caps.has_mask = true;
        } else if starts_with_svg_tag(rest, b"filter") {
            caps.has_filter = true;
        } else if starts_with_svg_tag(rest, b"pattern") {
            caps.has_pattern = true;
        } else if starts_with_svg_tag(rest, b"image") {
            caps.has_embedded_image = true;
        } else if starts_with_svg_tag(rest, b"text") {
            caps.has_text = true;
        }
        i = pos + 1;
    }
    caps
}

/// Returns `true` when SVG markup contains elements (`<mask>`, `<filter>`, `<pattern>`,
/// `<image>`, or `<text>`) that require NSH's `resvg`-backed `image(...)` renderer on
/// native targets instead of inline Canvas vector drawing.
pub fn needs_raster_supersample(markup: &str) -> bool {
    analyze_svg_capabilities(markup).needs_raster_backend()
}

fn starts_with_svg_tag(rest: &[u8], tag: &[u8]) -> bool {
    rest.len() > tag.len()
        && rest[..tag.len()].eq_ignore_ascii_case(tag)
        && matches!(
            rest[tag.len()],
            b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/'
        )
}

fn find_svg_open_tag(markup: &str) -> Option<(usize, usize)> {
    let bytes = markup.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rel = markup[i..].find('<')?;
        let pos = i + rel;
        let rest = &markup[pos..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->")?;
            i = pos + end + 3;
            continue;
        }
        if rest.starts_with("<?") {
            let end = rest.find("?>")?;
            i = pos + end + 2;
            continue;
        }
        if rest
            .as_bytes()
            .get(..9)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"<!doctype"))
        {
            let end = rest.find('>')?;
            i = pos + end + 1;
            continue;
        }
        if rest
            .as_bytes()
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"<svg"))
            && rest
                .as_bytes()
                .get(4)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            let mut cursor = pos + 4;
            let mut quote: Option<u8> = None;
            while cursor < bytes.len() {
                let b = bytes[cursor];
                match quote {
                    Some(q) if b == q => quote = None,
                    Some(_) => {}
                    None if b == b'"' || b == b'\'' => quote = Some(b),
                    None if b == b'>' => return Some((pos, cursor + 1)),
                    None => {}
                }
                cursor += 1;
            }
            return None;
        }
        i = pos + 1;
    }
    None
}

fn find_attr_value<'a>(tag: &'a str, target: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let mut i = 4; // skip "<svg"
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &tag[name_start..i];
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
        let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let slice = &tag[val_start..i];
            if i < bytes.len() {
                i += 1;
            }
            slice
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                i += 1;
            }
            &tag[val_start..i]
        };
        if name.eq_ignore_ascii_case(target) {
            return Some(val);
        }
    }
    None
}

fn parse_px_dimension(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let num_str = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("PX"))
        .unwrap_or(trimmed)
        .trim();
    let val: f32 = num_str.parse().ok()?;
    if val.is_finite() && val > 0.0 {
        Some(num_str)
    } else {
        None
    }
}

/// Returns `true` when fixed-paint SVG markup renders exclusively white visible artwork
/// (for example `SVG Loaders` authored with `stroke="#fff"` / `fill="#fff"` for dark surfaces).
///
/// Inspects only rendered geometry nodes (ignoring `<defs>`, `<mask>`, `<clipPath>`, etc.),
/// honors CSS `<style>` rules, inline `style="..."` declarations, inherited paint, and SVG's
/// default black `fill` when omitted. Returns `false` for malformed markup or when any
/// visible stroke/fill resolves to a non-white or unknown paint.
pub fn is_white_only_svg(markup: &str) -> bool {
    let Ok(doc) = roxmltree::Document::parse(markup) else {
        return false;
    };
    let css_rules = parse_paint_css(&doc);
    let mut by_id: std::collections::HashMap<&str, roxmltree::Node<'_, '_>> =
        std::collections::HashMap::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(id) = n.attribute("id") {
            by_id.insert(id, n);
        }
    }
    let state = PaintInherit {
        fill: Some("black"),
        fill_is_implicit: true,
        stroke: None,
        fill_opacity: 1.0,
        stroke_opacity: 1.0,
        stroke_width: 1.0,
        opacity: 1.0,
    };
    let mut check = PaintCheck::WhiteOnly { found_white: false };
    let ok = inspect_paint_node(doc.root_element(), state, &css_rules, &by_id, &mut check, 0);
    match check {
        PaintCheck::WhiteOnly { found_white } => ok && found_white,
        PaintCheck::Monochrome(_) => false,
    }
}

#[derive(Clone, Copy)]
struct PaintInherit<'a> {
    fill: Option<&'a str>,
    fill_is_implicit: bool,
    stroke: Option<&'a str>,
    fill_opacity: f32,
    stroke_opacity: f32,
    stroke_width: f32,
    opacity: f32,
}

#[derive(Default)]
struct MonochromeAnalysis {
    ink: Option<(u8, u8, u8)>,
    used_implicit_black: bool,
}

enum PaintCheck {
    WhiteOnly { found_white: bool },
    Monochrome(MonochromeAnalysis),
}

fn parse_paint_rgba(raw: &str) -> Option<(u8, u8, u8, u8)> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("black") {
        return Some((0, 0, 0, 255));
    }
    if s.eq_ignore_ascii_case("white") {
        return Some((255, 255, 255, 255));
    }
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.is_ascii() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return match hex.len() {
            3 | 4 => {
                let b = hex.as_bytes();
                let d = |c: u8| -> Option<u8> { Some((c as char).to_digit(16)? as u8 * 17) };
                let a = if hex.len() == 4 { d(b[3])? } else { 255 };
                Some((d(b[0])?, d(b[1])?, d(b[2])?, a))
            }
            6 | 8 => {
                let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
                let a = if hex.len() == 8 { p(6)? } else { 255 };
                Some((p(0)?, p(2)?, p(4)?, a))
            }
            _ => None,
        };
    }
    let compact: String = s
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let parse_chan = |p: &str| -> Option<u8> {
        if let Some(pct) = p.strip_suffix('%') {
            let v: f32 = pct.parse().ok()?;
            if !v.is_finite() {
                return None;
            }
            Some(((v.clamp(0.0, 100.0) / 100.0) * 255.0).round() as u8)
        } else {
            p.parse::<u8>().ok()
        }
    };
    if let Some(inner) = compact.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            return Some((
                parse_chan(parts[0])?,
                parse_chan(parts[1])?,
                parse_chan(parts[2])?,
                255,
            ));
        }
    }
    if let Some(inner) = compact
        .strip_prefix("rgba(")
        .and_then(|r| r.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let alpha = if let Some(pct) = parts[3].strip_suffix('%') {
                let v: f32 = pct.parse().ok()?;
                if !v.is_finite() {
                    return None;
                }
                ((v.clamp(0.0, 100.0) / 100.0) * 255.0).round() as u8
            } else {
                let v: f32 = parts[3].parse().ok()?;
                if !v.is_finite() {
                    return None;
                }
                (v.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            return Some((
                parse_chan(parts[0])?,
                parse_chan(parts[1])?,
                parse_chan(parts[2])?,
                alpha,
            ));
        }
    }
    None
}

/// Parses an opaque paint color for lossless monochrome normalization.
/// Translucent paints (`alpha < 255`) are rejected so rewriting to
/// `currentColor` or 6-digit hex cannot strip alpha.
fn parse_paint_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let (r, g, b, a) = parse_paint_rgba(raw)?;
    (a == 255).then_some((r, g, b))
}

fn is_monochrome_ink_rgb((r, g, b): (u8, u8, u8)) -> bool {
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let chroma = hi - lo;
    if chroma <= 28 {
        return true;
    }
    let lum = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    hi <= 105 && lum <= 65.0
}

fn rgb_close(a: (u8, u8, u8), b: (u8, u8, u8)) -> bool {
    a.0.abs_diff(b.0) <= 16 && a.1.abs_diff(b.1) <= 16 && a.2.abs_diff(b.2) <= 16
}

fn gradient_monochrome_rgb<'a>(
    id: &str,
    css_rules: &[PaintCssRule<'a>],
    by_id: &std::collections::HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    depth: u8,
) -> Option<(u8, u8, u8)> {
    if depth > 4 {
        return None;
    }
    let node = *by_id.get(id)?;
    let tag = node.tag_name().name();
    if tag != "linearGradient" && tag != "radialGradient" {
        return None;
    }
    let mut stop_rgb: Option<(u8, u8, u8)> = None;
    for child in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "stop")
    {
        let mut color = child.attribute("stop-color");
        for rule in css_rules {
            if rule.selectors.iter().any(|s| simple_selector_matches(s, child)) {
                if let Some(sc) = rule.stop_color {
                    color = Some(sc);
                }
            }
        }
        if let Some(style) = child.attribute("style") {
            apply_style_decls(style, |prop, val| {
                if prop == "stop-color" {
                    color = Some(val);
                }
            });
        }
        let rgb = parse_paint_rgb(color.unwrap_or("black"))?;
        if !is_monochrome_ink_rgb(rgb) {
            return None;
        }
        match stop_rgb {
            None => stop_rgb = Some(rgb),
            Some(prev) if rgb_close(prev, rgb) => {}
            Some(_) => return None,
        }
    }
    if stop_rgb.is_some() {
        return stop_rgb;
    }
    let href = node
        .attribute("href")
        .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
        .and_then(|h| h.trim().strip_prefix('#'))?;
    gradient_monochrome_rgb(href, css_rules, by_id, depth + 1)
}

fn analyze_monochrome_svg(markup: &str) -> Option<MonochromeAnalysis> {
    let doc = roxmltree::Document::parse(markup).ok()?;
    let css_rules = parse_paint_css(&doc);
    let mut by_id: std::collections::HashMap<&str, roxmltree::Node<'_, '_>> =
        std::collections::HashMap::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(id) = n.attribute("id") {
            by_id.insert(id, n);
        }
    }
    let state = PaintInherit {
        fill: Some("black"),
        fill_is_implicit: true,
        stroke: None,
        fill_opacity: 1.0,
        stroke_opacity: 1.0,
        stroke_width: 1.0,
        opacity: 1.0,
    };
    let mut check = PaintCheck::Monochrome(MonochromeAnalysis::default());
    let ok = inspect_paint_node(doc.root_element(), state, &css_rules, &by_id, &mut check, 0);
    if !ok {
        return None;
    }
    match check {
        PaintCheck::Monochrome(analysis) if analysis.ink.is_some() => Some(analysis),
        _ => None,
    }
}

fn rewrite_css_paint_block(css: &str, target_rgb: (u8, u8, u8)) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len() + 16);
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        let at_boundary = i == 0
            || matches!(
                bytes[i - 1],
                b'{' | b';' | b' ' | b'\t' | b'\n' | b'\r'
            );
        if at_boundary {
            let rest = &css[i..];
            let prop_len = ["stop-color", "stroke", "fill"].iter().find_map(|p| {
                let pl = p.len();
                if rest.len() > pl && rest.as_bytes()[..pl].eq_ignore_ascii_case(p.as_bytes()) {
                    let after = &rest[pl..];
                    let trimmed = after.trim_start();
                    if trimmed.starts_with(':') {
                        return Some(pl);
                    }
                }
                None
            });
            if let Some(pl) = prop_len {
                let mut cursor = i + pl;
                while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                if cursor < bytes.len() && bytes[cursor] == b':' {
                    cursor += 1;
                    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                        cursor += 1;
                    }
                    let val_start = cursor;
                    while cursor < bytes.len() && bytes[cursor] != b';' && bytes[cursor] != b'}' {
                        cursor += 1;
                    }
                    let raw_val = css[val_start..cursor].trim();
                    let (paint_part, suffix) = match raw_val.find('!') {
                        Some(bang) => (raw_val[..bang].trim(), &raw_val[bang..]),
                        None => (raw_val, ""),
                    };
                    if let Some(rgb) = parse_paint_rgb(paint_part)
                        && is_monochrome_ink_rgb(rgb)
                        && rgb_close(rgb, target_rgb)
                    {
                        out.push_str(&css[copied..val_start]);
                        out.push_str("currentColor");
                        if !suffix.is_empty() {
                            out.push(' ');
                            out.push_str(suffix);
                        }
                        copied = cursor;
                        i = cursor;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&css[copied..]);
    out
}

fn rewrite_open_tag_paints(
    tag: &str,
    tag_name: &str,
    target_rgb: (u8, u8, u8),
    inject_root_fill: bool,
    inject_mask_black: bool,
) -> String {
    let bytes = tag.as_bytes();
    let self_closing = tag.ends_with("/>");
    let body_end = if self_closing {
        bytes.len().saturating_sub(2)
    } else {
        bytes.len().saturating_sub(1)
    };
    let mut i = 1 + tag_name.len();
    let mut out = String::with_capacity(tag.len() + 24);
    let mut copied = 0;
    let mut has_fill_attr = false;

    while i < body_end {
        while i < body_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= body_end {
            break;
        }
        let name_start = i;
        while i < body_end && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let attr_name = &tag[name_start..i];
        while i < body_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= body_end || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < body_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= body_end {
            break;
        }
        let (val_start, val_end, next_i) = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            let vs = i + 1;
            let mut cur = vs;
            while cur < body_end && bytes[cur] != q {
                cur += 1;
            }
            (vs, cur, (cur + 1).min(body_end))
        } else {
            let vs = i;
            let mut cur = vs;
            while cur < body_end && !bytes[cur].is_ascii_whitespace() {
                cur += 1;
            }
            (vs, cur, cur)
        };
        let val = &tag[val_start..val_end];
        if attr_name.eq_ignore_ascii_case("fill") {
            has_fill_attr = true;
        }

        if inject_mask_black {
            // Do not rewrite explicit paints inside <mask> tags; only track `fill`.
            i = next_i;
            continue;
        }

        if attr_name.eq_ignore_ascii_case("fill")
            || attr_name.eq_ignore_ascii_case("stroke")
            || attr_name.eq_ignore_ascii_case("stop-color")
        {
            if let Some(rgb) = parse_paint_rgb(val)
                && is_monochrome_ink_rgb(rgb)
                && rgb_close(rgb, target_rgb)
            {
                out.push_str(&tag[copied..val_start]);
                out.push_str("currentColor");
                copied = val_end;
            }
        } else if attr_name.eq_ignore_ascii_case("style") {
            let rewritten = rewrite_css_paint_block(val, target_rgb);
            if rewritten != val {
                out.push_str(&tag[copied..val_start]);
                out.push_str(&rewritten);
                copied = val_end;
            }
        }
        i = next_i;
    }

    out.push_str(&tag[copied..body_end]);
    if inject_root_fill && !has_fill_attr {
        out.push_str(" fill=\"currentColor\"");
    }
    if inject_mask_black && !has_fill_attr {
        out.push_str(" fill=\"#000\"");
    }
    out.push_str(&tag[body_end..]);
    out
}

fn rewrite_monochrome_to_current_color(markup: &str, analysis: &MonochromeAnalysis) -> String {
    let target_rgb = analysis.ink.expect("monochrome ink present");
    let bytes = markup.as_bytes();
    let mut out = String::with_capacity(markup.len() + 32);
    let mut i = 0;
    let mut skip_depth = 0usize;
    let mut in_style = false;
    let mut root_svg_seen = false;

    while i < bytes.len() {
        let Some(rel) = markup[i..].find('<') else {
            let chunk = &markup[i..];
            if in_style && skip_depth == 0 {
                out.push_str(&rewrite_css_paint_block(chunk, target_rgb));
            } else {
                out.push_str(chunk);
            }
            break;
        };
        let text_chunk = &markup[i..i + rel];
        if in_style && skip_depth == 0 {
            out.push_str(&rewrite_css_paint_block(text_chunk, target_rgb));
        } else {
            out.push_str(text_chunk);
        }
        let pos = i + rel;

        // Pass comments, CDATA, processing instructions, and DOCTYPE through verbatim.
        if markup[pos..].starts_with("<!--") {
            let end = markup[pos + 4..]
                .find("-->")
                .map_or(bytes.len(), |p| pos + 4 + p + 3);
            out.push_str(&markup[pos..end]);
            i = end;
            continue;
        }
        if markup[pos..].starts_with("<![CDATA[") {
            let end = markup[pos + 9..]
                .find("]]>")
                .map_or(bytes.len(), |p| pos + 9 + p + 3);
            if in_style && skip_depth == 0 {
                let inner_end = end.saturating_sub(3);
                out.push_str("<![CDATA[");
                out.push_str(&rewrite_css_paint_block(
                    &markup[pos + 9..inner_end],
                    target_rgb,
                ));
                out.push_str(&markup[inner_end..end]);
            } else {
                out.push_str(&markup[pos..end]);
            }
            i = end;
            continue;
        }
        if markup[pos..].starts_with("<?") || markup[pos..].starts_with("<!") {
            let end = markup[pos..]
                .find('>')
                .map_or(bytes.len(), |p| pos + p + 1);
            out.push_str(&markup[pos..end]);
            i = end;
            continue;
        }

        // Scan balanced tag end respecting quoted attributes.
        let mut cur = pos + 1;
        let mut quote: Option<u8> = None;
        while cur < bytes.len() {
            let b = bytes[cur];
            match quote {
                Some(q) if b == q => quote = None,
                Some(_) => {}
                None if b == b'"' || b == b'\'' => quote = Some(b),
                None if b == b'>' => {
                    cur += 1;
                    break;
                }
                None => {}
            }
            cur += 1;
        }
        let tag = &markup[pos..cur];
        let closing = tag.starts_with("</");
        let self_closing = !closing && tag.ends_with("/>");
        let name_start = if closing { 2 } else { 1 };
        let name_end = tag[name_start..]
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .map_or(tag.len(), |p| name_start + p);
        let name = &tag[name_start..name_end];

        let is_skip_container = name.eq_ignore_ascii_case("mask")
            || name.eq_ignore_ascii_case("clipPath")
            || name.eq_ignore_ascii_case("filter");

        if closing {
            if name.eq_ignore_ascii_case("style") {
                in_style = false;
            }
            if is_skip_container {
                skip_depth = skip_depth.saturating_sub(1);
            }
            out.push_str(tag);
            i = cur;
            continue;
        }

        if is_skip_container {
            let inject_mask_black =
                analysis.used_implicit_black && skip_depth == 0 && name.eq_ignore_ascii_case("mask");
            if inject_mask_black {
                out.push_str(&rewrite_open_tag_paints(tag, name, target_rgb, false, true));
            } else {
                out.push_str(tag);
            }
            if !self_closing {
                skip_depth += 1;
            }
            i = cur;
            continue;
        }

        if skip_depth > 0 {
            out.push_str(tag);
            i = cur;
            continue;
        }

        if name.eq_ignore_ascii_case("style") && !self_closing {
            in_style = true;
            out.push_str(tag);
            i = cur;
            continue;
        }

        let is_root_svg = !root_svg_seen && name.eq_ignore_ascii_case("svg");
        if is_root_svg {
            root_svg_seen = true;
        }
        out.push_str(&rewrite_open_tag_paints(
            tag,
            name,
            target_rgb,
            is_root_svg && analysis.used_implicit_black,
            false,
        ));
        i = cur;
    }
    out
}

/// Converts a single-ink monochrome SVG (implicit black fill or hardcoded
/// monochrome/dark-ink fill/stroke) to use `currentColor`, so light/dark theme
/// inheritance and color tinting work uniformly across monochrome icon sets.
///
/// Returns `Some(markup)` when the SVG already uses `currentColor` (after
/// resolving `var(--..., fallback)`) or was normalized from a single monochrome
/// ink. Returns `None` for multi-color, chromatic, or raster-image artwork so
/// brand and emoji sets keep their authored palette untouched.
pub fn normalize_monochrome(markup: &str) -> Option<String> {
    let resolved = resolve_css_var_fallbacks(markup);
    if has_current_color(&resolved) {
        return Some(resolved.into_owned());
    }
    let analysis = analyze_monochrome_svg(&resolved)?;
    Some(rewrite_monochrome_to_current_color(&resolved, &analysis))
}

/// Returns `true` when SVG markup accepts color tinting — either via an explicit
/// `currentColor` input or by normalizing a single-ink monochrome SVG.
pub fn supports_color_adaptive(markup: &str) -> bool {
    let resolved = resolve_css_var_fallbacks(markup);
    has_current_color(&resolved) || analyze_monochrome_svg(&resolved).is_some()
}

/// Recolors an SVG with `color`: replaces `currentColor` when present, or
/// normalizes a single-ink monochrome SVG to `color` while preserving
/// multi-color and chromatic artwork unchanged.
pub fn recolor_adaptive(markup: &str, color: Rgb) -> String {
    let resolved = resolve_css_var_fallbacks(markup);
    if has_current_color(&resolved) {
        return recolor(&resolved, color);
    }
    match analyze_monochrome_svg(&resolved) {
        Some(analysis) => {
            let normalized = rewrite_monochrome_to_current_color(&resolved, &analysis);
            recolor(&normalized, color)
        }
        None => resolved.into_owned(),
    }
}

struct PaintCssRule<'a> {
    selectors: Vec<&'a str>,
    fill: Option<&'a str>,
    stroke: Option<&'a str>,
    stop_color: Option<&'a str>,
    fill_opacity: Option<f32>,
    stroke_opacity: Option<f32>,
    opacity: Option<f32>,
    display_none: bool,
    visibility_hidden: bool,
}

fn parse_paint_css<'a>(doc: &'a roxmltree::Document<'a>) -> Vec<PaintCssRule<'a>> {
    let mut out = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.tag_name().name() != "style" {
            continue;
        }
        let Some(text) = node.text() else {
            continue;
        };
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            // Skip comments and @-rules.
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
            if i < bytes.len() && bytes[i] == b'@' {
                let mut depth = 0usize;
                while i < bytes.len() {
                    if bytes[i] == b'{' {
                        depth += 1;
                    } else if bytes[i] == b'}' {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    } else if bytes[i] == b';' && depth == 0 {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            let sel_start = i;
            while i < bytes.len() && bytes[i] != b'{' {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let sel_raw = &text[sel_start..i];
            i += 1;
            let body_start = i;
            while i < bytes.len() && bytes[i] != b'}' {
                i += 1;
            }
            let body = &text[body_start..i];
            if i < bytes.len() {
                i += 1;
            }
            let mut rule = PaintCssRule {
                selectors: sel_raw
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect(),
                fill: None,
                stroke: None,
                stop_color: None,
                fill_opacity: None,
                stroke_opacity: None,
                opacity: None,
                display_none: false,
                visibility_hidden: false,
            };
            apply_style_decls(body, |prop, val| match prop {
                "fill" => rule.fill = Some(val),
                "stroke" => rule.stroke = Some(val),
                "stop-color" => rule.stop_color = Some(val),
                "fill-opacity" => rule.fill_opacity = val.parse::<f32>().ok(),
                "stroke-opacity" => rule.stroke_opacity = val.parse::<f32>().ok(),
                "opacity" => rule.opacity = val.parse::<f32>().ok(),
                "display" => rule.display_none = val.eq_ignore_ascii_case("none"),
                "visibility" => {
                    rule.visibility_hidden =
                        val.eq_ignore_ascii_case("hidden") || val.eq_ignore_ascii_case("collapse");
                }
                _ => {}
            });
            if !rule.selectors.is_empty() {
                out.push(rule);
            }
        }
    }
    out
}

fn apply_style_decls<'a>(raw: &'a str, mut cb: impl FnMut(&str, &'a str)) {
    for decl in raw.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let prop = k.trim();
        let val = v.split("!important").next().unwrap_or(v).trim();
        if !prop.is_empty() && !val.is_empty() {
            cb(&prop.to_ascii_lowercase(), val);
        }
    }
}

fn simple_selector_matches(sel: &str, node: roxmltree::Node<'_, '_>) -> bool {
    // Match the rightmost compound selector segment if there is a descendant combinator.
    let part = sel.split_whitespace().next_back().unwrap_or(sel);
    if part == "*" {
        return true;
    }
    if let Some(id) = part.strip_prefix('#') {
        return node.attribute("id") == Some(id);
    }
    if let Some(cls) = part.strip_prefix('.') {
        return node
            .attribute("class")
            .is_some_and(|c| c.split_whitespace().any(|t| t == cls));
    }
    if let Some((tag, cls)) = part.split_once('.') {
        return node.tag_name().name().eq_ignore_ascii_case(tag)
            && node
                .attribute("class")
                .is_some_and(|c| c.split_whitespace().any(|t| t == cls));
    }
    node.tag_name().name().eq_ignore_ascii_case(part)
}

fn normalize_paint_opt<'a>(val: &'a str) -> Option<&'a str> {
    let t = val.trim();
    if t.is_empty()
        || t.eq_ignore_ascii_case("none")
        || t.eq_ignore_ascii_case("transparent")
    {
        None
    } else {
        Some(t)
    }
}

fn is_white_paint(raw: &str) -> bool {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("#fff")
        || s.eq_ignore_ascii_case("#ffffff")
        || s.eq_ignore_ascii_case("#ffff")
        || s.eq_ignore_ascii_case("#ffffffff")
        || s.eq_ignore_ascii_case("white")
    {
        return true;
    }
    let compact: String = s
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if compact == "rgb(255,255,255)" || compact == "rgb(100%,100%,100%)" {
        return true;
    }
    if let Some(inner) = compact.strip_prefix("rgba(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4
            && parts[0] == "255"
            && parts[1] == "255"
            && parts[2] == "255"
            && parts[3].parse::<f32>().is_ok_and(|a| a > 0.01)
        {
            return true;
        }
    }
    false
}

fn parse_url_id(val: &str) -> Option<&str> {
    let s = val.trim();
    let inner = s.strip_prefix("url(")?.strip_suffix(')')?.trim();
    let inner = inner.trim_matches(|c| c == '"' || c == '\'');
    inner.strip_prefix('#')
}

fn gradient_is_white_only<'a>(
    id: &str,
    css_rules: &[PaintCssRule<'a>],
    by_id: &std::collections::HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    depth: u8,
) -> Option<bool> {
    if depth > 4 {
        return None;
    }
    let node = *by_id.get(id)?;
    let tag = node.tag_name().name();
    if tag != "linearGradient" && tag != "radialGradient" {
        return None;
    }
    let mut found_stop = false;
    for child in node.children().filter(|c| c.is_element() && c.tag_name().name() == "stop") {
        let mut color = child.attribute("stop-color");
        for rule in css_rules {
            if rule.selectors.iter().any(|s| simple_selector_matches(s, child)) {
                if let Some(sc) = rule.stop_color {
                    color = Some(sc);
                }
            }
        }
        if let Some(style) = child.attribute("style") {
            apply_style_decls(style, |prop, val| {
                if prop == "stop-color" {
                    color = Some(val);
                }
            });
        }
        let effective = color.unwrap_or("black");
        if !is_white_paint(effective) {
            return Some(false);
        }
        found_stop = true;
    }
    if found_stop {
        return Some(true);
    }
    let href = node
        .attribute("href")
        .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
        .and_then(|h| h.trim().strip_prefix('#'))?;
    gradient_is_white_only(href, css_rules, by_id, depth + 1)
}

fn check_paint_value<'a>(
    val: &str,
    is_implicit_black: bool,
    css_rules: &[PaintCssRule<'a>],
    by_id: &std::collections::HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    check: &mut PaintCheck,
) -> bool {
    if val.eq_ignore_ascii_case("currentcolor") {
        return false;
    }
    match check {
        PaintCheck::WhiteOnly { found_white } => {
            if let Some(id) = parse_url_id(val) {
                return match gradient_is_white_only(id, css_rules, by_id, 0) {
                    Some(true) => {
                        *found_white = true;
                        true
                    }
                    _ => false,
                };
            }
            if is_white_paint(val) {
                *found_white = true;
                true
            } else {
                false
            }
        }
        PaintCheck::Monochrome(analysis) => {
            let rgb = if let Some(id) = parse_url_id(val) {
                match gradient_monochrome_rgb(id, css_rules, by_id, 0) {
                    Some(rgb) => rgb,
                    None => return false,
                }
            } else {
                let Some(rgb) = parse_paint_rgb(val) else {
                    return false;
                };
                if !is_monochrome_ink_rgb(rgb) {
                    return false;
                }
                rgb
            };
            match analysis.ink {
                None => analysis.ink = Some(rgb),
                Some(prev) if rgb_close(prev, rgb) => {}
                Some(_) => return false,
            }
            if is_implicit_black {
                analysis.used_implicit_black = true;
            }
            true
        }
    }
}

fn inspect_paint_node<'a>(
    node: roxmltree::Node<'a, 'a>,
    inh: PaintInherit<'a>,
    css_rules: &[PaintCssRule<'a>],
    by_id: &std::collections::HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    check: &mut PaintCheck,
    depth: u8,
) -> bool {
    if depth > 32 {
        return true;
    }
    let tag = node.tag_name().name();
    if tag == "image" {
        return false;
    }
    if matches!(
        tag,
        "defs"
            | "mask"
            | "clipPath"
            | "pattern"
            | "filter"
            | "symbol"
            | "title"
            | "desc"
            | "metadata"
            | "style"
            | "script"
            | "linearGradient"
            | "radialGradient"
            | "animate"
            | "animateTransform"
            | "animateMotion"
            | "set"
            | "discard"
    ) {
        return true;
    }

    let mut fill = inh.fill;
    let mut fill_is_implicit = inh.fill_is_implicit;
    let mut stroke = inh.stroke;
    let mut fill_opacity = inh.fill_opacity;
    let mut stroke_opacity = inh.stroke_opacity;
    let mut stroke_width = inh.stroke_width;
    let mut local_opacity = 1.0_f32;
    let mut hidden = false;

    // 1. XML presentation attributes
    if let Some(v) = node.attribute("display") {
        if v.trim().eq_ignore_ascii_case("none") {
            hidden = true;
        }
    }
    if let Some(v) = node.attribute("visibility") {
        let t = v.trim();
        if t.eq_ignore_ascii_case("hidden") || t.eq_ignore_ascii_case("collapse") {
            hidden = true;
        }
    }
    if let Some(v) = node.attribute("opacity").and_then(|s| s.trim().parse::<f32>().ok()) {
        local_opacity = v.clamp(0.0, 1.0);
    }
    if let Some(v) = node.attribute("fill") {
        if !v.trim().eq_ignore_ascii_case("inherit") {
            fill = normalize_paint_opt(v);
            fill_is_implicit = false;
        }
    }
    if let Some(v) = node.attribute("stroke") {
        if !v.trim().eq_ignore_ascii_case("inherit") {
            stroke = normalize_paint_opt(v);
        }
    }
    if let Some(v) = node
        .attribute("fill-opacity")
        .and_then(|s| s.trim().parse::<f32>().ok())
    {
        fill_opacity = v.clamp(0.0, 1.0);
    }
    if let Some(v) = node
        .attribute("stroke-opacity")
        .and_then(|s| s.trim().parse::<f32>().ok())
    {
        stroke_opacity = v.clamp(0.0, 1.0);
    }
    if let Some(v) = node
        .attribute("stroke-width")
        .and_then(|s| s.trim().trim_end_matches("px").parse::<f32>().ok())
    {
        stroke_width = v.max(0.0);
    }

    // 2. Matching <style> rules (higher cascade precedence than presentation attributes)
    for rule in css_rules {
        if !rule.selectors.iter().any(|s| simple_selector_matches(s, node)) {
            continue;
        }
        if rule.display_none || rule.visibility_hidden {
            hidden = true;
        }
        if let Some(op) = rule.opacity {
            local_opacity = op.clamp(0.0, 1.0);
        }
        if let Some(f) = rule.fill {
            if !f.eq_ignore_ascii_case("inherit") {
                fill = normalize_paint_opt(f);
                fill_is_implicit = false;
            }
        }
        if let Some(s) = rule.stroke {
            if !s.eq_ignore_ascii_case("inherit") {
                stroke = normalize_paint_opt(s);
            }
        }
        if let Some(fo) = rule.fill_opacity {
            fill_opacity = fo.clamp(0.0, 1.0);
        }
        if let Some(so) = rule.stroke_opacity {
            stroke_opacity = so.clamp(0.0, 1.0);
        }
    }

    // 3. Inline style="..." (highest precedence)
    if let Some(style) = node.attribute("style") {
        apply_style_decls(style, |prop, val| match prop {
            "display" => hidden = val.eq_ignore_ascii_case("none"),
            "visibility" => {
                hidden =
                    val.eq_ignore_ascii_case("hidden") || val.eq_ignore_ascii_case("collapse");
            }
            "opacity" => {
                if let Ok(op) = val.parse::<f32>() {
                    local_opacity = op.clamp(0.0, 1.0);
                }
            }
            "fill" if !val.eq_ignore_ascii_case("inherit") => {
                fill = normalize_paint_opt(val);
                fill_is_implicit = false;
            }
            "stroke" if !val.eq_ignore_ascii_case("inherit") => stroke = normalize_paint_opt(val),
            "fill-opacity" => {
                if let Ok(fo) = val.parse::<f32>() {
                    fill_opacity = fo.clamp(0.0, 1.0);
                }
            }
            "stroke-opacity" => {
                if let Ok(so) = val.parse::<f32>() {
                    stroke_opacity = so.clamp(0.0, 1.0);
                }
            }
            "stroke-width" => {
                if let Ok(sw) = val.trim_end_matches("px").parse::<f32>() {
                    stroke_width = sw.max(0.0);
                }
            }
            _ => {}
        });
    }

    let opacity = inh.opacity * local_opacity;
    if hidden || opacity <= 0.02 {
        return true;
    }

    let next_inh = PaintInherit {
        fill,
        fill_is_implicit,
        stroke,
        fill_opacity,
        stroke_opacity,
        stroke_width,
        opacity,
    };

    if tag == "use" {
        if let Some(href) = node
            .attribute("href")
            .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
            .and_then(|h| h.trim().strip_prefix('#'))
        {
            if let Some(&target) = by_id.get(href) {
                if target.tag_name().name() == "symbol" {
                    for child in target.children().filter(|c| c.is_element()) {
                        if !inspect_paint_node(child, next_inh, css_rules, by_id, check, depth + 1) {
                            return false;
                        }
                    }
                    return true;
                }
                return inspect_paint_node(target, next_inh, css_rules, by_id, check, depth + 1);
            }
        }
        return true;
    }

    if matches!(
        tag,
        "path" | "circle" | "ellipse" | "rect" | "line" | "polyline" | "polygon" | "text" | "tspan"
    ) {
        if tag != "line" {
            if let Some(f) = fill {
                if opacity * fill_opacity > 0.02
                    && !check_paint_value(f, fill_is_implicit, css_rules, by_id, check)
                {
                    return false;
                }
            }
        }
        if let Some(s) = stroke {
            if opacity * stroke_opacity > 0.02
                && stroke_width > 0.0
                && !check_paint_value(s, false, css_rules, by_id, check)
            {
                return false;
            }
        }
        return true;
    }

    for child in node.children().filter(|c| c.is_element()) {
        if !inspect_paint_node(child, next_inh, css_rules, by_id, check, depth + 1) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_view_box_injects_missing_viewbox_from_dimensions() {
        let without = r#"<svg xmlns="http://www.w3.org/2000/svg" width="512px" height="512px"><path d="M0 0"/></svg>"#;
        assert_eq!(
            ensure_view_box(without),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="512px" height="512px" viewBox="0 0 512 512"><path d="M0 0"/></svg>"#,
        );
        let with_vb = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M0 0"/></svg>"#;
        assert_eq!(ensure_view_box(with_vb), with_vb);
        let multibyte = "<svg a=\"图\" width=\"24\" height=\"24\"/>";
        assert_eq!(
            ensure_view_box(multibyte),
            "<svg a=\"图\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\"/>",
        );
    }

    #[test]
    fn fixed_artwork_has_no_color_input() {
        let svg = r##"<svg><path fill="#FFA000"/><path fill="#000000"/></svg>"##;
        assert!(!has_current_color(svg));
        assert_eq!(recolor(svg, Rgb::new(0, 255, 0)), svg);
    }

    #[test]
    fn mixed_artwork_keeps_its_case_insensitive_color_input() {
        let svg = r##"<svg><path fill="#FFA000"/><path stroke="CuRrEnTcOlOr"/></svg>"##;
        assert!(has_current_color(svg));
        assert_eq!(
            recolor(svg, Rgb::new(0, 255, 0)),
            r##"<svg><path fill="#FFA000"/><path stroke="#00ff00"/></svg>"##,
        );
    }

    #[test]
    fn is_white_only_svg_checks_visible_paint_css_and_default_black_fill() {
        // Real white-only loader (svg-loaders/oval style): white stroke, fill=none.
        let oval = r##"<svg width="38" height="38" viewBox="0 0 38 38" stroke="#fff"><g fill="none"><circle cx="18" cy="18" r="18"/></g></svg>"##;
        assert!(is_white_only_svg(oval));

        // White-only via <style> class rule (carbon style).
        let css_white = r##"<svg viewBox="0 0 32 32"><defs><style>.cls-1{fill:#fff;}</style></defs><path class="cls-1" d="M0 0h10v10z"/></svg>"##;
        assert!(is_white_only_svg(css_white));

        // Mask with fill="#fff" over a visible path with default black fill must NOT be white-only.
        let masked_black = r##"<svg viewBox="0 0 24 24"><defs><mask id="m"><rect width="24" height="24" fill="#fff"/></mask></defs><path d="M2 2h20v20H2z" mask="url(#m)"/></svg>"##;
        assert!(!is_white_only_svg(masked_black));

        // Default-black background path + white foreground (game-icons style) must NOT be white-only.
        let game_icon = r##"<svg viewBox="0 0 512 512"><path d="M0 0h512v512H0z"/><path fill="#fff" d="M100 100h100v100H100z"/></svg>"##;
        assert!(!is_white_only_svg(game_icon));

        // Blue inline style fills + white gradient stop (vscode-icons azurepipelines style) must NOT be white-only.
        let azure = r##"<svg viewBox="0 0 32 32"><defs><linearGradient id="b"><stop offset="0" stop-color="#fff"/></linearGradient></defs><path d="M0 0h32v32H0z" style="fill:#0f46bd"/><path d="M0 0h10v10H0z" style="fill:url(#b)"/></svg>"##;
        assert!(!is_white_only_svg(azure));
    }

    #[test]
    fn needs_raster_supersample_detects_non_canvas_svg_features() {
        assert!(needs_raster_supersample(
            r#"<svg viewBox="0 0 24 24"><defs><mask id="m"><path d="M0 0"/></mask></defs></svg>"#
        ));
        assert!(needs_raster_supersample(
            r#"<svg viewBox="0 0 24 24"><defs><FILTER id="f"/></defs></svg>"#
        ));
        assert!(needs_raster_supersample(
            r#"<svg viewBox="0 0 24 24"><defs><pattern id="p" width="4" height="4"/></defs></svg>"#
        ));
        assert!(needs_raster_supersample(
            r#"<svg viewBox="0 0 256 256"><image href="data:image/png;base64,AA==" width="256" height="256"/></svg>"#
        ));
        assert!(needs_raster_supersample(
            r#"<svg viewBox="0 0 24 24"><text x="2" y="12">Hi</text></svg>"#
        ));
        // Commented-out tags and attribute names must not trigger false positives.
        assert!(!needs_raster_supersample(
            r#"<svg viewBox="0 0 24 24"><!-- <mask id="m"/> <image/> --><path id="masked" class="image" d="M0 0"/></svg>"#
        ));
        assert!(!needs_raster_supersample(
            r#"<svg viewBox="0 0 24 24"><g fill="none" stroke="currentColor"><circle cx="12" cy="12" r="9"/></g></svg>"#
        ));

        let caps = analyze_svg_capabilities(
            r#"<svg viewBox="0 0 24 24"><defs><pattern id="p"/></defs><image href="x"/></svg>"#,
        );
        assert!(caps.has_pattern && caps.has_embedded_image);
        assert!(!caps.has_mask && !caps.has_filter && !caps.has_text);
        assert!(caps.needs_raster_backend());
    }

    #[test]
    fn resolve_css_var_fallbacks_unwraps_fallback_and_preserves_bare_vars() {
        let cil = r#"<svg viewBox="0 0 512 512"><path fill="var(--ci-primary-color, currentColor)" d="M0 0"/></svg>"#;
        assert_eq!(
            resolve_css_var_fallbacks(cil),
            r#"<svg viewBox="0 0 512 512"><path fill="currentColor" d="M0 0"/></svg>"#
        );
        assert_eq!(
            recolor(cil, Rgb::new(0x0f, 0x17, 0x2a)),
            r##"<svg viewBox="0 0 512 512"><path fill="#0f172a" d="M0 0"/></svg>"##
        );

        let devicon = r##"<svg><path fill="var(--darkreader-background-00a8f4, #0086c3)"/></svg>"##;
        assert_eq!(
            resolve_css_var_fallbacks(devicon),
            r##"<svg><path fill="#0086c3"/></svg>"##
        );

        let nested = r#"<svg><path fill="var(--accent, rgb(10, 20, 30))"/></svg>"#;
        assert_eq!(
            resolve_css_var_fallbacks(nested),
            r#"<svg><path fill="rgb(10, 20, 30)"/></svg>"#
        );

        let bare = r#"<svg><path fill="var(--missing-fallback)"/></svg>"#;
        assert_eq!(resolve_css_var_fallbacks(bare), bare);
    }

    #[test]
    fn monochrome_normalization_handles_implicit_black_explicit_ink_css_and_masks() {
        let white = Rgb::new(0xf1, 0xf5, 0xf9);

        // 1. Implicit black (mdi / fa / material-symbols / bx / svg-spinners style)
        let implicit = r#"<svg viewBox="0 0 24 24"><path d="M10 20v-6h4v6"/></svg>"#;
        assert!(supports_color_adaptive(implicit));
        assert_eq!(
            normalize_monochrome(implicit).as_deref(),
            Some(r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M10 20v-6h4v6"/></svg>"#)
        );
        assert!(recolor_adaptive(implicit, white).contains(r##"fill="#f1f5f9""##));

        // 2. Explicit dark ink (fluent / streamline / hugeicons / codex style)
        let huge = r##"<svg viewBox="0 0 24 24" fill="none"><path stroke="#141B34" stroke-width="1.5" d="M2 12h20"/></svg>"##;
        assert!(supports_color_adaptive(huge));
        assert_eq!(
            recolor_adaptive(huge, white),
            r##"<svg viewBox="0 0 24 24" fill="none"><path stroke="#f1f5f9" stroke-width="1.5" d="M2 12h20"/></svg>"##
        );

        // 3. CSS <style> monochrome (arcticons style)
        let css = r##"<svg viewBox="0 0 48 48"><defs><style>.c{fill:none;stroke:#000;}</style></defs><path class="c" d="M4 4h40"/></svg>"##;
        assert!(supports_color_adaptive(css));
        assert!(recolor_adaptive(css, white).contains("stroke:#f1f5f9"));

        // 4. Implicit black + <mask> preserves mask default black hole instead of turning it white
        let masked = r##"<svg viewBox="0 0 24 24"><defs><mask id="m"><rect fill="#fff" width="24" height="24"/><circle cx="12" cy="12" r="4"/></mask></defs><rect width="24" height="24" mask="url(#m)"/></svg>"##;
        let norm_masked = normalize_monochrome(masked).expect("masked implicit black");
        assert!(norm_masked.contains(r#"<svg viewBox="0 0 24 24" fill="currentColor">"#));
        assert!(norm_masked.contains(r##"<mask id="m" fill="#000">"##));
        assert!(norm_masked.contains(r##"<rect fill="#fff""##));

        // 5. Counterparts: game-icons (black bg + white fg), chromatic logo, and raster <image> stay untouched
        let game = r##"<svg viewBox="0 0 512 512"><path d="M0 0h512v512H0z"/><path fill="#fff" d="M100 100h100v100H100z"/></svg>"##;
        assert!(!supports_color_adaptive(game));
        assert_eq!(recolor_adaptive(game, white), game);

        let brand_red = r##"<svg viewBox="0 0 24 24"><path fill="#ff0000" d="M0 0h24v24z"/></svg>"##;
        assert!(!supports_color_adaptive(brand_red));
        assert_eq!(recolor_adaptive(brand_red, white), brand_red);

        let emoji = r#"<svg viewBox="0 0 256 256"><image href="data:image/png;base64,AA=="/></svg>"#;
        assert!(!supports_color_adaptive(emoji));
        assert_eq!(recolor_adaptive(emoji, white), emoji);

        // 6. Translucent monochrome paints (#RGBA, #RRGGBBAA, rgba) are NOT stripped to opaque
        for translucent in [
            r##"<svg viewBox="0 0 24 24"><path fill="#0008" d="M0 0h24v24z"/></svg>"##,
            r##"<svg viewBox="0 0 24 24"><path fill="#00000080" d="M0 0h24v24z"/></svg>"##,
            r#"<svg viewBox="0 0 24 24"><path fill="rgba(0, 0, 0, 0.5)" d="M0 0h24v24z"/></svg>"#,
        ] {
            assert!(!supports_color_adaptive(translucent), "must reject {translucent}");
            assert_eq!(normalize_monochrome(translucent), None);
            assert_eq!(recolor_adaptive(translucent, white), translucent);
        }

        // Opaque alpha paints and explicit fill-opacity remain normalizable
        let opaque_alpha = r##"<svg viewBox="0 0 24 24"><path fill="#000000ff" fill-opacity="0.5" d="M0 0h24v24z"/></svg>"##;
        assert!(supports_color_adaptive(opaque_alpha));
        assert_eq!(
            recolor_adaptive(opaque_alpha, white),
            r##"<svg viewBox="0 0 24 24"><path fill="#f1f5f9" fill-opacity="0.5" d="M0 0h24v24z"/></svg>"##
        );
    }
}
