//! Pure-Rust CSS keyframe & simple class-rule pose resolver (replaces `postcss` + `css-pose.mjs`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

const PROPERTIES: &[&str] = &["opacity", "r", "transform"];

type PoseMap = BTreeMap<String, String>;

#[derive(Clone, Debug)]
struct CssRule {
    class_name: String,
    decls: Vec<(String, String)>,
}

pub struct CssPoseResolver {
    frames: BTreeMap<String, Vec<PoseMap>>,
    rules: Vec<CssRule>,
}

fn numeric_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"-?(?:\d+(?:\.\d+)?|\.\d+)").unwrap())
}

fn scalar_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^-?(?:\d+(?:\.\d+)?|\.\d+)$").unwrap())
}

fn transform_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:\s*(?:translate|scale)\(\s*[-.\d]+(?:[ ,]+[-.\d]+)?\s*\)\s*)+$").unwrap()
    })
}

fn hidden(prop: &str, value: Option<&str>) -> bool {
    let Some(v) = value else {
        return false;
    };
    if prop == "transform" {
        static SCALE0: OnceLock<Regex> = OnceLock::new();
        let re = SCALE0.get_or_init(|| Regex::new(r"\bscale\(\s*0(?:[\s,)])").unwrap());
        re.is_match(v)
    } else {
        v.trim().parse::<f64>().is_ok_and(|n| n == 0.0)
    }
}

fn strip_vendor_prefix(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for p in ["-webkit-", "-moz-", "-ms-", "-o-"] {
        if let Some(rest) = lower.strip_prefix(p) {
            return rest.to_string();
        }
    }
    lower
}

fn strip_css_comments(css: &str) -> Result<String, ()> {
    let mut out = String::with_capacity(css.len());
    let bytes = css.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                i += 1;
                out.push(bytes[i] as char);
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let Some(end) = css[i + 2..].find("*/") else {
                return Err(());
            };
            i += 2 + end + 2;
            continue;
        }
        let ch = css[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    Ok(out)
}

fn split_top_level(input: &str, delim: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    let mut iter = input.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        if let Some(q) = quote {
            if ch == '\\' {
                iter.next();
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if c == delim && depth == 0 => {
                parts.push(input[start..idx].to_string());
                start = idx + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(input[start..].to_string());
    parts
}

fn split_space_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    let mut iter = input.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        if let Some(q) = quote {
            if ch == '\\' {
                iter.next();
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                if start.is_none() {
                    start = Some(idx);
                }
                quote = Some(ch);
            }
            '(' => {
                if start.is_none() {
                    start = Some(idx);
                }
                depth += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
            }
            c if c.is_whitespace() && depth == 0 => {
                if let Some(s) = start.take() {
                    out.push(input[s..idx].to_string());
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(idx);
                }
            }
        }
    }
    if let Some(s) = start {
        out.push(input[s..].to_string());
    }
    out
}

fn parse_declarations(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw in split_top_level(body, ';') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(colon) = trimmed.find(':') {
            let prop = trimmed[..colon].trim().to_string();
            let val = trimmed[colon + 1..].trim().to_string();
            if !prop.is_empty() {
                out.push((prop, val));
            }
        }
    }
    out
}

fn find_matching_brace(s: &str, open_idx: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut iter = s[open_idx..].char_indices().peekable();
    while let Some((rel, ch)) = iter.next() {
        if let Some(q) = quote {
            if ch == '\\' {
                iter.next();
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open_idx + rel);
                }
            }
            _ => {}
        }
    }
    None
}

fn strip_px_after_digit(value: &str) -> String {
    static PX_RE: OnceLock<Regex> = OnceLock::new();
    let re = PX_RE.get_or_init(|| Regex::new(r"(\d)px\b").unwrap());
    re.replace_all(value, "$1").into_owned()
}

fn read_keyframes_body(body: &str) -> Vec<PoseMap> {
    let mut frames: Vec<(f64, PoseMap)> = Vec::new();
    let pct_re = Regex::new(r"^\d+(?:\.\d+)?%$").unwrap();
    let mut cursor = 0usize;

    while cursor < body.len() {
        let rest = &body[cursor..];
        let trimmed_offset = rest.len() - rest.trim_start().len();
        cursor += trimmed_offset;
        if cursor >= body.len() {
            break;
        }
        let Some(rel_open) = body[cursor..].find('{') else {
            return Vec::new();
        };
        let open_idx = cursor + rel_open;
        let selector_str = body[cursor..open_idx].trim();
        if selector_str.starts_with('@') {
            return Vec::new();
        }
        let Some(close_idx) = find_matching_brace(body, open_idx) else {
            return Vec::new();
        };
        let decl_body = &body[open_idx + 1..close_idx];
        cursor = close_idx + 1;

        let mut pose = PoseMap::new();
        for (prop, val) in parse_declarations(decl_body) {
            if !PROPERTIES.contains(&prop.as_str()) {
                continue;
            }
            let cleaned = strip_px_after_digit(&val);
            let ok = if prop == "transform" {
                transform_re().is_match(&cleaned)
            } else {
                scalar_re().is_match(&cleaned)
            };
            if !ok {
                return Vec::new();
            }
            pose.insert(prop, cleaned);
        }

        for sel in selector_str.split(',').map(str::trim) {
            let time = if sel == "from" {
                0.0
            } else if sel == "to" {
                100.0
            } else if pct_re.is_match(sel) {
                sel[..sel.len() - 1].parse::<f64>().unwrap_or(f64::NAN)
            } else {
                return Vec::new();
            };
            if !(0.0..=100.0).contains(&time) {
                return Vec::new();
            }
            if let Some((_, existing)) = frames.iter_mut().find(|(t, _)| (*t - time).abs() < 1e-12) {
                for (k, v) in &pose {
                    existing.insert(k.clone(), v.clone());
                }
            } else {
                frames.push((time, pose.clone()));
            }
        }
    }

    frames.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    frames.into_iter().map(|(_, p)| p).collect()
}

fn format_js_number(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn midpoint(a: &PoseMap, b: &PoseMap) -> Option<PoseMap> {
    if a.len() != b.len() {
        return None;
    }
    let mut result = PoseMap::new();
    let num_re = numeric_re();
    for (prop, val_a) in a {
        let val_b = b.get(prop)?;
        if num_re.replace_all(val_a, "#") != num_re.replace_all(val_b, "#") {
            return None;
        }
        let nums_b: Vec<f64> = num_re
            .find_iter(val_b)
            .filter_map(|m| m.as_str().parse::<f64>().ok())
            .collect();
        let mut idx = 0usize;
        let mut interp = String::with_capacity(val_a.len());
        let mut last = 0usize;
        for m in num_re.find_iter(val_a) {
            interp.push_str(&val_a[last..m.start()]);
            let na: f64 = m.as_str().parse().ok()?;
            let nb = *nums_b.get(idx)?;
            idx += 1;
            interp.push_str(&format_js_number((na + nb) / 2.0));
            last = m.end();
        }
        interp.push_str(&val_a[last..]);
        result.insert(prop.clone(), interp);
    }
    Some(result)
}

fn overrides_pose(style: Option<&str>) -> bool {
    let Some(style) = style else {
        return false;
    };
    for raw in split_top_level(style, ';') {
        if let Some(colon) = raw.find(':') {
            let prop = strip_vendor_prefix(raw[..colon].trim());
            if PROPERTIES.contains(&prop.as_str())
                || prop == "animation"
                || prop == "animation-name"
            {
                return true;
            }
        }
    }
    false
}

fn decode_style(text: &str) -> &str {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("<![CDATA[")
        && let Some(inner) = rest.strip_suffix("]]>")
    {
        return inner;
    }
    text
}

pub fn css_pose_for(svg: &str) -> Option<CssPoseResolver> {
    static KF_CHECK: OnceLock<Regex> = OnceLock::new();
    static CLASS_CHECK: OnceLock<Regex> = OnceLock::new();
    static STYLE_RE: OnceLock<Regex> = OnceLock::new();
    static MEDIA_RE: OnceLock<Regex> = OnceLock::new();
    static SIMPLE_CLASS_RE: OnceLock<Regex> = OnceLock::new();
    static KF_AT_RE: OnceLock<Regex> = OnceLock::new();

    let kf_check =
        KF_CHECK.get_or_init(|| Regex::new(r"(?i)@(?:-(?:webkit|moz|ms|o)-)?keyframes\b").unwrap());
    let class_check = CLASS_CHECK.get_or_init(|| Regex::new(r"(?i)\bclass\s*=").unwrap());
    if !kf_check.is_match(svg) || !class_check.is_match(svg) {
        return None;
    }

    let style_re = STYLE_RE.get_or_init(|| {
        Regex::new(r"(?is)<!--.*?-->|<!\[CDATA\[.*?\]\]>|<style\b([^>]*)>(.*?)</style>").unwrap()
    });
    let media_re = MEDIA_RE.get_or_init(|| Regex::new(r"\bmedia\s*=").unwrap());
    let simple_class_re = SIMPLE_CLASS_RE.get_or_init(|| Regex::new(r"^\.[\w-]+$").unwrap());
    let kf_at_re =
        KF_AT_RE.get_or_init(|| Regex::new(r"(?i)^@(?:-(?:webkit|moz|ms|o)-)?keyframes\s+(.+)$").unwrap());

    let mut frames: BTreeMap<String, Vec<PoseMap>> = BTreeMap::new();
    let mut rules: Vec<CssRule> = Vec::new();
    let mut saw_style = false;

    for cap in style_re.captures_iter(svg) {
        let Some(css_match) = cap.get(2) else {
            continue;
        };
        saw_style = true;
        let attrs = cap.get(1).map_or("", |m| m.as_str());
        if media_re.is_match(attrs) {
            return None;
        }
        let css_clean = strip_css_comments(decode_style(css_match.as_str())).ok()?;

        let mut cursor = 0usize;
        while cursor < css_clean.len() {
            let rest = &css_clean[cursor..];
            let ws_len = rest.len() - rest.trim_start().len();
            cursor += ws_len;
            if cursor >= css_clean.len() {
                break;
            }
            let Some(rel_open) = css_clean[cursor..].find('{') else {
                return None;
            };
            let open_idx = cursor + rel_open;
            let prelude = css_clean[cursor..open_idx].trim();
            let Some(close_idx) = find_matching_brace(&css_clean, open_idx) else {
                return None;
            };
            let block = &css_clean[open_idx + 1..close_idx];
            cursor = close_idx + 1;

            if let Some(kf_cap) = kf_at_re.captures(prelude) {
                let name = kf_cap[1].trim().to_string();
                frames.insert(name, read_keyframes_body(block));
            } else if simple_class_re.is_match(prelude) {
                rules.push(CssRule {
                    class_name: prelude[1..].to_string(),
                    decls: parse_declarations(block),
                });
            } else {
                return None;
            }
        }
    }

    if !saw_style {
        return None;
    }
    Some(CssPoseResolver { frames, rules })
}

impl CssPoseResolver {
    pub fn resolve(&self, attrs: &BTreeMap<String, String>) -> Vec<(String, String)> {
        let Some(class_attr) = attrs.get("class") else {
            return Vec::new();
        };
        if overrides_pose(attrs.get("style").map(String::as_str)) {
            return Vec::new();
        }
        if !PROPERTIES
            .iter()
            .any(|p| hidden(p, attrs.get(*p).map(String::as_str)))
        {
            return Vec::new();
        }
        let classes: Vec<&str> = class_attr.split_whitespace().collect();
        let mut steps: Option<&Vec<PoseMap>> = None;

        for rule in &self.rules {
            if !classes.iter().any(|&c| c == rule.class_name) {
                continue;
            }
            for (raw_prop, val) in &rule.decls {
                let prop = strip_vendor_prefix(raw_prop);
                if PROPERTIES.contains(&prop.as_str()) {
                    return Vec::new();
                }
                if prop == "animation" || prop == "animation-name" {
                    let comma_count = split_top_level(val, ',').len();
                    let names: Vec<String> = split_space_tokens(val)
                        .into_iter()
                        .filter(|n| self.frames.contains_key(n))
                        .collect();
                    if names.len() == 1 && comma_count == 1 {
                        steps = self.frames.get(&names[0]);
                    } else {
                        steps = None;
                    }
                }
            }
        }

        let Some(steps) = steps else {
            return Vec::new();
        };
        if steps.is_empty() {
            return Vec::new();
        }

        let is_visible = |pose: &PoseMap| -> bool {
            !PROPERTIES.iter().any(|&p| {
                let v = pose
                    .get(p)
                    .map(String::as_str)
                    .or_else(|| attrs.get(p).map(String::as_str));
                hidden(p, v)
            })
        };

        let mut chosen: Option<PoseMap> = steps.iter().find(|p| is_visible(p)).cloned();
        if chosen.is_none() {
            for i in 1..steps.len() {
                if let Some(sample) = midpoint(&steps[i - 1], &steps[i])
                    && is_visible(&sample)
                {
                    chosen = Some(sample);
                    break;
                }
            }
        }
        chosen
            .map(|m| m.into_iter().collect())
            .unwrap_or_default()
    }
}
