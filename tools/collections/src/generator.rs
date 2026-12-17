//! Pure generator logic: publisher SVG documents -> static poses, indexed
//! shards, Rust source and license manifests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

use flate2::Compression;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::css_pose::css_pose_for;
use crate::deterministic_gzip::zlib_deflate;
use crate::license_file::resolve_license_file;

/// Bytes per generated index record. Kept in sync with `nsh-icons-core`.
pub const RECORD_LEN: usize = 24;

/// Target ceiling for one data package's checked-in data files.
pub const DEFAULT_MAX_DATA_BYTES: usize = 7 * 1024 * 1024;

const ANIMATION_TAGS: &[&str] = &[
    "animate",
    "animateTransform",
    "animateMotion",
    "animateColor",
    "set",
    "discard",
];

const SHAPE_TAGS: &[&str] = &[
    "path", "circle", "rect", "line", "polyline", "polygon", "ellipse",
];

const RUST_KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where",
    "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
];

#[derive(Clone, Debug)]
pub struct RenderedIcon {
    pub name: String,
    pub raw: String,
    pub static_svg: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CollectionRecord {
    pub name: String,
    pub category_set: usize,
    pub raw: Vec<u8>,
    pub static_pose: Option<Vec<u8>>,
    pub raw_bytes: usize,
    pub static_bytes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExclusionRecord {
    pub name: String,
    pub reason: String,
    pub direct: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySummary {
    pub upstream_icons: usize,
    pub upstream_aliases: usize,
    pub included: usize,
    pub excluded: usize,
}

#[derive(Clone, Debug)]
pub struct CollectionStats {
    pub icons: usize,
    pub animated: usize,
    pub raw_bytes: usize,
    pub compressed_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct CollectionData {
    pub names: Vec<String>,
    pub records: Vec<CollectionRecord>,
    pub category_sets: Vec<Vec<String>>,
    pub warnings: Vec<String>,
    pub exclusions: Vec<ExclusionRecord>,
    pub inventory: InventorySummary,
    pub stats: CollectionStats,
}

#[derive(Clone, Debug)]
pub struct PackedShard {
    pub index: Vec<u8>,
    pub names: Vec<u8>,
    pub payload: Vec<u8>,
    pub category_sets: Vec<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct CollectionMetaInfo {
    pub prefix: String,
    pub name: String,
    pub author: String,
    pub license: String,
    pub license_url: String,
    pub source: String,
    pub license_file: String,
    pub palette: bool,
    pub category: String,
    pub tags: Vec<String>,
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct IncludedPolicyEntry {
    pub raw: Value,
    pub license: String,
    pub license_file: String,
    pub author: String,
    pub source: String,
    pub license_url: String,
    pub obligations: Vec<String>,
    pub excluded_icons: BTreeMap<String, Value>,
    pub gpl_source_required: bool,
    pub source_recipe_sha256: Option<String>,
    pub license_text: Vec<u8>,
    pub license_sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExcludedPolicyEntry {
    pub prefix: String,
    pub reason: String,
    pub license: String,
}

pub struct PolicyValidation {
    pub included: BTreeMap<String, IncludedPolicyEntry>,
    pub excluded: Vec<ExcludedPolicyEntry>,
    pub errors: Vec<String>,
}

pub fn compare_names(left: &str, right: &str) -> std::cmp::Ordering {
    left.as_bytes().cmp(right.as_bytes())
}

pub fn has_animation(markup: &str) -> bool {
    static STYLE_BLOCK: OnceLock<Regex> = OnceLock::new();
    static ANIM_CSS: OnceLock<Regex> = OnceLock::new();
    static ANIM_EL: OnceLock<Regex> = OnceLock::new();
    static STYLE_ATTR: OnceLock<Regex> = OnceLock::new();
    static INLINE_ANIM: OnceLock<Regex> = OnceLock::new();

    let style_block = STYLE_BLOCK.get_or_init(|| {
        Regex::new(r"(?is)<!--.*?-->|<!\[CDATA\[.*?\]\]>|<style\b([^>]*)>(.*?)</style>").unwrap()
    });
    let anim_css = ANIM_CSS.get_or_init(|| {
        Regex::new(
            r"(?i)@(?:-webkit-|-moz-|-ms-|-o-)?keyframes\b|(?:^|[;{])\s*(?:-webkit-|-moz-|-ms-|-o-)?animation(?:-[a-z-]+)?\s*:",
        )
        .unwrap()
    });
    let anim_el = ANIM_EL.get_or_init(|| {
        Regex::new(r"<(?:animate|animateTransform|animateMotion|animateColor|set|discard)\b")
            .unwrap()
    });
    let style_attr = STYLE_ATTR
        .get_or_init(|| Regex::new(r#"(?i)\sstyle\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
    let inline_anim = INLINE_ANIM.get_or_init(|| {
        Regex::new(r"(?i)(?:^|;)\s*(?:-webkit-|-moz-|-ms-|-o-)?animation(?:-[a-z-]+)?\s*:").unwrap()
    });

    let mut animated = false;
    let mut structural = String::with_capacity(markup.len());
    let mut last = 0;
    for cap in style_block.captures_iter(markup) {
        let m = cap.get(0).unwrap();
        structural.push_str(&markup[last..m.start()]);
        if let Some(css) = cap.get(2)
            && anim_css.is_match(css.as_str())
        {
            animated = true;
        }
        last = m.end();
    }
    structural.push_str(&markup[last..]);

    if animated || anim_el.is_match(&structural) {
        return true;
    }
    for cap in style_attr.captures_iter(&structural) {
        let val = cap
            .get(1)
            .or_else(|| cap.get(2))
            .map_or("", |m| m.as_str());
        if inline_anim.is_match(val) {
            return true;
        }
    }
    false
}

pub fn render_icon(collection: &Value, name: &str) -> Result<RenderedIcon, String> {
    let prefix = collection["prefix"].as_str().unwrap_or("collection");
    let mut target = name.to_string();
    if let Some(aliases) = collection.get("aliases").and_then(Value::as_object)
        && aliases.contains_key(&target)
    {
        let mut seen = HashSet::new();
        while let Some(alias) = aliases.get(&target) {
            if !seen.insert(target.clone()) {
                return Err(format!("{prefix}: cyclic alias {name:?}"));
            }
            let obj = alias.as_object().ok_or_else(|| {
                format!("{prefix}: alias {target:?} must name a source icon only")
            })?;
            let parent = obj.get("parent").and_then(Value::as_str);
            if parent.is_none() || obj.keys().any(|k| k != "parent") {
                return Err(format!(
                    "{prefix}: alias {target:?} must name a source icon only"
                ));
            }
            target = parent.unwrap().to_string();
        }
    }

    let raw = collection
        .get("icons")
        .and_then(|i| i.get(&target))
        .and_then(|i| i.get("svg"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            format!("{prefix}: {name:?} needs a complete publisher SVG document")
        })?;
    static SVG_OPEN: OnceLock<Regex> = OnceLock::new();
    let svg_open = SVG_OPEN.get_or_init(|| Regex::new(r"<svg(?:\s|>)").unwrap());
    if !svg_open.is_match(raw) {
        return Err(format!(
            "{prefix}: {name:?} needs a complete publisher SVG document"
        ));
    }

    let static_svg = if has_animation(raw) {
        let posed = static_pose(raw);
        if posed == raw { None } else { Some(posed) }
    } else {
        None
    };

    Ok(RenderedIcon {
        name: name.to_string(),
        raw: raw.to_string(),
        static_svg,
    })
}

enum Token {
    Text(String),
    Tag {
        raw: String,
        name: String,
        attributes: String,
        closing: bool,
        self_closing: bool,
    },
}

fn tokenize(markup: &str) -> Vec<Token> {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| {
        Regex::new(r#"^<(\/?)([A-Za-z][A-Za-z0-9:_.-]*)((?:[^>"']|"[^"]*"|'[^']*')*?)(\/?)>"#)
            .unwrap()
    });

    let mut tokens = Vec::new();
    let mut index = 0usize;
    let bytes = markup.as_bytes();
    while index < markup.len() {
        let Some(rel_open) = markup[index..].find('<') else {
            tokens.push(Token::Text(markup[index..].to_string()));
            break;
        };
        let open = index + rel_open;
        if open > index {
            tokens.push(Token::Text(markup[index..open].to_string()));
        }
        let rest = &markup[open..];
        if rest.starts_with("<!--") {
            let next = match markup[open + 4..].find("-->") {
                Some(rel) => open + 4 + rel + 3,
                None => markup.len(),
            };
            tokens.push(Token::Text(markup[open..next].to_string()));
            index = next;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let next = match markup[open + 9..].find("]]>") {
                Some(rel) => open + 9 + rel + 3,
                None => markup.len(),
            };
            tokens.push(Token::Text(markup[open..next].to_string()));
            index = next;
            continue;
        }
        if rest.starts_with("<?") {
            let next = match markup[open + 2..].find("?>") {
                Some(rel) => open + 2 + rel + 2,
                None => markup.len(),
            };
            tokens.push(Token::Text(markup[open..next].to_string()));
            index = next;
            continue;
        }
        if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case("<!doctype") {
            let mut cursor = open + 2;
            let mut subset = 0usize;
            while cursor < bytes.len() {
                match bytes[cursor] {
                    b'[' => subset += 1,
                    b']' => subset = subset.saturating_sub(1),
                    b'>' if subset == 0 => {
                        cursor += 1;
                        break;
                    }
                    _ => {}
                }
                cursor += 1;
            }
            tokens.push(Token::Text(markup[open..cursor].to_string()));
            index = cursor;
            continue;
        }
        let Some(cap) = tag_re.captures(rest) else {
            tokens.push(Token::Text("<".to_string()));
            index = open + 1;
            continue;
        };
        let full = cap.get(0).unwrap();
        let raw = full.as_str().to_string();
        let closing = &cap[1] == "/";
        let name = cap[2].to_string();
        let attributes = cap[3].to_string();
        let self_closing = &cap[4] == "/";
        index = open + full.end();
        let raw_text_tag = !closing && !self_closing && (name == "style" || name == "script");
        let close_tag_name = if raw_text_tag { Some(name.clone()) } else { None };
        tokens.push(Token::Tag {
            raw,
            name,
            attributes,
            closing,
            self_closing,
        });
        if let Some(tag_name) = close_tag_name {
            let close_re = Regex::new(&format!(r"(?i)</{tag_name}\s*>")).unwrap();
            if let Some(m) = close_re.find(&markup[index..]) {
                if m.start() > 0 {
                    tokens.push(Token::Text(markup[index..index + m.start()].to_string()));
                }
                index += m.start();
            } else {
                if index < markup.len() {
                    tokens.push(Token::Text(markup[index..].to_string()));
                }
                index = markup.len();
            }
        }
    }
    tokens
}

enum RenderedItem {
    Text(String),
    Closing {
        raw: String,
    },
    Element {
        name: String,
        raw: String,
        animated_subtree: bool,
        rest_hidden: bool,
        d_animated: bool,
        dash_reveal_frozen: bool,
        dash_inherited: bool,
        closer_idx: Option<usize>,
    },
}

pub fn static_pose(body: &str) -> String {
    let class_pose = css_pose_for(body);
    let cleaned_styles = clean_style_elements(body);
    let tokens = tokenize(&cleaned_styles);

    let mut rendered: Vec<RenderedItem> = Vec::with_capacity(tokens.len());
    let mut stack: Vec<usize> = Vec::new();
    let mut skipping: Option<(String, usize)> = None;

    for token in tokens {
        match token {
            Token::Text(val) => {
                if skipping.is_none() {
                    rendered.push(RenderedItem::Text(val));
                }
            }
            Token::Tag {
                raw,
                name,
                attributes,
                closing,
                self_closing,
            } => {
                if let Some((ref skip_name, ref mut depth)) = skipping {
                    if !closing && &name == skip_name && !self_closing {
                        *depth += 1;
                    } else if closing && &name == skip_name {
                        *depth -= 1;
                        if *depth == 0 {
                            skipping = None;
                        }
                    }
                    continue;
                }

                if closing {
                    let close_idx = rendered.len();
                    rendered.push(RenderedItem::Closing { raw });
                    for pos in (0..stack.len()).rev() {
                        let item_idx = stack[pos];
                        if let RenderedItem::Element {
                            name: ref el_name,
                            ref mut closer_idx,
                            ..
                        } = rendered[item_idx]
                            && el_name == &name
                        {
                            *closer_idx = Some(close_idx);
                            stack.truncate(pos);
                            break;
                        }
                    }
                    continue;
                }

                if ANIMATION_TAGS.contains(&name.as_str()) {
                    if !self_closing {
                        skipping = Some((name.clone(), 1));
                    }
                    if !stack.is_empty() {
                        for &anc_idx in &stack {
                            if let RenderedItem::Element {
                                ref mut animated_subtree,
                                ..
                            } = rendered[anc_idx]
                            {
                                *animated_subtree = true;
                            }
                        }
                        freeze_animation(&mut rendered, &stack, &name, &attributes);
                    }
                    continue;
                }

                let mut item_raw = clean_inline_style(&raw);
                if let Some(ref resolver) = class_pose
                    && attributes.contains("class")
                {
                    let parsed_attrs = parse_attributes(&attributes);
                    for (k, v) in resolver.resolve(&parsed_attrs) {
                        item_raw = set_attribute(&item_raw, &k, &v);
                    }
                }
                let idx = rendered.len();
                rendered.push(RenderedItem::Element {
                    name,
                    raw: item_raw,
                    animated_subtree: false,
                    rest_hidden: false,
                    d_animated: false,
                    dash_reveal_frozen: false,
                    dash_inherited: false,
                    closer_idx: None,
                });
                if !self_closing {
                    stack.push(idx);
                }
            }
        }
    }

    let has_visible_non_rest_hidden_shape = {
        let mut hidden_closers: Vec<usize> = Vec::new();
        let mut found = false;
        for (idx, item) in rendered.iter().enumerate() {
            match item {
                RenderedItem::Closing { .. } => {
                    hidden_closers.retain(|&c| c != idx);
                }
                RenderedItem::Element {
                    name,
                    rest_hidden,
                    closer_idx,
                    ..
                } => {
                    if *rest_hidden {
                        if let Some(cidx) = closer_idx {
                            hidden_closers.push(*cidx);
                        }
                    } else if hidden_closers.is_empty()
                        && SHAPE_TAGS.contains(&name.to_ascii_lowercase().as_str())
                    {
                        found = true;
                        break;
                    }
                }
                RenderedItem::Text(_) => {}
            }
        }
        found
    };

    let mut closer_rewrites: Vec<(usize, &'static str)> = Vec::new();
    for item in &mut rendered {
        let RenderedItem::Element {
            name,
            raw,
            animated_subtree,
            rest_hidden,
            d_animated: _,
            dash_reveal_frozen,
            dash_inherited,
            closer_idx,
        } = item
        else {
            continue;
        };

        let keep_hidden = *rest_hidden && has_visible_non_rest_hidden_shape;
        let mut out = if *animated_subtree && !keep_hidden {
            neutralize_hidden_attributes(raw)
        } else {
            raw.clone()
        };

        if *dash_reveal_frozen {
            out = remove_attribute(&out, "stroke-dashoffset");
            let attrs = parse_attributes(&out);
            let pl = attrs.get("pathLength").map(String::as_str);
            if let Some(own_dash) = attrs.get("stroke-dasharray")
                && is_dead_draw_dash(own_dash.trim(), pl)
            {
                out = remove_attribute(&out, "stroke-dasharray");
                if pl.is_some() {
                    out = remove_attribute(&out, "pathLength");
                }
            } else if *dash_inherited {
                out = set_attribute(&out, "stroke-dasharray", "none");
            }
        }

        if name.eq_ignore_ascii_case("path")
            && let Some(circle_tag) = canonicalize_circle_path(&out)
        {
            out = circle_tag;
            if let Some(cidx) = *closer_idx {
                closer_rewrites.push((cidx, "</circle>"));
            }
        }
        *raw = out;
    }

    for (cidx, new_raw) in closer_rewrites {
        if let RenderedItem::Closing { ref mut raw } = rendered[cidx] {
            *raw = new_raw.to_string();
        }
    }

    let mut out = String::with_capacity(body.len());
    for item in rendered {
        match item {
            RenderedItem::Text(s) => out.push_str(&s),
            RenderedItem::Closing { raw } => out.push_str(&raw),
            RenderedItem::Element { raw, .. } => out.push_str(&raw),
        }
    }
    out
}

fn neutralize_hidden_attributes(tag: &str) -> String {
    static OPACITY_0_DQ: OnceLock<Regex> = OnceLock::new();
    static OPACITY_0_SQ: OnceLock<Regex> = OnceLock::new();
    static DISPLAY_DQ: OnceLock<Regex> = OnceLock::new();
    static DISPLAY_SQ: OnceLock<Regex> = OnceLock::new();
    static VIS_DQ: OnceLock<Regex> = OnceLock::new();
    static VIS_SQ: OnceLock<Regex> = OnceLock::new();
    static TF_DQ: OnceLock<Regex> = OnceLock::new();
    static TF_SQ: OnceLock<Regex> = OnceLock::new();
    static SCALE0: OnceLock<Regex> = OnceLock::new();

    let s = OPACITY_0_DQ
        .get_or_init(|| {
            Regex::new(r#"(?i)(\s(?:opacity|fill-opacity|stroke-opacity|stop-opacity)\s*=\s*)"0(?:\.0*)?""#).unwrap()
        })
        .replace_all(tag, "${1}\"1\"");
    let s = OPACITY_0_SQ
        .get_or_init(|| {
            Regex::new(r"(?i)(\s(?:opacity|fill-opacity|stroke-opacity|stop-opacity)\s*=\s*)'0(?:\.0*)?'").unwrap()
        })
        .replace_all(&s, "${1}\"1\"");
    let s = DISPLAY_DQ
        .get_or_init(|| Regex::new(r#"(?i)(\sdisplay\s*=\s*)"none""#).unwrap())
        .replace_all(&s, "${1}\"inline\"");
    let s = DISPLAY_SQ
        .get_or_init(|| Regex::new(r"(?i)(\sdisplay\s*=\s*)'none'").unwrap())
        .replace_all(&s, "${1}\"inline\"");
    let s = VIS_DQ
        .get_or_init(|| Regex::new(r#"(?i)(\svisibility\s*=\s*)"(?:hidden|collapse)""#).unwrap())
        .replace_all(&s, "${1}\"visible\"");
    let s = VIS_SQ
        .get_or_init(|| Regex::new(r"(?i)(\svisibility\s*=\s*)'(?:hidden|collapse)'").unwrap())
        .replace_all(&s, "${1}\"visible\"");

    let scale0 = SCALE0
        .get_or_init(|| Regex::new(r"(?i)scale\s*\(\s*0(?:\s*[ ,]\s*0)?\s*\)").unwrap());
    let s = TF_DQ
        .get_or_init(|| Regex::new(r#"(?i)(\stransform\s*=\s*)"([^"]*)""#).unwrap())
        .replace_all(&s, |caps: &regex::Captures| {
            let replaced = scale0.replace_all(&caps[2], "scale(1)");
            format!("{}\"{}\"", &caps[1], replaced)
        });
    let s = TF_SQ
        .get_or_init(|| Regex::new(r"(?i)(\stransform\s*=\s*)'([^']*)'").unwrap())
        .replace_all(&s, |caps: &regex::Captures| {
            let replaced = scale0.replace_all(&caps[2], "scale(1)");
            format!("{}'{}'", &caps[1], replaced)
        });
    s.into_owned()
}

fn has_visible_stroke(rendered: &[RenderedItem], stack: &[usize]) -> bool {
    for &idx in stack.iter().rev() {
        if let RenderedItem::Element { ref raw, .. } = rendered[idx]
            && let Some(st) = parse_attributes(raw).get("stroke")
        {
            let trimmed = st.trim();
            if !trimmed.is_empty() {
                return !trimmed.eq_ignore_ascii_case("none");
            }
        }
    }
    false
}

fn freeze_animation(
    rendered: &mut [RenderedItem],
    stack: &[usize],
    token_name: &str,
    token_attrs: &str,
) {
    let attributes = parse_attributes(token_attrs);
    let transform_animation = token_name == "animateTransform";
    if token_name == "animateMotion" || token_name == "discard" {
        return;
    }
    let anim_type = attributes
        .get("type")
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("rotate");
    let attr_name: String = if transform_animation {
        "transform".to_string()
    } else {
        match attributes.get("attributeName") {
            Some(n) if !n.is_empty() => n.clone(),
            _ => return,
        }
    };

    let parent_idx = *stack.last().unwrap();
    let (parent_raw, parent_d_animated) = match &rendered[parent_idx] {
        RenderedItem::Element {
            raw, d_animated, ..
        } => (raw.clone(), *d_animated),
        _ => return,
    };
    let parent_attrs = parse_attributes(&parent_raw);
    let base = parent_attrs.get(&attr_name).map(String::as_str);

    let candidates = animation_candidates(&attributes, base, transform_animation, anim_type);
    if candidates.is_empty() {
        return;
    }

    let indefinite = attributes
        .get("repeatCount")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("indefinite"));

    if (!indefinite || !parent_d_animated)
        && matches!(
            attr_name.as_str(),
            "opacity" | "fill-opacity" | "stroke-opacity"
        )
        && base.and_then(parse_opacity) == Some(0.0)
        && candidates.len() >= 2
        && parse_opacity(&candidates[0]) == Some(0.0)
        && parse_opacity(candidates.last().unwrap()) == Some(0.0)
    {
        if let RenderedItem::Element {
            ref mut raw,
            ref mut rest_hidden,
            ..
        } = rendered[parent_idx]
        {
            *rest_hidden = true;
            *raw = set_attribute(raw, &attr_name, "0");
        }
        return;
    }

    if !indefinite
        && attr_name == "fill"
        && base.is_some_and(|b| b.trim().eq_ignore_ascii_case("none"))
        && candidates.len() >= 2
        && candidates[0].eq_ignore_ascii_case("none")
        && has_visible_stroke(rendered, stack)
    {
        if let RenderedItem::Element { ref mut raw, .. } = rendered[parent_idx] {
            *raw = set_attribute(raw, &attr_name, "none");
        }
        return;
    }

    let freeze = !indefinite
        && attributes
            .get("fill")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("freeze"));
    let in_mask = stack.iter().any(|&idx| {
        matches!(&rendered[idx], RenderedItem::Element { name, .. } if name.eq_ignore_ascii_case("mask"))
    });

    let mut dash_array: Option<String> = None;
    let mut dash_owner_pos: Option<usize> = None;
    for pos in (0..stack.len()).rev() {
        if let RenderedItem::Element { ref raw, .. } = rendered[stack[pos]]
            && let Some(da) = parse_attributes(raw).get("stroke-dasharray")
        {
            let trimmed = da.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
                dash_array = Some(trimmed.to_string());
                dash_owner_pos = Some(pos);
                break;
            }
        }
    }

    let chosen = if attr_name == "transform" {
        choose_transform(
            &candidates,
            if transform_animation {
                Some(anim_type)
            } else {
                None
            },
            attributes.get("additive").map(String::as_str),
            indefinite,
        )
    } else {
        Some(choose_visible_value(
            &attr_name,
            &candidates,
            base,
            in_mask,
            dash_array.as_deref(),
            freeze,
        ))
    };

    let Some(mut value) = chosen else {
        return;
    };

    if transform_animation
        && attributes.get("additive").map(String::as_str) == Some("sum")
        && let Some(current) = parent_attrs.get("transform")
        && !current.is_empty()
        && current != "none"
    {
        value = format!("{current} {value}");
    }

    if let RenderedItem::Element {
        ref mut raw,
        ref mut rest_hidden,
        ref mut d_animated,
        ref mut dash_reveal_frozen,
        ref mut dash_inherited,
        ..
    } = rendered[parent_idx]
    {
        *raw = set_attribute(raw, &attr_name, &value);
        if attr_name == "d" {
            *d_animated = true;
            if indefinite {
                *rest_hidden = false;
            }
        }
        let updated_attrs = parse_attributes(raw);
        let pl = updated_attrs.get("pathLength").map(String::as_str);
        if attr_name == "stroke-dashoffset"
            && freeze
            && let Some(ref da) = dash_array
            && value.trim().parse::<f64>().ok() == Some(0.0)
            && is_draw_on_reveal_dash(da, Some(candidates[0].as_str()), pl)
        {
            *dash_reveal_frozen = true;
            if let Some(pos) = dash_owner_pos
                && pos < stack.len() - 1
            {
                *dash_inherited = true;
            }
        } else if attr_name == "stroke-dasharray" && freeze {
            let trimmed = value.trim();
            let offset_zero = updated_attrs
                .get("stroke-dashoffset")
                .is_none_or(|v| parse_number(v) == Some(0.0));
            if trimmed.eq_ignore_ascii_case("none")
                || (pl.is_some() && is_full_path_length_dash(trimmed, pl) && offset_zero)
            {
                *dash_reveal_frozen = true;
            }
        }
    }
}

fn transform_identity(kind: &str) -> &'static str {
    match kind.to_ascii_lowercase().as_str() {
        "rotate" | "skewx" | "skewy" => "0",
        "scale" => "1",
        "translate" => "0 0",
        "matrix" => "1 0 0 1 0 0",
        _ => "1",
    }
}

fn transform_base(value: Option<&str>, kind: &str) -> String {
    let identity = transform_identity(kind);
    let Some(v) = value else {
        return identity.to_string();
    };
    let trimmed = v.trim();
    if trimmed.is_empty() || trimmed == "none" {
        return identity.to_string();
    }
    let escaped = regex::escape(&kind.to_ascii_lowercase());
    let re = Regex::new(&format!(r"(?i)(?:^|[\s,]){escaped}\s*\(([^)]*)\)")).unwrap();
    match re.captures(v) {
        Some(c) => c[1].trim().to_string(),
        None => identity.to_string(),
    }
}

fn add_relative(base: &str, by: &str) -> Option<String> {
    static NUM_UNIT: OnceLock<Regex> = OnceLock::new();
    let re = NUM_UNIT.get_or_init(|| {
        Regex::new(r"(?i)([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)([a-z%]*)").unwrap()
    });
    let by_nums: Vec<(f64, String)> = re
        .captures_iter(by)
        .filter_map(|c| {
            let n = c[1].parse::<f64>().ok()?;
            Some((n, c[2].to_string()))
        })
        .collect();
    if by_nums.is_empty() {
        return None;
    }
    let mut idx = 0usize;
    let mut replaced = false;
    let out = re.replace_all(base, |caps: &regex::Captures| {
        let base_num: f64 = caps[1].parse().unwrap_or(0.0);
        let base_unit = &caps[2];
        let (delta, by_unit) = by_nums
            .get(idx)
            .map(|(n, u)| (*n, u.as_str()))
            .unwrap_or((0.0, ""));
        idx += 1;
        replaced = true;
        let unit = if !base_unit.is_empty() {
            base_unit
        } else {
            by_unit
        };
        format!("{}{unit}", format_number(base_num + delta))
    });
    if replaced {
        Some(out.into_owned())
    } else {
        None
    }
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let rounded: f64 = format!("{value:.6}").parse().unwrap_or(value);
    if rounded == 0.0 {
        "0".to_string()
    } else {
        format!("{rounded}")
    }
}

fn animation_candidates(
    attributes: &BTreeMap<String, String>,
    base: Option<&str>,
    transform: bool,
    anim_type: &str,
) -> Vec<String> {
    let mut values = Vec::new();
    if let Some(vals) = attributes.get("values") {
        for part in vals.split(';') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                values.push(trimmed.to_string());
            }
        }
        if !values.is_empty() {
            return values;
        }
    }

    let from = attributes.get("from").map(|s| s.trim()).unwrap_or("");
    let to = attributes.get("to").map(|s| s.trim()).unwrap_or("");
    let by = attributes.get("by").map(|s| s.trim()).unwrap_or("");

    if !from.is_empty() {
        values.push(from.to_string());
    }
    if !to.is_empty() {
        values.push(to.to_string());
    }
    if by.is_empty() {
        return values;
    }

    let origin = if !from.is_empty() {
        from.to_string()
    } else if transform {
        transform_base(base, anim_type)
    } else {
        base.map(|b| b.trim().to_string()).unwrap_or_default()
    };

    let relative = if !origin.is_empty() {
        add_relative(&origin, by)
    } else {
        None
    };

    if !from.is_empty() {
        if let Some(rel) = relative {
            values.push(rel);
        }
    } else if !origin.is_empty() {
        values.push(origin);
        if let Some(rel) = relative {
            values.push(rel);
        }
    } else {
        values.push(by.to_string());
    }
    values
}

fn choose_visible_value(
    name: &str,
    candidates: &[String],
    base: Option<&str>,
    in_mask: bool,
    dash_array: Option<&str>,
    freeze: bool,
) -> String {
    let last = candidates.last().unwrap().clone();
    match name {
        "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity" => {
            let first = parse_opacity(&candidates[0]);
            let peak = choose_largest(
                candidates,
                |v| parse_opacity(v).unwrap_or(f64::NEG_INFINITY),
                "1",
            );
            let peak_num = parse_opacity(&peak);
            if first.is_some_and(|v| v >= 0.5) {
                return candidates[0].clone();
            }
            if first.is_some_and(|v| v > 0.0) && peak_num.is_none_or(|p| p < 0.5) {
                return candidates[0].clone();
            }
            peak
        }
        "stroke-dashoffset" => choose_dash_offset(candidates, in_mask, dash_array, freeze),
        "stroke-dasharray" => {
            if last.eq_ignore_ascii_case("none") {
                return last;
            }
            candidates
                .iter()
                .find(|v| numbers_in(v).first().is_none_or(|&n| n > 0.0))
                .cloned()
                .unwrap_or(last)
        }
        "r" | "rx" | "ry" | "width" | "height" | "stroke-width" => {
            let base_num = base.and_then(parse_number);
            let first = parse_number(&candidates[0]);
            let last_num = parse_number(&last);
            if base_num.is_some_and(|b| b <= 0.0) && last_num.is_some_and(|l| l > 0.0) {
                return last;
            }
            if first.is_some_and(|f| f > 0.0) {
                return candidates[0].clone();
            }
            if last_num.is_some_and(|l| l > 0.0) {
                return last;
            }
            choose_largest(
                candidates,
                |v| parse_number(v).unwrap_or(f64::NEG_INFINITY),
                &last,
            )
        }
        "fill" | "stroke" => candidates
            .iter()
            .find(|v| !v.eq_ignore_ascii_case("none"))
            .cloned()
            .unwrap_or(last),
        "display" => candidates
            .iter()
            .find(|v| !v.eq_ignore_ascii_case("none"))
            .cloned()
            .unwrap_or_else(|| "inline".to_string()),
        "visibility" => candidates
            .iter()
            .find(|v| {
                !v.eq_ignore_ascii_case("hidden") && !v.eq_ignore_ascii_case("collapse")
            })
            .cloned()
            .unwrap_or_else(|| "visible".to_string()),
        _ => last,
    }
}

fn choose_largest<F: Fn(&str) -> f64>(candidates: &[String], score: F, fallback: &str) -> String {
    let mut best: Option<(&str, f64)> = None;
    for c in candidates {
        let val = score(c);
        if best.is_none_or(|(_, s)| val >= s) {
            best = Some((c.as_str(), val));
        }
    }
    match best {
        Some((cand, s)) if s.is_finite() && s > 0.0 => cand.to_string(),
        _ => fallback.to_string(),
    }
}

fn choose_dash_offset(
    candidates: &[String],
    in_mask: bool,
    dash_array: Option<&str>,
    freeze: bool,
) -> String {
    let numeric: Vec<&String> = candidates
        .iter()
        .filter(|c| parse_number(c).is_some())
        .collect();
    if numeric.is_empty() {
        return candidates.last().unwrap().clone();
    }
    if in_mask {
        if freeze {
            return (*numeric.last().unwrap()).clone();
        }
        if numeric.iter().any(|c| parse_number(c) == Some(0.0)) {
            return "0".to_string();
        }
        return numeric
            .into_iter()
            .min_by(|a, b| {
                parse_number(a)
                    .unwrap()
                    .abs()
                    .partial_cmp(&parse_number(b).unwrap().abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap()
            .clone();
    }
    if numeric.iter().any(|c| parse_number(c) == Some(0.0)) {
        return "0".to_string();
    }
    let dash_nums = dash_array.map(numbers_in).unwrap_or_default();
    if (dash_nums.len() == 1 && dash_nums[0] > 0.0)
        || (dash_nums.len() == 2 && dash_nums[0] > 0.0 && dash_nums[1] > 0.0)
    {
        let dash_len = dash_nums[0];
        let period = if dash_nums.len() == 2 {
            dash_nums[0] + dash_nums[1]
        } else {
            dash_len * 2.0
        };
        let mod_phase = |v: f64| ((v % period) + period) % period;
        if let Some(vis) = numeric.iter().find(|c| {
            let phase = mod_phase(parse_number(c).unwrap());
            phase < 1e-4 || (phase - period).abs() < 1e-4
        }) {
            return (*vis).clone();
        }
        if freeze {
            let last = *numeric.last().unwrap();
            let phase = mod_phase(parse_number(last).unwrap());
            if (phase - dash_len).abs() > 1e-4 {
                return last.clone();
            }
        }
        return "0".to_string();
    }
    if freeze {
        return (*numeric.last().unwrap()).clone();
    }
    "0".to_string()
}

struct TransformMetrics {
    value: String,
    scale: f64,
    min_scale: f64,
    max_scale: f64,
    translation: f64,
    rotation: f64,
}

fn analyze_transform(value: &str) -> TransformMetrics {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"([A-Za-z]+)\s*\(([^)]*)\)").unwrap());
    let mut min_scale = 1.0f64;
    let mut max_scale = 1.0f64;
    let mut translation = 0.0f64;
    let mut rotation = 0.0f64;

    for cap in re.captures_iter(value) {
        let name = cap[1].to_ascii_lowercase();
        let nums = numbers_in(&cap[2]);
        match name.as_str() {
            "scale" => {
                let x = nums.first().copied().unwrap_or(1.0).abs();
                let y = nums.get(1).copied().unwrap_or(x).abs();
                min_scale *= x.min(y);
                max_scale *= x.max(y);
            }
            "matrix" => {
                let sx = nums.first().copied().unwrap_or(1.0).abs();
                let sy = nums.get(3).copied().unwrap_or(1.0).abs();
                min_scale *= sx.min(sy);
                max_scale *= sx.max(sy);
                translation += nums.get(4).copied().unwrap_or(0.0).abs()
                    + nums.get(5).copied().unwrap_or(0.0).abs();
            }
            "translate" => {
                translation += nums.first().copied().unwrap_or(0.0).abs()
                    + nums.get(1).copied().unwrap_or(0.0).abs();
            }
            "rotate" => {
                let deg = (nums.first().copied().unwrap_or(0.0) % 360.0).abs();
                rotation += deg.min(360.0 - deg);
            }
            _ => {}
        }
    }

    TransformMetrics {
        value: value.to_string(),
        scale: max_scale,
        min_scale,
        max_scale,
        translation,
        rotation,
    }
}

fn choose_transform(
    candidates: &[String],
    anim_type: Option<&str>,
    additive: Option<&str>,
    indefinite: bool,
) -> Option<String> {
    let evaluated: Vec<TransformMetrics> = candidates
        .iter()
        .map(|c| {
            let val = match anim_type {
                Some(t) => format!("{t}({c})"),
                None => c.clone(),
            };
            analyze_transform(&val)
        })
        .collect();
    if evaluated.is_empty() {
        return None;
    }

    let is_resting = |e: &TransformMetrics| e.min_scale >= 0.5 && e.max_scale <= 1.01;
    let is_neutral = |e: &TransformMetrics| {
        (e.min_scale - 1.0).abs() < 1e-3
            && (e.max_scale - 1.0).abs() < 1e-3
            && e.translation < 1e-3
            && e.rotation < 0.5
    };

    let first = &evaluated[0];
    let last = evaluated.last().unwrap();

    if additive == Some("sum") && indefinite && !evaluated.iter().any(is_neutral) {
        return None;
    }

    if is_resting(first) {
        if is_neutral(first) {
            return Some(first.value.clone());
        }
        if let Some(neutral) = evaluated.iter().find(|e| is_neutral(e)) {
            return Some(neutral.value.clone());
        }
        if first.translation <= 1e-3 {
            return Some(first.value.clone());
        }
    }

    if is_resting(last) {
        return Some(last.value.clone());
    }

    let mut best: Option<(&str, f64)> = None;
    for entry in &evaluated {
        if entry.min_scale <= 1e-4 {
            continue;
        }
        let overshoot = (entry.max_scale - 1.0).max(0.0) * 4.0;
        let dist = (entry.min_scale - 1.0).abs()
            + (entry.max_scale - 1.0).abs()
            + overshoot
            + entry.translation / 24.0
            + entry.rotation / 180.0;
        if best.is_none_or(|(_, d)| dist < d) {
            best = Some((entry.value.as_str(), dist));
        }
    }
    if let Some((v, _)) = best {
        return Some(v.to_string());
    }

    static SCALE0: OnceLock<Regex> = OnceLock::new();
    let replaced = SCALE0
        .get_or_init(|| Regex::new(r"(?i)\bscale\s*\(\s*0(?:\s*[ ,]\s*0)?\s*\)").unwrap())
        .replace_all(&last.value, "scale(1)");
    if analyze_transform(&replaced).scale > 0.0 {
        Some(replaced.into_owned())
    } else {
        Some("scale(1)".to_string())
    }
}

fn numbers_in(source: &str) -> Vec<f64> {
    source
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(parse_number)
        .collect()
}

fn parse_number(value: &str) -> Option<f64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(%?)$").unwrap()
    });
    let cap = re.captures(value.trim())?;
    cap[1].parse::<f64>().ok()
}

fn parse_opacity(value: &str) -> Option<f64> {
    let parsed = parse_number(value)?;
    if value.trim().ends_with('%') {
        Some(parsed / 100.0)
    } else {
        Some(parsed)
    }
}

pub fn parse_attributes(source: &str) -> BTreeMap<String, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"([A-Za-z_:][A-Za-z0-9:_.-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>/]+))"#)
            .unwrap()
    });
    let mut attrs = BTreeMap::new();
    for cap in re.captures_iter(source) {
        let val = cap
            .get(2)
            .or_else(|| cap.get(3))
            .or_else(|| cap.get(4))
            .map_or("", |m| m.as_str());
        attrs.insert(cap[1].to_string(), val.to_string());
    }
    attrs
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

fn set_attribute(tag: &str, name: &str, value: &str) -> String {
    let escaped_name = regex::escape(name);
    let re = Regex::new(&format!(
        r#"(?i)(\s{escaped_name}\s*=\s*)(?:"[^"]*"|'[^']*'|[^\s>]+)"#
    ))
    .unwrap();
    let encoded = format!("\"{}\"", escape_attribute(value));
    if re.is_match(tag) {
        return re
            .replace(tag, |caps: &regex::Captures| {
                format!("{}{encoded}", &caps[1])
            })
            .into_owned();
    }
    let self_closing_re = Regex::new(r"/\s*>$").unwrap();
    let (closing, idx) = if let Some(m) = self_closing_re.find(tag) {
        ("/>", m.start())
    } else {
        (">", tag.rfind('>').unwrap_or(tag.len()))
    };
    let head = tag[..idx].trim_end();
    format!("{head} {name}={encoded}{closing}")
}

fn remove_attribute(tag: &str, name: &str) -> String {
    let escaped_name = regex::escape(name);
    let re = Regex::new(&format!(
        r#"(?i)\s+{escaped_name}\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#
    ))
    .unwrap();
    re.replace_all(tag, "").into_owned()
}

fn is_single_number_dash(dash_array: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d+(?:\.\d+)?$").unwrap())
        .is_match(dash_array)
}

fn is_full_path_length_dash(dash_array: &str, path_length_attr: Option<&str>) -> bool {
    let Some(pl) = path_length_attr.and_then(parse_number) else {
        return false;
    };
    if pl <= 0.0 {
        return false;
    }
    let nums = numbers_in(dash_array);
    nums.len() == 2 && nums[0] >= pl - 1e-4 && nums[1] >= 0.0
}

fn is_draw_on_reveal_dash(
    dash_array: &str,
    first_offset: Option<&str>,
    path_length_attr: Option<&str>,
) -> bool {
    if is_single_number_dash(dash_array) {
        return true;
    }
    if is_full_path_length_dash(dash_array, path_length_attr) {
        return true;
    }
    let nums = numbers_in(dash_array);
    let start_off = first_offset.and_then(parse_number).map(f64::abs);
    if nums.len() == 2
        && let Some(off) = start_off
        && off.is_finite()
        && nums[0] > 0.0
    {
        let (dash_len, gap_len) = (nums[0], nums[1]);
        if gap_len >= dash_len * 2.0 && off >= dash_len * 0.9 && off <= dash_len * 1.15 {
            return true;
        }
    }
    false
}

fn is_dead_draw_dash(dash_array: &str, path_length_attr: Option<&str>) -> bool {
    if dash_array.eq_ignore_ascii_case("none") {
        return true;
    }
    if is_single_number_dash(dash_array) {
        return true;
    }
    if is_full_path_length_dash(dash_array, path_length_attr) {
        return true;
    }
    let nums = numbers_in(dash_array);
    nums.len() == 2 && nums[0] > 0.0 && nums[1] >= nums[0] * 2.0
}

fn format_svg_num(value: f64) -> String {
    let half = (value * 2.0).round() / 2.0;
    let snapped = if (value - half).abs() <= 0.01 {
        half
    } else {
        value
    };
    let rounded = (snapped * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        "0".to_string()
    } else if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

fn parse_four_cubic_circle(d: &str) -> Option<(f64, f64, f64)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        let n = r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?";
        let seg = format!(
            r"([cC])\s*({n})[\s,]+({n})[\s,]+({n})[\s,]+({n})[\s,]+({n})[\s,]+({n})\s*"
        );
        Regex::new(&format!(r"^M\s*({n})[\s,]+({n})\s*{seg}{seg}{seg}{seg}[Zz]?$")).unwrap()
    });
    let m = re.captures(d.trim())?;
    let mut cur_x: f64 = m[1].parse().ok()?;
    let mut cur_y: f64 = m[2].parse().ok()?;
    let mut pts = vec![(cur_x, cur_y)];
    let mut ctrls = Vec::with_capacity(4);
    for k in 0..4 {
        let base = 3 + k * 7;
        let rel = &m[base] == "c";
        let ox = if rel { cur_x } else { 0.0 };
        let oy = if rel { cur_y } else { 0.0 };
        let c1 = (
            ox + m[base + 1].parse::<f64>().ok()?,
            oy + m[base + 2].parse::<f64>().ok()?,
        );
        let c2 = (
            ox + m[base + 3].parse::<f64>().ok()?,
            oy + m[base + 4].parse::<f64>().ok()?,
        );
        let p = (
            ox + m[base + 5].parse::<f64>().ok()?,
            oy + m[base + 6].parse::<f64>().ok()?,
        );
        ctrls.push((c1, c2));
        pts.push(p);
        cur_x = p.0;
        cur_y = p.1;
    }
    if (pts[4].0 - pts[0].0).hypot(pts[4].1 - pts[0].1) > 0.03 {
        return None;
    }
    let cx = (pts[0].0 + pts[1].0 + pts[2].0 + pts[3].0) / 4.0;
    let cy = (pts[0].1 + pts[1].1 + pts[2].1 + pts[3].1) / 4.0;
    let vecs: Vec<(f64, f64)> = pts[..4].iter().map(|(x, y)| (x - cx, y - cy)).collect();
    let radii: Vec<f64> = vecs.iter().map(|(vx, vy)| vx.hypot(*vy)).collect();
    let r = (radii[0] + radii[1] + radii[2] + radii[3]) / 4.0;
    if !r.is_finite() || r < 0.25 {
        return None;
    }

    let r_tol = 0.03_f64.max(0.01 * r);
    for k in 0..4 {
        if (radii[k] - r).abs() > r_tol {
            return None;
        }
        let opp = vecs[(k + 2) % 4];
        if (vecs[k].0 + opp.0).hypot(vecs[k].1 + opp.1) > r_tol {
            return None;
        }
        let nxt = vecs[(k + 1) % 4];
        let dot = vecs[k].0 * nxt.0 + vecs[k].1 * nxt.1;
        if dot.abs() > 0.03 * r * r {
            return None;
        }
    }

    let h_tol = 0.04_f64.max(0.015 * r);
    for k in 0..4 {
        let p0 = pts[k];
        let p1 = pts[k + 1];
        let v0 = vecs[k];
        let v1 = vecs[(k + 1) % 4];
        let (c1, c2) = ctrls[k];
        let h1x = c1.0 - p0.0;
        let h1y = c1.1 - p0.1;
        let k1 = (h1x * v1.0 + h1y * v1.1) / (r * r);
        let perp1 = (h1x * v0.0 + h1y * v0.1).abs() / r;
        if !(0.535..=0.575).contains(&k1) || perp1 > h_tol {
            return None;
        }
        let h2x = c2.0 - p1.0;
        let h2y = c2.1 - p1.1;
        let k2 = (h2x * v0.0 + h2y * v0.1) / (r * r);
        let perp2 = (h2x * v1.0 + h2y * v1.1).abs() / r;
        if !(0.535..=0.575).contains(&k2) || perp2 > h_tol {
            return None;
        }
    }
    Some((cx, cy, r))
}

fn parse_two_arc_circle(d: &str) -> Option<(f64, f64, f64)> {
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re =
        NUM_RE.get_or_init(|| Regex::new(r"^[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?").unwrap());
    let src = d.trim();
    let bytes = src.as_bytes();
    if bytes.is_empty()
        || (bytes[0] != b'M' && bytes[0] != b'm')
        || (!src.contains('A') && !src.contains('a'))
    {
        return None;
    }
    let mut i = 0usize;
    let skip_ws = |idx: &mut usize| {
        while *idx < bytes.len()
            && matches!(bytes[*idx], b' ' | b'\t' | b'\n' | b'\r' | b',')
        {
            *idx += 1;
        }
    };
    let read_num = |idx: &mut usize| -> Option<f64> {
        skip_ws(idx);
        let m = num_re.find(&src[*idx..])?;
        *idx += m.end();
        m.as_str().parse::<f64>().ok()
    };
    let read_flag = |idx: &mut usize| -> Option<u8> {
        skip_ws(idx);
        if *idx >= bytes.len() {
            return None;
        }
        match bytes[*idx] {
            b'0' => {
                *idx += 1;
                Some(0)
            }
            b'1' => {
                *idx += 1;
                Some(1)
            }
            _ => None,
        }
    };

    i += 1; // skip M/m
    let x0 = read_num(&mut i)?;
    let y0 = read_num(&mut i)?;
    let mut cur_x = x0;
    let mut cur_y = y0;
    let mut last_arc_cmd: Option<u8> = None;

    struct ArcSeg {
        rx: f64,
        ry: f64,
        sweep: u8,
        nx: f64,
        ny: f64,
    }
    let mut arcs = Vec::with_capacity(2);
    for k in 0..2 {
        skip_ws(&mut i);
        let cmd = if i < bytes.len() && (bytes[i] == b'A' || bytes[i] == b'a') {
            let c = bytes[i];
            i += 1;
            last_arc_cmd = Some(c);
            c
        } else if k == 0 {
            return None;
        } else {
            last_arc_cmd?
        };
        let rx = read_num(&mut i)?;
        let ry = read_num(&mut i)?;
        let _rot = read_num(&mut i)?;
        let _large_arc = read_flag(&mut i)?;
        let sweep = read_flag(&mut i)?;
        let dx = read_num(&mut i)?;
        let dy = read_num(&mut i)?;
        let nx = if cmd == b'a' { cur_x + dx } else { dx };
        let ny = if cmd == b'a' { cur_y + dy } else { dy };
        arcs.push(ArcSeg {
            rx: rx.abs(),
            ry: ry.abs(),
            sweep,
            nx,
            ny,
        });
        cur_x = nx;
        cur_y = ny;
    }
    skip_ws(&mut i);
    if i < bytes.len() && (bytes[i] == b'Z' || bytes[i] == b'z') {
        i += 1;
        skip_ws(&mut i);
    }
    if i != bytes.len() {
        return None;
    }

    let (a1, a2) = (&arcs[0], &arcs[1]);
    let r = (a1.rx + a1.ry + a2.rx + a2.ry) / 4.0;
    if !r.is_finite() || r < 0.25 {
        return None;
    }
    let tol = 0.02_f64.max(0.005 * r);
    if (a1.rx - r).abs() > tol
        || (a1.ry - r).abs() > tol
        || (a2.rx - r).abs() > tol
        || (a2.ry - r).abs() > tol
    {
        return None;
    }
    if a1.sweep != a2.sweep {
        return None;
    }
    let diam = (a1.nx - x0).hypot(a1.ny - y0);
    let close_err = (a2.nx - x0).hypot(a2.ny - y0);
    let geom_tol = 0.03_f64.max(0.01 * r);
    if (diam - 2.0 * r).abs() > geom_tol || close_err > geom_tol {
        return None;
    }
    Some(((x0 + a1.nx) / 2.0, (y0 + a1.ny) / 2.0, r))
}

fn canonicalize_circle_path(tag: &str) -> Option<String> {
    let attrs = parse_attributes(tag);
    let d = attrs.get("d")?;
    let (cx, cy, r) = parse_four_cubic_circle(d).or_else(|| parse_two_arc_circle(d))?;
    static PATH_HEAD: OnceLock<Regex> = OnceLock::new();
    let mut out = PATH_HEAD
        .get_or_init(|| Regex::new(r"(?i)^<path(\s|/|>|$)").unwrap())
        .replace(tag, "<circle$1")
        .into_owned();
    out = remove_attribute(&out, "d");
    out = set_attribute(&out, "cx", &format_svg_num(cx));
    out = set_attribute(&out, "cy", &format_svg_num(cy));
    out = set_attribute(&out, "r", &format_svg_num(r));
    Some(out)
}

fn clean_inline_style(tag: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?i)(\sstyle\s*=\s*)("([^"]*)"|'([^']*)')"#).unwrap()
    });
    re.replace(tag, |caps: &regex::Captures| {
        let inner = caps
            .get(3)
            .or_else(|| caps.get(4))
            .map_or("", |m| m.as_str());
        let cleaned = strip_animation_declarations(inner);
        if cleaned.trim().is_empty() {
            return String::new();
        }
        let delim = if caps[2].starts_with('"') { '"' } else { '\'' };
        format!("{}{delim}{cleaned}{delim}", &caps[1])
    })
    .into_owned()
}

fn clean_style_elements(markup: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?is)<!--.*?-->|<!\[CDATA\[.*?\]\]>|<style\b([^>]*)>(.*?)</style>").unwrap()
    });
    re.replace_all(markup, |caps: &regex::Captures| {
        let Some(css_m) = caps.get(2) else {
            return caps[0].to_string();
        };
        let attrs = caps.get(1).map_or("", |m| m.as_str());
        let css = css_m.as_str();
        let trimmed = css.trim();
        let (has_cdata, inner) = if let Some(rest) = trimmed.strip_prefix("<![CDATA[")
            && let Some(body) = rest.strip_suffix("]]>")
        {
            (true, body)
        } else {
            (false, css)
        };
        let cleaned = strip_animation_declarations(&strip_keyframes(inner));
        if cleaned.trim().is_empty() {
            return String::new();
        }
        if has_cdata {
            format!("<style{attrs}><![CDATA[{cleaned}]]></style>")
        } else {
            format!("<style{attrs}>{cleaned}</style>")
        }
    })
    .into_owned()
}

fn strip_keyframes(css: &str) -> String {
    static KF_RE: OnceLock<Regex> = OnceLock::new();
    let kf_re =
        KF_RE.get_or_init(|| Regex::new(r"(?i)@(?:-webkit-|-moz-|-ms-|-o-)?keyframes\b").unwrap());
    let mut output = String::with_capacity(css.len());
    let mut index = 0usize;
    let bytes = css.as_bytes();
    while index < css.len() {
        let rest = &css[index..];
        let Some(m) = kf_re.find(rest) else {
            output.push_str(rest);
            break;
        };
        let start = index + m.start();
        output.push_str(&css[index..start]);
        let Some(rel_brace) = css[start..].find('{') else {
            break;
        };
        let mut cursor = start + rel_brace;
        let mut depth = 0usize;
        while cursor < bytes.len() {
            if bytes[cursor] == b'{' {
                depth += 1;
            } else if bytes[cursor] == b'}' {
                depth -= 1;
                if depth == 0 {
                    cursor += 1;
                    break;
                }
            }
            cursor += 1;
        }
        index = cursor;
    }
    output
}

fn parse_declaration_list(list: &str) -> Vec<String> {
    let mut decls = Vec::new();
    let mut start = 0usize;
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    let mut iter = list.char_indices().peekable();
    while let Some((i, ch)) = iter.next() {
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
            ';' if depth == 0 => {
                let part = list[start..i].trim();
                if !part.is_empty() {
                    decls.push(part.to_string());
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    let tail = list[start..].trim();
    if !tail.is_empty() {
        decls.push(tail.to_string());
    }
    decls
}

fn has_static_transform_decl(decls: &[String]) -> bool {
    decls.iter().any(|decl| {
        decl.find(':').is_some_and(|colon| {
            let prop = decl[..colon].trim().to_ascii_lowercase();
            prop == "transform" || prop == "-webkit-transform"
        })
    })
}

fn filter_declaration_list(decls: &[String], has_static_transform: bool) -> String {
    let kept: Vec<&str> = decls
        .iter()
        .filter(|decl| {
            let Some(colon) = decl.find(':') else {
                return true;
            };
            let raw = decl[..colon].trim().to_ascii_lowercase();
            let prop = raw
                .strip_prefix("-webkit-")
                .or_else(|| raw.strip_prefix("-moz-"))
                .or_else(|| raw.strip_prefix("-ms-"))
                .or_else(|| raw.strip_prefix("-o-"))
                .unwrap_or(&raw);
            if prop == "animation"
                || prop.starts_with("animation-")
                || prop == "transition"
                || prop.starts_with("transition-")
            {
                return false;
            }
            if !has_static_transform && (prop == "transform-origin" || prop == "transform-box") {
                return false;
            }
            true
        })
        .map(String::as_str)
        .collect();
    kept.join(";")
}

fn strip_animation_declarations(css: &str) -> String {
    if !css.contains('{') {
        let decls = parse_declaration_list(css);
        return filter_declaration_list(&decls, has_static_transform_decl(&decls));
    }
    let mut rules: Vec<(String, Vec<String>)> = Vec::new();
    let mut trailing = "";
    let mut index = 0usize;
    let bytes = css.as_bytes();
    while index < css.len() {
        let Some(rel_brace) = css[index..].find('{') else {
            trailing = &css[index..];
            break;
        };
        let brace = index + rel_brace;
        let header = css[index..brace].trim().to_string();
        let mut depth = 1usize;
        let mut cursor = brace + 1;
        while cursor < bytes.len() && depth > 0 {
            if bytes[cursor] == b'{' {
                depth += 1;
            } else if bytes[cursor] == b'}' {
                depth -= 1;
            }
            cursor += 1;
        }
        let body = &css[brace + 1..cursor.saturating_sub(1)];
        rules.push((header, parse_declaration_list(body)));
        index = cursor;
    }
    let sheet_has_static_transform = rules.iter().any(|(_, d)| has_static_transform_decl(d));
    let mut out = String::new();
    for (header, decls) in rules {
        let cleaned = filter_declaration_list(&decls, sheet_has_static_transform);
        if !cleaned.is_empty() {
            out.push_str(&header);
            out.push('{');
            out.push_str(&cleaned);
            out.push('}');
        }
    }
    out.push_str(trailing);
    out
}

pub fn exclusion_plan(
    json: &Value,
    excluded_icons: &BTreeMap<String, Value>,
) -> Result<(BTreeMap<String, String>, HashSet<String>), String> {
    let prefix = json["prefix"].as_str().unwrap_or("collection");
    let icons = json.get("icons").and_then(Value::as_object);
    let aliases = json.get("aliases").and_then(Value::as_object);

    let mut direct_set = HashSet::new();
    let mut excluded = BTreeMap::new();
    for (name, value) in excluded_icons {
        let reason = match value {
            Value::String(s) => s.as_str(),
            Value::Object(m) => m.get("reason").and_then(Value::as_str).unwrap_or(""),
            _ => "",
        };
        if reason.trim().is_empty() {
            return Err(format!(
                "{prefix}: excluded icon {name:?} needs a non-empty reason"
            ));
        }
        let exists = icons.is_some_and(|m| m.contains_key(name))
            || aliases.is_some_and(|m| m.contains_key(name));
        if !exists {
            return Err(format!("{prefix}: excluded icon {name:?} is not in the set"));
        }
        direct_set.insert(name.clone());
        excluded.insert(name.clone(), reason.trim().to_string());
    }

    if let Some(aliases) = aliases {
        let mut changed = true;
        while changed {
            changed = false;
            for (alias_name, alias) in aliases {
                if excluded.contains_key(alias_name) {
                    continue;
                }
                if let Some(parent) = alias.get("parent").and_then(Value::as_str)
                    && excluded.contains_key(parent)
                {
                    excluded.insert(
                        alias_name.clone(),
                        format!("alias descendant of excluded icon {parent:?}"),
                    );
                    changed = true;
                }
            }
        }
    }
    Ok((excluded, direct_set))
}

pub fn icon_names(
    json: &Value,
    excluded: &BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    let prefix = json["prefix"].as_str().unwrap_or("collection");
    let icons = json.get("icons").and_then(Value::as_object);
    let aliases = json.get("aliases").and_then(Value::as_object);
    if let Some(aliases) = aliases {
        for name in aliases.keys() {
            if icons.is_some_and(|m| m.contains_key(name)) {
                return Err(format!(
                    "{prefix}: alias {name:?} collides with a publisher icon"
                ));
            }
        }
    }
    let mut names = HashSet::new();
    if let Some(icons) = icons {
        for name in icons.keys() {
            if !excluded.contains_key(name) {
                names.insert(name.clone());
            }
        }
    }
    if let Some(aliases) = aliases {
        for name in aliases.keys() {
            if !excluded.contains_key(name) {
                names.insert(name.clone());
            }
        }
    }
    let mut list: Vec<String> = names.into_iter().collect();
    list.sort_by(|a, b| compare_names(a, b));
    Ok(list)
}

pub fn categories_by_icon(
    json: &Value,
    included_names: Option<&[String]>,
) -> (HashMap<String, Vec<String>>, Vec<String>) {
    let mut known = HashSet::new();
    if let Some(icons) = json.get("icons").and_then(Value::as_object) {
        known.extend(icons.keys().cloned());
    }
    if let Some(aliases) = json.get("aliases").and_then(Value::as_object) {
        known.extend(aliases.keys().cloned());
    }
    let included: HashSet<String> = match included_names {
        Some(list) => list.iter().cloned().collect(),
        None => known.clone(),
    };

    let mut mapping: HashMap<String, Vec<String>> = HashMap::new();
    let mut warnings = Vec::new();
    if let Some(cats) = json.get("categories").and_then(Value::as_object) {
        let mut cat_names: Vec<&String> = cats.keys().collect();
        cat_names.sort_by(|a, b| compare_names(a, b));
        for category in cat_names {
            let Some(members) = cats[category].as_array() else {
                warnings.push(format!("category {category:?} is not an array"));
                continue;
            };
            for m in members {
                let Some(name) = m.as_str() else {
                    continue;
                };
                if !known.contains(name) {
                    warnings.push(format!(
                        "category {category:?} references unknown icon {name:?}"
                    ));
                    continue;
                }
                if !included.contains(name) {
                    continue;
                }
                mapping
                    .entry(name.to_string())
                    .or_default()
                    .push(category.clone());
            }
        }
    }
    for list in mapping.values_mut() {
        list.sort_by(|a, b| compare_names(a, b));
    }
    (mapping, warnings)
}

pub fn build_collection_data(
    json: &Value,
    excluded_icons: &BTreeMap<String, Value>,
) -> Result<CollectionData, String> {
    let prefix = json["prefix"].as_str().unwrap_or("collection");
    let (excluded, direct) = exclusion_plan(json, excluded_icons)?;
    let names = icon_names(json, &excluded)?;
    let (mapping, warnings) = categories_by_icon(json, Some(&names));

    let mut category_sets: Vec<Vec<String>> = vec![Vec::new()];
    let mut category_set_ids: HashMap<Vec<String>, usize> = HashMap::new();
    category_set_ids.insert(Vec::new(), 0);
    let mut record_categories = Vec::with_capacity(names.len());

    for name in &names {
        let cats = mapping.get(name).cloned().unwrap_or_default();
        let id = if let Some(&existing) = category_set_ids.get(&cats) {
            existing
        } else {
            let next_id = category_sets.len();
            if next_id > 0xffff {
                return Err(format!("{prefix}: more than 65535 distinct category sets"));
            }
            category_set_ids.insert(cats.clone(), next_id);
            category_sets.push(cats);
            next_id
        };
        record_categories.push(id);
    }

    let mut records = Vec::with_capacity(names.len());
    let mut raw_bytes = 0usize;
    let mut compressed_bytes = 0usize;
    let mut animated = 0usize;

    for (index, name) in names.iter().enumerate() {
        if name.len() > 0xffff {
            return Err(format!("{prefix}: icon name too long: {name}"));
        }
        let rendered = render_icon(json, name)?;
        let raw = zlib_deflate(rendered.raw.as_bytes(), Compression::best())?;
        let static_pose = match &rendered.static_svg {
            Some(s) => Some(zlib_deflate(s.as_bytes(), Compression::best())?),
            None => None,
        };
        if static_pose.is_some() {
            animated += 1;
        }
        raw_bytes += rendered.raw.len();
        compressed_bytes += raw.len() + static_pose.as_ref().map_or(0, Vec::len);
        let static_bytes = rendered.static_svg.as_ref().map_or(0, String::len);
        records.push(CollectionRecord {
            name: name.clone(),
            category_set: record_categories[index],
            raw,
            static_pose,
            raw_bytes: rendered.raw.len(),
            static_bytes,
        });
    }

    let mut exclusions: Vec<ExclusionRecord> = excluded
        .iter()
        .map(|(name, reason)| ExclusionRecord {
            name: name.clone(),
            reason: reason.clone(),
            direct: direct.contains(name),
        })
        .collect();
    exclusions.sort_by(|a, b| compare_names(&a.name, &b.name));

    let upstream_icons = json
        .get("icons")
        .and_then(Value::as_object)
        .map_or(0, |m| m.len());
    let upstream_aliases = json
        .get("aliases")
        .and_then(Value::as_object)
        .map_or(0, |m| m.len());

    Ok(CollectionData {
        names,
        inventory: InventorySummary {
            upstream_icons,
            upstream_aliases,
            included: records.len(),
            excluded: excluded.len(),
        },
        stats: CollectionStats {
            icons: records.len(),
            animated,
            raw_bytes,
            compressed_bytes,
        },
        records,
        category_sets,
        warnings,
        exclusions,
    })
}

pub fn pack_shard(
    records: &[CollectionRecord],
    category_sets: &[Vec<String>],
) -> Result<PackedShard, String> {
    let mut index = vec![0u8; records.len() * RECORD_LEN];
    let mut names = Vec::new();
    let mut payload = Vec::new();

    for (pos, record) in records.iter().enumerate() {
        let name_bytes = record.name.as_bytes();
        let name_offset = names.len();
        let payload_offset = payload.len();
        if name_offset > u32::MAX as usize || payload_offset > u32::MAX as usize {
            return Err("generated shard exceeds the 4 GiB index limit".to_string());
        }
        let base = pos * RECORD_LEN;
        index[base..base + 4].copy_from_slice(&(name_offset as u32).to_le_bytes());
        index[base + 4..base + 6].copy_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        index[base + 6..base + 8].copy_from_slice(&(record.category_set as u16).to_le_bytes());
        index[base + 8..base + 12].copy_from_slice(&(payload_offset as u32).to_le_bytes());
        index[base + 12..base + 16].copy_from_slice(&(record.raw.len() as u32).to_le_bytes());

        names.extend_from_slice(name_bytes);
        payload.extend_from_slice(&record.raw);

        if let Some(ref still) = record.static_pose {
            let static_off = payload.len();
            index[base + 16..base + 20].copy_from_slice(&(static_off as u32).to_le_bytes());
            index[base + 20..base + 24].copy_from_slice(&(still.len() as u32).to_le_bytes());
            payload.extend_from_slice(still);
        }
    }

    Ok(PackedShard {
        index,
        names,
        payload,
        category_sets: category_sets.to_vec(),
    })
}

pub fn partition_records(
    records: &[CollectionRecord],
    max_data_bytes: usize,
) -> Result<Vec<Vec<CollectionRecord>>, String> {
    let mut shards: Vec<Vec<CollectionRecord>> = Vec::new();
    let mut current: Vec<CollectionRecord> = Vec::new();
    let mut size = 0usize;

    for record in records {
        let record_size = RECORD_LEN
            + record.name.len()
            + record.raw.len()
            + record.static_pose.as_ref().map_or(0, Vec::len);
        if record_size > max_data_bytes {
            return Err(format!(
                "{}: requires {record_size} bytes, exceeds the {max_data_bytes}-byte data budget",
                record.name
            ));
        }
        if !current.is_empty() && size + record_size > max_data_bytes {
            shards.push(std::mem::take(&mut current));
            size = 0;
        }
        current.push(record.clone());
        size += record_size;
    }
    if !current.is_empty() {
        shards.push(current);
    }
    if shards.is_empty() {
        shards.push(Vec::new());
    }
    Ok(shards)
}

fn normalize_posix(p: &str) -> String {
    let replaced = p.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in replaced.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.last().is_none_or(|&x| x == "..") {
                    parts.push("..");
                } else {
                    parts.pop();
                }
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

pub fn validate_policy(
    policy: &Value,
    upstream_prefixes: &[String],
    project_root: &Path,
) -> Result<PolicyValidation, String> {
    let mut errors = Vec::new();
    let mut included = BTreeMap::new();
    let mut excluded = Vec::new();
    let upstream: HashSet<&String> = upstream_prefixes.iter().collect();

    if !policy.is_object() {
        return Err("policy must be a JSON object".to_string());
    }
    if policy.get("schema").and_then(Value::as_i64) != Some(1) {
        errors.push("policy.schema must be 1".to_string());
    }
    let Some(entries) = policy.get("collections").and_then(Value::as_object) else {
        errors.push("policy.collections must be an object".to_string());
        return Ok(PolicyValidation {
            included,
            excluded,
            errors,
        });
    };

    for prefix in upstream_prefixes {
        if !entries.contains_key(prefix) {
            errors.push(format!("{prefix}: missing from policy.collections"));
        }
    }
    for prefix in entries.keys() {
        if !upstream.contains(prefix) {
            errors.push(format!("{prefix}: policy entry has no publisher source record"));
        }
    }

    let mut sorted_prefixes: Vec<&String> = entries.keys().collect();
    sorted_prefixes.sort_by(|a, b| compare_names(a, b));
    let unknown_lic_re = Regex::new(r"(?i)^(?:NOASSERTION|NONE|UNKNOWN)$").unwrap();
    let http_re = Regex::new(r"(?i)^https?://").unwrap();

    for prefix in sorted_prefixes {
        let entry = &entries[prefix];
        let Some(obj) = entry.as_object() else {
            errors.push(format!("{prefix}: policy entry must be an object"));
            continue;
        };
        let status = obj.get("status").and_then(Value::as_str);
        if status != Some("include") && status != Some("exclude") {
            errors.push(format!("{prefix}: status must be \"include\" or \"exclude\""));
            continue;
        }
        if status == Some("exclude") {
            let reason = obj.get("reason").and_then(Value::as_str).unwrap_or("");
            if reason.trim().is_empty() {
                errors.push(format!("{prefix}: excluded entry needs a precise reason"));
                continue;
            }
            excluded.push(ExcludedPolicyEntry {
                prefix: prefix.clone(),
                reason: reason.to_string(),
                license: obj
                    .get("license")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            });
            continue;
        }

        for field in ["license", "license_file", "author", "source", "license_url"] {
            let valid = obj
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty());
            if !valid {
                errors.push(format!("{prefix}: included entry needs a non-empty {field}"));
            }
        }
        let obligations: Vec<String> = match obj.get("obligations").and_then(Value::as_array) {
            Some(arr) if arr.iter().all(Value::is_string) => arr
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect(),
            _ => {
                errors.push(format!("{prefix}: obligations must be an array of strings"));
                Vec::new()
            }
        };
        let license = obj.get("license").and_then(Value::as_str).unwrap_or("");
        if unknown_lic_re.is_match(license.trim()) {
            errors.push(format!(
                "{prefix}: license must be identified, not {license}"
            ));
        }
        for field in ["source", "license_url"] {
            if let Some(val) = obj.get(field).and_then(Value::as_str)
                && !http_re.is_match(val)
            {
                errors.push(format!("{prefix}: {field} must be an http(s) evidence URL"));
            }
        }

        let license_file_raw = obj.get("license_file").and_then(Value::as_str).unwrap_or("");
        let license_relative = normalize_posix(license_file_raw);
        if !license_relative.starts_with("collections/licenses/")
            || license_relative.starts_with("../")
        {
            errors.push(format!(
                "{prefix}: license_file must be an exact file under collections/licenses/ (got {license_file_raw:?})"
            ));
            continue;
        }
        let Some(resolved) = resolve_license_file(&license_relative, &[project_root]) else {
            errors.push(format!(
                "{prefix}: license_file {license_file_raw:?} is missing or empty"
            ));
            continue;
        };

        let mut excluded_icons = BTreeMap::new();
        if let Some(ex_val) = obj.get("excluded_icons") {
            if let Some(ex_obj) = ex_val.as_object() {
                for (k, v) in ex_obj {
                    excluded_icons.insert(k.clone(), v.clone());
                }
            } else {
                errors.push(format!(
                    "{prefix}: excluded_icons must be a JSON object mapping icon names to reasons"
                ));
                continue;
            }
        }

        included.insert(
            prefix.clone(),
            IncludedPolicyEntry {
                raw: entry.clone(),
                license: license.to_string(),
                license_file: license_relative,
                author: obj
                    .get("author")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                source: obj
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                license_url: obj
                    .get("license_url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                obligations,
                excluded_icons,
                gpl_source_required: obj
                    .get("gpl_source_required")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                source_recipe_sha256: obj
                    .get("source_recipe_sha256")
                    .and_then(Value::as_str)
                    .map(String::from),
                license_text: resolved.bytes,
                license_sha256: resolved.sha256,
            },
        );
    }

    Ok(PolicyValidation {
        included,
        excluded,
        errors,
    })
}

pub fn collection_meta(json: &Value, policy_entry: &IncludedPolicyEntry) -> CollectionMetaInfo {
    let prefix = json["prefix"].as_str().unwrap_or("").to_string();
    let info = json.get("info").and_then(Value::as_object);
    let name = info
        .and_then(|i| i.get("name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| prefix.clone());
    let palette = info
        .and_then(|i| i.get("palette"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let category = info
        .and_then(|i| i.get("category"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tags = info
        .and_then(|i| i.get("tags"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let version = info
        .and_then(|i| i.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    CollectionMetaInfo {
        prefix,
        name,
        author: policy_entry.author.clone(),
        license: policy_entry.license.clone(),
        license_url: policy_entry.license_url.clone(),
        source: policy_entry.source.clone(),
        license_file: policy_entry.license_file.clone(),
        palette,
        category,
        tags,
        version,
    }
}

pub fn rust_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
                use std::fmt::Write as _;
                let _ = write!(&mut output, "\\u{{{:x}}}", c as u32);
            }
            c => output.push(c),
        }
    }
    output.push('"');
    output
}

pub fn meta_source(meta: &CollectionMetaInfo) -> String {
    let tags = meta
        .tags
        .iter()
        .map(|t| rust_string(t))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "CollectionMeta {{\n    prefix: {},\n    name: {},\n    author: {},\n    license: {},\n    license_url: {},\n    source: {},\n    license_file: {},\n    palette: {},\n    category: {},\n    tags: &[{tags}],\n    version: {},\n}}",
        rust_string(&meta.prefix),
        rust_string(&meta.name),
        rust_string(&meta.author),
        rust_string(&meta.license),
        rust_string(&meta.license_url),
        rust_string(&meta.source),
        rust_string(&meta.license_file),
        meta.palette,
        rust_string(&meta.category),
        rust_string(&meta.version),
    )
}

pub fn category_sets_source(category_sets: &[Vec<String>]) -> String {
    let sets = category_sets
        .iter()
        .map(|cats| {
            let items = cats
                .iter()
                .map(|c| rust_string(c))
                .collect::<Vec<_>>()
                .join(", ");
            format!("&[{items}]")
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("const CATEGORY_SETS: &[&[&str]] = &[{sets}];")
}

pub fn collection_features_source() -> &'static str {
    "[features]\ndefault = [\"nsh\"]\nnsh = [\"dep:nsh-core\", \"nsh-icons-core/nsh\"]"
}

pub fn data_crate_imports_source(part: bool) -> &'static str {
    if part {
        "use nsh_icons_core::{Collection, CollectionMeta};"
    } else {
        "pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};\n\n#[cfg(feature = \"nsh\")]\npub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};"
    }
}

pub fn collection_usage_source(prefix: &str, module: &str) -> String {
    let path = if module.is_empty() {
        format!("nsh_icons_{}", ident(prefix))
    } else {
        format!("nsh_icons_{}::{module}", ident(prefix))
    };
    let subject = if module.is_empty() {
        "package"
    } else {
        "catalog module"
    };
    format!(
        concat!(
            "The {subject} re-exports the runtime API, so one dependency is enough.\n",
            "Build NSH elements inside a component on the engine thread:\n",
            "\n",
            "```rust\n",
            "# #[cfg(feature = \"nsh\")]\n",
            "# mod example {{\n",
            "use nsh_core::prelude::*;\n",
            "use {path}::{{COLLECTION, Rgb, icon_with}};\n",
            "\n",
            "#[component]\n",
            "fn IconPreview() -> impl IntoElement {{\n",
            "    let mut content = view();\n",
            "    if let Some(icon) = COLLECTION.icons().next() {{\n",
            "        content = content.child(icon_with(icon, Rgb::new(0x25, 0x63, 0xeb)).size(px(24.0)));\n",
            "    }}\n",
            "    content\n",
            "}}\n",
            "# }}\n",
            "```\n",
            "\n",
            "`nsh` is a default feature; with `default-features = false` the {subject} still\n",
            "provides `Collection`, `Icon` and `Rgb` without the Native Shell adapter.",
        ),
        subject = subject,
        path = path,
    )
}

pub fn ident(prefix: &str) -> String {
    let mut value = prefix.replace(['-', '.'], "_");
    if value.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        value.insert(0, '_');
    }
    if RUST_KEYWORDS.contains(&value.as_str()) {
        value.push('_');
    }
    value
}

pub fn license_expression(license: &str) -> String {
    let trimmed = license.trim();
    if trimmed == "MIT" {
        return "MIT".to_string();
    }
    let simple = Regex::new(r"^[A-Za-z0-9.-]+$").unwrap();
    if simple.is_match(trimmed) {
        format!("MIT AND {trimmed}")
    } else {
        format!("MIT AND ({trimmed})")
    }
}
