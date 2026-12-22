//! Pure generator logic: publisher SVG documents -> static poses, indexed
//! shards, Rust source and license manifests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

use flate2::Compression;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::css::{
    CssSheetItem, css_prop_eq, is_unconditional_media_prelude, parse_css_decls,
    parse_stylesheet_items, selector_mentions_attr, selector_requires_siblings_or_unsupported,
    selector_specificity_for_elem, split_css_selector_list, strip_animation_from_inline_style,
    strip_animation_from_stylesheet,
};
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
    pub is_animated: bool,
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
        if rest
            .as_bytes()
            .get(..9)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"<!doctype"))
        {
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

#[derive(Clone)]
struct FrozenPropRecord {
    attr_name: String,
    css_val: String,
    /// Ordered frozen transform operations `(is_additive_sum, raw_svg_transform)`.
    /// Non-empty for `<animateTransform>` / `transform` animations; additive ops append
    /// while replace ops reset the sequence.
    transform_ops: Vec<(bool, String)>,
    had_inline_important: bool,
    orig_xml_transform: Option<String>,
}

enum RenderedItem {
    Text(String),
    Closing {
        raw: String,
    },
    Element {
        name: String,
        raw: String,
        orig_attrs: BTreeMap<String, String>,
        animated_subtree: bool,
        rest_hidden: bool,
        d_animated: bool,
        dash_reveal_frozen: bool,
        dash_inherited: bool,
        closer_idx: Option<usize>,
        frozen_props: Vec<FrozenPropRecord>,
    },
}

pub fn static_pose(body: &str) -> String {
    let class_pose = css_pose_for(body);
    let cleaned_styles = clean_style_elements(body);
    let tokens = tokenize(&cleaned_styles);
    let static_css_rules = parse_static_css_rules_from_tokens(&tokens);

    let mut rendered: Vec<RenderedItem> = Vec::with_capacity(tokens.len());
    enum PendingAnimTarget {
        DirectStack(Vec<usize>),
        HrefId(String),
    }
    struct PendingAnim {
        target: PendingAnimTarget,
        name: String,
        attributes: String,
    }
    let mut stack: Vec<usize> = Vec::new();
    let mut pending_anims: Vec<PendingAnim> = Vec::new();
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
                    let parsed_anim_attrs = parse_attributes(&attributes);
                    let href_target = parsed_anim_attrs
                        .get("href")
                        .or_else(|| parsed_anim_attrs.get("xlink:href"))
                        .map(|h| h.trim().to_string());
                    if let Some(href) = href_target {
                        if let Some(target_id) = href.strip_prefix('#')
                            && !target_id.is_empty()
                        {
                            pending_anims.push(PendingAnim {
                                target: PendingAnimTarget::HrefId(target_id.to_string()),
                                name,
                                attributes,
                            });
                        }
                    } else if !stack.is_empty() {
                        for &anc_idx in &stack {
                            if let RenderedItem::Element {
                                ref mut animated_subtree,
                                ..
                            } = rendered[anc_idx]
                            {
                                *animated_subtree = true;
                            }
                        }
                        pending_anims.push(PendingAnim {
                            target: PendingAnimTarget::DirectStack(stack.clone()),
                            name,
                            attributes,
                        });
                    }
                    continue;
                }

                // R36-10: Snapshot original attributes BEFORE stripping inline animation declarations
                // so `[style]` rule compensation detects lost `[style]` matches (e.g. `rect[style]`).
                let orig_attrs = parse_attributes(&raw);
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
                    orig_attrs,
                    animated_subtree: false,
                    rest_hidden: false,
                    d_animated: false,
                    dash_reveal_frozen: false,
                    dash_inherited: false,
                    closer_idx: None,
                    frozen_props: Vec::new(),
                });
                if !self_closing {
                    stack.push(idx);
                }
            }
        }
    }

    // R37-08: Freeze all direct-child and `href` animations in exact document order after
    // the full element tree (IDs and closing indices) has been built.
    for anim in pending_anims {
        match anim.target {
            PendingAnimTarget::DirectStack(target_stack) => {
                freeze_animation(
                    &mut rendered,
                    &target_stack,
                    &anim.name,
                    &anim.attributes,
                    &static_css_rules,
                );
            }
            PendingAnimTarget::HrefId(target_id) => {
                let target_idx = rendered.iter().position(|item| {
                    let RenderedItem::Element { raw, .. } = item else {
                        return false;
                    };
                    parse_attributes(raw).get("id").is_some_and(|id| id == &target_id)
                });
                if let Some(tidx) = target_idx {
                    let mut target_stack: Vec<usize> = rendered[..tidx]
                        .iter()
                        .enumerate()
                        .filter_map(|(i, item)| match item {
                            RenderedItem::Element {
                                closer_idx: Some(cidx),
                                ..
                            } if *cidx > tidx => Some(i),
                            _ => None,
                        })
                        .collect();
                    target_stack.push(tidx);
                    for &anc_idx in &target_stack {
                        if let RenderedItem::Element {
                            ref mut animated_subtree,
                            ..
                        } = rendered[anc_idx]
                        {
                            *animated_subtree = true;
                        }
                    }
                    freeze_animation(
                        &mut rendered,
                        &target_stack,
                        &anim.name,
                        &anim.attributes,
                        &static_css_rules,
                    );
                }
            }
        }
    }

    // R34-03 / R35-08 / R36-13 / R36-14: Reconcile stylesheet competition AFTER all animations
    // across all elements have frozen their final attributes, recomputing full transform chains
    // from the immutable pre-freeze cascade (inline `!important` > stylesheet `!important` >
    // normal inline > normal stylesheet > XML) so multi-animation freeze is order-independent.
    if !static_css_rules.is_empty() {
        let count = rendered.len();
        for idx in 0..count {
            let (tag_name, raw_snapshot, orig_attrs_snapshot, records) = match &rendered[idx] {
                RenderedItem::Element {
                    name,
                    raw,
                    orig_attrs,
                    frozen_props,
                    ..
                } if !frozen_props.is_empty() => (
                    name.clone(),
                    raw.clone(),
                    orig_attrs.clone(),
                    frozen_props.clone(),
                ),
                _ => continue,
            };
            let anc_info = collect_doc_ancestors_info(&rendered, idx);
            let mut cur_raw = raw_snapshot;
            let mut changed = false;
            for rec in records {
                if !is_css_presentation_prop_gen(&rec.attr_name) {
                    continue;
                }
                let cur_attrs = parse_attributes(&cur_raw);
                let has_cur_inline =
                    inline_style_prop_with_important(&cur_attrs, &rec.attr_name).is_some();
                if rec.transform_ops.is_empty() {
                    if has_cur_inline {
                        continue;
                    }
                    if !stylesheet_may_declare_prop(
                        &static_css_rules,
                        &rec.attr_name,
                        &tag_name,
                        &cur_attrs,
                        None,
                        &anc_info,
                    ) {
                        continue;
                    }
                    cur_raw = set_inline_style_prop(
                        &cur_raw,
                        &rec.attr_name,
                        &rec.css_val,
                        rec.had_inline_important,
                    );
                    changed = true;
                    continue;
                }

                if !stylesheet_may_declare_prop(
                    &static_css_rules,
                    &rec.attr_name,
                    &tag_name,
                    &cur_attrs,
                    None,
                    &anc_info,
                ) {
                    continue;
                }
                let orig_inline_tf =
                    inline_style_prop_with_important(&orig_attrs_snapshot, "transform");
                let ss_tf = resolve_stylesheet_only_css_prop_with_important(
                    &tag_name,
                    &cur_attrs,
                    &anc_info,
                    &static_css_rules,
                    "transform",
                )
                .or_else(|| {
                    resolve_stylesheet_only_css_prop_with_important(
                        &tag_name,
                        &cur_attrs,
                        &anc_info,
                        &static_css_rules,
                        "-webkit-transform",
                    )
                });
                let first_is_additive = rec.transform_ops[0].0;
                let mut parts: Vec<String> = Vec::with_capacity(rec.transform_ops.len() + 1);
                if first_is_additive {
                    let base_css = if let Some((ref v, true)) = orig_inline_tf {
                        resolve_css_transform_base(v, &anc_info, &static_css_rules)
                    } else if let Some((ref v, true)) = ss_tf {
                        resolve_css_transform_base(v, &anc_info, &static_css_rules)
                    } else if let Some((ref v, false)) = orig_inline_tf {
                        resolve_css_transform_base(v, &anc_info, &static_css_rules)
                    } else if let Some((ref v, false)) = ss_tf {
                        resolve_css_transform_base(v, &anc_info, &static_css_rules)
                    } else if let Some(ref xml_tf) = rec.orig_xml_transform {
                        resolve_css_transform_base(xml_tf, &anc_info, &static_css_rules)
                            .map(|b| svg_transform_to_css_value(&b))
                    } else {
                        None
                    };
                    if let Some(base) = base_css {
                        parts.push(base);
                    }
                }
                for (_, raw_tf) in &rec.transform_ops {
                    parts.push(svg_transform_to_css_value(raw_tf));
                }
                let effective_css_val = parts.join(" ");
                let emit_imp = orig_inline_tf.as_ref().is_some_and(|(_, imp)| *imp)
                    || rec.had_inline_important;
                if has_cur_inline
                    && inline_style_prop_with_important(&cur_attrs, &rec.attr_name)
                        .is_some_and(|(v, imp)| {
                            v.trim() == effective_css_val.trim() && imp == emit_imp
                        })
                {
                    continue;
                }
                cur_raw = set_inline_style_prop(
                    &cur_raw,
                    &rec.attr_name,
                    &effective_css_val,
                    emit_imp,
                );
                changed = true;
            }
            if changed && let RenderedItem::Element { ref mut raw, .. } = rendered[idx] {
                *raw = cur_raw;
            }
        }

        // R34-02 / R35-05 / R35-06: Pre-order `[style]` rule compensation pass comparing
        // original pre-freeze specificity (element + original ancestors) against post-freeze
        // specificity (element + updated ancestors) so newly matched or specificity-upgraded
        // `[style]` rules (including `g[style] rect` and `rect, #a[style]`) never alter
        // unrelated properties such as `display`.
        let has_style_rules = static_css_rules.iter().any(|rule| {
            rule.selectors
                .iter()
                .any(|s| selector_mentions_attr(s, "style"))
        });
        if has_style_rules {
            for idx in 0..count {
                let (lower_tag, raw_snapshot, orig_attrs_snapshot, frozen_snapshot) =
                    match &rendered[idx] {
                        RenderedItem::Element {
                            name,
                            raw,
                            orig_attrs,
                            frozen_props,
                            ..
                        } => (
                            name.clone(),
                            raw.clone(),
                            orig_attrs.clone(),
                            frozen_props.clone(),
                        ),
                        _ => continue,
                    };
                let orig_anc = collect_orig_doc_ancestors_info(&rendered, idx);
                let cur_anc = collect_doc_ancestors_info(&rendered, idx);
                let compensated = compensate_newly_activated_style_rules_gen(
                    &raw_snapshot,
                    &lower_tag,
                    &orig_attrs_snapshot,
                    &orig_anc,
                    &cur_anc,
                    &frozen_snapshot,
                    &static_css_rules,
                );
                if compensated != raw_snapshot
                    && let RenderedItem::Element { ref mut raw, .. } = rendered[idx]
                {
                    *raw = compensated;
                }
            }
        }
    }

    let elem_ancestors_info = |anc_indices: &[usize]| -> Vec<(String, BTreeMap<String, String>)> {
        anc_indices
            .iter()
            .filter_map(|&i| match &rendered[i] {
                RenderedItem::Element { name, raw, .. } => {
                    Some((name.clone(), parse_attributes(raw)))
                }
                _ => None,
            })
            .collect()
    };

    // `display: none` and `opacity: 0` hide the entire subtree unconditionally (descendants cannot override).
    let is_subtree_hidden = |lower_tag: &str, ancestors: &[usize], raw: &str| -> bool {
        let attrs = parse_attributes(raw);
        let anc_info = elem_ancestors_info(ancestors);
        if resolve_elem_css_prop(lower_tag, &attrs, &anc_info, &static_css_rules, "display")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("none"))
        {
            return true;
        }
        if resolve_elem_css_prop(lower_tag, &attrs, &anc_info, &static_css_rules, "opacity")
            .and_then(|v| parse_opacity(&v))
            .is_some_and(|o| o <= 0.0)
        {
            return true;
        }
        false
    };

    let is_painted_shape = |lower_tag: &str, ancestors: &[usize], current_raw: &str| -> bool {
        let cur_attrs = parse_attributes(current_raw);
        let anc_info = elem_ancestors_info(ancestors);
        let resolve_prop = |prop: &str| -> Option<String> {
            if let Some(v) =
                resolve_elem_css_prop(lower_tag, &cur_attrs, &anc_info, &static_css_rules, prop)
                && !v.eq_ignore_ascii_case("inherit")
            {
                return Some(v);
            }
            for depth in (0..anc_info.len()).rev() {
                let (ref anc_tag, ref anc_attrs) = anc_info[depth];
                if let Some(v) = resolve_elem_css_prop(
                    anc_tag,
                    anc_attrs,
                    &anc_info[..depth],
                    &static_css_rules,
                    prop,
                ) && !v.eq_ignore_ascii_case("inherit")
                {
                    return Some(v);
                }
            }
            None
        };

        // `visibility` is inherited and descendants may explicitly override with `visibility="visible"`.
        if resolve_prop("visibility").is_some_and(|v| {
            let t = v.trim();
            t.eq_ignore_ascii_case("hidden") || t.eq_ignore_ascii_case("collapse")
        }) {
            return false;
        }

        let fill_painted = if lower_tag == "line" {
            false
        } else {
            let fill_none = resolve_prop("fill").is_some_and(|f| {
                let t = f.trim();
                t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("transparent")
            });
            let fill_op_zero = resolve_prop("fill-opacity")
                .and_then(|v| parse_opacity(&v))
                .is_some_and(|o| o <= 0.0);
            !fill_none && !fill_op_zero
        };
        if fill_painted {
            return true;
        }

        let has_stroke = resolve_prop("stroke").is_some_and(|s| {
            let t = s.trim();
            !t.is_empty()
                && !t.eq_ignore_ascii_case("none")
                && !t.eq_ignore_ascii_case("transparent")
        });
        if !has_stroke {
            return false;
        }
        let stroke_op_zero = resolve_prop("stroke-opacity")
            .and_then(|v| parse_opacity(&v))
            .is_some_and(|o| o <= 0.0);
        let stroke_w_zero = resolve_prop("stroke-width")
            .and_then(|v| parse_length(&v))
            .is_some_and(|w| w <= 0.0);
        !stroke_op_zero && !stroke_w_zero
    };

    let id_to_idx: HashMap<String, usize> = rendered
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            if let RenderedItem::Element { raw, .. } = item {
                parse_attributes(raw)
                    .get("id")
                    .filter(|id| !id.is_empty())
                    .map(|id| (id.clone(), i))
            } else {
                None
            }
        })
        .collect();

    let has_visible_non_rest_hidden_shape = {
        let mut hidden_closers: Vec<usize> = Vec::new();
        let mut inert_closers: Vec<usize> = Vec::new();
        let mut open_ancestors: Vec<(usize, usize)> = Vec::new();
        let mut found = false;
        for (idx, item) in rendered.iter().enumerate() {
            match item {
                RenderedItem::Closing { .. } => {
                    hidden_closers.retain(|&c| c != idx);
                    inert_closers.retain(|&c| c != idx);
                    open_ancestors.retain(|&(_, c)| c != idx);
                }
                RenderedItem::Element {
                    name,
                    raw,
                    rest_hidden,
                    closer_idx,
                    ..
                } => {
                    let lower = name.to_ascii_lowercase();
                    let anc_ids: Vec<usize> = open_ancestors.iter().map(|&(i, _)| i).collect();
                    let hidden_subtree = is_subtree_hidden(name, &anc_ids, raw);
                    if matches!(
                        lower.as_str(),
                        "defs" | "mask" | "clippath" | "symbol" | "pattern" | "marker" | "filter"
                    ) || hidden_subtree
                    {
                        if let Some(cidx) = closer_idx {
                            inert_closers.push(*cidx);
                        }
                    } else if *rest_hidden {
                        if let Some(cidx) = closer_idx {
                            hidden_closers.push(*cidx);
                        }
                    } else if hidden_closers.is_empty() && inert_closers.is_empty() {
                        if SHAPE_TAGS.contains(&lower.as_str())
                            && is_painted_shape(name, &anc_ids, raw)
                        {
                            found = true;
                            break;
                        }
                        if lower == "use" {
                            let use_attrs = parse_attributes(raw);
                            let href = use_attrs
                                .get("href")
                                .or_else(|| use_attrs.get("xlink:href"))
                                .map(|s| s.trim());
                            if let Some(target_id) = href.and_then(|h| h.strip_prefix('#'))
                                && let Some(&target_idx) = id_to_idx.get(target_id)
                            {
                                let mut inherit_anc = elem_ancestors_info(&anc_ids);
                                inherit_anc.push((name.clone(), use_attrs));
                                let mut visited = HashSet::new();
                                if is_visible_use_target(
                                    target_idx,
                                    &rendered,
                                    &id_to_idx,
                                    &static_css_rules,
                                    &inherit_anc,
                                    &mut visited,
                                ) {
                                    found = true;
                                    break;
                                }
                            }
                        }
                    }
                    if let Some(cidx) = closer_idx {
                        open_ancestors.push((idx, *cidx));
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
            ..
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
    static SCALE0: OnceLock<Regex> = OnceLock::new();
    let scale0 = SCALE0
        .get_or_init(|| Regex::new(r"(?i)scale\s*\(\s*0(?:\s*[ ,]\s*0)?\s*\)").unwrap());
    let spans = scan_xml_attr_spans(tag);
    let mut out = String::with_capacity(tag.len());
    let mut last = 0usize;
    for span in spans {
        let name = &tag[span.name_start..span.name_end];
        let raw_val = &tag[span.val_inner_start..span.val_inner_end];
        let decoded = decode_xml_entities(raw_val);
        let trimmed = decoded.trim();
        let replacement: Option<String> = if (name.eq_ignore_ascii_case("opacity")
            || name.eq_ignore_ascii_case("fill-opacity")
            || name.eq_ignore_ascii_case("stroke-opacity")
            || name.eq_ignore_ascii_case("stop-opacity"))
            && parse_opacity(trimmed).is_some_and(|o| o <= 0.0)
        {
            Some("1".to_string())
        } else if name.eq_ignore_ascii_case("display") && trimmed.eq_ignore_ascii_case("none") {
            Some("inline".to_string())
        } else if name.eq_ignore_ascii_case("visibility")
            && (trimmed.eq_ignore_ascii_case("hidden")
                || trimmed.eq_ignore_ascii_case("collapse"))
        {
            Some("visible".to_string())
        } else if name.eq_ignore_ascii_case("transform") && scale0.is_match(&decoded) {
            Some(scale0.replace_all(&decoded, "scale(1)").into_owned())
        } else {
            None
        };
        if let Some(new_val) = replacement {
            out.push_str(&tag[last..span.val_token_start]);
            out.push('"');
            out.push_str(&escape_attribute(&new_val));
            out.push('"');
            last = span.attr_end;
        }
    }
    out.push_str(&tag[last..]);
    neutralize_hidden_inline_style(&out)
}

struct StaticCssRule {
    selectors: Vec<String>,
    decls: Vec<(String, String, bool)>,
}

fn strip_xml_comments_and_cdata(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        if rest.starts_with("<!--") {
            match input[i + 4..].find("-->") {
                Some(rel) => i = i + 4 + rel + 3,
                None => break,
            }
        } else if rest.starts_with("<![CDATA[") {
            match input[i + 9..].find("]]>") {
                Some(rel) => {
                    out.push_str(&input[i + 9..i + 9 + rel]);
                    i = i + 9 + rel + 3;
                }
                None => {
                    out.push_str(&input[i + 9..]);
                    break;
                }
            }
        } else {
            let step = rest.chars().next().map_or(1, char::len_utf8);
            let next = rest[step..]
                .find('<')
                .map_or(input.len(), |rel| i + step + rel);
            out.push_str(&decode_xml_entities(&input[i..next]));
            i = next;
        }
    }
    out
}

fn is_subtree_hidden_with_anc(
    lower_tag: &str,
    attrs: &BTreeMap<String, String>,
    anc_info: &[(String, BTreeMap<String, String>)],
    rules: &[StaticCssRule],
) -> bool {
    if resolve_elem_css_prop(lower_tag, attrs, anc_info, rules, "display")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("none"))
    {
        return true;
    }
    if resolve_elem_css_prop(lower_tag, attrs, anc_info, rules, "opacity")
        .and_then(|v| parse_opacity(&v))
        .is_some_and(|o| o <= 0.0)
    {
        return true;
    }
    false
}

fn is_painted_shape_with_anc(
    lower_tag: &str,
    cur_attrs: &BTreeMap<String, String>,
    doc_anc_info: &[(String, BTreeMap<String, String>)],
    inherit_anc_info: &[(String, BTreeMap<String, String>)],
    rules: &[StaticCssRule],
) -> bool {
    let resolve_prop = |prop: &str| -> Option<String> {
        if let Some(v) = resolve_elem_css_prop(lower_tag, cur_attrs, doc_anc_info, rules, prop)
            && !v.eq_ignore_ascii_case("inherit")
        {
            return Some(v);
        }
        for depth in (0..inherit_anc_info.len()).rev() {
            let (ref anc_tag, ref anc_attrs) = inherit_anc_info[depth];
            if let Some(v) = resolve_elem_css_prop(
                anc_tag,
                anc_attrs,
                &inherit_anc_info[..depth],
                rules,
                prop,
            ) && !v.eq_ignore_ascii_case("inherit")
            {
                return Some(v);
            }
        }
        None
    };

    if resolve_prop("visibility").is_some_and(|v| {
        let t = v.trim();
        t.eq_ignore_ascii_case("hidden") || t.eq_ignore_ascii_case("collapse")
    }) {
        return false;
    }

    let fill_painted = if lower_tag == "line" {
        false
    } else {
        let fill_none = resolve_prop("fill").is_some_and(|f| {
            let t = f.trim();
            t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("transparent")
        });
        let fill_op_zero = resolve_prop("fill-opacity")
            .and_then(|v| parse_opacity(&v))
            .is_some_and(|o| o <= 0.0);
        !fill_none && !fill_op_zero
    };
    if fill_painted {
        return true;
    }

    let has_stroke = resolve_prop("stroke").is_some_and(|s| {
        let t = s.trim();
        !t.is_empty()
            && !t.eq_ignore_ascii_case("none")
            && !t.eq_ignore_ascii_case("transparent")
    });
    if !has_stroke {
        return false;
    }
    let stroke_op_zero = resolve_prop("stroke-opacity")
        .and_then(|v| parse_opacity(&v))
        .is_some_and(|o| o <= 0.0);
    let stroke_w_zero = resolve_prop("stroke-width")
        .and_then(|v| parse_length(&v))
        .is_some_and(|w| w <= 0.0);
    !stroke_op_zero && !stroke_w_zero
}

fn collect_doc_ancestors_info(
    rendered: &[RenderedItem],
    target_idx: usize,
) -> Vec<(String, BTreeMap<String, String>)> {
    rendered[..target_idx]
        .iter()
        .filter_map(|item| match item {
            RenderedItem::Element {
                name,
                raw,
                closer_idx: Some(cidx),
                ..
            } if *cidx > target_idx => Some((name.clone(), parse_attributes(raw))),
            _ => None,
        })
        .collect()
}

fn collect_orig_doc_ancestors_info(
    rendered: &[RenderedItem],
    target_idx: usize,
) -> Vec<(String, BTreeMap<String, String>)> {
    rendered[..target_idx]
        .iter()
        .filter_map(|item| match item {
            RenderedItem::Element {
                name,
                orig_attrs,
                closer_idx: Some(cidx),
                ..
            } if *cidx > target_idx => Some((name.clone(), orig_attrs.clone())),
            _ => None,
        })
        .collect()
}

fn is_visible_use_target(
    target_idx: usize,
    rendered: &[RenderedItem],
    id_to_idx: &HashMap<String, usize>,
    rules: &[StaticCssRule],
    use_inherit_anc: &[(String, BTreeMap<String, String>)],
    visited: &mut HashSet<usize>,
) -> bool {
    if !visited.insert(target_idx) {
        return false;
    }
    let result = is_visible_use_target_inner(
        target_idx,
        rendered,
        id_to_idx,
        rules,
        use_inherit_anc,
        visited,
    );
    visited.remove(&target_idx);
    result
}

fn is_visible_use_target_inner(
    target_idx: usize,
    rendered: &[RenderedItem],
    id_to_idx: &HashMap<String, usize>,
    rules: &[StaticCssRule],
    use_inherit_anc: &[(String, BTreeMap<String, String>)],
    visited: &mut HashSet<usize>,
) -> bool {
    let RenderedItem::Element {
        name,
        raw,
        rest_hidden,
        closer_idx,
        ..
    } = &rendered[target_idx]
    else {
        return false;
    };
    if *rest_hidden {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "mask" | "clippath" | "pattern" | "marker" | "filter" | "defs"
    ) {
        return false;
    }
    let attrs = parse_attributes(raw);
    let doc_anc = collect_doc_ancestors_info(rendered, target_idx);
    if is_subtree_hidden_with_anc(name, &attrs, &doc_anc, rules) {
        return false;
    }
    if SHAPE_TAGS.contains(&lower.as_str()) {
        return is_painted_shape_with_anc(name, &attrs, &doc_anc, use_inherit_anc, rules);
    }
    if lower == "use" {
        let href = attrs
            .get("href")
            .or_else(|| attrs.get("xlink:href"))
            .map(|s| s.trim());
        if let Some(target_id) = href.and_then(|h| h.strip_prefix('#'))
            && let Some(&next_idx) = id_to_idx.get(target_id)
        {
            let mut next_inherit = use_inherit_anc.to_vec();
            next_inherit.push((name.clone(), attrs));
            return is_visible_use_target(
                next_idx,
                rendered,
                id_to_idx,
                rules,
                &next_inherit,
                visited,
            );
        }
        return false;
    }
    let Some(end_idx) = *closer_idx else {
        return false;
    };
    let mut inert_closers: Vec<usize> = Vec::new();
    let mut hidden_closers: Vec<usize> = Vec::new();
    let mut sub_anc: Vec<(usize, String, BTreeMap<String, String>)> =
        vec![(end_idx, name.clone(), attrs)];
    for (idx, item) in rendered.iter().enumerate().take(end_idx).skip(target_idx + 1) {
        match item {
            RenderedItem::Closing { .. } => {
                inert_closers.retain(|&c| c != idx);
                hidden_closers.retain(|&c| c != idx);
                sub_anc.retain(|&(c, _, _)| c != idx);
            }
            RenderedItem::Element {
                name: cname,
                raw: craw,
                rest_hidden: crest_hidden,
                closer_idx: ccloser,
                ..
            } => {
                let clower = cname.to_ascii_lowercase();
                let cattrs = parse_attributes(craw);
                let mut cur_doc_anc = doc_anc.clone();
                let mut cur_inherit_anc = use_inherit_anc.to_vec();
                for (_, t, a) in &sub_anc {
                    cur_doc_anc.push((t.clone(), a.clone()));
                    cur_inherit_anc.push((t.clone(), a.clone()));
                }
                let hidden_sub = is_subtree_hidden_with_anc(cname, &cattrs, &cur_doc_anc, rules);
                if matches!(
                    clower.as_str(),
                    "defs" | "mask" | "clippath" | "symbol" | "pattern" | "marker" | "filter"
                ) || hidden_sub
                {
                    if let Some(cc) = ccloser {
                        inert_closers.push(*cc);
                    }
                } else if *crest_hidden {
                    if let Some(cc) = ccloser {
                        hidden_closers.push(*cc);
                    }
                } else if inert_closers.is_empty() && hidden_closers.is_empty() {
                    if SHAPE_TAGS.contains(&clower.as_str())
                        && is_painted_shape_with_anc(
                            cname,
                            &cattrs,
                            &cur_doc_anc,
                            &cur_inherit_anc,
                            rules,
                        )
                    {
                        return true;
                    }
                    if clower == "use" {
                        let href = cattrs
                            .get("href")
                            .or_else(|| cattrs.get("xlink:href"))
                            .map(|s| s.trim());
                        if let Some(tid) = href.and_then(|h| h.strip_prefix('#'))
                            && let Some(&next_idx) = id_to_idx.get(tid)
                        {
                            cur_inherit_anc.push((cname.clone(), cattrs.clone()));
                            if is_visible_use_target(
                                next_idx,
                                rendered,
                                id_to_idx,
                                rules,
                                &cur_inherit_anc,
                                visited,
                            ) {
                                return true;
                            }
                        }
                    }
                }
                if let Some(cc) = ccloser {
                    sub_anc.push((*cc, cname.clone(), cattrs));
                }
            }
            RenderedItem::Text(_) => {}
        }
    }
    false
}

fn parse_static_css_rules_from_tokens(tokens: &[Token]) -> Vec<StaticCssRule> {
    const SVG_NS: &str = "http://www.w3.org/2000/svg";
    let mut rules = Vec::new();
    let mut open_stack: Vec<(String, BTreeMap<String, String>)> = Vec::new();
    let mut active_style_name: Option<String> = None;
    let mut style_buf = String::new();

    for tok in tokens {
        match tok {
            Token::Text(t) => {
                if active_style_name.is_some() {
                    style_buf.push_str(t);
                }
            }
            Token::Tag {
                name,
                attributes,
                closing,
                self_closing,
                ..
            } => {
                if *closing {
                    if active_style_name.as_deref() == Some(name.as_str()) {
                        active_style_name = None;
                        if !style_buf.is_empty() {
                            parse_static_css_rules_into(&style_buf, &mut rules);
                            style_buf.clear();
                        }
                    }
                    if let Some(pos) = open_stack.iter().rposition(|(n, _)| n == name) {
                        open_stack.truncate(pos);
                    }
                    continue;
                }
                let attrs = parse_attributes(attributes);
                if !*self_closing {
                    let (prefix_opt, local_name) = match name.split_once(':') {
                        Some((p, l)) => (Some(p), l),
                        None => (None, name.as_str()),
                    };
                    if active_style_name.is_none() && local_name.eq_ignore_ascii_case("style") {
                        let ns_attr_key = prefix_opt.map(|p| format!("xmlns:{p}"));
                        let key = ns_attr_key.as_deref().unwrap_or("xmlns");
                        let mut active_ns: Option<&str> = None;
                        for (_, anc_attrs) in &open_stack {
                            if let Some(u) = anc_attrs.get(key) {
                                active_ns = Some(u.trim());
                            }
                        }
                        if let Some(u) = attrs.get(key) {
                            active_ns = Some(u.trim());
                        }
                        let is_svg_style = match prefix_opt {
                            Some(_) => active_ns == Some(SVG_NS),
                            None => active_ns.is_none_or(|u| u == SVG_NS),
                        };
                        if is_svg_style {
                            active_style_name = Some(name.clone());
                            style_buf.clear();
                        }
                    }
                    open_stack.push((name.clone(), attrs));
                }
            }
        }
    }
    rules
}

fn parse_static_css_items_into(css: &str, rules: &mut Vec<StaticCssRule>) {
    for item in parse_stylesheet_items(css) {
        match item {
            CssSheetItem::QualifiedRule {
                prelude: sel_raw,
                body,
            } => {
                let decls: Vec<(String, String, bool)> = parse_css_decls(body)
                    .into_iter()
                    .filter(|d| !d.name.is_empty() && !d.value.is_empty())
                    .map(|d| (d.name, d.value.to_string(), d.important))
                    .collect();
                if !decls.is_empty() {
                    let selectors: Vec<String> = split_css_selector_list(sel_raw)
                        .into_iter()
                        .map(str::to_string)
                        .collect();
                    if !selectors.is_empty() {
                        rules.push(StaticCssRule { selectors, decls });
                    }
                }
            }
            CssSheetItem::AtRule {
                name,
                prelude,
                block: Some(body),
            } if name.eq_ignore_ascii_case("media")
                && is_unconditional_media_prelude(prelude) =>
            {
                parse_static_css_items_into(body, rules);
            }
            CssSheetItem::AtRule { .. } => {}
        }
    }
}

fn parse_static_css_rules_into(raw_inner: &str, rules: &mut Vec<StaticCssRule>) {
    let no_cdata = strip_xml_comments_and_cdata(raw_inner);
    parse_static_css_items_into(&no_cdata, rules);
}

fn is_inherited_svg_prop_gen(prop: &str) -> bool {
    matches!(
        prop.to_ascii_lowercase().as_str(),
        "fill"
            | "fill-opacity"
            | "fill-rule"
            | "stroke"
            | "stroke-opacity"
            | "stroke-width"
            | "stroke-dasharray"
            | "stroke-dashoffset"
            | "stroke-linecap"
            | "stroke-linejoin"
            | "stroke-miterlimit"
            | "color"
            | "visibility"
    )
}

fn svg_initial_css_prop_value_gen(prop: &str) -> &'static str {
    match prop.to_ascii_lowercase().as_str() {
        "display" => "inline",
        "visibility" => "visible",
        "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity" | "flood-opacity"
        | "stroke-width" => "1",
        "stroke-miterlimit" => "4",
        "fill" | "stop-color" | "flood-color" => "#000000",
        "stroke" | "transform" | "-webkit-transform" | "stroke-dasharray" | "clip-path"
        | "mask" | "filter" => "none",
        "stroke-dashoffset" => "0",
        "stroke-linecap" => "butt",
        "stroke-linejoin" => "miter",
        "fill-rule" | "clip-rule" => "nonzero",
        _ => "unset",
    }
}

fn resolve_effective_prop_with_anc(
    lower_tag: &str,
    attrs: &BTreeMap<String, String>,
    anc_info: &[(String, BTreeMap<String, String>)],
    rules: &[StaticCssRule],
    prop: &str,
) -> String {
    if let Some(v) = resolve_elem_css_prop(lower_tag, attrs, anc_info, rules, prop)
        && !v.eq_ignore_ascii_case("inherit")
    {
        return v;
    }
    if is_inherited_svg_prop_gen(prop) {
        for depth in (0..anc_info.len()).rev() {
            let (ref anc_tag, ref anc_attrs) = anc_info[depth];
            if let Some(v) =
                resolve_elem_css_prop(anc_tag, anc_attrs, &anc_info[..depth], rules, prop)
                && !v.eq_ignore_ascii_case("inherit")
            {
                return v;
            }
        }
    }
    svg_initial_css_prop_value_gen(prop).to_string()
}

fn compensate_newly_activated_style_rules_gen(
    tag: &str,
    lower_tag: &str,
    pre_attrs: &BTreeMap<String, String>,
    orig_anc_info: &[(String, BTreeMap<String, String>)],
    cur_anc_info: &[(String, BTreeMap<String, String>)],
    frozen_props: &[FrozenPropRecord],
    static_css_rules: &[StaticCssRule],
) -> String {
    let resolve_eff = |attrs: &BTreeMap<String, String>,
                       anc: &[(String, BTreeMap<String, String>)],
                       prop: &str|
     -> String {
        if prop.eq_ignore_ascii_case("transform") || prop.eq_ignore_ascii_case("-webkit-transform") {
            match resolve_elem_css_prop_with_origin(lower_tag, attrs, anc, static_css_rules, prop) {
                Some((v, 0)) => {
                    if is_css_identity_transform_keyword(&v) {
                        "none".to_string()
                    } else {
                        svg_transform_to_css_value(&v)
                    }
                }
                Some((v, _)) => v,
                None => "none".to_string(),
            }
        } else {
            resolve_effective_prop_with_anc(lower_tag, attrs, anc, static_css_rules, prop)
        }
    };
    let mut cur_tag = tag.to_string();
    for _ in 0..4 {
        let post_attrs = parse_attributes(&cur_tag);
        let mut changed = false;
        for rule in static_css_rules {
            if !rule
                .selectors
                .iter()
                .any(|s| selector_mentions_attr(s, "style"))
            {
                continue;
            }
            let prev_spec = rule
                .selectors
                .iter()
                .filter_map(|s| {
                    selector_specificity_for_elem(s, lower_tag, pre_attrs, orig_anc_info)
                })
                .max();
            let now_spec = rule
                .selectors
                .iter()
                .filter_map(|s| {
                    selector_specificity_for_elem(s, lower_tag, &post_attrs, cur_anc_info)
                })
                .max();
            if now_spec == prev_spec {
                continue;
            }
            for (prop, _, rule_imp) in &rule.decls {
                if frozen_props
                    .iter()
                    .any(|r| r.attr_name.eq_ignore_ascii_case(prop))
                {
                    if now_spec > prev_spec && *rule_imp {
                        let latest_attrs = parse_attributes(&cur_tag);
                        if let Some((existing_val, existing_imp)) =
                            inline_style_prop_with_important(&latest_attrs, prop)
                            && !existing_imp
                        {
                            cur_tag = set_inline_style_prop(&cur_tag, prop, &existing_val, true);
                            changed = true;
                        }
                    }
                    continue;
                }
                // R37-07 / R38-07: Only compensate when the element's effective cascaded value of
                // `prop` actually changed, comparing case-sensitively so SVG fragment refs
                // (`url(#g)` vs `url(#G)`) and CSS custom properties are never conflated.
                let orig_val = resolve_eff(pre_attrs, orig_anc_info, prop);
                let cur_val = resolve_eff(&post_attrs, cur_anc_info, prop);
                if orig_val.trim() == cur_val.trim() {
                    continue;
                }
                let need_imp = resolve_stylesheet_only_css_prop_with_important(
                    lower_tag,
                    &post_attrs,
                    cur_anc_info,
                    static_css_rules,
                    prop,
                )
                .is_some_and(|(_, imp)| imp);
                let latest_attrs = parse_attributes(&cur_tag);
                if inline_style_prop_with_important(&latest_attrs, prop)
                    .is_some_and(|(v, imp)| v.trim() == orig_val.trim() && imp == need_imp)
                {
                    continue;
                }
                cur_tag = set_inline_style_prop(&cur_tag, prop, &orig_val, need_imp);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    cur_tag
}

fn resolve_stylesheet_only_css_prop_with_important(
    lower_tag: &str,
    attrs: &BTreeMap<String, String>,
    ancestors: &[(String, BTreeMap<String, String>)],
    rules: &[StaticCssRule],
    prop: &str,
) -> Option<(String, bool)> {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    struct Prio {
        important: bool,
        spec: (u16, u16, u16),
        order: usize,
        decl_idx: usize,
    }
    let mut best: Option<(String, Prio)> = None;
    for (rule_idx, rule) in rules.iter().enumerate() {
        let Some(spec) = rule
            .selectors
            .iter()
            .filter_map(|sel| selector_specificity_for_elem(sel, lower_tag, attrs, ancestors))
            .max()
        else {
            continue;
        };
        for (decl_idx, (p, v, imp)) in rule.decls.iter().enumerate() {
            if css_prop_eq(p, prop) {
                let t = v.trim();
                let prio = Prio {
                    important: *imp,
                    spec,
                    order: rule_idx,
                    decl_idx,
                };
                if !t.is_empty() && best.as_ref().is_none_or(|(_, cur)| prio >= *cur) {
                    best = Some((t.to_string(), prio));
                }
            }
        }
    }
    best.map(|(v, p)| (v, p.important))
}

fn resolve_stylesheet_only_css_prop(
    lower_tag: &str,
    attrs: &BTreeMap<String, String>,
    ancestors: &[(String, BTreeMap<String, String>)],
    rules: &[StaticCssRule],
    prop: &str,
) -> Option<String> {
    resolve_stylesheet_only_css_prop_with_important(lower_tag, attrs, ancestors, rules, prop)
        .map(|(v, _)| v)
}

fn resolve_elem_css_prop_with_origin(
    lower_tag: &str,
    attrs: &BTreeMap<String, String>,
    ancestors: &[(String, BTreeMap<String, String>)],
    rules: &[StaticCssRule],
    prop: &str,
) -> Option<(String, u8)> {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    struct Prio {
        important: bool,
        origin: u8,
        spec: (u16, u16, u16),
        order: usize,
        decl_idx: usize,
    }
    let mut best: Option<(String, Prio)> = None;
    let mut assign = |val: &str, prio: Prio| {
        let t = val.trim();
        if !t.is_empty() && best.as_ref().is_none_or(|(_, cur)| prio >= *cur) {
            best = Some((t.to_string(), prio));
        }
    };
    if !prop.starts_with("--")
        && let Some((_, v)) = attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(prop))
    {
        assign(
            v,
            Prio {
                important: false,
                origin: 0,
                spec: (0, 0, 0),
                order: 0,
                decl_idx: 0,
            },
        );
    }
    for (rule_idx, rule) in rules.iter().enumerate() {
        let Some(spec) = rule
            .selectors
            .iter()
            .filter_map(|sel| selector_specificity_for_elem(sel, lower_tag, attrs, ancestors))
            .max()
        else {
            continue;
        };
        for (decl_idx, (p, v, imp)) in rule.decls.iter().enumerate() {
            if css_prop_eq(p, prop) {
                assign(
                    v,
                    Prio {
                        important: *imp,
                        origin: 1,
                        spec,
                        order: rule_idx,
                        decl_idx,
                    },
                );
            }
        }
    }
    if let Some(style) = attrs.get("style") {
        for (decl_idx, decl) in parse_css_decls(style).into_iter().enumerate() {
            if css_prop_eq(&decl.name, prop) {
                assign(
                    decl.value,
                    Prio {
                        important: decl.important,
                        origin: 2,
                        spec: (0, 0, 0),
                        order: 0,
                        decl_idx,
                    },
                );
            }
        }
    }
    best.map(|(v, p)| (v, p.origin))
}

fn resolve_elem_css_prop(
    lower_tag: &str,
    attrs: &BTreeMap<String, String>,
    ancestors: &[(String, BTreeMap<String, String>)],
    rules: &[StaticCssRule],
    prop: &str,
) -> Option<String> {
    resolve_elem_css_prop_with_origin(lower_tag, attrs, ancestors, rules, prop).map(|(v, _)| v)
}

fn inline_style_prop_with_important(
    attrs: &BTreeMap<String, String>,
    prop: &str,
) -> Option<(String, bool)> {
    let style = attrs.get("style")?;
    let mut normal: Option<String> = None;
    let mut important: Option<String> = None;
    for decl in parse_css_decls(style) {
        if css_prop_eq(&decl.name, prop) && !decl.value.is_empty() {
            if decl.important {
                important = Some(decl.value.to_string());
            } else {
                normal = Some(decl.value.to_string());
            }
        }
    }
    important
        .map(|v| (v, true))
        .or_else(|| normal.map(|v| (v, false)))
}

fn inline_style_prop(attrs: &BTreeMap<String, String>, prop: &str) -> Option<String> {
    inline_style_prop_with_important(attrs, prop).map(|(v, _)| v)
}

fn set_inline_style_prop(tag: &str, prop: &str, new_val: &str, important: bool) -> String {
    let stripped = remove_inline_style_prop(tag, prop);
    let suffix = if important { " !important" } else { "" };
    let new_decl = format!("{prop}:{new_val}{suffix}");
    if let Some(span) = find_xml_attr_span(&stripped, "style") {
        let raw_inner = &stripped[span.val_inner_start..span.val_inner_end];
        let decoded = decode_xml_entities(raw_inner);
        let inner = decoded.trim().trim_end_matches(';');
        let combined = if inner.is_empty() {
            new_decl
        } else {
            format!("{inner};{new_decl}")
        };
        let encoded = format!("\"{}\"", escape_attribute(&combined));
        format!(
            "{}{}{}",
            &stripped[..span.val_token_start],
            encoded,
            &stripped[span.attr_end..]
        )
    } else {
        set_attribute(&stripped, "style", &new_decl)
    }
}

fn svg_single_transform_to_css(name: &str, inner: &str, raw_fn: &str) -> String {
    let args: Vec<&str> = inner
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    match name.to_ascii_lowercase().as_str() {
        "rotate" => match args.as_slice() {
            [a] => {
                let deg = a.parse::<f64>().ok().map(format_transform_num);
                format!("rotate({}deg)", deg.as_deref().unwrap_or(a))
            }
            [a, cx, cy] => {
                if let (Ok(ang), Ok(x), Ok(y)) =
                    (a.parse::<f64>(), cx.parse::<f64>(), cy.parse::<f64>())
                    && ang.is_finite()
                    && x.is_finite()
                    && y.is_finite()
                {
                    let ang_s = format_transform_num(ang);
                    if x == 0.0 && y == 0.0 {
                        format!("rotate({ang_s}deg)")
                    } else {
                        format!(
                            "translate({}px, {}px) rotate({ang_s}deg) translate({}px, {}px)",
                            format_transform_num(x),
                            format_transform_num(y),
                            format_transform_num(-x),
                            format_transform_num(-y),
                        )
                    }
                } else {
                    raw_fn.to_string()
                }
            }
            _ => raw_fn.to_string(),
        },
        "translate" => match args.as_slice() {
            [x] => format!("translate({x}px)"),
            [x, y] => format!("translate({x}px, {y}px)"),
            _ => raw_fn.to_string(),
        },
        "scale" => match args.as_slice() {
            [sx] => format!("scale({sx})"),
            [sx, sy] => format!("scale({sx}, {sy})"),
            _ => raw_fn.to_string(),
        },
        "skewx" if args.len() == 1 => format!("skewX({}deg)", args[0]),
        "skewy" if args.len() == 1 => format!("skewY({}deg)", args[0]),
        "matrix" if args.len() == 6 => format!("matrix({})", args.join(", ")),
        _ => raw_fn.to_string(),
    }
}

fn svg_transform_to_css_value(svg_tf: &str) -> String {
    let trimmed = svg_tf.trim();
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let fn_start = i;
        while i < bytes.len() && bytes[i] != b'(' {
            i += 1;
        }
        if i >= bytes.len() {
            return trimmed.to_string();
        }
        let name = trimmed[fn_start..i].trim();
        let inner_start = i + 1;
        let mut depth = 1usize;
        i += 1;
        while i < bytes.len() && depth > 0 {
            match bytes[i] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        if depth != 0 {
            return trimmed.to_string();
        }
        let inner = &trimmed[inner_start..i - 1];
        let raw_fn = &trimmed[fn_start..i];
        out.push(svg_single_transform_to_css(name, inner, raw_fn));
    }
    if out.is_empty() {
        trimmed.to_string()
    } else {
        out.join(" ")
    }
}

fn is_css_presentation_prop_gen(prop: &str) -> bool {
    matches!(
        prop.to_ascii_lowercase().as_str(),
        "opacity"
            | "fill"
            | "fill-opacity"
            | "fill-rule"
            | "stroke"
            | "stroke-opacity"
            | "stroke-width"
            | "stroke-dasharray"
            | "stroke-dashoffset"
            | "stroke-linecap"
            | "stroke-linejoin"
            | "stroke-miterlimit"
            | "color"
            | "display"
            | "visibility"
            | "stop-color"
            | "stop-opacity"
            | "transform"
            | "transform-origin"
    )
}

fn mul_affine_2d(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn is_css_identity_transform_keyword(val: &str) -> bool {
    let t = val.trim();
    t.is_empty()
        || t.eq_ignore_ascii_case("none")
        || t.eq_ignore_ascii_case("initial")
        || t.eq_ignore_ascii_case("unset")
        || t.eq_ignore_ascii_case("revert")
        || t.eq_ignore_ascii_case("revert-layer")
}

fn resolve_css_transform_base(
    raw_val: &str,
    anc_info: &[(String, BTreeMap<String, String>)],
    static_css_rules: &[StaticCssRule],
) -> Option<String> {
    let trimmed = raw_val.trim();
    if is_css_identity_transform_keyword(trimmed) {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("inherit") {
        let Some((parent_tag, parent_attrs)) = anc_info.last() else {
            return None;
        };
        let parent_anc = &anc_info[..anc_info.len() - 1];
        let (parent_tf, origin) = resolve_elem_css_prop_with_origin(
            parent_tag,
            parent_attrs,
            parent_anc,
            static_css_rules,
            "transform",
        )
        .or_else(|| {
            resolve_elem_css_prop_with_origin(
                parent_tag,
                parent_attrs,
                parent_anc,
                static_css_rules,
                "-webkit-transform",
            )
        })?;
        let resolved = resolve_css_transform_base(&parent_tf, parent_anc, static_css_rules)?;
        // R35-09: Convert inherited SVG XML `transform` presentation attribute to valid CSS syntax.
        return Some(if origin == 0 {
            svg_transform_to_css_value(&resolved)
        } else {
            resolved
        });
    }
    Some(trimmed.to_string())
}

fn eval_svg_transform_matrix(svg_tf: &str) -> Option<[f64; 6]> {
    let trimmed = svg_tf.trim();
    if is_css_identity_transform_keyword(trimmed) {
        return Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut mat = [1.0_f64, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut saw_any = false;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && bytes[i] != b'(' {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let name = trimmed[name_start..i].trim();
        let inner_start = i + 1;
        let mut depth = 1usize;
        i += 1;
        while i < bytes.len() && depth > 0 {
            match bytes[i] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        if depth != 0 {
            return None;
        }
        let inner = &trimmed[inner_start..i - 1];
        let args: Option<Vec<f64>> = inner
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect();
        let args = args?;
        let step = match name.to_ascii_lowercase().as_str() {
            "translate" => match args.as_slice() {
                [tx] => [1.0, 0.0, 0.0, 1.0, *tx, 0.0],
                [tx, ty] => [1.0, 0.0, 0.0, 1.0, *tx, *ty],
                _ => return None,
            },
            "scale" => match args.as_slice() {
                [sx] => [*sx, 0.0, 0.0, *sx, 0.0, 0.0],
                [sx, sy] => [*sx, 0.0, 0.0, *sy, 0.0, 0.0],
                _ => return None,
            },
            "rotate" => match args.as_slice() {
                [deg] => {
                    let (s, c) = libm::sincos(deg.to_radians());
                    [c, s, -s, c, 0.0, 0.0]
                }
                [deg, cx, cy] => {
                    let (s, c) = libm::sincos(deg.to_radians());
                    mul_affine_2d(
                        mul_affine_2d([1.0, 0.0, 0.0, 1.0, *cx, *cy], [c, s, -s, c, 0.0, 0.0]),
                        [1.0, 0.0, 0.0, 1.0, -cx, -cy],
                    )
                }
                _ => return None,
            },
            "skewx" if args.len() == 1 => {
                [1.0, 0.0, libm::tan(args[0].to_radians()), 1.0, 0.0, 0.0]
            }
            "skewy" if args.len() == 1 => {
                [1.0, libm::tan(args[0].to_radians()), 0.0, 1.0, 0.0, 0.0]
            }
            "matrix" if args.len() == 6 => [args[0], args[1], args[2], args[3], args[4], args[5]],
            _ => return None,
        };
        mat = mul_affine_2d(mat, step);
        saw_any = true;
    }
    saw_any.then_some(mat)
}

fn is_strict_identity_svg_transform(svg_tf: &str) -> bool {
    let Some(m) = eval_svg_transform_matrix(svg_tf) else {
        return false;
    };
    (m[0] - 1.0).abs() < 1e-6
        && m[1].abs() < 1e-6
        && m[2].abs() < 1e-6
        && (m[3] - 1.0).abs() < 1e-6
        && m[4].abs() < 1e-6
        && m[5].abs() < 1e-6
}

fn stylesheet_may_declare_prop(
    static_css_rules: &[StaticCssRule],
    prop: &str,
    lower_tag: &str,
    attrs: &BTreeMap<String, String>,
    post_freeze_attrs: Option<&BTreeMap<String, String>>,
    anc_info: &[(String, BTreeMap<String, String>)],
) -> bool {
    static_css_rules.iter().any(|rule| {
        let declares = rule.decls.iter().any(|(p, _, _)| {
            p.eq_ignore_ascii_case(prop)
                || (prop.eq_ignore_ascii_case("transform")
                    && p.eq_ignore_ascii_case("-webkit-transform"))
        });
        if !declares {
            return false;
        }
        rule.selectors.iter().any(|sel| {
            // Fail closed on selectors requiring sibling context or dynamic/unsupported syntax
            // so inline CSS cascade priority is never dropped.
            if selector_requires_siblings_or_unsupported(sel) {
                return true;
            }
            selector_specificity_for_elem(sel, lower_tag, attrs, anc_info).is_some()
                || post_freeze_attrs.is_some_and(|post| {
                    selector_specificity_for_elem(sel, lower_tag, post, anc_info).is_some()
                })
        })
    })
}

fn effective_elem_prop(attrs: &BTreeMap<String, String>, prop: &str) -> Option<String> {
    inline_style_prop(attrs, prop).or_else(|| {
        attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(prop))
            .map(|(_, v)| v.trim().to_string())
    })
}

fn remove_inline_style_prop(tag: &str, prop: &str) -> String {
    let Some(span) = find_xml_attr_span(tag, "style") else {
        return tag.to_string();
    };
    let raw_inner = &tag[span.val_inner_start..span.val_inner_end];
    let decoded = decode_xml_entities(raw_inner);
    let kept: Vec<&str> = parse_css_decls(&decoded)
        .into_iter()
        .filter(|d| !css_prop_eq(&d.name, prop))
        .map(|d| d.raw)
        .collect();
    if kept.is_empty() {
        return format!("{}{}", &tag[..span.ws_start], &tag[span.attr_end..]);
    }
    let encoded = format!("\"{}\"", escape_attribute(&kept.join(";")));
    format!(
        "{}{}{}",
        &tag[..span.val_token_start],
        encoded,
        &tag[span.attr_end..]
    )
}

fn neutralize_hidden_inline_style(tag: &str) -> String {
    static SCALE0: OnceLock<Regex> = OnceLock::new();
    let Some(span) = find_xml_attr_span(tag, "style") else {
        return tag.to_string();
    };
    let scale0 = SCALE0
        .get_or_init(|| Regex::new(r"(?i)scale\s*\(\s*0(?:\s*[ ,]\s*0)?\s*\)").unwrap());
    let raw_inner = &tag[span.val_inner_start..span.val_inner_end];
    let decoded = decode_xml_entities(raw_inner);
    let mut out_decls: Vec<String> = Vec::new();
    for decl in parse_css_decls(&decoded) {
        let prop = decl.name.as_str();
        let val = decl.value;
        let imp_suffix = if decl.important { " !important" } else { "" };
        if (prop == "opacity"
            || prop == "fill-opacity"
            || prop == "stroke-opacity"
            || prop == "stop-opacity")
            && parse_opacity(val).is_some_and(|o| o <= 0.0)
        {
            out_decls.push(format!("{prop}:1{imp_suffix}"));
        } else if prop == "display" && val.eq_ignore_ascii_case("none") {
            out_decls.push(format!("{prop}:inline{imp_suffix}"));
        } else if prop == "visibility"
            && (val.eq_ignore_ascii_case("hidden") || val.eq_ignore_ascii_case("collapse"))
        {
            out_decls.push(format!("{prop}:visible{imp_suffix}"));
        } else if prop == "transform" && scale0.is_match(val) {
            let rep = scale0.replace_all(val, "scale(1)");
            out_decls.push(format!("{prop}:{rep}{imp_suffix}"));
        } else {
            out_decls.push(decl.raw.to_string());
        }
    }
    if out_decls.is_empty() {
        return format!("{}{}", &tag[..span.ws_start], &tag[span.attr_end..]);
    }
    let encoded = format!("\"{}\"", escape_attribute(&out_decls.join(";")));
    format!(
        "{}{}{}",
        &tag[..span.val_token_start],
        encoded,
        &tag[span.attr_end..]
    )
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
    static_css_rules: &[StaticCssRule],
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
    let base_owned = effective_elem_prop(&parent_attrs, &attr_name);
    let base = base_owned.as_deref();

    let candidates = animation_candidates(&attributes, base, transform_animation, anim_type);
    if candidates.is_empty() {
        return;
    }

    let indefinite = attributes
        .get("repeatCount")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("indefinite"));

    let parent_lower_tag = match &rendered[parent_idx] {
        RenderedItem::Element { name, .. } => name.clone(),
        _ => String::new(),
    };
    let parent_anc_info: Vec<(String, BTreeMap<String, String>)> = stack[..stack.len() - 1]
        .iter()
        .filter_map(|&idx| match &rendered[idx] {
            RenderedItem::Element { name, raw, .. } => {
                Some((name.clone(), parse_attributes(raw)))
            }
            _ => None,
        })
        .collect();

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
        let inline_orig = inline_style_prop_with_important(&parent_attrs, &attr_name);
        let mut post_attrs = parent_attrs.clone();
        post_attrs.insert(attr_name.clone(), "0".to_string());
        let has_competing = stylesheet_may_declare_prop(
            static_css_rules,
            &attr_name,
            &parent_lower_tag,
            &parent_attrs,
            Some(&post_attrs),
            &parent_anc_info,
        );
        let preserve_inline =
            has_competing || inline_orig.as_ref().is_some_and(|(_, is_imp)| *is_imp);
        if let RenderedItem::Element {
            ref mut raw,
            ref mut rest_hidden,
            ref mut frozen_props,
            ..
        } = rendered[parent_idx]
        {
            *rest_hidden = true;
            let is_imp = inline_orig.is_some_and(|(_, imp)| imp);
            frozen_props.retain(|r| !r.attr_name.eq_ignore_ascii_case(&attr_name));
            frozen_props.push(FrozenPropRecord {
                attr_name: attr_name.clone(),
                css_val: "0".to_string(),
                transform_ops: Vec::new(),
                had_inline_important: is_imp,
                orig_xml_transform: None,
            });
            if preserve_inline {
                let with_style = set_inline_style_prop(raw, &attr_name, "0", is_imp);
                *raw = if parent_attrs.keys().any(|k| k.eq_ignore_ascii_case(&attr_name)) {
                    set_attribute(&with_style, &attr_name, "0")
                } else {
                    with_style
                };
            } else {
                let stripped = remove_inline_style_prop(raw, &attr_name);
                *raw = set_attribute(&stripped, &attr_name, "0");
            }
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
        let inline_orig = inline_style_prop_with_important(&parent_attrs, &attr_name);
        let mut post_attrs = parent_attrs.clone();
        post_attrs.insert(attr_name.clone(), "none".to_string());
        let has_competing = stylesheet_may_declare_prop(
            static_css_rules,
            &attr_name,
            &parent_lower_tag,
            &parent_attrs,
            Some(&post_attrs),
            &parent_anc_info,
        );
        let preserve_inline =
            has_competing || inline_orig.as_ref().is_some_and(|(_, is_imp)| *is_imp);
        if let RenderedItem::Element {
            ref mut raw,
            ref mut frozen_props,
            ..
        } = rendered[parent_idx]
        {
            let is_imp = inline_orig.is_some_and(|(_, imp)| imp);
            frozen_props.retain(|r| !r.attr_name.eq_ignore_ascii_case(&attr_name));
            frozen_props.push(FrozenPropRecord {
                attr_name: attr_name.clone(),
                css_val: "none".to_string(),
                transform_ops: Vec::new(),
                had_inline_important: is_imp,
                orig_xml_transform: None,
            });
            if preserve_inline {
                let with_style = set_inline_style_prop(raw, &attr_name, "none", is_imp);
                *raw = if parent_attrs.keys().any(|k| k.eq_ignore_ascii_case(&attr_name)) {
                    set_attribute(&with_style, &attr_name, "none")
                } else {
                    with_style
                };
            } else {
                let stripped = remove_inline_style_prop(raw, &attr_name);
                *raw = set_attribute(&stripped, &attr_name, "none");
            }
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

    let raw_chosen_value = value.clone();
    let orig_xml_tf = parent_attrs.get("transform").cloned();
    let is_sum_transform =
        transform_animation && attributes.get("additive").map(String::as_str) == Some("sum");
    let mut keep_inline_transform = false;
    let mut write_inline_prop: Option<(String, bool)> = None;
    let mut recorded_inline_imp = false;
    let mut post_attrs = parent_attrs.clone();
    post_attrs.insert(attr_name.clone(), value.clone());
    if transform_animation {
        let is_sum = is_sum_transform;
        let inline_tf_orig = inline_style_prop_with_important(&parent_attrs, "transform");
        let has_competing_css_tf = stylesheet_may_declare_prop(
            static_css_rules,
            "transform",
            &parent_lower_tag,
            &parent_attrs,
            Some(&post_attrs),
            &parent_anc_info,
        );
        if let Some((inline_tf, inline_important)) = inline_tf_orig {
            recorded_inline_imp = inline_important;
            let resolved_inline =
                resolve_css_transform_base(&inline_tf, &parent_anc_info, static_css_rules);
            if inline_important || has_competing_css_tf {
                // Preserve inline CSS cascade origin (and `!important`) so a lower-specificity
                // stylesheet `transform` rule cannot override the frozen pose.
                let css_anim = svg_transform_to_css_value(&value);
                let composed = if is_sum && let Some(ref base_css) = resolved_inline {
                    format!("{base_css} {css_anim}")
                } else {
                    css_anim
                };
                write_inline_prop = Some((composed, inline_important));
            } else if is_sum && let Some(ref base_css) = resolved_inline {
                if let Some(svg_current) = css_transform_to_svg_attr(base_css) {
                    value = format!("{svg_current} {value}");
                } else {
                    // Preserve unconvertible CSS inline transform (e.g. `calc(50% + 6px)`) rather than
                    // deleting it and writing malformed XML `transform`.
                    keep_inline_transform = true;
                }
            }
        } else if has_competing_css_tf {
            let css_anim = svg_transform_to_css_value(&value);
            if is_sum {
                let stylesheet_tf_raw = resolve_stylesheet_only_css_prop(
                    &parent_lower_tag,
                    &parent_attrs,
                    &parent_anc_info,
                    static_css_rules,
                    "transform",
                )
                .or_else(|| {
                    resolve_stylesheet_only_css_prop(
                        &parent_lower_tag,
                        &parent_attrs,
                        &parent_anc_info,
                        static_css_rules,
                        "-webkit-transform",
                    )
                });
                match stylesheet_tf_raw {
                    Some(ref raw_ss) => {
                        if let Some(css_base) =
                            resolve_css_transform_base(raw_ss, &parent_anc_info, static_css_rules)
                        {
                            write_inline_prop = Some((format!("{css_base} {css_anim}"), false));
                        } else {
                            // Explicit stylesheet `none`/`initial`/`unset`/`revert` overrides XML `transform`;
                            // do not resurrect the overridden XML presentation attribute.
                            write_inline_prop = Some((css_anim, false));
                        }
                    }
                    None => {
                        if let Some(xml_tf) = parent_attrs
                            .get("transform")
                            .and_then(|s| {
                                resolve_css_transform_base(s, &parent_anc_info, static_css_rules)
                            })
                        {
                            write_inline_prop = Some((
                                format!("{} {css_anim}", svg_transform_to_css_value(&xml_tf)),
                                false,
                            ));
                        } else if is_strict_identity_svg_transform(&value) {
                            keep_inline_transform = true;
                        } else {
                            write_inline_prop = Some((css_anim, false));
                        }
                    }
                }
            } else {
                write_inline_prop = Some((css_anim, false));
            }
        } else if is_sum
            && let Some(xml_tf) = parent_attrs
                .get("transform")
                .and_then(|s| resolve_css_transform_base(s, &parent_anc_info, static_css_rules))
        {
            value = format!("{xml_tf} {value}");
        }
    } else {
        let inline_orig = inline_style_prop_with_important(&parent_attrs, &attr_name);
        let inline_important = inline_orig.as_ref().is_some_and(|(_, imp)| *imp);
        recorded_inline_imp = inline_important;
        let has_competing = stylesheet_may_declare_prop(
            static_css_rules,
            &attr_name,
            &parent_lower_tag,
            &parent_attrs,
            Some(&post_attrs),
            &parent_anc_info,
        );
        if inline_important
            || (has_competing && (inline_orig.is_some() || is_css_presentation_prop_gen(&attr_name)))
        {
            let css_val = if attr_name.eq_ignore_ascii_case("transform") {
                svg_transform_to_css_value(&value)
            } else {
                value.clone()
            };
            write_inline_prop = Some((css_val, inline_important));
        }
    }

    if let RenderedItem::Element {
        ref mut raw,
        ref mut rest_hidden,
        ref mut d_animated,
        ref mut dash_reveal_frozen,
        ref mut dash_inherited,
        ref mut frozen_props,
        ..
    } = rendered[parent_idx]
    {
        let record_frozen_prop =
            |frozen_props: &mut Vec<FrozenPropRecord>, css_val: String, is_imp: bool| {
                if transform_animation
                    && is_sum_transform
                    && let Some(existing) = frozen_props
                        .iter_mut()
                        .find(|r| r.attr_name.eq_ignore_ascii_case(&attr_name))
                {
                    existing.css_val = css_val;
                    existing.transform_ops.push((true, raw_chosen_value.clone()));
                    existing.had_inline_important |= is_imp;
                    return;
                }
                frozen_props.retain(|r| !r.attr_name.eq_ignore_ascii_case(&attr_name));
                frozen_props.push(FrozenPropRecord {
                    attr_name: attr_name.clone(),
                    css_val,
                    transform_ops: if transform_animation {
                        vec![(is_sum_transform, raw_chosen_value.clone())]
                    } else {
                        Vec::new()
                    },
                    had_inline_important: is_imp,
                    orig_xml_transform: orig_xml_tf.clone(),
                });
            };
        if let Some((css_val, is_imp)) = write_inline_prop {
            *raw = set_inline_style_prop(raw, &attr_name, &css_val, is_imp);
            record_frozen_prop(frozen_props, css_val, is_imp);
        } else if !keep_inline_transform {
            let stripped = remove_inline_style_prop(raw, &attr_name);
            *raw = set_attribute(&stripped, &attr_name, &value);
            let css_val = if attr_name.eq_ignore_ascii_case("transform") {
                svg_transform_to_css_value(&value)
            } else {
                value.clone()
            };
            record_frozen_prop(frozen_props, css_val, recorded_inline_imp);
        }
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

fn parse_css_scalar_token(tok: &str, expect_angle: bool) -> Option<f64> {
    let t = tok.trim();
    if t.is_empty() {
        return None;
    }
    let b = t.as_bytes();
    if expect_angle {
        if b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b"turn") {
            return t[..b.len() - 4]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| v * 360.0);
        }
        if b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b"grad") {
            return t[..b.len() - 4]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| v * 0.9);
        }
        if b.len() >= 3 && b[b.len() - 3..].eq_ignore_ascii_case(b"deg") {
            return t[..b.len() - 3]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite());
        }
        if b.len() >= 3 && b[b.len() - 3..].eq_ignore_ascii_case(b"rad") {
            return t[..b.len() - 3]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(f64::to_degrees);
        }
        return t.parse::<f64>().ok().filter(|v| v.is_finite());
    }
    if b.len() >= 2 && b[b.len() - 2..].eq_ignore_ascii_case(b"px") {
        return t[..b.len() - 2]
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite());
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn eval_simple_css_calc(expr: &str, expect_angle: bool) -> Option<f64> {
    let s = expr.trim();
    if s.is_empty() {
        return None;
    }
    // Strip outer balanced parentheses if wrapping the entire expression.
    if s.starts_with('(') && s.ends_with(')') {
        let mut depth = 0i32;
        let mut wraps_all = true;
        for (i, ch) in s.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i + 1 < s.len() {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all && depth == 0 {
            return eval_simple_css_calc(&s[1..s.len() - 1], expect_angle);
        }
    }
    // Strip `calc(...)` wrapper only when its opening `(` matches the final `)`.
    if s.len() >= 6 && s.as_bytes()[..5].eq_ignore_ascii_case(b"calc(") && s.ends_with(')') {
        let mut depth = 0i32;
        let mut wraps_all = true;
        for (i, ch) in s[4..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && 4 + i + 1 < s.len() {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all && depth == 0 {
            return eval_simple_css_calc(&s[5..s.len() - 1], expect_angle);
        }
    }
    // Find rightmost top-level `+` or `-` (with surrounding whitespace per CSS calc syntax).
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut add_pos: Option<(usize, u8)> = None;
    let mut mul_pos: Option<(usize, u8)> = None;
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            b'+' | b'-'
                if depth == 0
                    && i > 0
                    && i + 1 < bytes.len()
                    && bytes[i - 1].is_ascii_whitespace()
                    && bytes[i + 1].is_ascii_whitespace() =>
            {
                add_pos = Some((i, bytes[i]));
            }
            b'*' | b'/' if depth == 0 && i > 0 && i + 1 < bytes.len() => {
                mul_pos = Some((i, bytes[i]));
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    if let Some((pos, op)) = add_pos {
        let lhs = eval_simple_css_calc(&s[..pos], expect_angle)?;
        let rhs = eval_simple_css_calc(&s[pos + 1..], expect_angle)?;
        let res = if op == b'+' { lhs + rhs } else { lhs - rhs };
        return res.is_finite().then_some(res);
    }
    if let Some((pos, op)) = mul_pos {
        let lhs = eval_simple_css_calc(&s[..pos], expect_angle)?;
        let rhs = eval_simple_css_calc(&s[pos + 1..], false)?;
        let res = if op == b'*' {
            lhs * rhs
        } else if rhs.abs() > 1e-12 {
            lhs / rhs
        } else {
            return None;
        };
        return res.is_finite().then_some(res);
    }
    parse_css_scalar_token(s, expect_angle)
}

fn split_balanced_transform_args(inner: &str) -> Option<Vec<&str>> {
    let mut args: Vec<&str> = Vec::new();
    let bytes = inner.as_bytes();
    let mut depth = 0i32;
    let mut start: Option<usize> = None;
    for i in 0..bytes.len() {
        let b = bytes[i];
        match b {
            b'(' => {
                if start.is_none() {
                    start = Some(i);
                }
                depth += 1;
            }
            b')' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            b',' | b' ' | b'\t' | b'\n' | b'\r' if depth == 0 => {
                if let Some(s) = start.take() {
                    args.push(&inner[s..i]);
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(i);
                }
            }
        }
    }
    if depth != 0 {
        return None;
    }
    if let Some(s) = start {
        args.push(&inner[s..]);
    }
    Some(args)
}

fn format_transform_num(value: f64) -> String {
    if !value.is_finite() || value == 0.0 {
        return "0".to_string();
    }
    let s = value.to_string();
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

fn css_transform_to_svg_attr(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let mut parts: Vec<String> = Vec::new();
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
        {
            i += 1;
        }
        let name = &raw[name_start..i];
        if name.is_empty() {
            return None;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'(' {
            return None;
        }
        let inner_start = i + 1;
        let mut depth = 1i32;
        i += 1;
        while i < bytes.len() && depth > 0 {
            match bytes[i] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        if depth != 0 {
            return None;
        }
        let inner = &raw[inner_start..i - 1];
        let lower = name.to_ascii_lowercase();
        let raw_args = split_balanced_transform_args(inner)?;
        if raw_args.is_empty() {
            return None;
        }
        let mut args: Vec<String> = Vec::with_capacity(raw_args.len());
        for (idx, tok) in raw_args.into_iter().enumerate() {
            let is_angle = matches!(lower.as_str(), "skewx" | "skewy")
                || (matches!(lower.as_str(), "rotate" | "rotatez") && idx == 0);
            let val = eval_simple_css_calc(tok, is_angle)?;
            args.push(format_transform_num(val));
        }
        match lower.as_str() {
            "translatex" if args.len() == 1 => parts.push(format!("translate({} 0)", args[0])),
            "translatey" if args.len() == 1 => parts.push(format!("translate(0 {})", args[0])),
            "translate" if args.len() == 1 || args.len() == 2 => {
                parts.push(format!("translate({})", args.join(" ")));
            }
            "scalex" if args.len() == 1 => parts.push(format!("scale({} 1)", args[0])),
            "scaley" if args.len() == 1 => parts.push(format!("scale(1 {})", args[0])),
            "scale" if args.len() == 1 || args.len() == 2 => {
                parts.push(format!("scale({})", args.join(" ")));
            }
            "rotate" | "rotatez" if args.len() == 1 || args.len() == 3 => {
                parts.push(format!("rotate({})", args.join(" ")));
            }
            "skewx" if args.len() == 1 => parts.push(format!("skewX({})", args[0])),
            "skewy" if args.len() == 1 => parts.push(format!("skewY({})", args[0])),
            "matrix" if args.len() == 6 => parts.push(format!("matrix({})", args.join(" "))),
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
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

fn parse_length(value: &str) -> Option<f64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(?:%|px|pt|pc|mm|cm|in|q|em|rem|ex|ch|vw|vh|vmin|vmax)?$").unwrap()
    });
    let cap = re.captures(value.trim())?;
    cap[1].parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_opacity(value: &str) -> Option<f64> {
    let parsed = parse_number(value)?;
    if value.trim().ends_with('%') {
        Some(parsed / 100.0)
    } else {
        Some(parsed)
    }
}

fn decode_xml_char_ref_at(raw: &str, amp_idx: usize) -> Option<(char, usize)> {
    let bytes = raw.as_bytes();
    if bytes.get(amp_idx) != Some(&b'&') {
        return None;
    }
    let rest = &raw[amp_idx + 1..];
    if let Some(num_rest) = rest.strip_prefix('#') {
        let (is_hex, digits_start_rel) =
            if num_rest.starts_with('x') || num_rest.starts_with('X') {
                (true, 1usize)
            } else {
                (false, 0usize)
            };
        let digits_slice = &num_rest[digits_start_rel..];
        let dbytes = digits_slice.as_bytes();
        let mut len = 0usize;
        while len < dbytes.len()
            && if is_hex {
                dbytes[len].is_ascii_hexdigit()
            } else {
                dbytes[len].is_ascii_digit()
            }
        {
            len += 1;
        }
        if len == 0 || dbytes.get(len) != Some(&b';') {
            return None;
        }
        let end_idx = amp_idx + 1 + 1 + digits_start_rel + len + 1;
        let trimmed = digits_slice[..len].trim_start_matches('0');
        let max_sig_digits = if is_hex { 6 } else { 7 };
        if trimmed.is_empty() || trimmed.len() > max_sig_digits {
            return None;
        }
        let code = u32::from_str_radix(trimmed, if is_hex { 16 } else { 10 }).ok()?;
        let is_xml_char = matches!(
            code,
            0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
        );
        return is_xml_char
            .then(|| char::from_u32(code))
            .flatten()
            .map(|ch| (ch, end_idx));
    }
    for (name, ch) in [
        ("amp;", '&'),
        ("lt;", '<'),
        ("gt;", '>'),
        ("quot;", '"'),
        ("apos;", '\''),
    ] {
        if rest.starts_with(name) {
            return Some((ch, amp_idx + 1 + name.len()));
        }
    }
    None
}

fn decode_xml_entities(raw: &str) -> String {
    if !raw.as_bytes().contains(&b'&') {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some((ch, end)) = decode_xml_char_ref_at(raw, i)
        {
            out.push(ch);
            i = end;
            continue;
        }
        let step = raw[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&raw[i..i + step]);
        i += step;
    }
    out
}

#[derive(Clone, Copy)]
struct XmlAttrSpan {
    ws_start: usize,
    name_start: usize,
    name_end: usize,
    val_token_start: usize,
    val_inner_start: usize,
    val_inner_end: usize,
    attr_end: usize,
}

fn scan_xml_attr_spans(source: &str) -> Vec<XmlAttrSpan> {
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut limit = bytes.len();
    while i < limit && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i < limit && bytes[i] == b'<' {
        i += 1;
        while i < limit && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/'
        {
            i += 1;
        }
        if let Some(gt) = source[i..].rfind('>') {
            limit = i + gt;
            while limit > i && bytes[limit - 1].is_ascii_whitespace() {
                limit -= 1;
            }
            if limit > i && bytes[limit - 1] == b'/' {
                limit -= 1;
            }
        }
    }
    let mut spans = Vec::new();
    while i < limit {
        let ws_start = i;
        while i < limit && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= limit || bytes[i] == b'/' || bytes[i] == b'>' {
            break;
        }
        let name_start = i;
        while i < limit
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'/' | b'>' | b'"' | b'\'')
        {
            i += 1;
        }
        let name_end = i;
        if name_end == name_start {
            i += 1;
            continue;
        }
        while i < limit && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= limit || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < limit && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= limit {
            break;
        }
        let val_token_start = i;
        let (val_inner_start, val_inner_end, attr_end) = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            let inner_s = i + 1;
            let mut cur = inner_s;
            while cur < limit && bytes[cur] != q {
                cur += 1;
            }
            let end = if cur < limit { cur + 1 } else { cur };
            (inner_s, cur, end)
        } else {
            let inner_s = i;
            let mut cur = inner_s;
            while cur < limit && !bytes[cur].is_ascii_whitespace() && bytes[cur] != b'>' {
                cur += 1;
            }
            (inner_s, cur, cur)
        };
        spans.push(XmlAttrSpan {
            ws_start,
            name_start,
            name_end,
            val_token_start,
            val_inner_start,
            val_inner_end,
            attr_end,
        });
        i = attr_end;
    }
    spans
}

fn find_xml_attr_span(tag: &str, name: &str) -> Option<XmlAttrSpan> {
    scan_xml_attr_spans(tag)
        .into_iter()
        .find(|s| &tag[s.name_start..s.name_end] == name)
}

pub fn parse_attributes(source: &str) -> BTreeMap<String, String> {
    let mut attrs = BTreeMap::new();
    for span in scan_xml_attr_spans(source) {
        let name = &source[span.name_start..span.name_end];
        let val = &source[span.val_inner_start..span.val_inner_end];
        attrs.insert(name.to_string(), decode_xml_entities(val));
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
    let encoded = format!("\"{}\"", escape_attribute(value));
    if let Some(span) = find_xml_attr_span(tag, name) {
        return format!(
            "{}{}{}",
            &tag[..span.val_token_start],
            encoded,
            &tag[span.attr_end..]
        );
    }
    static SELF_CLOSING_RE: OnceLock<Regex> = OnceLock::new();
    let self_closing_re = SELF_CLOSING_RE.get_or_init(|| Regex::new(r"/\s*>$").unwrap());
    let (closing, idx) = if let Some(m) = self_closing_re.find(tag) {
        ("/>", m.start())
    } else {
        (">", tag.rfind('>').unwrap_or(tag.len()))
    };
    let head = tag[..idx].trim_end();
    format!("{head} {name}={encoded}{closing}")
}

fn remove_attribute(tag: &str, name: &str) -> String {
    let mut cur = tag.to_string();
    while let Some(span) = find_xml_attr_span(&cur, name) {
        cur = format!("{}{}", &cur[..span.ws_start], &cur[span.attr_end..]);
    }
    cur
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
    if libm::hypot(pts[4].0 - pts[0].0, pts[4].1 - pts[0].1) > 0.03 {
        return None;
    }
    let cx = (pts[0].0 + pts[1].0 + pts[2].0 + pts[3].0) / 4.0;
    let cy = (pts[0].1 + pts[1].1 + pts[2].1 + pts[3].1) / 4.0;
    let vecs: Vec<(f64, f64)> = pts[..4].iter().map(|(x, y)| (x - cx, y - cy)).collect();
    let radii: Vec<f64> = vecs.iter().map(|(vx, vy)| libm::hypot(*vx, *vy)).collect();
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
        if libm::hypot(vecs[k].0 + opp.0, vecs[k].1 + opp.1) > r_tol {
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
    let diam = libm::hypot(a1.nx - x0, a1.ny - y0);
    let close_err = libm::hypot(a2.nx - x0, a2.ny - y0);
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
    let Some(span) = find_xml_attr_span(tag, "style") else {
        return tag.to_string();
    };
    let raw_inner = &tag[span.val_inner_start..span.val_inner_end];
    let decoded = decode_xml_entities(raw_inner);
    let cleaned = strip_animation_from_inline_style(&decoded);
    if cleaned == decoded {
        return tag.to_string();
    }
    if cleaned.trim().is_empty() {
        return format!("{}{}", &tag[..span.ws_start], &tag[span.attr_end..]);
    }
    let delim = tag.as_bytes()[span.val_token_start];
    let encoded = if delim == b'\'' {
        let esc = cleaned
            .replace('&', "&amp;")
            .replace('\'', "&apos;")
            .replace('<', "&lt;");
        format!("'{esc}'")
    } else {
        format!("\"{}\"", escape_attribute(&cleaned))
    };
    format!(
        "{}{}{}",
        &tag[..span.val_token_start],
        encoded,
        &tag[span.attr_end..]
    )
}

fn escape_xml_style_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i..].starts_with("]]>") {
            out.push_str("]]&gt;");
            i += 3;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap();
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            _ => out.push(ch),
        }
        i += ch.len_utf8();
    }
    out
}

fn find_xml_tag_close(s: &str, open_start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = open_start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_style_close_tag(s: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--") {
            match s[i + 4..].find("-->") {
                Some(rel) => i = i + 4 + rel + 3,
                None => return None,
            }
            continue;
        }
        if bytes[i..].starts_with(b"<![CDATA[") {
            match s[i + 9..].find("]]>") {
                Some(rel) => i = i + 9 + rel + 3,
                None => return None,
            }
            continue;
        }
        if bytes[i] == b'<'
            && i + 7 <= bytes.len()
            && bytes[i + 1] == b'/'
            && bytes[i + 2..i + 7].eq_ignore_ascii_case(b"style")
        {
            let mut j = i + 7;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'>' {
                return Some((i, j + 1));
            }
        }
        i += 1;
    }
    None
}

fn clean_style_elements(markup: &str) -> String {
    let bytes = markup.as_bytes();
    let mut out = String::with_capacity(markup.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &markup[i..];
        if rest.starts_with("<!--") {
            let end = markup[i + 4..]
                .find("-->")
                .map_or(bytes.len(), |rel| i + 4 + rel + 3);
            out.push_str(&markup[i..end]);
            i = end;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let end = markup[i + 9..]
                .find("]]>")
                .map_or(bytes.len(), |rel| i + 9 + rel + 3);
            out.push_str(&markup[i..end]);
            i = end;
            continue;
        }
        if bytes[i] == b'<'
            && i + 6 <= bytes.len()
            && bytes[i + 1..i + 6].eq_ignore_ascii_case(b"style")
            && (i + 6 == bytes.len()
                || bytes[i + 6].is_ascii_whitespace()
                || bytes[i + 6] == b'>'
                || bytes[i + 6] == b'/')
            && let Some(gt) = find_xml_tag_close(markup, i + 6)
        {
            let attrs = &markup[i + 6..gt];
            if attrs.trim_end().ends_with('/') {
                out.push_str(&markup[i..=gt]);
                i = gt + 1;
                continue;
            }
            if let Some((close_start, close_end)) = find_style_close_tag(markup, gt + 1) {
                let css = &markup[gt + 1..close_start];
                let trimmed = css.trim();
                let (has_single_cdata, decoded_owned, inner) =
                    if let Some(rest_cd) = trimmed.strip_prefix("<![CDATA[")
                        && let Some(body) = rest_cd.strip_suffix("]]>")
                        && !body.contains("]]>")
                    {
                        (true, String::new(), body)
                    } else {
                        let decoded = strip_xml_comments_and_cdata(css);
                        (false, decoded, "")
                    };
                let css_source = if has_single_cdata {
                    inner
                } else {
                    decoded_owned.as_str()
                };
                let cleaned = strip_animation_from_stylesheet(css_source);
                if !cleaned.trim().is_empty() {
                    if has_single_cdata {
                        out.push_str(&format!("<style{attrs}><![CDATA[{cleaned}]]></style>"));
                    } else {
                        let escaped = escape_xml_style_text(&cleaned);
                        out.push_str(&format!("<style{attrs}>{escaped}</style>"));
                    }
                }
                i = close_end;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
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

    let dummy_recs: Vec<CollectionRecord> = names
        .iter()
        .map(|name| CollectionRecord {
            name: name.clone(),
            category_set: 0,
            raw: Vec::new(),
            static_pose: None,
            is_animated: false,
            raw_bytes: 0,
            static_bytes: 0,
        })
        .collect();
    let nd_set: HashSet<String> = crate::generate::extract_no_derivatives_names(prefix, json, &dummy_recs)
        .into_iter()
        .collect();

    for (index, name) in names.iter().enumerate() {
        if name.len() > 0xffff {
            return Err(format!("{prefix}: icon name too long: {name}"));
        }
        let rendered = render_icon(json, name)?;
        let no_derivatives = nd_set.contains(name);
        let compiled = vecanim_compiler::compile_svg_with_static(
            &rendered.raw,
            rendered.static_svg.as_deref(),
            vecanim_compiler::CompileOptions {
                no_derivatives,
                prefer_vector: true,
            },
        )
        .map_err(|e| format!("{prefix}/{name}: VA01 compile failed: {e}"))?;
        let is_animated = compiled.is_animated() || rendered.static_svg.is_some();
        let compiled = if !compiled.is_animated()
            && !no_derivatives
            && let Some(ref still_svg) = rendered.static_svg
        {
            vecanim_compiler::compile_svg(
                still_svg,
                vecanim_compiler::CompileOptions {
                    no_derivatives: false,
                    prefer_vector: true,
                },
            )
            .unwrap_or(compiled)
        } else {
            compiled
        };
        let encoded = compiled.encode();
        let raw = zlib_deflate(&encoded, Compression::best())?;
        if is_animated {
            animated += 1;
        }
        raw_bytes += encoded.len();
        compressed_bytes += raw.len();
        records.push(CollectionRecord {
            name: name.clone(),
            category_set: record_categories[index],
            raw,
            static_pose: None,
            is_animated,
            raw_bytes: encoded.len(),
            static_bytes: 0,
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
        } else if record.is_animated {
            // NI01 embeds both the representative static pose and animation tracks/frames in
            // one compressed record; mirror raw_offset/raw_len so `Collection::is_animated`
            // remains O(1) without duplicating payload bytes.
            index[base + 16..base + 20].copy_from_slice(&(payload_offset as u32).to_le_bytes());
            index[base + 20..base + 24].copy_from_slice(&(record.raw.len() as u32).to_le_bytes());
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

#[cfg(test)]
mod tests {
    use super::static_pose;

    #[test]
    fn static_pose_ignores_inert_defs_shapes_and_resolves_href_target() {
        // R21-20: Unused shape inside `<defs>` must not suppress neutralizing the only visible animated circle.
        let defs_hidden = r#"<defs><path id="unused" d="M0 0H24V24Z"/></defs><circle cx="12" cy="12" r="8" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></circle>"#;
        let pose = static_pose(defs_hidden);
        assert!(
            !pose.contains(r#"opacity="0""#),
            "only visible animated shape must be neutralized to visible when <defs> only has inert shapes: {pose}"
        );

        // R21-13: `<animate href="#a"/>` targets `#a` rather than its parent container.
        let href_anim = r##"<g id="parent"><rect id="a" width="12" height="24"/><rect id="b" x="12" width="12" height="24"/><animate href="#a" attributeName="opacity" values="0;1" dur="1s"/></g>"##;
        let pose_href = static_pose(href_anim);
        assert!(
            !pose_href.contains(r#"<g id="parent" opacity="#),
            "parent <g> must not receive href-targeted frozen attribute: {pose_href}"
        );

        // R22-16: Hidden non-animated shape (`display="none"`) must not suppress neutralizing
        // the only visible animated circle.
        let hidden_sibling = r#"<path display="none" d="M0 0H24V24Z"/><circle cx="12" cy="12" r="8" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></circle>"#;
        let pose_hidden = static_pose(hidden_sibling);
        assert!(
            !pose_hidden.contains(r#"opacity="0""#),
            "only visible animated circle must neutralize to visible when sibling has display=none: {pose_hidden}"
        );

        // R23-21: Unpainted placeholder `<path fill="none" d="..."/>` (no fill and no stroke)
        // must not suppress neutralizing the only visible animated circle.
        let unpainted_sibling = r#"<path fill="none" d="M0 0H24V24H0Z"/><circle cx="12" cy="12" r="8" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></circle>"#;
        let pose_unpainted = static_pose(unpainted_sibling);
        assert!(
            !pose_unpainted.contains(r#"opacity="0""#),
            "only visible animated circle must neutralize to visible when sibling is unpainted fill=none: {pose_unpainted}"
        );

        // R23-22: Inline `style="opacity:0"` on animated circle must not survive to override frozen `opacity="1"`.
        let inline_opacity_zero = r#"<circle cx="12" cy="12" r="8" style="opacity:0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></circle>"#;
        let pose_inline = static_pose(inline_opacity_zero);
        assert!(
            !pose_inline.contains("opacity:0") && !pose_inline.contains(r#"opacity="0""#),
            "inline style=opacity:0 must not override frozen visible opacity: {pose_inline}"
        );
        assert!(
            pose_inline.contains(r#"opacity="1""#),
            "animated circle must freeze/neutralize to visible opacity=1: {pose_inline}"
        );

        // R24-10: Placeholder `<path fill="none" stroke="black" stroke-width="0px"/>` has zero stroke width
        // and must not suppress neutralizing the only visible animated circle.
        let zero_px_stroke = r#"<path d="M0 0H24V24H0Z" fill="none" stroke="black" stroke-width="0px"/><circle cx="12" cy="12" r="8" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></circle>"#;
        let pose_zero_px = static_pose(zero_px_stroke);
        assert!(
            !pose_zero_px.contains(r#"opacity="0""#),
            "stroke-width=0px placeholder must not keep only animated circle at opacity=0: {pose_zero_px}"
        );

        // R25-06: `additive="sum"` `<animateTransform>` must preserve inline `style="transform:..."` base transform.
        let inline_tf_sum = r#"<rect x="-10" y="8" width="4" height="4" style="transform:matrix(1,0,0,1,12,0)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_tf_sum = static_pose(inline_tf_sum);
        assert!(
            pose_tf_sum.contains("matrix(1 0 0 1 12 0) rotate(0)")
                && !pose_tf_sum.contains("style="),
            "additive=sum must compose inline base transform into XML transform: {pose_tf_sum}"
        );

        // R25-07: Inline `style="display:inline"` overriding XML `display="none"` keeps sibling visible,
        // so rest-hidden animated rect must stay at `opacity="0"`. Reverse override must neutralize.
        let inline_show = r#"<rect width="24" height="24" fill="blue" display="none" style="display:inline"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_inline_show = static_pose(inline_show);
        assert!(
            pose_inline_show.contains(r#"fill="red" opacity="0""#),
            "visible sibling with style=display:inline must keep rest-hidden red rect at opacity=0: {pose_inline_show}"
        );
        let inline_hide = r#"<rect width="24" height="24" fill="blue" display="inline" style="display:none"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_inline_hide = static_pose(inline_hide);
        assert!(
            !pose_inline_hide.contains(r#"opacity="0""#),
            "hidden sibling with style=display:none must neutralize red rect to visible: {pose_inline_hide}"
        );

        // R26-05: Inline `style="transform:translateX(calc(6px + 6px))"` with additive `animateTransform`
        // must resolve nested `calc()` cleanly to `translate(12 0) rotate(0)` (and preserve unconvertible CSS).
        let inline_calc_sum = r#"<rect x="-10" y="8" width="4" height="4" style="transform:translateX(calc(6px + 6px))"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_calc_sum = static_pose(inline_calc_sum);
        assert!(
            pose_calc_sum.contains(r#"transform="translate(12 0) rotate(0)""#)
                && !pose_calc_sum.contains("style="),
            "nested calc() inline transform must evaluate to translate(12 0) rotate(0): {pose_calc_sum}"
        );
        let inline_pct_calc = r#"<rect x="-10" y="8" width="4" height="4" style="transform:translateX(calc(50% + 6px))"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_pct_calc = static_pose(inline_pct_calc);
        assert!(
            pose_pct_calc.contains(r#"style="transform:translateX(calc(50% + 6px))""#),
            "unconvertible inline CSS transform must be preserved rather than corrupted: {pose_pct_calc}"
        );

        // R26-06: Inherited `visibility="hidden"` overridden by child `visibility="visible"` keeps child visible
        // (so red animated rect stays at `opacity="0"`), whereas ancestor `display="none"` or `opacity="0"` cannot be overridden.
        let vis_override = r#"<g visibility="hidden"><rect width="24" height="24" fill="blue" visibility="visible"/></g><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            static_pose(vis_override).contains(r#"fill="red" opacity="0""#),
            "child visibility=visible inside g visibility=hidden keeps red rect hidden"
        );
        let vis_inherited_hidden = r#"<g visibility="hidden"><rect width="24" height="24" fill="blue"/></g><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            !static_pose(vis_inherited_hidden).contains(r#"opacity="0""#),
            "child inheriting visibility=hidden must neutralize red rect to visible"
        );
        let disp_none_parent = r#"<g display="none"><rect width="24" height="24" fill="blue" visibility="visible"/></g><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            !static_pose(disp_none_parent).contains(r#"opacity="0""#),
            "g display=none hides subtree unconditionally -> neutralize red rect to visible"
        );
        let op_zero_parent = r#"<g opacity="0"><rect width="24" height="24" fill="blue" visibility="visible"/></g><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_op_zero = static_pose(op_zero_parent);
        assert!(
            pose_op_zero.contains(r#"fill="red" opacity="1""#),
            "g opacity=0 hides subtree unconditionally -> neutralize red rect to opacity=1: {pose_op_zero}"
        );

        // R27-07: Comma-separated SVG XML `transform="translate(12 0),scale(1)"` must be preserved
        // alongside additive `animateTransform` verbatim without losing its base transform list.
        let xml_comma_tf = r#"<rect x="-10" y="8" width="4" height="4" transform="translate(12 0),scale(1)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_comma = static_pose(xml_comma_tf);
        assert!(
            pose_comma.contains(r#"transform="translate(12 0),scale(1) rotate(0)""#),
            "comma-separated SVG XML transform must retain base translate+scale: {pose_comma}"
        );

        // R27-08: Stylesheet `#base { visibility:visible }` overrides ancestor `<g visibility="hidden">`,
        // so the blue rect counts as visible and the red animated overlay stays at `opacity="0"`.
        let css_vis_override = r#"<style>#base { visibility:visible }</style><g visibility="hidden"><rect id="base" width="24" height="24" fill="blue"/></g><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_css_vis = static_pose(css_vis_override);
        assert!(
            pose_css_vis.contains(r#"fill="red" opacity="0""#),
            "stylesheet visibility:visible override must keep red animated overlay hidden: {pose_css_vis}"
        );
        let inline_vis_override = r#"<g visibility="hidden"><rect width="24" height="24" fill="blue" style="visibility:visible"/></g><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            static_pose(inline_vis_override).contains(r#"fill="red" opacity="0""#),
            "inline style visibility:visible override must keep red animated overlay hidden"
        );

        // R28-01: Small-scale XML `transform="matrix(0.005 0 0 0.005 0 0)"` and CSS inline matrix
        // must NOT snap `0.005` to `0`.
        let xml_small_mat = r#"<rect x="400" y="400" width="4000" height="4000" fill="blue" transform="matrix(0.005 0 0 0.005 0 0)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_small_mat = static_pose(xml_small_mat);
        assert!(
            pose_small_mat.contains(r#"transform="matrix(0.005 0 0 0.005 0 0) rotate(0)""#),
            "small-scale XML matrix must preserve 0.005 verbatim: {pose_small_mat}"
        );
        let css_small_mat = r#"<rect x="400" y="400" width="4000" height="4000" fill="blue" style="transform:matrix(0.005, 0, 0, 0.005, 0, 0)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_css_small_mat = static_pose(css_small_mat);
        assert!(
            pose_css_small_mat.contains(r#"transform="matrix(0.005 0 0 0.005 0 0) rotate(0)""#),
            "small-scale CSS inline matrix must preserve 0.005 without snapping to 0: {pose_css_small_mat}"
        );

        // R28-06: Backtracking descendant combinator `#root > g rect` through nested `<g><g>` matches blue rect,
        // while `#root > g > rect` does NOT match double-nested `<g><g>`.
        let backtrack_vis = r#"<style>#root > g rect { visibility:visible }</style><g id="root" visibility="hidden"><g><g><rect width="24" height="24" fill="blue"/></g></g></g><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_backtrack = static_pose(backtrack_vis);
        assert!(
            pose_backtrack.contains(r#"fill="red" opacity="0""#),
            "backtracking `#root > g rect` must match blue rect and keep red overlay hidden: {pose_backtrack}"
        );
        let strict_child_no_match = backtrack_vis.replace("#root > g rect", "#root > g > rect");
        let pose_strict_no_match = static_pose(&strict_child_no_match);
        assert!(
            pose_strict_no_match.contains(r#"fill="red" opacity="1""#),
            "strict child `#root > g > rect` must not match double-nested g: {pose_strict_no_match}"
        );

        // R28-07: Commented-out `<!-- <style>#base { display:none }</style> -->` must NOT hide `#base`,
        // whereas an active `<style>#base { display:none }</style>` DOES hide `#base`.
        let commented_style = r#"<!-- <style>#base { display:none }</style> --><rect id="base" width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_commented = static_pose(commented_style);
        assert!(
            pose_commented.contains(r#"fill="red" opacity="0""#),
            "commented-out <style> must be ignored so red overlay stays hidden: {pose_commented}"
        );
        let active_display_none = r#"<style>#base { display:none }</style><rect id="base" width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_active_none = static_pose(active_display_none);
        assert!(
            pose_active_none.contains(r#"fill="red" opacity="1""#),
            "active <style> display:none hides #base so red overlay becomes visible: {pose_active_none}"
        );

        // R29-01: `<use href="#base"/>` / `<use xlink:href="#base"/>` instantiating a `<defs>` shape
        // counts as visible (red animated overlay stays hidden), while `<use display="none">` or missing ID does not.
        let use_href = r##"<defs><rect id="base" width="24" height="24" fill="blue"/></defs><use href="#base"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"##;
        assert!(
            static_pose(use_href).contains(r#"fill="red" opacity="0""#),
            "<use href=#base> instantiates visible rect so red overlay stays hidden"
        );
        let use_xlink = use_href.replace(r##"href="#base""##, r##"xlink:href="#base""##);
        assert!(
            static_pose(&use_xlink).contains(r#"fill="red" opacity="0""#),
            "<use xlink:href=#base> instantiates visible rect so red overlay stays hidden"
        );
        let use_hidden = use_href.replace("<use ", r#"<use display="none" "#);
        assert!(
            static_pose(&use_hidden).contains(r#"fill="red" opacity="1""#),
            "<use display=none> hides instance so red overlay becomes visible"
        );
        let use_missing = use_href.replace("#base", "#missing");
        assert!(
            static_pose(&use_missing).contains(r#"fill="red" opacity="1""#),
            "<use href=#missing> has no visible target so red overlay becomes visible"
        );

        // R29-02: Inline CSS `style="transform:translateX(2px)"` with competing `<style>rect { transform: translateX(100px) }</style>`
        // must keep inline CSS cascade origin rather than demoting to XML `transform` attribute.
        let competing_css_tf = r#"<style>rect { transform: translateX(100px) }</style><rect width="12" height="12" fill="blue" style="transform:translateX(2px)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_competing = static_pose(competing_css_tf);
        assert!(
            pose_competing.contains(r#"style="transform:translateX(2px) rotate(0deg)""#),
            "inline CSS transform must keep inline cascade priority over stylesheet rule: {pose_competing}"
        );
        let imp_inline_tf = competing_css_tf.replace("translateX(2px)", "translateX(2px) !important");
        let pose_imp_inline = static_pose(&imp_inline_tf);
        assert!(
            pose_imp_inline.contains(r#"style="transform:translateX(2px) rotate(0deg) !important""#),
            "!important inline CSS transform must retain !important: {pose_imp_inline}"
        );

        // R29-03: Sub-1e-6 CSS matrix scale (`0.0000004`) must NOT round to `0`.
        let tiny_css_mat = r#"<rect x="5000000" y="5000000" width="50000000" height="50000000" fill="blue" style="transform:matrix(0.0000004,0,0,0.0000004,0,0)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_tiny_css_mat = static_pose(tiny_css_mat);
        assert!(
            pose_tiny_css_mat.contains(r#"transform="matrix(0.0000004 0 0 0.0000004 0 0) rotate(0)""#),
            "tiny CSS matrix scale 0.0000004 must not round to 0: {pose_tiny_css_mat}"
        );

        // R29-04: Valid CSS `! important` (with whitespace/comments/case) must participate in cascade priority.
        for imp_variant in [
            "display:inline!important",
            "display:inline !important",
            "display:inline ! important",
            "display:inline ! IMPORTANT",
            "display:inline !/**/important",
        ] {
            let svg = format!(
                r#"<style>#base {{ display:none }} rect {{ {imp_variant} }}</style><rect id="base" width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#
            );
            let pose = static_pose(&svg);
            assert!(
                pose.contains(r#"fill="red" opacity="0""#),
                "CSS `{imp_variant}` must beat `#base {{ display:none }}` and keep red overlay hidden: {pose}"
            );
        }
        let non_imp = r#"<style>#base { display:none } rect { display:inline }</style><rect id="base" width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            static_pose(non_imp).contains(r#"fill="red" opacity="1""#),
            "normal `rect {{ display:inline }}` loses to `#base {{ display:none }}` -> red overlay becomes visible"
        );

        // R30-01: Non-visible `<use href="#shape" fill="none"/>` must NOT permanently block a sibling
        // `<use href="#shape" fill="blue"/>` inside the same `<g>`.
        let multi_use = r##"<defs><rect id="shape" width="24" height="24"/><g id="group"><use href="#shape" fill="none"/><use href="#shape" fill="blue"/></g></defs><use href="#group"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"##;
        assert!(
            static_pose(multi_use).contains(r#"fill="red" opacity="0""#),
            "second visible <use fill=blue> must keep red overlay hidden even after fill=none sibling"
        );

        // R30-02: XML character-reference encoded `<use href="&#35;base"/>` / `&#x23;base` / `#b&#97;se` must resolve.
        for enc_href in [r#"&#35;base"#, r#"&#x23;base"#, r#"#b&#97;se"#] {
            let svg = format!(
                r#"<defs><rect id="base" width="24" height="24" fill="blue"/></defs><use href="{enc_href}"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#
            );
            assert!(
                static_pose(&svg).contains(r#"fill="red" opacity="0""#),
                "encoded <use href={enc_href}> must resolve #base and keep red overlay hidden"
            );
        }

        // R30-03: Competing stylesheet rule with `+` / `~` sibling combinators preserves inline CSS transform.
        for sel in ["circle + rect", "circle ~ rect"] {
            let svg = format!(
                r#"<style>{sel} {{ transform:translateX(100px) }}</style><circle cx="1" cy="1" r="1"/><rect width="12" height="12" fill="blue" style="transform:translateX(2px)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#
            );
            let pose = static_pose(&svg);
            assert!(
                pose.contains(r#"style="transform:translateX(2px) rotate(0deg)""#),
                "selector `{sel}` must preserve inline CSS transform priority: {pose}"
            );
        }

        // R30-04: Negative/signed rotate center (`0 -4 12`, `0 +4 -12`) must numerically negate (`4px`, `-4px`), never `--4px`.
        let neg_center = r#"<style>rect { transform:translateX(100px) }</style><rect width="12" height="12" fill="blue" style="transform:translateX(2px)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0 -4 12;90 -4 12" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_neg = static_pose(neg_center);
        assert!(
            pose_neg.contains("translate(-4px, 12px) rotate(0deg) translate(4px, -12px)")
                && !pose_neg.contains("--"),
            "negative rotate center must produce valid CSS translate(4px, -12px): {pose_neg}"
        );
        let plus_center = neg_center.replace("0 -4 12;90 -4 12", "0 +4 -12;90 +4 -12");
        let pose_plus = static_pose(&plus_center);
        assert!(
            pose_plus.contains("translate(4px, -12px) rotate(0deg) translate(-4px, 12px)")
                && !pose_plus.contains("-+"),
            "plus-signed rotate center must produce valid CSS translate(-4px, 12px): {pose_plus}"
        );

        // R30-05: Resting `opacity:0` from inline CSS with competing `#overlay { opacity:1 }` must keep inline `style="opacity:0"`.
        let competing_op = r#"<style>#overlay { opacity:1 }</style><rect width="24" height="24" fill="blue"/><rect id="overlay" width="24" height="24" fill="red" opacity="0" style="opacity:0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_op = static_pose(competing_op);
        assert!(
            pose_op.contains(r#"style="opacity:0""#),
            "inline opacity:0 must retain inline CSS priority over #overlay {{ opacity:1 }}: {pose_op}"
        );
        // When red rect is the ONLY visible shape, neutralizing still updates inline `style="opacity:1"`.
        let sole_op = competing_op.replace(r#"<rect width="24" height="24" fill="blue"/>"#, "");
        let pose_sole_op = static_pose(&sole_op);
        assert!(
            pose_sole_op.contains(r#"style="opacity:1""#),
            "sole animated shape must neutralize inline opacity:0 to opacity:1: {pose_sole_op}"
        );

        // R31-01: Inline style writeback with quotes (`url("#g")`) must XML-escape inside existing `style="..."` / `style='...'`.
        for style_attr in [
            r#"style="stroke:black;fill:blue""#,
            r#"style='stroke:black;fill:blue'"#,
        ] {
            let grad_svg = format!(
                r##"<defs><linearGradient id="g"><stop offset="0" stop-color="blue"/><stop offset="1" stop-color="red"/></linearGradient></defs><style>rect {{ fill:green }}</style><rect width="24" height="24" {style_attr}><animate attributeName="fill" to='url("#g")' dur="1s" fill="freeze"/></rect>"##
            );
            let pose_grad = static_pose(&grad_svg);
            assert!(
                pose_grad.contains(r##"style="stroke:black;fill:url(&quot;#g&quot;)""##),
                "R31-01: inline style writeback must XML-escape quotes: {pose_grad}"
            );
            let full_doc = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{pose_grad}</svg>"#);
            let mut reader = quick_xml::Reader::from_str(&full_doc);
            loop {
                match reader.read_event() {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(
                        quick_xml::events::Event::Start(e) | quick_xml::events::Event::Empty(e),
                    ) => {
                        for attr in e.attributes() {
                            assert!(attr.is_ok(), "R31-01 malformed XML attribute in: {full_doc}");
                        }
                    }
                    Ok(_) => {}
                    Err(err) => panic!("R31-01 output must remain well-formed XML ({err}): {full_doc}"),
                }
            }
        }

        // R31-02: Post-freeze attribute selector `rect[opacity]`, prefix selector `rect[id^="over"]`,
        // and non-CDATA `<style>` `&gt;` must preserve inline CSS priority.
        let attr_sel_svg = r#"<style>rect[opacity] { opacity:1 }</style><rect width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" style="opacity:0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_attr_sel = static_pose(attr_sel_svg);
        assert!(
            pose_attr_sel.contains(r#"style="opacity:0""#) && !pose_attr_sel.contains(r#"opacity="0""#),
            "R31-02: rect[opacity] must preserve inline opacity:0 without triggering [opacity]: {pose_attr_sel}"
        );
        let prefix_sel_svg = r#"<style>rect[id^="over"] { opacity:1 }</style><rect width="24" height="24" fill="blue"/><rect id="overlay" width="24" height="24" fill="red" style="opacity:0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_prefix_sel = static_pose(prefix_sel_svg);
        assert!(
            pose_prefix_sel.contains(r#"style="opacity:0""#),
            "R31-02: rect[id^=\"over\"] must preserve inline opacity:0: {pose_prefix_sel}"
        );
        let gt_style_svg = r#"<style>g &gt; rect { opacity:0 }</style><g><rect width="24" height="24" fill="blue"><animate attributeName="opacity" from="0" to="1" dur="1s" fill="freeze"/></rect></g>"#;
        let pose_gt_style = static_pose(gt_style_svg);
        assert!(
            pose_gt_style.contains(r#"style="opacity:1""#),
            "self-review: non-CDATA `&gt;` stylesheet rule must promote frozen opacity to inline style: {pose_gt_style}"
        );

        // R31-03: Leading-zero XML numeric character references (`&#000000035;base`, `&#x000000023;base`) must decode.
        for padded_href in ["&#000000035;base", "&#x000000023;base"] {
            let padded_svg = format!(
                r#"<defs><rect id="base" width="24" height="24" fill="blue"/></defs><use href="{padded_href}"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#
            );
            assert!(
                static_pose(&padded_svg).contains(r#"fill="red" opacity="0""#),
                "R31-03: padded numeric char ref `{padded_href}` must resolve #base"
            );
        }
        assert_eq!(
            super::decode_xml_entities("&#000000035;&#x000000023;&#xD800;&#x110000;&#0;&#35"),
            "##&#xD800;&#x110000;&#0;&#35"
        );

        // R32-01: Attribute selector whitespace (`rect[id = "overlay"]`) and case flags (`rect[id^="OVER" i]` vs `s`).
        for sel in [
            r#"rect[id="overlay"]"#,
            r#"rect[id = "overlay"]"#,
            r#"rect[id^="OVER" i]"#,
        ] {
            let svg = format!(
                r#"<style>{sel} {{ opacity:1 }}</style><rect width="24" height="24" fill="blue"/><rect id="overlay" width="24" height="24" fill="red" opacity="0" style="opacity:0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#
            );
            let pose = static_pose(&svg);
            assert!(
                pose.contains(r#"style="opacity:0""#),
                "R32-01: selector `{sel}` must preserve inline opacity:0: {pose}"
            );
        }
        // Verify case-sensitive `rect[id^="OVER" s]` does NOT match `id="overlay"` in visibility evaluation.
        let cs_hide = r#"<style>rect[id^="OVER" s] { display:none }</style><rect id="overlay" width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            static_pose(cs_hide).contains(r#"fill="red" opacity="0""#),
            "R32-01: case-sensitive rect[id^=\"OVER\" s] must not hide id=\"overlay\""
        );
        let ci_hide = cs_hide.replace(r#""OVER" s]"#, r#""OVER" i]"#);
        assert!(
            static_pose(&ci_hide).contains(r#"fill="red" opacity="1""#),
            "R32-01: case-insensitive rect[id^=\"OVER\" i] hides id=\"overlay\" -> red becomes visible"
        );

        // R32-02: Multi-animation freeze order (`opacity` before `stroke-width` AND reversed)
        // must preserve inline `opacity:0` against `rect[stroke-width] { opacity:1 }`.
        let multi_order_1 = r#"<style>rect[stroke-width] { opacity:1 }</style><rect width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0" style="opacity:0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/></rect>"#;
        let multi_order_2 = r#"<style>rect[stroke-width] { opacity:1 }</style><rect width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0" style="opacity:0"><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        for (label, svg) in [("opacity-first", multi_order_1), ("stroke-width-first", multi_order_2)] {
            let pose = static_pose(svg);
            assert!(
                pose.contains(r#"style="opacity:0""#),
                "R32-02 ({label}): must preserve inline opacity:0 against rect[stroke-width]: {pose}"
            );
        }

        // R32-03: Semicolons inside quoted CSS strings (`--label:'x;opacity:0;y'`) must NOT be parsed as `opacity:0`.
        for benign_style in [
            r#"style="--label:'x;opacity:0;y'""#,
            r#"style="--label:'x;display:none;y'""#,
        ] {
            let svg = format!(
                r#"<rect width="24" height="24" fill="blue" {benign_style}/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#
            );
            assert!(
                static_pose(&svg).contains(r#"fill="red" opacity="0""#),
                "R32-03: quoted semicolon in {benign_style} must not hide blue rect"
            );
        }
        let real_hidden = r#"<rect width="24" height="24" fill="blue" style="--label:'x;opacity:0;y';opacity:0"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            static_pose(real_hidden).contains(r#"fill="red" opacity="1""#),
            "R32-03: real opacity:0 after quoted custom property must still hide blue rect"
        );

        // R32-04: `additive="sum"` `<animateTransform>` must preserve stylesheet base `transform:translateX(12px)`.
        let ss_base_sum = r#"<style>rect { transform:translateX(12px) }</style><rect x="-10" y="8" width="4" height="4" fill="blue"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_ss_sum = static_pose(ss_base_sum);
        assert!(
            pose_ss_sum.contains(r#"style="transform:translateX(12px) rotate(0deg)""#),
            "R32-04: additive=sum must compose stylesheet base transform: {pose_ss_sum}"
        );
        let ss_base_replace = ss_base_sum.replace(r#"additive="sum""#, r#"additive="replace""#);
        let pose_ss_rep = static_pose(&ss_base_replace);
        assert!(
            pose_ss_rep.contains(r#"style="transform:rotate(0deg)""#),
            "R32-04: additive=replace must override stylesheet base transform: {pose_ss_rep}"
        );

        // R33-03: Text like `style='fill:red'` inside another attribute (`data-note="..."`)
        // must never be matched or corrupted by inline style rewriting.
        let note_attr = r#"<rect width="24" height="24" data-note="example style='fill:red'"><animate attributeName="opacity" values="1;0.5" dur="1s" fill="freeze"/></rect>"#;
        let pose_note = static_pose(note_attr);
        assert!(
            pose_note.contains(r#"data-note="example style='fill:red'""#),
            "R33-03: data-note containing style='...' must remain intact: {pose_note}"
        );
        let note_doc = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{pose_note}</svg>"#);
        let mut reader = quick_xml::Reader::from_str(&note_doc);
        loop {
            match reader.read_event() {
                Ok(quick_xml::events::Event::Eof) => break,
                Ok(quick_xml::events::Event::Start(e) | quick_xml::events::Event::Empty(e)) => {
                    for attr in e.attributes() {
                        assert!(attr.is_ok(), "R33-03 malformed XML: {note_doc}");
                    }
                }
                Ok(_) => {}
                Err(err) => panic!("R33-03 malformed XML ({err}): {note_doc}"),
            }
        }

        // R33-04: Unmatched `rect[data-alt] { fill:red }` must NOT inject a new `style` attribute
        // that would activate `rect[style] { display:none }`.
        let unused_alt = r#"<style>rect[data-alt] { fill:red } rect[style] { display:none }</style><rect width="24" height="24" fill="blue"><animate attributeName="fill" values="blue;green" dur="1s"/></rect>"#;
        let pose_unused = static_pose(unused_alt);
        assert!(
            !pose_unused.contains("style=") && pose_unused.contains(r#"fill="blue""#),
            "R33-04: unmatched [data-alt] must not inject style= and activate rect[style]: {pose_unused}"
        );
        let matched_alt = unused_alt.replace(r#"fill="blue">"#, r#"data-alt="1" fill="blue">"#);
        let pose_matched = static_pose(&matched_alt);
        assert!(
            pose_matched.contains("fill:blue") && pose_matched.contains("display:inline"),
            "R34-02: matched [data-alt] must promote fill AND compensate rect[style] display:none: {pose_matched}"
        );

        // R33-05: CSS comments containing `;opacity:0;` (`style="/*;opacity:0;*/fill:blue"`)
        // must not hide the blue rect, while real `opacity:0` after a comment still hides it.
        let comment_inline = r#"<rect width="24" height="24" fill="blue" style="/*;opacity:0;*/fill:blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        assert!(
            static_pose(comment_inline).contains(r#"fill="red" opacity="0""#),
            "R33-05: commented opacity:0 must not hide blue rect"
        );
        let real_after_comment = comment_inline.replace(
            r#"style="/*;opacity:0;*/fill:blue""#,
            r#"style="/*ok*/opacity:0;fill:blue""#,
        );
        assert!(
            static_pose(&real_after_comment).contains(r#"fill="red" opacity="1""#),
            "R33-05 control: real opacity:0 after CSS comment still hides blue rect"
        );

        // R33-06: `additive="sum"` with stylesheet `transform:none` must NOT resurrect overridden XML `transform`.
        let ss_none_sum = r#"<style>rect { transform:none }</style><rect x="4" y="4" width="8" height="8" transform="translate(100 0)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0;90" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_ss_none = static_pose(ss_none_sum);
        assert!(
            pose_ss_none.contains(r#"style="transform:rotate(0deg)""#)
                && !pose_ss_none.contains("translate(100px"),
            "R33-06: stylesheet transform:none must not resurrect XML translate(100 0): {pose_ss_none}"
        );

        // R33-07: Negative mirror scale (`scale(-1 1)`) and skew (`skewX(45)`) are NOT identity transforms.
        let mirror_svg = r#"<style>rect[data-alt] { transform:translateX(2px) }</style><rect x="-10" y="4" width="4" height="4"><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/></rect>"#;
        let pose_mirror = static_pose(mirror_svg);
        assert!(
            pose_mirror.contains("scale(-1 1)") || pose_mirror.contains("scale(-1, 1)"),
            "R33-07: scale(-1 1) must be preserved, not dropped as identity: {pose_mirror}"
        );
        assert!(super::is_strict_identity_svg_transform("scale(1 1)"));
        assert!(super::is_strict_identity_svg_transform("rotate(360)"));
        assert!(!super::is_strict_identity_svg_transform("scale(-1 1)"));
        assert!(!super::is_strict_identity_svg_transform("skewX(45)"));

        // R34-03: Multi-animation freeze without initial inline `style` must be order-independent
        // when the 2nd animation adds an attribute that activates a competing stylesheet rule.
        let r34_03_a = r#"<style>rect[stroke-width] { opacity:1 }</style><rect width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/></rect>"#;
        let r34_03_b = r#"<style>rect[stroke-width] { opacity:1 }</style><rect width="24" height="24" fill="blue"/><rect width="24" height="24" fill="red" opacity="0"><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/></rect>"#;
        let pose_03_a = static_pose(r34_03_a);
        let pose_03_b = static_pose(r34_03_b);
        assert!(
            pose_03_a.contains(r#"style="opacity:0""#) && pose_03_b.contains(r#"style="opacity:0""#),
            "R34-03: both animation orders must promote opacity:0 to inline style: A={pose_03_a} B={pose_03_b}"
        );

        // R34-04: CSS global keywords (`initial`, `unset`) in stylesheet `transform` must NOT be
        // concatenated into illegal `transform:initial scale(-1, 1)`.
        for kw in ["initial", "unset", "none"] {
            let kw_svg = format!(
                r#"<style>rect {{ transform:{kw} }}</style><rect x="-10" y="4" width="4" height="4"><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/></rect>"#
            );
            let pose_kw = static_pose(&kw_svg);
            assert!(
                pose_kw.contains(r#"style="transform:scale(-1, 1)""#)
                    && !pose_kw.contains(&format!("{kw} scale")),
                "R34-04 ({kw}): must emit valid scale(-1, 1) without {kw} prefix: {pose_kw}"
            );
        }

        // Self-review: `clean_inline_style` must not corrupt `style='...'` embedded inside `data-note`.
        let note_anim_style = r#"<rect data-note="example style='animation: spin 1s'" style="fill:blue" width="24" height="24"/>"#;
        let pose_note_clean = static_pose(note_anim_style);
        assert!(
            pose_note_clean.contains(r#"data-note="example style='animation: spin 1s'""#)
                && pose_note_clean.contains(r#"style="fill:blue""#),
            "Self-review clean_inline_style must preserve data-note and real style: {pose_note_clean}"
        );

        // R35-08: Synthesized inline additive transform must still re-evaluate after a later animation
        // adds `stroke-width`, producing identical poses in both animation document orders.
        let r35_08_a = r#"<style>rect { transform:none } rect[stroke-width] { transform:translateX(100px) }</style><rect x="-10" y="4" width="4" height="4"><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/></rect>"#;
        let r35_08_b = r#"<style>rect { transform:none } rect[stroke-width] { transform:translateX(100px) }</style><rect x="-10" y="4" width="4" height="4"><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/></rect>"#;
        let pose_08_a = static_pose(r35_08_a);
        let pose_08_b = static_pose(r35_08_b);
        assert!(
            pose_08_a.contains("transform:translateX(100px) scale(-1, 1)")
                && pose_08_b.contains("transform:translateX(100px) scale(-1, 1)"),
            "R35-08: both animation orders must match transform:translateX(100px) scale(-1, 1): A={pose_08_a} B={pose_08_b}"
        );

        // R35-09: `transform:inherit` from parent XML `transform="translate(5 0)"` must convert to CSS syntax.
        let r35_09 = r#"<style>rect { transform:inherit }</style><g transform="translate(5 0)"><rect x="-10" y="4" width="4" height="4"><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/></rect></g>"#;
        let pose_09 = static_pose(r35_09);
        assert!(
            pose_09.contains(r#"style="transform:translate(5px, 0px) scale(-1, 1)""#),
            "R35-09: inherited XML transform must be converted to CSS translate(5px, 0px): {pose_09}"
        );

        // R35-05 & R35-06 in generator: selector-list specificity upgrade and descendant `g[style] rect`
        // must both be compensated when inline `style` is introduced.
        let r35_05_gen = r#"<style>rect[data-alt] { fill:red } rect, #a[style] { display:none } .show { display:inline }</style><rect id="a" class="show" data-alt="1" fill="blue" width="24" height="24"><animate attributeName="fill" values="blue;green" dur="1s"/></rect>"#;
        let pose_05_gen = static_pose(r35_05_gen);
        assert!(
            pose_05_gen.contains("fill:blue") && pose_05_gen.contains("display:inline"),
            "R35-05 (generator): #a must compensate display:inline over upgraded #a[style]: {pose_05_gen}"
        );
        let r35_06_gen = r#"<style>g[data-alt] { fill:red } g[style] rect { display:none }</style><g data-alt="1" fill="blue"><animate attributeName="fill" values="blue;green" dur="1s"/><rect width="12" height="12"/></g>"#;
        let pose_06_gen = static_pose(r35_06_gen);
        assert!(
            pose_06_gen.contains(r#"<rect width="12" height="12" style="display:inline"/>"#),
            "R35-06 (generator): descendant rect must compensate g[style] rect display:none: {pose_06_gen}"
        );

        // R36-10 (generator): Stripping inline `animation:` that loses `rect[style] { display:inline }`
        // must compensate `display:inline` so `rect { display:none }` does not hide the element.
        let r36_10_gen = r#"<style>@keyframes fade { from { opacity:0 } to { opacity:1 } } rect { display:none } rect[style] { display:inline }</style><rect width="24" height="24" style="animation:fade 1s linear forwards"/>"#;
        let pose_10_gen = static_pose(r36_10_gen);
        assert!(
            pose_10_gen.contains(r#"style="display:inline""#),
            "R36-10 (generator): lost [style] match must compensate display:inline: {pose_10_gen}"
        );

        // R36-11 & R36-12 (generator): CSS escapes in selector chains (`#a\2e b`) and attribute values
        // (`[data-key="a\.b"]`, `[data-key="a\2e b"]`, unquoted `[data-key=a\2e b]`) must match.
        for sel in [
            r#"rect[data-key="a\.b"][style]"#,
            r#"rect[data-key="a\2e b"][style]"#,
            r#"rect[data-key=a\2e b][style]"#,
            r#"#a\2e b[style]"#,
        ] {
            let svg = format!(
                r#"<style>rect[data-alt] {{ fill:red }} {sel} {{ display:none }}</style><rect id="a.b" data-alt="1" data-key="a.b" fill="blue" width="24" height="24"><animate attributeName="fill" values="blue;green" dur="1s"/></rect>"#
            );
            let pose = static_pose(&svg);
            assert!(
                pose.contains("fill:blue") && pose.contains("display:inline"),
                "R36-11/R36-12 ({sel}): must compensate display:inline: {pose}"
            );
        }

        // R36-13: Post-freeze reconciliation must preserve chained `additive="sum"` transforms
        // AND respect replace-then-additive / additive-then-replace ordering.
        let r36_13 = r#"<style>rect { transform:none }</style><rect x="-10" y="-10" width="4" height="4"><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/><animateTransform attributeName="transform" type="scale" additive="sum" values="1 -1;2 -1" dur="1s"/></rect>"#;
        let pose_13 = static_pose(r36_13);
        assert!(
            pose_13.contains(r#"style="transform:scale(-1, 1) scale(1, -1)""#),
            "R36-13: chained additive transforms must both survive post-freeze reconciliation: {pose_13}"
        );
        let r36_13_replace_then_sum = r#"<style>rect { transform:translateX(100px) }</style><rect x="-10" y="-10" width="4" height="4"><animateTransform attributeName="transform" type="scale" values="-1 1;-1 2" dur="1s"/><animateTransform attributeName="transform" type="scale" additive="sum" values="1 -1;2 -1" dur="1s"/></rect>"#;
        let pose_13_mix = static_pose(r36_13_replace_then_sum);
        assert!(
            pose_13_mix.contains(r#"style="transform:scale(-1, 1) scale(1, -1)""#)
                && !pose_13_mix.contains("translateX(100px) scale"),
            "R36-13 replace+sum: replace resets base and subsequent additive appends: {pose_13_mix}"
        );

        // R36-14: Author inline `style="transform:translateX(5px)"` must beat normal stylesheet
        // `rect[stroke-width] { transform:translateX(100px) }` in BOTH animation document orders.
        let r36_14_a = r#"<style>rect[stroke-width] { transform:translateX(100px) }</style><rect x="-10" y="4" width="4" height="4" style="transform:translateX(5px)"><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/></rect>"#;
        let r36_14_b = r#"<style>rect[stroke-width] { transform:translateX(100px) }</style><rect x="-10" y="4" width="4" height="4" style="transform:translateX(5px)"><animate attributeName="stroke-width" from="2" to="4" dur="1s" fill="freeze"/><animateTransform attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/></rect>"#;
        let pose_14_a = static_pose(r36_14_a);
        let pose_14_b = static_pose(r36_14_b);
        assert!(
            pose_14_a.contains("transform:translateX(5px) scale(-1, 1)")
                && pose_14_b.contains("transform:translateX(5px) scale(-1, 1)"),
            "R36-14: original inline transform must outrank stylesheet rule in both orders: A={pose_14_a} B={pose_14_b}"
        );

        // R37-07 (generator): Losing `[style*="animation"] { fill:green }` must NOT promote
        // losing inline `fill:none` to `fill:none !important` over `rect { fill:red !important }`.
        let r37_07_gen = r#"<style>@keyframes fade { from { opacity:0 } to { opacity:1 } } rect { fill:red !important } rect[style*="animation"] { fill:green }</style><rect width="24" height="24" style="fill:none;animation:fade 1s linear forwards"/>"#;
        let pose_37_07 = static_pose(r37_07_gen);
        assert!(
            !pose_37_07.contains("fill:none !important"),
            "R37-07 (generator): losing inline fill:none must not be promoted to !important: {pose_37_07}"
        );
        // Self-review: frozen SMIL `fill="green"` must not be overwritten by lost `[style*="animation"] { fill:blue }`.
        let r37_sr_gen = r#"<style>rect[style*="animation"] { fill:blue }</style><rect width="24" height="24" style="animation:spin 1s"><animate attributeName="fill" values="green;yellow" dur="1s"/></rect>"#;
        let pose_37_sr = static_pose(r37_sr_gen);
        assert!(
            pose_37_sr.contains(r#"<rect width="24" height="24" fill="green"></rect>"#),
            "R37 self-review (generator): frozen fill must not be clobbered by lost [style] rule: {pose_37_sr}"
        );

        // R37-08: External `href` replace BEFORE `<rect>` + child `additive="sum"` INSIDE `<rect>`
        // must freeze in exact document order (replace first, then additive -> `scale(-1 1) scale(1 -1)`),
        // while external `href` additive BEFORE `<rect>` + child replace INSIDE `<rect>` yields `scale(1 1)`.
        let r37_08_rep_add = r##"<animateTransform href="#r" attributeName="transform" type="scale" values="-1 1;-1 2" dur="1s"/><rect id="r" x="-10" y="-10" width="4" height="4"><animateTransform attributeName="transform" type="scale" additive="sum" values="1 -1;2 -1" dur="1s"/></rect>"##;
        let pose_37_08_a = static_pose(r37_08_rep_add);
        assert!(
            pose_37_08_a.contains(r#"transform="scale(-1 1) scale(1 -1)""#),
            "R37-08: earlier href replace + later child additive must compose both: {pose_37_08_a}"
        );
        let r37_08_add_rep = r##"<animateTransform href="#r" attributeName="transform" type="scale" additive="sum" values="-1 1;-1 2" dur="1s"/><rect id="r" x="4" y="4" width="4" height="4"><animateTransform attributeName="transform" type="scale" values="1 1;1 2" dur="1s"/></rect>"##;
        let pose_37_08_b = static_pose(r37_08_add_rep);
        assert!(
            pose_37_08_b.contains(r#"transform="scale(1 1)""#)
                && !pose_37_08_b.contains("scale(-1 1)"),
            "R37-08 control: earlier href additive + later child replace must replace: {pose_37_08_b}"
        );

        // R38-07 (generator): Case-sensitive SVG fragment refs (`url(#g)` vs `url(#G)`) must
        // trigger `[style]` compensation when inline `style` activates `rect[style] { fill:url(#G) }`.
        let r38_07_gen = r##"<defs><linearGradient id="g"><stop offset="0" stop-color="red"/></linearGradient><linearGradient id="G"><stop offset="0" stop-color="blue"/></linearGradient></defs><style>rect { opacity:1; fill:url(#g) } rect[style] { fill:url(#G) }</style><rect id="r" width="24" height="24"/><set href="#r" attributeName="opacity" to="0.5" dur="1s"/>"##;
        let pose_38_07 = static_pose(r38_07_gen);
        assert!(
            pose_38_07.contains("fill:url(#g)"),
            "R38-07 (generator): url(#g) vs url(#G) must compensate fill:url(#g): {pose_38_07}"
        );

        // R40-03: Non-CDATA `<style>` containing XML character references (`fill:&#35;f00;`)
        // must decode entities before CSS stripping so semicolons inside entities are never split.
        let r40_03 = r#"<style>rect{fill:&#35;f00;animation:fade 1s}</style><rect width="24" height="24"/>"#;
        let pose_40_03 = static_pose(r40_03);
        assert!(
            pose_40_03.contains("fill:#f00") && !pose_40_03.contains("&#35}"),
            "R40-03: entity-encoded #f00 in <style> must stay valid XML/CSS: {pose_40_03}"
        );

        // R40-06 (generator): Uppercase `RECT` selector must not match lowercase SVG `<rect>`.
        let r40_06_upper = r#"<style>RECT { fill: red; }</style><rect width="24" height="24"><animate attributeName="fill" values="green;blue" dur="1s"/></rect>"#;
        let pose_40_06_upper = static_pose(r40_06_upper);
        assert!(
            pose_40_06_upper.contains(r#"fill="green""#)
                && !pose_40_06_upper.contains("style=\"fill:green\""),
            "R40-06 (generator): uppercase RECT must not match lowercase <rect>: {pose_40_06_upper}"
        );
        let r40_06_lower = r#"<style>rect { fill: red; }</style><rect width="24" height="24"><animate attributeName="fill" values="green;blue" dur="1s"/></rect>"#;
        let pose_40_06_lower = static_pose(r40_06_lower);
        assert!(
            pose_40_06_lower.contains(r#"style="fill:green""#),
            "R40-06 control: lowercase rect must match <rect> and emit inline style override: {pose_40_06_lower}"
        );

        // R41-01: Mixed CDATA + XML character reference inside `<style>` must preserve static `fill:#f00`.
        let r41_01 = r#"<style><![CDATA[rect{fill:]]>&#35;f00;animation:fade 1s}</style><rect width="24" height="24"/>"#;
        let pose_41_01 = static_pose(r41_01);
        assert!(
            pose_41_01.contains("fill:#f00") && !pose_41_01.contains("<![CDATA["),
            "R41-01: mixed CDATA + entity in <style> must keep fill:#f00: {pose_41_01}"
        );

        // R41-03: `@media all` competing fill rule must trigger inline override for frozen `<animate>`.
        let r41_03 = r#"<style>@media all { rect { fill:red } }</style><rect width="24" height="24"><animate attributeName="fill" values="green;blue" dur="1s"/></rect>"#;
        let pose_41_03 = static_pose(r41_03);
        assert!(
            pose_41_03.contains(r#"style="fill:green""#),
            "R41-03: @media all competing fill must emit inline style override: {pose_41_03}"
        );

        // R41-04: XML attribute lookup/update is case-sensitive (`FILL` != `fill`).
        let r41_04 = r#"<rect width="24" height="24" FILL="red" fill="blue"><animate attributeName="fill" values="green;yellow" dur="1s"/></rect>"#;
        let pose_41_04 = static_pose(r41_04);
        assert!(
            pose_41_04.contains(r#"FILL="red""#) && pose_41_04.contains(r#"fill="green""#),
            "R41-04: freeze must update lowercase fill without clobbering uppercase FILL: {pose_41_04}"
        );

        // R42-01 & R43-01: `</style>` inside CDATA and multi-byte UTF-8 inside `<style>` must not truncate or panic.
        let r42_01 = r#"<style><![CDATA[/* </style> 中文 */rect{fill:]]>&#35;f00;animation:fade 1s}</style><rect width="24" height="24"/>"#;
        let pose_42_01 = static_pose(r42_01);
        assert!(
            pose_42_01.contains("<style>rect{fill:#f00}</style>")
                && pose_42_01.matches("</style>").count() == 1,
            "R42-01: </style> inside CDATA must not truncate <style>: {pose_42_01}"
        );
        let r43_01 = r#"<style>/* 中文 */path{fill:red;animation:fade 1s}</style><path d="M0 0h10"/>"#;
        let pose_43_01 = static_pose(r43_01);
        assert!(
            pose_43_01.contains("fill:red"),
            "R43-01: multi-byte UTF-8 inside <style> must not panic: {pose_43_01}"
        );
    }
}
