use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Expression, JSXAttribute, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild,
    JSXElement, JSXExpression, TemplateLiteral,
};
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::{Map, Value};

use crate::adapters::common::{
    camel_to_kebab_attr, escape_xml_attr_no_gt, find_jsx_elements_by_tag, format_js_number,
    jsx_ident_name, parse_svg_font,
};
use crate::sources::{ExtractedCollection, ExtractedIcon, InsertionMap, PublisherAccess};

const SVG_NS: &str = "http://www.w3.org/2000/svg";

fn kebab_gp(value: &str) -> String {
    static CAMEL: OnceLock<Regex> = OnceLock::new();
    static SEP: OnceLock<Regex> = OnceLock::new();
    static DASH: OnceLock<Regex> = OnceLock::new();
    let camel = CAMEL.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let sep = SEP.get_or_init(|| Regex::new(r"[_\s]+").unwrap());
    let dash = DASH.get_or_init(|| Regex::new(r"-+").unwrap());
    let s = camel.replace_all(value, "$1-$2");
    let s = sep.replace_all(&s, "-");
    let s = dash.replace_all(&s, "-");
    s.trim_matches('-').to_lowercase()
}

fn stem_svg(file: &str) -> &str {
    let base = file.rsplit_once('/').map_or(file, |(_, f)| f);
    if base.len() >= 4 && base.as_bytes()[base.len() - 4..].eq_ignore_ascii_case(b".svg") {
        &base[..base.len() - 4]
    } else {
        base
    }
}

fn assert_svg(svg: &str, source: &str) -> Result<(), String> {
    if !(svg.contains("<svg ") || svg.contains("<svg>")) {
        return Err(format!("gp adapter: {source} is not a complete SVG document"));
    }
    Ok(())
}

fn ensure_unique(
    icons: &BTreeMap<String, ExtractedIcon>,
    name: &str,
    source: &str,
) -> Result<(), String> {
    if icons.contains_key(name) {
        return Err(format!(
            "gp adapter: duplicate publisher icon name {name} ({source})"
        ));
    }
    Ok(())
}

fn collect_game_icons(access: &mut dyn PublisherAccess) -> Result<ExtractedCollection, String> {
    let files = access.list("*/*.svg", &[])?;
    if files.is_empty() {
        return Err("gp adapter: game-icons: no publisher SVG files".to_string());
    }
    let mut stem_count: HashMap<String, usize> = HashMap::new();
    for file in &files {
        *stem_count.entry(stem_svg(file).to_string()).or_insert(0) += 1;
    }
    let mut icons = BTreeMap::new();
    for file in files {
        let author = file.split('/').next().unwrap_or("");
        let fs = stem_svg(&file);
        let name = if stem_count[fs] == 1 {
            fs.to_string()
        } else {
            format!("{fs}-{}", kebab_gp(author))
        };
        ensure_unique(&icons, &name, &file)?;
        let svg = String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
        assert_svg(&svg, &file)?;
        icons.insert(
            name,
            ExtractedIcon {
                svg,
                source_file: file,
                source_files: Vec::new(),
            },
        );
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

fn collect_glyphs(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let set = entry["adapterOptions"]["set"].as_str().unwrap_or("");
    let variant = entry["adapterOptions"]["variant"].as_str().unwrap_or("");
    let mapping: &[(&str, &str)] = match variant {
        "base" => &[
            ("path", ""),
            ("bold", "-bold"),
            ("duo", "-duo"),
            ("outline", "-outline"),
        ],
        "poly" => &[("poly", "")],
        _ => {
            return Err(format!(
                "gp adapter: glyphs: unknown set/variant ({set:?}, {variant:?})"
            ));
        }
    };
    if set.is_empty() {
        return Err(format!(
            "gp adapter: glyphs: unknown set/variant ({set:?}, {variant:?})"
        ));
    }
    let map_file = format!("packages/svg/{set}/map.json");
    let comp_file = format!("packages/svg/{set}/components.json");
    let _ = access.list(&map_file, &[])?;
    let _ = access.list(&comp_file, &[])?;
    let docs: Value = serde_json::from_str(
        &String::from_utf8(access.read(&map_file)?).map_err(|e| format!("{map_file}: {e}"))?,
    )
    .map_err(|e| format!("{map_file}: {e}"))?;
    let comps: Vec<Value> = serde_json::from_str(
        &String::from_utf8(access.read(&comp_file)?).map_err(|e| format!("{comp_file}: {e}"))?,
    )
    .map_err(|e| format!("{comp_file}: expected a component array: {e}"))?;

    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    for comp in comps {
        let Some(comp_name) = comp.get("name").and_then(Value::as_str) else {
            return Err(format!("gp adapter: {comp_file}: component without a name"));
        };
        for &(key, suffix) in mapping {
            let Some(node_id) = comp
                .get("variants")
                .and_then(|v| v.get(key))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let Some(svg) = docs.get(node_id).and_then(Value::as_str) else {
                return Err(format!(
                    "gp adapter: {map_file}: no SVG document for {comp_name} variant {key} ({node_id})"
                ));
            };
            let name = format!("{}{suffix}", kebab_gp(comp_name));
            ensure_unique(&icons, &name, &format!("{comp_file}#{node_id}"))?;
            assert_svg(svg, &format!("{map_file}#{node_id}"))?;
            icons.insert(
                name.clone(),
                ExtractedIcon {
                    svg: svg.to_string(),
                    source_file: map_file.clone(),
                    source_files: vec![comp_file.clone()],
                },
            );
            if let Some(cats) = comp.get("categories").and_then(Value::as_array) {
                for c in cats {
                    if let Some(cs) = c.as_str() {
                        let k = kebab_gp(cs);
                        if !k.is_empty() {
                            categories.entry(k).or_default().push(name.clone());
                        }
                    }
                }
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

fn is_grommet_camel_attr(name: &str) -> bool {
    matches!(
        name,
        "attributeName"
            | "baseFrequency"
            | "baseProfile"
            | "calcMode"
            | "clipPathUnits"
            | "diffuseConstant"
            | "edgeMode"
            | "filterUnits"
            | "glyphRef"
            | "gradientTransform"
            | "gradientUnits"
            | "kernelMatrix"
            | "kernelUnitLength"
            | "keyPoints"
            | "keySplines"
            | "keyTimes"
            | "lengthAdjust"
            | "limitingConeAngle"
            | "markerHeight"
            | "markerUnits"
            | "markerWidth"
            | "maskContentUnits"
            | "maskUnits"
            | "numOctaves"
            | "pathLength"
            | "patternContentUnits"
            | "patternTransform"
            | "patternUnits"
            | "pointsAtX"
            | "pointsAtY"
            | "pointsAtZ"
            | "preserveAlpha"
            | "preserveAspectRatio"
            | "primitiveUnits"
            | "refX"
            | "refY"
            | "repeatCount"
            | "repeatDur"
            | "requiredExtensions"
            | "requiredFeatures"
            | "specularConstant"
            | "specularExponent"
            | "spreadMethod"
            | "startOffset"
            | "stdDeviation"
            | "stitchTiles"
            | "surfaceScale"
            | "systemLanguage"
            | "tableValues"
            | "targetX"
            | "targetY"
            | "textLength"
            | "viewBox"
            | "viewTarget"
            | "xChannelSelector"
            | "yChannelSelector"
            | "zoomAndPan"
    )
}

fn grommet_attr_name(name: &str) -> String {
    if is_grommet_camel_attr(name) {
        name.to_string()
    } else {
        camel_to_kebab_attr(name)
    }
}

fn resolve_template_literal(
    tpl: &TemplateLiteral<'_>,
    file: &str,
    prefix: &str,
) -> Result<String, String> {
    let mut out = String::new();
    for (i, q) in tpl.quasis.iter().enumerate() {
        if let Some(c) = q.value.cooked {
            out.push_str(&c.display().to_string());
        } else {
            out.push_str(q.value.raw.as_str());
        }
        if let Some(expr) = tpl.expressions.get(i) {
            if let Expression::Identifier(id) = expr
                && id.name == "prefix"
            {
                out.push_str(prefix);
            } else {
                return Err(format!("gp adapter: {file}: unsupported template expression"));
            }
        }
    }
    Ok(out)
}

fn grommet_literal_attr(
    attr: &JSXAttribute<'_>,
    file: &str,
    prefix: &str,
) -> Result<String, String> {
    let Some(val) = &attr.value else {
        return Ok(String::new());
    };
    match val {
        JSXAttributeValue::StringLiteral(s) => Ok(s.value.display().to_string()),
        JSXAttributeValue::ExpressionContainer(c) => match &c.expression {
            JSXExpression::StringLiteral(s) => Ok(s.value.display().to_string()),
            JSXExpression::NumericLiteral(n) => Ok(format_js_number(n.value)),
            JSXExpression::BooleanLiteral(b) => Ok(if b.value { "true" } else { "false" }.to_string()),
            JSXExpression::TemplateLiteral(t) => resolve_template_literal(t, file, prefix),
            JSXExpression::Identifier(id) if id.name == "prefix" => Ok(prefix.to_string()),
            _ => Err(format!("gp adapter: {file}: unsupported dynamic attribute")),
        },
        _ => Err(format!("gp adapter: {file}: unsupported attribute value type")),
    }
}

fn serialize_grommet_child(
    child: &JSXChild<'_>,
    file: &str,
    prefix: &str,
) -> Result<String, String> {
    match child {
        JSXChild::Text(t) => {
            if !t.value.trim().is_empty() {
                return Err(format!(
                    "gp adapter: {file}: unsupported text content in icon markup"
                ));
            }
            Ok(String::new())
        }
        JSXChild::ExpressionContainer(c) => match &c.expression {
            JSXExpression::EmptyExpression(_) => Ok(String::new()),
            JSXExpression::JSXElement(el) => serialize_grommet_element(el, file, prefix),
            JSXExpression::JSXFragment(f) => {
                let mut s = String::new();
                for ch in &f.children {
                    s.push_str(&serialize_grommet_child(ch, file, prefix)?);
                }
                Ok(s)
            }
            _ => Err(format!(
                "gp adapter: {file}: unsupported expression in icon markup"
            )),
        },
        JSXChild::Fragment(f) => {
            let mut s = String::new();
            for ch in &f.children {
                s.push_str(&serialize_grommet_child(ch, file, prefix)?);
            }
            Ok(s)
        }
        JSXChild::Element(el) => serialize_grommet_element(el, file, prefix),
        _ => Err(format!("gp adapter: {file}: unsupported JSX node")),
    }
}

fn serialize_grommet_element(
    el: &JSXElement<'_>,
    file: &str,
    prefix: &str,
) -> Result<String, String> {
    let tag = jsx_ident_name(&el.opening_element.name)
        .ok_or_else(|| format!("gp adapter: {file}: unsupported element name"))?;
    let mut attrs = String::new();
    for item in &el.opening_element.attributes {
        match item {
            JSXAttributeItem::SpreadAttribute(_) => continue,
            JSXAttributeItem::Attribute(a) => {
                let name = match &a.name {
                    JSXAttributeName::Identifier(id) => id.name.as_str(),
                    _ => return Err(format!("gp adapter: {file}: unsupported attribute name")),
                };
                if name == "a11yTitle" || name == "aria-label" {
                    continue;
                }
                let val = grommet_literal_attr(a, file, prefix)?;
                attrs.push_str(&format!(
                    r#" {}="{}""#,
                    grommet_attr_name(name),
                    escape_xml_attr_no_gt(&val)
                ));
            }
        }
    }
    let mut children = String::new();
    for ch in &el.children {
        children.push_str(&serialize_grommet_child(ch, file, prefix)?);
    }
    if children.is_empty() {
        Ok(format!("<{tag}{attrs}/>"))
    } else {
        Ok(format!("<{tag}{attrs}>{children}</{tag}>"))
    }
}

fn collect_grommet_icons(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let mut excluded: Vec<String> = vec!["src/js/icons/index.js".to_string()];
    if let Some(assets) = entry.get("assets").and_then(Value::as_array) {
        for rule in assets {
            if let Some(ex) = rule.get("exclude").and_then(Value::as_array) {
                for item in ex {
                    if let Some(s) = item.as_str()
                        && !excluded.iter().any(|e| e == s)
                    {
                        excluded.push(s.to_string());
                    }
                }
            }
        }
    }
    let files: Vec<String> = access
        .list("src/js/icons/*.js", &excluded)?
        .into_iter()
        .filter(|f| !excluded.iter().any(|e| e == f))
        .collect();
    if files.is_empty() {
        return Err("gp adapter: grommet-icons: no publisher component files".to_string());
    }
    let mut icons = BTreeMap::new();
    for file in files {
        let source = String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, &source, SourceType::jsx()).parse();
        if !parsed.diagnostics.is_empty() {
            return Err(format!("gp adapter: {file}: {}", parsed.diagnostics[0]));
        }
        let mut found = Vec::new();
        find_jsx_elements_by_tag(&parsed.program.body, "StyledIcon", &mut found);
        if found.len() != 1 {
            return Err(format!(
                "gp adapter: {file}: expected exactly one <StyledIcon> wrapper, found {}",
                found.len()
            ));
        }
        let el = found[0];
        let base = file.rsplit_once('/').map_or(file.as_str(), |(_, f)| f);
        let stem = base.strip_suffix(".js").unwrap_or(base);
        let prefix = format!("_grommeticons-{stem}");
        let mut view_box = "0 0 24 24".to_string();
        for attr in &el.opening_element.attributes {
            if let JSXAttributeItem::Attribute(a) = attr
                && let JSXAttributeName::Identifier(id) = &a.name
                && id.name == "viewBox"
            {
                view_box = grommet_literal_attr(a, &file, &prefix)?;
            }
        }
        let mut children = String::new();
        for ch in &el.children {
            children.push_str(&serialize_grommet_child(ch, &file, &prefix)?);
        }
        if children.is_empty() {
            continue;
        }
        let name = kebab_gp(stem);
        ensure_unique(&icons, &name, &file)?;
        let svg = format!(
            r#"<svg xmlns="{SVG_NS}" viewBox="{}">{children}</svg>"#,
            escape_xml_attr_no_gt(&view_box)
        );
        icons.insert(
            name,
            ExtractedIcon {
                svg,
                source_file: file,
                source_files: Vec::new(),
            },
        );
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

fn collect_openmoji(access: &mut dyn PublisherAccess) -> Result<ExtractedCollection, String> {
    let meta_file = "data/openmoji.json";
    let _ = access.list(meta_file, &[])?;
    let meta: Vec<Value> = serde_json::from_str(
        &String::from_utf8(access.read(meta_file)?).map_err(|e| format!("{meta_file}: {e}"))?,
    )
    .map_err(|e| format!("{meta_file}: expected an emoji array: {e}"))?;

    let mut names: HashMap<String, String> = HashMap::new();
    let mut groups: HashMap<String, String> = HashMap::new();
    let mut used: HashSet<String> = HashSet::new();
    for emoji in meta {
        let Some(hex) = emoji.get("hexcode").and_then(Value::as_str) else {
            continue;
        };
        let Some(ann) = emoji.get("annotation").and_then(Value::as_str) else {
            continue;
        };
        let hex_lower = hex.to_ascii_lowercase();
        let mut name = kebab_gp(ann);
        if name.is_empty() {
            return Err(format!("gp adapter: {meta_file}: unusable annotation {ann:?}"));
        }
        if used.contains(&name) {
            name = format!("{name}-{hex_lower}");
        }
        used.insert(name.clone());
        names.insert(hex_lower.clone(), name);
        if let Some(g) = emoji.get("group").and_then(Value::as_str) {
            groups.insert(hex_lower, kebab_gp(g));
        }
    }

    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    for (glob, suffix) in [("color/svg/*.svg", ""), ("black/svg/*.svg", "-black")] {
        for file in access.list(glob, &[])? {
            let hex = stem_svg(&file).to_ascii_lowercase();
            let base = names.get(&hex).ok_or_else(|| {
                format!("gp adapter: {file}: no publisher metadata entry for {hex}")
            })?;
            let name = format!("{base}{suffix}");
            ensure_unique(&icons, &name, &file)?;
            let svg =
                String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
            assert_svg(&svg, &file)?;
            icons.insert(
                name.clone(),
                ExtractedIcon {
                    svg,
                    source_file: file,
                    source_files: Vec::new(),
                },
            );
            if let Some(g) = groups.get(&hex)
                && !g.is_empty()
            {
                categories.entry(g.clone()).or_default().push(name);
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

fn ligature_name(unicode: &str) -> Option<String> {
    if unicode.len() == 1 && unicode.as_bytes()[0].is_ascii_uppercase() {
        return Some(format!("{}-upper-case", unicode.to_ascii_lowercase()));
    }
    let name = kebab_gp(unicode);
    static VALID: OnceLock<Regex> = OnceLock::new();
    let valid = VALID.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9-]*$").unwrap());
    if valid.is_match(&name) {
        Some(name)
    } else {
        None
    }
}

fn collect_ls_font(access: &mut dyn PublisherAccess) -> Result<ExtractedCollection, String> {
    let font_file = "LigatureSymbols-2.11.svg";
    let _ = access.list(font_file, &[])?;
    let xml = String::from_utf8(access.read(font_file)?)
        .map_err(|e| format!("gp adapter: {font_file}: {e}"))?;
    let parsed = parse_svg_font(&xml, font_file).map_err(|e| format!("gp adapter: {e}"))?;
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
    let (Some(units), Some(ascent), Some(descent)) = (units, ascent, descent) else {
        return Err(format!(
            "gp adapter: {font_file}: font-face is missing unit metrics"
        ));
    };
    let height = ascent - descent;
    let mut icons = BTreeMap::new();
    for g in parsed.glyphs {
        let (Some(unicode), Some(d)) = (g.get("unicode"), g.get("d")) else {
            continue;
        };
        if unicode.is_empty() || d.is_empty() {
            continue;
        }
        let Some(name) = ligature_name(unicode) else {
            continue;
        };
        let label = g.get("glyph-name").map(String::as_str).unwrap_or(unicode);
        ensure_unique(&icons, &name, &format!("{font_file}#{label}"))?;
        let adv = g
            .get("horiz-adv-x")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v != 0.0)
            .unwrap_or(units);
        let w = format_js_number(adv);
        let h = format_js_number(height);
        let asc = format_js_number(ascent);
        let svg = format!(
            r#"<svg xmlns="{SVG_NS}" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><g transform="translate(0 {asc}) scale(1 -1)"><path fill="currentColor" d="{}"/></g></svg>"#,
            escape_xml_attr_no_gt(d)
        );
        icons.insert(
            name,
            ExtractedIcon {
                svg,
                source_file: font_file.to_string(),
                source_files: Vec::new(),
            },
        );
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

fn read_css_escape(bytes: &[u8], index: usize, file: &str) -> Result<(String, usize), String> {
    let mut cursor = index + 1;
    if cursor >= bytes.len() {
        return Err(format!("gp adapter: {file}: unterminated CSS escape"));
    }
    let ch = bytes[cursor];
    if ch == b'\n' || ch == 0x0c {
        return Ok((String::new(), cursor + 1));
    }
    if ch == b'\r' {
        let next = if bytes.get(cursor + 1) == Some(&b'\n') {
            cursor + 2
        } else {
            cursor + 1
        };
        return Ok((String::new(), next));
    }
    let hex_start = cursor;
    while cursor < bytes.len() && cursor - hex_start < 6 && bytes[cursor].is_ascii_hexdigit() {
        cursor += 1;
    }
    if cursor == hex_start {
        let s = std::str::from_utf8(&bytes[cursor..])
            .map_err(|_| format!("gp adapter: {file}: invalid UTF-8"))?;
        let c = s.chars().next().unwrap();
        return Ok((c.to_string(), cursor + c.len_utf8()));
    }
    let hex_str = std::str::from_utf8(&bytes[hex_start..cursor]).unwrap();
    let mut cp = u32::from_str_radix(hex_str, 16).unwrap_or(0xfffd);
    if cp == 0 || cp > 0x10ffff || (0xd800..=0xdfff).contains(&cp) {
        cp = 0xfffd;
    }
    if cursor < bytes.len() {
        if bytes[cursor] == b'\r' && bytes.get(cursor + 1) == Some(&b'\n') {
            cursor += 2;
        } else if matches!(bytes[cursor], b' ' | b'\t' | b'\n' | b'\r' | 0x0c) {
            cursor += 1;
        }
    }
    let c = char::from_u32(cp).unwrap_or('\u{fffd}');
    Ok((c.to_string(), cursor))
}

fn read_css_string(content: &str, start: usize, file: &str) -> Result<(String, usize), String> {
    let bytes = content.as_bytes();
    let Some(&quote) = bytes.get(start) else {
        return Err(format!("gp adapter: {file}: expected a quoted CSS string"));
    };
    if quote != b'"' && quote != b'\'' {
        return Err(format!("gp adapter: {file}: expected a quoted CSS string"));
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == quote {
            return Ok((out, i + 1));
        }
        if b == b'\\' {
            let (val, next) = read_css_escape(bytes, i, file)?;
            out.push_str(&val);
            i = next;
            continue;
        }
        if b == b'\n' || b == b'\r' || b == 0x0c {
            return Err(format!("gp adapter: {file}: newline inside a CSS string"));
        }
        let s = &content[i..];
        let c = s.chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    Err(format!("gp adapter: {file}: unterminated CSS string"))
}

fn collect_css_font(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let map_icons = entry["adapterOptions"]["mode"].as_str() == Some("map-font");
    let css_file = if map_icons {
        "dist/css/map-icons.css"
    } else {
        "ps-icon-pack.css"
    };
    let font_file = if map_icons {
        "dist/fonts/map-icons.svg"
    } else {
        "fonts/prestashop-icon-font.svg"
    };
    let class_prefix = if map_icons { "map-icon-" } else { "ps-icon-" };
    let _ = access.list(css_file, &[])?;
    let _ = access.list(font_file, &[])?;
    let xml = String::from_utf8(access.read(font_file)?)
        .map_err(|e| format!("gp adapter: {font_file}: {e}"))?;
    let parsed = parse_svg_font(&xml, font_file).map_err(|e| format!("gp adapter: {e}"))?;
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
    let (Some(units), Some(ascent), Some(descent)) = (units, ascent, descent) else {
        return Err(format!(
            "gp adapter: {font_file}: font-face is missing unit metrics"
        ));
    };
    let mut by_unicode: HashMap<String, (String, f64)> = HashMap::new();
    for g in parsed.glyphs {
        if let (Some(u), Some(d)) = (g.get("unicode"), g.get("d"))
            && !u.is_empty()
            && !d.is_empty()
        {
            let adv = g
                .get("horiz-adv-x")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v != 0.0)
                .unwrap_or(units);
            by_unicode.insert(u.clone(), (d.clone(), adv));
        }
    }

    let css = String::from_utf8(access.read(css_file)?)
        .map_err(|e| format!("gp adapter: {css_file}: {e}"))?;
    let re = Regex::new(&format!(
        r"\.{}([a-z0-9-]+):before\s*\{{[^{{}}]*?content:\s*",
        regex::escape(class_prefix)
    ))
    .unwrap();
    let height = ascent - descent;
    let h = format_js_number(height);
    let asc = format_js_number(ascent);
    let mut icons = BTreeMap::new();
    let mut pos = 0usize;
    while let Some(cap) = re.captures(&css[pos..]) {
        let m = cap.get(0).unwrap();
        let class_name = cap[1].to_string();
        let str_start = pos + m.end();
        let (unicode, next) = read_css_string(&css, str_start, css_file)?;
        pos = next;
        let Some((d, adv)) = by_unicode.get(&unicode) else {
            return Err(format!(
                "gp adapter: {css_file}: .{class_prefix}{class_name} has no outline in {font_file} ({unicode:?})"
            ));
        };
        let name = kebab_gp(&class_name);
        ensure_unique(&icons, &name, &format!("{css_file}.{class_prefix}{class_name}"))?;
        let w = format_js_number(*adv);
        let svg = format!(
            r#"<svg xmlns="{SVG_NS}" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><g transform="translate(0 {asc}) scale(1 -1)"><path fill="currentColor" d="{}"/></g></svg>"#,
            escape_xml_attr_no_gt(d)
        );
        icons.insert(
            name,
            ExtractedIcon {
                svg,
                source_file: font_file.to_string(),
                source_files: vec![css_file.to_string()],
            },
        );
    }
    if icons.is_empty() {
        return Err(format!(
            "gp adapter: {css_file}: no {class_prefix} rules found"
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
    let mode = entry
        .get("adapterOptions")
        .and_then(|o| o.get("mode"))
        .and_then(Value::as_str);
    let res = match mode {
        Some("game-icons") => collect_game_icons(access)?,
        Some("glyphs") => collect_glyphs(entry, access)?,
        Some("grommet-icons") => collect_grommet_icons(entry, access)?,
        Some("openmoji") => collect_openmoji(access)?,
        Some("ls-font") => collect_ls_font(access)?,
        Some("ps-font") | Some("map-font") => collect_css_font(entry, access)?,
        other => return Err(format!("gp adapter: unknown adapterOptions.mode {other:?}")),
    };
    if res.icons.is_empty() {
        return Err(format!("gp adapter: {:?}: adapter produced no icons", mode.unwrap_or("")));
    }
    Ok(res)
}
