use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement, JSXExpression,
};
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

use crate::adapters::common::{
    escape_xml_attr, find_jsx_elements_by_tag, format_js_number, jsx_ident_name, kebab_basic,
    parse_svg_font,
};
use crate::sources::{ExtractedCollection, ExtractedIcon, InsertionMap, PublisherAccess};

fn svg_name(relative: &str, rule: &Value) -> Result<String, String> {
    let mut name = relative.to_string();
    if let Some(strip) = rule.get("stripPrefix").and_then(Value::as_str) {
        if !name.starts_with(strip) {
            return Err(format!("{relative}: does not start with {strip}"));
        }
        name = name[strip.len()..].to_string();
    }
    if rule.get("basename").and_then(Value::as_bool).unwrap_or(false)
        && let Some(pos) = name.rfind('/')
    {
        name = name[pos + 1..].to_string();
    }
    if name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".svg") {
        name.truncate(name.len() - 4);
    }
    if let Some(renames) = rule.get("rename").and_then(Value::as_array) {
        for r in renames {
            let pat = r["pattern"].as_str().unwrap_or("");
            let rep = r["replacement"].as_str().unwrap_or("");
            let re = Regex::new(pat).map_err(|e| format!("invalid rename regex {pat:?}: {e}"))?;
            name = re.replace_all(&name, rep).into_owned();
        }
    }
    name = name.replace('/', "-");
    if rule.get("kebabCase").and_then(Value::as_bool).unwrap_or(false) {
        name = kebab_basic(&name);
    }
    let pre = rule.get("prefix").and_then(Value::as_str).unwrap_or("");
    let suf = rule.get("suffix").and_then(Value::as_str).unwrap_or("");
    Ok(format!("{pre}{name}{suf}"))
}

fn qualified(value: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"[^a-z0-9]+").unwrap());
    let lower = value.to_ascii_lowercase();
    re.replace_all(&lower, "-")
        .trim_matches('-')
        .to_string()
}

fn collect_svg_files(
    prefix: &str,
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    let mut owners: HashMap<String, String> = HashMap::new();
    let assets = entry["assets"]
        .as_array()
        .ok_or_else(|| format!("{prefix}: missing assets"))?;

    for rule in assets {
        let glob = rule["glob"].as_str().unwrap_or("");
        let exclude: Vec<String> = rule
            .get("exclude")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let files = access.list(glob, &exclude)?;
        if files.is_empty() {
            return Err(format!("{prefix}: no publisher assets match {glob}"));
        }
        for file in files {
            let mut name = svg_name(&file, rule)?;
            if owners.contains_key(&name) {
                let dir = file
                    .rsplit_once('/')
                    .map(|(d, _)| d.rsplit_once('/').map_or(d, |(_, b)| b))
                    .unwrap_or("");
                let qual_src = rule
                    .get("category")
                    .and_then(Value::as_str)
                    .unwrap_or(dir);
                let q = qualified(qual_src);
                let q = if q.is_empty() { "alternate" } else { q.as_str() };
                let base = format!("{name}-{q}");
                name = base.clone();
                let mut idx = 2usize;
                while owners.contains_key(&name) {
                    name = format!("{base}-{idx}");
                    idx += 1;
                }
            }
            if name.is_empty()
                || name
                    .bytes()
                    .any(|b| b <= 0x20 || b == b'/' || b == b'\\')
            {
                return Err(format!("{prefix}: invalid icon name {name:?} ({file})"));
            }
            owners.insert(name.clone(), file.clone());
            let svg = String::from_utf8(access.read(&file)?)
                .map_err(|e| format!("{prefix}: {file}: invalid UTF-8: {e}"))?;
            icons.insert(
                name.clone(),
                ExtractedIcon {
                    svg,
                    source_file: file,
                    source_files: Vec::new(),
                },
            );
            if let Some(cat) = rule.get("category").and_then(Value::as_str) {
                categories.entry(cat.to_string()).or_default().push(name);
            }
        }
    }

    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

fn stash_svg_attr(name: &str, prefix: &str) -> Result<Option<&'static str>, String> {
    if name == "ref" {
        return Ok(None);
    }
    let mapped = match name {
        "clipPath" => Some("clip-path"),
        "clipRule" => Some("clip-rule"),
        "fillOpacity" => Some("fill-opacity"),
        "fillRule" => Some("fill-rule"),
        "strokeDasharray" => Some("stroke-dasharray"),
        "strokeDashoffset" => Some("stroke-dashoffset"),
        "strokeLinecap" => Some("stroke-linecap"),
        "strokeLinejoin" => Some("stroke-linejoin"),
        "strokeMiterlimit" => Some("stroke-miterlimit"),
        "strokeOpacity" => Some("stroke-opacity"),
        "strokeWidth" => Some("stroke-width"),
        "stopColor" => Some("stop-color"),
        "stopOpacity" => Some("stop-opacity"),
        "xlinkHref" => Some("xlink:href"),
        "baseFrequency" => Some("baseFrequency"),
        "clipPathUnits" => Some("clipPathUnits"),
        "gradientTransform" => Some("gradientTransform"),
        "gradientUnits" => Some("gradientUnits"),
        "lengthAdjust" => Some("lengthAdjust"),
        "markerHeight" => Some("markerHeight"),
        "markerWidth" => Some("markerWidth"),
        "maskUnits" => Some("maskUnits"),
        "numOctaves" => Some("numOctaves"),
        "pathLength" => Some("pathLength"),
        "patternUnits" => Some("patternUnits"),
        "preserveAspectRatio" => Some("preserveAspectRatio"),
        "refX" => Some("refX"),
        "refY" => Some("refY"),
        "spreadMethod" => Some("spreadMethod"),
        "startOffset" => Some("startOffset"),
        "stitchTiles" => Some("stitchTiles"),
        "textLength" => Some("textLength"),
        "viewBox" => Some("viewBox"),
        _ => None,
    };
    if let Some(m) = mapped {
        return Ok(Some(m));
    }
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(format!("{prefix}: unmapped JSX SVG attribute {name}"));
    }
    Ok(None)
}

fn stash_attr_value(val: Option<&JSXAttributeValue<'_>>, prefix: &str) -> Result<String, String> {
    let Some(val) = val else {
        return Ok(String::new());
    };
    match val {
        JSXAttributeValue::StringLiteral(s) => Ok(s.value.display().to_string()),
        JSXAttributeValue::ExpressionContainer(c) => match &c.expression {
            JSXExpression::Identifier(id) if id.name == "color" => Ok("currentColor".to_string()),
            JSXExpression::StringLiteral(s) => Ok(s.value.display().to_string()),
            JSXExpression::NumericLiteral(n) => Ok(format_js_number(n.value)),
            other => Err(format!(
                "{prefix}: unsupported JSX attribute expression {other:?}"
            )),
        },
        other => Err(format!("{prefix}: unsupported JSX attribute value {other:?}")),
    }
}

fn render_stash_jsx(el: &JSXElement<'_>, prefix: &str) -> Result<String, String> {
    let tag = jsx_ident_name(&el.opening_element.name)
        .ok_or_else(|| format!("{prefix}: unsupported JSX element name"))?;
    let mut attrs = Vec::new();
    for attr in &el.opening_element.attributes {
        match attr {
            JSXAttributeItem::SpreadAttribute(_) => {
                if tag == "svg" {
                    continue;
                }
                return Err(format!("{prefix}: unsupported spread attribute on <{tag}>"));
            }
            JSXAttributeItem::Attribute(a) => {
                let raw_name = match &a.name {
                    JSXAttributeName::Identifier(id) => id.name.as_str(),
                    other => {
                        return Err(format!(
                            "{prefix}: unsupported JSX attribute name {other:?}"
                        ));
                    }
                };
                if raw_name == "ref" {
                    continue;
                }
                let attr_name = match stash_svg_attr(raw_name, prefix)? {
                    Some(mapped) => mapped.to_string(),
                    None => raw_name.to_string(),
                };
                let value = stash_attr_value(a.value.as_ref(), prefix)?;
                attrs.push(format!(r#"{attr_name}="{}""#, escape_xml_attr(&value)));
            }
        }
    }
    let rendered = if attrs.is_empty() {
        tag.to_string()
    } else {
        format!("{tag} {}", attrs.join(" "))
    };
    let mut children = Vec::new();
    for child in &el.children {
        match child {
            JSXChild::Text(t) => {
                if !t.value.trim().is_empty() {
                    return Err(format!("{prefix}: unexpected JSX text in <{tag}>"));
                }
            }
            JSXChild::ExpressionContainer(c) => {
                if matches!(c.expression, JSXExpression::EmptyExpression(_)) {
                    continue;
                }
                return Err(format!("{prefix}: unsupported JSX expression child"));
            }
            JSXChild::Element(ch) => children.push(render_stash_jsx(ch, prefix)?),
            _ => return Err(format!("{prefix}: unsupported JSX child")),
        }
    }
    if children.is_empty() {
        Ok(format!("<{rendered}/>"))
    } else {
        Ok(format!("<{rendered}>{}</{tag}>", children.join("")))
    }
}

fn stash_name(file: &str, suffix: &str) -> String {
    static B1: OnceLock<Regex> = OnceLock::new();
    static B2: OnceLock<Regex> = OnceLock::new();
    static B3: OnceLock<Regex> = OnceLock::new();
    static B4: OnceLock<Regex> = OnceLock::new();
    let b1 = B1.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let b2 = B2.get_or_init(|| Regex::new(r"([A-Z]+)([A-Z][a-z])").unwrap());
    let b3 = B3.get_or_init(|| Regex::new(r"([a-zA-Z])(\d)").unwrap());
    let b4 = B4.get_or_init(|| Regex::new(r"(\d)([a-zA-Z])").unwrap());
    let base = file.rsplit_once('/').map_or(file, |(_, f)| f);
    let base = base.strip_suffix("Icon.tsx").unwrap_or(base);
    let s = b1.replace_all(base, "$1-$2");
    let s = b2.replace_all(&s, "$1-$2");
    let s = b3.replace_all(&s, "$1-$2");
    let s = b4.replace_all(&s, "$1-$2");
    format!("{}{suffix}", s.to_ascii_lowercase())
}

fn collect_stash(
    prefix: &str,
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let mut icons = BTreeMap::new();
    let pkgs = options
        .get("packages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for pkg in pkgs {
        let pkg_path = pkg["path"].as_str().unwrap_or("");
        let suffix = pkg.get("suffix").and_then(Value::as_str).unwrap_or("");
        let files: Vec<String> = access
            .list(&format!("{pkg_path}/*.tsx"), &[])?
            .into_iter()
            .filter(|f| f.ends_with("Icon.tsx"))
            .collect();
        if files.is_empty() {
            return Err(format!("{prefix}: no Stash icon components under {pkg_path}"));
        }
        for file in files {
            let name = stash_name(&file, suffix);
            if name.is_empty()
                || name
                    .bytes()
                    .any(|b| b <= 0x20 || b == b'/' || b == b'\\')
            {
                return Err(format!("{prefix}: invalid icon name {name:?} ({file})"));
            }
            if icons.contains_key(&name) {
                return Err(format!("{prefix}: duplicate icon name {name} ({file})"));
            }
            let source = String::from_utf8(access.read(&file)?)
                .map_err(|e| format!("{prefix}: {file}: invalid UTF-8: {e}"))?;
            let allocator = Allocator::default();
            let parsed = Parser::new(&allocator, &source, SourceType::tsx()).parse();
            if !parsed.diagnostics.is_empty() {
                return Err(format!(
                    "{prefix}: {file}: cannot parse TSX ({})",
                    parsed.diagnostics[0]
                ));
            }
            let mut found = Vec::new();
            find_jsx_elements_by_tag(&parsed.program.body, "svg", &mut found);
            let svg_el = found
                .first()
                .ok_or_else(|| format!("{prefix}: {file}: no JSX <svg> element"))?;
            let rendered = render_stash_jsx(svg_el, prefix)?;
            let doc = if rendered.contains("xmlns=") {
                rendered
            } else {
                rendered.replacen("<svg", r#"<svg xmlns="http://www.w3.org/2000/svg""#, 1)
            };
            icons.insert(
                name,
                ExtractedIcon {
                    svg: doc,
                    source_file: file,
                    source_files: Vec::new(),
                },
            );
        }
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

fn css_codepoint(value: &str, prefix: &str) -> Result<String, String> {
    static HEX: OnceLock<Regex> = OnceLock::new();
    let hex_re = HEX.get_or_init(|| Regex::new(r"^\\([0-9a-fA-F]{1,6})\s?$").unwrap());
    if let Some(cap) = hex_re.captures(value) {
        let cp = u32::from_str_radix(&cap[1], 16)
            .map_err(|_| format!("{prefix}: unsupported CSS content value {value:?}"))?;
        let ch = char::from_u32(cp)
            .ok_or_else(|| format!("{prefix}: unsupported CSS content value {value:?}"))?;
        return Ok(ch.to_string());
    }
    if value.chars().count() == 1 {
        return Ok(value.to_string());
    }
    Err(format!(
        "{prefix}: unsupported CSS content value {value:?}"
    ))
}

fn collect_vesper(
    prefix: &str,
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let font_path = options["font"]
        .as_str()
        .ok_or_else(|| format!("{prefix}: missing adapterOptions.font"))?;
    let css_path = options["css"]
        .as_str()
        .ok_or_else(|| format!("{prefix}: missing adapterOptions.css"))?;
    let font_src = String::from_utf8(access.read(font_path)?)
        .map_err(|e| format!("{prefix}: {font_path}: {e}"))?;
    let css_raw = String::from_utf8(access.read(css_path)?)
        .map_err(|e| format!("{prefix}: {css_path}: {e}"))?;
    static COMMENT: OnceLock<Regex> = OnceLock::new();
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    static CONTENT: OnceLock<Regex> = OnceLock::new();
    static SEL: OnceLock<Regex> = OnceLock::new();
    let css = COMMENT
        .get_or_init(|| Regex::new(r"(?s)/\*.*?\*/").unwrap())
        .replace_all(&css_raw, "");
    let parsed = parse_svg_font(&font_src, font_path)
        .map_err(|e| format!("{prefix}: {e}"))?;
    let units = parsed
        .face_attrs
        .get("units-per-em")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let ascent = parsed
        .face_attrs
        .get("ascent")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let descent = parsed
        .face_attrs
        .get("descent")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let advance = parsed
        .font_attrs
        .get("horiz-adv-x")
        .or_else(|| parsed.face_attrs.get("horiz-adv-x"))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let (Some(_units), Some(ascent), Some(descent), Some(advance)) =
        (units, ascent, descent, advance)
    else {
        return Err(format!("{prefix}: {font_path}: incomplete font-face metrics"));
    };
    let mut glyphs: HashMap<String, String> = HashMap::new();
    for g in parsed.glyphs {
        if let (Some(u), Some(d)) = (g.get("unicode"), g.get("d"))
            && !d.is_empty()
        {
            glyphs.insert(u.clone(), d.clone());
        }
    }
    let height = ascent - descent;

    let block_re = BLOCK.get_or_init(|| Regex::new(r"([^{}]+)\{([^{}]*)\}").unwrap());
    let content_re = CONTENT.get_or_init(|| Regex::new(r#"content\s*:\s*"([^"]*)""#).unwrap());
    let sel_re = SEL.get_or_init(|| Regex::new(r"^\.vs-([a-zA-Z0-9_-]+):before$").unwrap());

    let mut rules: Vec<(Vec<String>, String)> = Vec::new();
    for cap in block_re.captures_iter(&css) {
        let Some(c_cap) = content_re.captures(&cap[2]) else {
            continue;
        };
        let mut names = Vec::new();
        for s in cap[1].split(',') {
            if let Some(nc) = sel_re.captures(s.trim()) {
                names.push(nc[1].to_string());
            }
        }
        if !names.is_empty() {
            rules.push((names, c_cap[1].to_string()));
        }
    }
    if rules.is_empty() {
        return Err(format!(
            "{prefix}: {css_path}: no .vs-*:before content rules"
        ));
    }

    let mut icons = BTreeMap::new();
    let mut aliases = InsertionMap::new();
    for (names, val) in rules {
        let ch = css_codepoint(&val, prefix)?;
        let outline = glyphs.get(&ch).ok_or_else(|| {
            format!(
                "{prefix}: {css_path}: class .vs-{} references a missing glyph {ch:?}",
                names[0]
            )
        })?;
        let name = names[0].clone();
        if icons.contains_key(&name) {
            return Err(format!("{prefix}: duplicate Vesper icon {name}"));
        }
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}"><path fill="currentColor" d="{}" transform="translate(0 {}) scale(1 -1)"/></svg>"#,
            format_js_number(advance),
            format_js_number(height),
            escape_xml_attr(outline),
            format_js_number(ascent),
        );
        icons.insert(
            name.clone(),
            ExtractedIcon {
                svg,
                source_file: font_path.to_string(),
                source_files: vec![css_path.to_string()],
            },
        );
        for alias in names.into_iter().skip(1) {
            if icons.contains_key(&alias) || aliases.contains_key(&alias) {
                continue;
            }
            aliases.insert(alias, serde_json::json!({ "parent": name }));
        }
    }
    Ok(ExtractedCollection {
        icons,
        aliases,
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

fn simple_icons_slug(title: &str) -> String {
    let stripped: String = title
        .nfd()
        .filter(|&c| !('\u{0300}'..='\u{036f}').contains(&c))
        .collect();
    let lower = stripped
        .to_lowercase()
        .replace('+', "plus")
        .replace('.', "dot")
        .replace('&', "and");
    lower
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

fn license_types(entry: &Value) -> Vec<String> {
    let Some(lic) = entry.get("license") else {
        return Vec::new();
    };
    if lic.is_null() {
        return Vec::new();
    }
    if let Some(arr) = lic.as_array() {
        return arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .or_else(|| item.get("type").and_then(Value::as_str))
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            })
            .collect();
    }
    if let Some(s) = lic.as_str() {
        return vec![s.to_string()];
    }
    if let Some(t) = lic.get("type").and_then(Value::as_str)
        && !t.is_empty()
    {
        return vec![t.to_string()];
    }
    Vec::new()
}

fn collect_simple_icons(
    prefix: &str,
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let allowed: HashSet<String> = options
        .get("licenses")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if allowed.is_empty() {
        return Err(format!("{prefix}: adapterOptions.licenses is required"));
    }
    let default_license = "CC0-1.0";
    let meta_path = options["metadata"]
        .as_str()
        .ok_or_else(|| format!("{prefix}: adapterOptions.metadata is required"))?;
    let meta_raw = String::from_utf8(access.read(meta_path)?)
        .map_err(|e| format!("{prefix}: {meta_path}: {e}"))?;
    let metadata: Vec<Value> = serde_json::from_str(&meta_raw)
        .map_err(|e| format!("{prefix}: {meta_path}: {e}"))?;
    let mut by_slug: HashMap<String, Value> = HashMap::new();
    for item in metadata {
        let slug = item
            .get("slug")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| simple_icons_slug(item["title"].as_str().unwrap_or("")));
        by_slug.insert(slug, item);
    }
    let files = access.list("icons/*.svg", &[])?;
    if files.is_empty() {
        return Err(format!("{prefix}: no publisher SVG icons"));
    }
    static SLUG_RE: OnceLock<Regex> = OnceLock::new();
    let slug_re = SLUG_RE.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9._-]*$").unwrap());
    let mut icons = BTreeMap::new();
    for file in files {
        let base = file.rsplit_once('/').map_or(file.as_str(), |(_, f)| f);
        let slug = base.strip_suffix(".svg").unwrap_or(base);
        let item = by_slug.get(slug).ok_or_else(|| {
            format!("{prefix}: {file}: publisher metadata has no entry for {slug:?}")
        })?;
        let mut types = license_types(item);
        if types.is_empty() {
            if !allowed.contains(default_license) {
                return Err(format!(
                    "{prefix}: {file}: no per-icon license and {default_license} is not approved"
                ));
            }
            types.push(default_license.to_string());
        }
        if types.iter().any(|t| !allowed.contains(t)) {
            continue;
        }
        if !slug_re.is_match(slug) {
            return Err(format!("{prefix}: unexpected icon filename {file}"));
        }
        let svg = String::from_utf8(access.read(&file)?)
            .map_err(|e| format!("{prefix}: {file}: {e}"))?;
        icons.insert(
            slug.to_string(),
            ExtractedIcon {
                svg,
                source_file: file,
                source_files: vec![meta_path.to_string()],
            },
        );
    }
    if icons.is_empty() {
        return Err(format!(
            "{prefix}: no icons passed the per-icon license filter"
        ));
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

fn collect_thesvg(
    prefix: &str,
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let allowed: HashSet<String> = options
        .get("licenses")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if allowed.is_empty() {
        return Err(format!("{prefix}: adapterOptions.licenses is required"));
    }
    let variant = options
        .get("variant")
        .and_then(Value::as_str)
        .unwrap_or("mono");
    let meta_path = options["metadata"]
        .as_str()
        .ok_or_else(|| format!("{prefix}: adapterOptions.metadata is required"))?;
    let meta_raw = String::from_utf8(access.read(meta_path)?)
        .map_err(|e| format!("{prefix}: {meta_path}: {e}"))?;
    let mut metadata: Vec<Value> = serde_json::from_str(&meta_raw)
        .map_err(|e| format!("{prefix}: {meta_path}: {e}"))?;
    metadata.sort_by(|a, b| {
        a["slug"]
            .as_str()
            .unwrap_or("")
            .cmp(b["slug"].as_str().unwrap_or(""))
    });
    let present: HashSet<String> = access
        .list("public/icons/**/*.svg", &[])?
        .into_iter()
        .collect();
    let mut icons = BTreeMap::new();
    for item in metadata {
        let lic = item.get("license").and_then(Value::as_str).unwrap_or("");
        if !allowed.contains(lic) {
            continue;
        }
        let variants = item.get("variants").and_then(Value::as_object);
        let chosen = variants.and_then(|v| {
            v.get(variant).and_then(Value::as_str).or_else(|| {
                if variant == "color" {
                    v.get("default").and_then(Value::as_str)
                } else {
                    None
                }
            })
        });
        let Some(chosen) = chosen else {
            continue;
        };
        let slug = item["slug"].as_str().unwrap_or("");
        let file = format!("public{chosen}");
        if !present.contains(&file) {
            return Err(format!(
                "{prefix}: {slug}: manifest variant is not published at {file}"
            ));
        }
        if icons.contains_key(slug) {
            return Err(format!("{prefix}: duplicate icon slug {slug}"));
        }
        let svg = String::from_utf8(access.read(&file)?)
            .map_err(|e| format!("{prefix}: {file}: {e}"))?;
        icons.insert(
            slug.to_string(),
            ExtractedIcon {
                svg,
                source_file: file,
                source_files: vec![meta_path.to_string()],
            },
        );
    }
    if icons.is_empty() {
        return Err(format!(
            "{prefix}: no icons passed the per-icon license filter"
        ));
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

pub fn collect(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let options = entry
        .get("adapterOptions")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let prefix = entry
        .get("info")
        .and_then(|i| i.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("collection");
    match options.get("kind").and_then(Value::as_str) {
        Some("svg-files") => collect_svg_files(prefix, entry, access),
        Some("stash-tsx") => collect_stash(prefix, &options, access),
        Some("vesper-font") => collect_vesper(prefix, &options, access),
        Some("simple-icons-json") => collect_simple_icons(prefix, &options, access),
        Some("thesvg-json") => collect_thesvg(prefix, &options, access),
        other => Err(format!("{prefix}: unsupported qz adapter kind {other:?}")),
    }
}
