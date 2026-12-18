use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct GlyphOutline {
    pub path: String,
    pub advance: f64,
    pub units_per_em: f64,
}

const TEXT_ATTRIBUTES: &[&str] = &[
    "x",
    "y",
    "font-size",
    "text-anchor",
    "font-family",
    "font-weight",
    "font-style",
    "font-variant",
    "font-stretch",
    "font-size-adjust",
    "letter-spacing",
    "word-spacing",
    "kerning",
    "textLength",
    "lengthAdjust",
    "text-decoration",
    "dominant-baseline",
    "alignment-baseline",
    "baseline-shift",
    "dx",
    "dy",
    "rotate",
    "writing-mode",
    "direction",
    "unicode-bidi",
    "xml:space",
];

const REJECTED_TEXT_ATTRIBUTES: &[&str] = &[
    "font-style",
    "font-variant",
    "font-stretch",
    "font-size-adjust",
    "letter-spacing",
    "word-spacing",
    "kerning",
    "textLength",
    "lengthAdjust",
    "text-decoration",
    "dominant-baseline",
    "alignment-baseline",
    "baseline-shift",
    "dx",
    "dy",
    "rotate",
    "writing-mode",
    "direction",
    "unicode-bidi",
    "xml:space",
];

pub fn load_glyphs(path: &Path) -> Result<HashMap<char, GlyphOutline>, String> {
    let source =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let data: Value =
        serde_json::from_str(&source).map_err(|e| format!("glyphs.json is not valid JSON: {e}"))?;
    let map = data
        .as_object()
        .ok_or("glyphs.json must be an object mapping one character to a glyph")?;
    let mut glyphs = HashMap::new();
    for (key, glyph) in map {
        let mut chars = key.chars();
        let Some(ch) = chars.next() else {
            return Err(format!("glyphs.json: {key:?} is not one character"));
        };
        if chars.next().is_some() {
            return Err(format!("glyphs.json: {key:?} is not one character"));
        }
        let obj = glyph
            .as_object()
            .ok_or_else(|| format!("glyphs.json: {key:?} must map to an object"))?;
        let p = obj
            .get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("glyphs.json: {key:?} has no path"))?;
        if p.contains('<') || p.contains('>') || p.contains('"') {
            return Err(format!(
                "glyphs.json: {key:?} path contains markup or a quote"
            ));
        }
        let advance = obj
            .get("advance")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or_else(|| format!("glyphs.json: {key:?} has an invalid advance"))?;
        let units_per_em = obj
            .get("unitsPerEm")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| format!("glyphs.json: {key:?} has an invalid unitsPerEm"))?;
        glyphs.insert(
            ch,
            GlyphOutline {
                path: p.to_string(),
                advance,
                units_per_em,
            },
        );
    }
    Ok(glyphs)
}

fn parse_attributes(source: &str) -> Result<Vec<(String, String)>, String> {
    static ATTR_RE: OnceLock<Regex> = OnceLock::new();
    let re = ATTR_RE.get_or_init(|| Regex::new(r#"(?:^|\s+)([:\w-]+)\s*=\s*"([^"]*)""#).unwrap());
    let mut attrs = Vec::new();
    let mut seen = HashSet::new();
    let mut last = 0;
    for cap in re.captures_iter(source) {
        let m = cap.get(0).unwrap();
        if !source[last..m.start()].trim().is_empty() {
            return Err(format!(
                "unexpected text attribute syntax near {:?}",
                &source[last..m.start()]
            ));
        }
        let name = cap[1].to_string();
        let value = cap[2].to_string();
        if !seen.insert(name.clone()) {
            return Err(format!("text repeats the {name} attribute"));
        }
        attrs.push((name, value));
        last = m.end();
    }
    if !source[last..].trim().is_empty() {
        return Err(format!(
            "unexpected text attribute syntax near {:?}",
            &source[last..]
        ));
    }
    Ok(attrs)
}

fn number_attribute(attrs: &[(String, String)], name: &str) -> Result<f64, String> {
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re =
        NUM_RE.get_or_init(|| Regex::new(r"(?i)^-?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$").unwrap());
    let (_, value) = attrs
        .iter()
        .find(|(k, _)| k == name)
        .ok_or_else(|| format!("text is missing the {name} attribute"))?;
    if !num_re.is_match(value) {
        return Err(format!("text has a non-numeric {name}: {value:?}"));
    }
    let number: f64 = value
        .parse()
        .map_err(|_| format!("text has a non-numeric {name}: {value:?}"))?;
    if !number.is_finite() {
        return Err(format!("text has a non-finite {name}"));
    }
    Ok(number)
}

fn decode_content(content: &str) -> Result<String, String> {
    if content.contains('<') {
        return Err("text contains nested markup".to_string());
    }
    Ok(content
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&"))
}

fn format_number(number: f64) -> Result<String, String> {
    if !number.is_finite() {
        return Err("glyph layout produced a non-finite number".to_string());
    }
    let normalized = if number.abs() < 1e-12 { 0.0 } else { number };
    if normalized == 0.0 {
        return Ok("0".to_string());
    }
    let rounded: f64 = format!("{normalized:.11e}").parse().unwrap();
    Ok(format!("{rounded}"))
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn convert_text(
    attr_source: &str,
    content: &str,
    glyphs: &HashMap<char, GlyphOutline>,
) -> Result<String, String> {
    let attrs = parse_attributes(attr_source)?;
    let x = number_attribute(&attrs, "x")?;
    let y = number_attribute(&attrs, "y")?;
    let size = number_attribute(&attrs, "font-size")?;
    if !(size > 0.0) {
        return Err("text has a non-positive font-size".to_string());
    }
    let anchor = attrs
        .iter()
        .find(|(k, _)| k == "text-anchor")
        .map(|(_, v)| v.as_str());
    if anchor != Some("middle") {
        return Err(format!(
            "text-anchor must be \"middle\" (found {anchor:?})"
        ));
    }
    let weight = attrs
        .iter()
        .find(|(k, _)| k == "font-weight")
        .map(|(_, v)| v.as_str())
        .ok_or("text is missing the font-weight attribute")?;
    if weight != "700" && weight != "bold" {
        return Err(format!(
            "text must be bold to use the supplied glyphs (found weight {weight:?})"
        ));
    }
    for (name, _) in &attrs {
        if REJECTED_TEXT_ATTRIBUTES.contains(&name.as_str()) {
            return Err(format!("text uses unsupported {name}"));
        }
    }

    let text = decode_content(content)?;
    if text.is_empty() {
        return Err("text has no content".to_string());
    }
    let mut layout = Vec::new();
    for ch in text.chars() {
        let glyph = glyphs.get(&ch).ok_or_else(|| {
            format!("no glyph for {ch:?} (U+{:04X})", ch as u32)
        })?;
        layout.push((glyph, size / glyph.units_per_em));
    }

    let total: f64 = layout.iter().map(|(g, sc)| g.advance * sc).sum();
    let mut cursor = x - total / 2.0;
    let mut paths = String::new();
    for (glyph, scale) in layout {
        if !cursor.is_finite() {
            return Err("glyph layout produced a non-finite cursor".to_string());
        }
        let transform = format!(
            "translate({} {}) scale({} {})",
            format_number(cursor)?,
            format_number(y)?,
            format_number(scale)?,
            format_number(-scale)?,
        );
        cursor += glyph.advance * scale;
        paths.push_str(&format!(
            "<path d=\"{}\" transform=\"{transform}\"/>",
            escape_attribute(&glyph.path)
        ));
    }

    let mut preserved = String::new();
    for (name, value) in &attrs {
        if !TEXT_ATTRIBUTES.contains(&name.as_str()) {
            preserved.push_str(&format!(" {name}=\"{value}\""));
        }
    }
    Ok(format!("<g{preserved}>{paths}</g>"))
}

pub fn outline_text(markup: &str, glyphs: &HashMap<char, GlyphOutline>) -> Result<String, String> {
    static TEXT_RE: OnceLock<Regex> = OnceLock::new();
    static UNSUPPORTED: OnceLock<[(&'static str, Regex); 9]> = OnceLock::new();
    static HREF_RE: OnceLock<Regex> = OnceLock::new();

    let output = if markup.contains("<text") {
        let text_re = TEXT_RE.get_or_init(|| {
            Regex::new(r#"<text\b((?:\s+[:\w-]+\s*=\s*"[^"]*")*)\s*>([^<]*)</text>"#).unwrap()
        });
        let mut out = String::with_capacity(markup.len());
        let mut last = 0;
        for cap in text_re.captures_iter(markup) {
            let m = cap.get(0).unwrap();
            out.push_str(&markup[last..m.start()]);
            out.push_str(&convert_text(&cap[1], &cap[2], glyphs)?);
            last = m.end();
        }
        out.push_str(&markup[last..]);
        out
    } else {
        markup.to_string()
    };

    let unsupported = UNSUPPORTED.get_or_init(|| {
        [
            ("<text>", Regex::new(r"(?i)<text\b").unwrap()),
            ("<tspan>", Regex::new(r"(?i)<tspan\b").unwrap()),
            ("<textPath>", Regex::new(r"(?i)<textPath\b").unwrap()),
            ("<image>", Regex::new(r"(?i)<image\b").unwrap()),
            ("<foreignObject>", Regex::new(r"(?i)<foreignObject\b").unwrap()),
            ("<use>", Regex::new(r"(?i)<use\b").unwrap()),
            ("<script>", Regex::new(r"(?i)<script\b").unwrap()),
            ("<style>", Regex::new(r"(?i)<style\b").unwrap()),
            (
                "animation element",
                Regex::new(r"(?i)<(?:animate|animateMotion|animateTransform|set|discard)\b").unwrap(),
            ),
        ]
    });
    for (label, re) in unsupported {
        if re.is_match(&output) {
            return Err(format!("unsupported SVG after text normalization: {label}"));
        }
    }
    if output.contains("href") || output.contains("HREF") {
        let href_re = HREF_RE.get_or_init(|| {
            Regex::new(r#"(?i)\b(?:xlink:)?href\s*=\s*"([^"]*)""#).unwrap()
        });
        for cap in href_re.captures_iter(&output) {
            if !cap[1].starts_with('#') {
                return Err("unsupported SVG after text normalization: external href".to_string());
            }
        }
    }
    Ok(output)
}
