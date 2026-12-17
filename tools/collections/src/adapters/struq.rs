use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use oxc_allocator::Allocator;
use oxc_ast::ast::{BindingPattern, Expression, Statement, UnaryOperator};
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::{Map, Value};

use crate::adapters::common::{format_fixed_trim, format_js_number};
use crate::sources::{ExtractedCollection, ExtractedIcon, InsertionMap, PublisherAccess};

const CATALOG_FILE: &str = "dist/catalog.json";
const DRAW_FILE: &str = "dist/draw/index.js";
const NEUTRAL_PREFIX: &str = "dist/svg/neutral/";
const FADE: &str = "struq-draw-fade";
const STROKE: &str = "struq-draw-stroke";
const KEYFRAMES: &str = "@keyframes struq-draw-fade{from{opacity:0}to{opacity:1}}@keyframes struq-draw-stroke{from{stroke-dasharray:1;stroke-dashoffset:1}to{stroke-dasharray:1;stroke-dashoffset:0}}";

struct CatalogItem {
    name: String,
    tier: String,
    category: Option<String>,
}

struct DrawSpec {
    ease: [f64; 4],
    duration: f64,
    stagger: f64,
    cap_fade: f64,
    shapes: HashSet<String>,
}

fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9-]*$").unwrap())
}

fn read_catalog(text: &str) -> Result<Vec<CatalogItem>, String> {
    let data: Value = serde_json::from_str(text)
        .map_err(|e| format!("struq: {CATALOG_FILE} is not valid JSON: {e}"))?;
    let icons = data
        .get("icons")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| format!("struq: {CATALOG_FILE} must list the publisher icons"))?;
    let categories = data
        .get("categories")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("struq: {CATALOG_FILE} must list publisher categories"))?;
    let mut cat_ids = HashSet::new();
    for cat in categories {
        let Some(id) = cat.get("id").and_then(Value::as_str) else {
            return Err(format!("struq: invalid publisher category {:?}", cat.get("id")));
        };
        if !name_re().is_match(id) {
            return Err(format!("struq: invalid publisher category {id:?}"));
        }
        cat_ids.insert(id.to_string());
    }
    let mut seen = HashSet::new();
    let mut items = Vec::with_capacity(icons.len());
    for item in icons {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            return Err(format!(
                "struq: {CATALOG_FILE} has an invalid icon name {:?}",
                item.get("name")
            ));
        };
        if !name_re().is_match(name) {
            return Err(format!(
                "struq: {CATALOG_FILE} has an invalid icon name {name:?}"
            ));
        }
        let tier = item.get("tier").and_then(Value::as_str).unwrap_or("");
        if !matches!(tier, "icon" | "glyph" | "status") {
            return Err(format!(
                "struq: {name} has unsupported tier {:?}",
                item.get("tier")
            ));
        }
        let category = match item.get("category") {
            None => None,
            Some(v) => {
                let s = v.as_str().unwrap_or("");
                if !cat_ids.contains(s) {
                    return Err(format!("struq: {name} has unknown category {v:?}"));
                }
                Some(s.to_string())
            }
        };
        if !seen.insert(name.to_string()) {
            return Err(format!("struq: duplicate catalog icon name {name}"));
        }
        items.push(CatalogItem {
            name: name.to_string(),
            tier: tier.to_string(),
            category,
        });
    }
    Ok(items)
}

fn numeric_expr(expr: &Expression<'_>) -> Option<f64> {
    match expr {
        Expression::NumericLiteral(n) => Some(n.value),
        Expression::UnaryExpression(u) => match u.operator {
            UnaryOperator::UnaryNegation => numeric_expr(&u.argument).map(|v| -v),
            UnaryOperator::UnaryPlus => numeric_expr(&u.argument),
            _ => None,
        },
        _ => None,
    }
}

fn read_draw(source: &str) -> Result<DrawSpec, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::jsx()).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(format!(
            "struq: cannot parse {DRAW_FILE}: {}",
            parsed.diagnostics[0]
        ));
    }
    let mut decls: HashMap<String, &Expression<'_>> = HashMap::new();
    for stmt in &parsed.program.body {
        let Statement::VariableDeclaration(vd) = stmt else {
            continue;
        };
        for d in &vd.declarations {
            if let BindingPattern::BindingIdentifier(id) = &d.id
                && let Some(init) = &d.init
            {
                decls.insert(id.name.to_string(), init);
            }
        }
    }
    let get_pos_num = |name: &str| -> Result<f64, String> {
        let v = decls
            .get(name)
            .and_then(|e| numeric_expr(e))
            .filter(|v| v.is_finite() && *v > 0.0);
        v.ok_or_else(|| format!("struq: {DRAW_FILE} {name} must be a positive number literal"))
    };
    let Some(Expression::ArrayExpression(ease_arr)) = decls.get("EASE").copied() else {
        return Err(format!(
            "struq: {DRAW_FILE} EASE must be a four-value array literal"
        ));
    };
    if ease_arr.elements.len() != 4 {
        return Err(format!(
            "struq: {DRAW_FILE} EASE must be a four-value array literal"
        ));
    }
    let mut ease = [0.0; 4];
    for (i, el) in ease_arr.elements.iter().enumerate() {
        let v = el
            .as_expression()
            .and_then(numeric_expr)
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                format!("struq: {DRAW_FILE} EASE must contain number literals only")
            })?;
        ease[i] = v;
    }
    let Some(Expression::StringLiteral(shape_lit)) = decls.get("SHAPES").copied() else {
        return Err(format!("struq: {DRAW_FILE} SHAPES must be a string literal"));
    };
    static SHAPE_RE: OnceLock<Regex> = OnceLock::new();
    let shape_re = SHAPE_RE.get_or_init(|| Regex::new(r"^[a-z][a-z0-9]*$").unwrap());
    let shape_str = shape_lit.value.display().to_string();
    let shapes: HashSet<String> = shape_str
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if shapes.is_empty() || shapes.iter().any(|s| !shape_re.is_match(s)) {
        return Err(format!(
            "struq: {DRAW_FILE} SHAPES must list SVG shape element names"
        ));
    }
    Ok(DrawSpec {
        ease,
        duration: get_pos_num("DURATION")?,
        stagger: get_pos_num("STAGGER")?,
        cap_fade: get_pos_num("CAP_FADE")?,
        shapes,
    })
}

fn has_attr(attrs: &str, name: &str) -> bool {
    let pat = format!(r"(?:^|\s){}\s*=", regex::escape(name));
    Regex::new(&pat).unwrap().is_match(attrs)
}

fn attr_value(attrs: &str, name: &str) -> Option<String> {
    let pat = format!(
        r#"(?:^|\s){}\s*=\s*(?:"([^"]*)"|'([^']*)')"#,
        regex::escape(name)
    );
    let cap = Regex::new(&pat).unwrap().captures(attrs)?;
    cap.get(1)
        .or_else(|| cap.get(2))
        .map(|m| m.as_str().to_string())
}

fn add_attributes(tag: &str, text: &str) -> String {
    static END: OnceLock<Regex> = OnceLock::new();
    let re = END.get_or_init(|| Regex::new(r"(\s*/?)>$").unwrap());
    re.replace(tag, format!("{text}$1>")).into_owned()
}

fn seconds(v: f64) -> String {
    format!("{}s", format_fixed_trim(v, 4))
}

fn animate_shape(tag: &str, attrs: &str, draw: &DrawSpec, part_idx: usize) -> Result<String, String> {
    for forbidden in ["pathLength", "style", "stroke-dasharray", "stroke-dashoffset"] {
        if has_attr(attrs, forbidden) {
            return Err(format!(
                "struq: neutral publisher shape already carries {forbidden}"
            ));
        }
    }
    let delay = seconds(draw.stagger * part_idx as f64);
    let easing = format!(
        "cubic-bezier({},{},{},{})",
        format_js_number(draw.ease[0]),
        format_js_number(draw.ease[1]),
        format_js_number(draw.ease[2]),
        format_js_number(draw.ease[3]),
    );
    let style = format!(
        "animation:{FADE} {} {easing} {delay} both,{STROKE} {} {easing} {delay} both",
        seconds(draw.cap_fade),
        seconds(draw.duration),
    );
    Ok(add_attributes(
        tag,
        &format!(r#" pathLength="1" style="{style}""#),
    ))
}

fn rewrite(svg: &str, accent_opacity: Option<f64>, draw: Option<&DrawSpec>) -> Result<String, String> {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| {
        Regex::new(r#"<(/?)([A-Za-z][A-Za-z0-9:_.-]*)((?:[^>"']|"[^"]*"|'[^']*')*?)(/?)>"#).unwrap()
    });
    let mut output = String::with_capacity(svg.len() + 256);
    let mut last = 0usize;
    let mut next_part = 0usize;
    let mut stack: Vec<(String, Option<usize>)> = Vec::new();
    for cap in tag_re.captures_iter(svg) {
        let m = cap.get(0).unwrap();
        output.push_str(&svg[last..m.start()]);
        last = m.end();
        let raw = m.as_str();
        let closing = !cap[1].is_empty();
        let name = &cap[2];
        let attrs = &cap[3];
        let self_closing = !cap[4].is_empty();
        if closing {
            output.push_str(raw);
            if let Some(pos) = stack.iter().rposition(|(n, _)| n == name) {
                stack.truncate(pos);
            }
            continue;
        }
        let parent_part = stack.last().and_then(|(_, p)| *p);
        let is_part = name == "g"
            && stack.len() == 1
            && stack[0].0 == "svg"
            && has_attr(attrs, "data-part");
        let mut tag = raw.to_string();
        let mut part = parent_part;
        if is_part {
            part = Some(next_part);
            next_part += 1;
            if let Some(op) = accent_opacity
                && attr_value(attrs, "data-part").as_deref() != Some("base")
            {
                if has_attr(attrs, "opacity") {
                    return Err(
                        "struq: neutral publisher part group already carries opacity".to_string(),
                    );
                }
                tag = tag.replacen("<g", &format!(r#"<g opacity="{}""#, format_js_number(op)), 1);
            }
        } else if let (Some(d), Some(pp)) = (draw, parent_part)
            && d.shapes.contains(name)
        {
            tag = animate_shape(&tag, attrs, d, pp)?;
        }
        if draw.is_some() && stack.is_empty() && name == "svg" {
            tag.push_str(&format!("<style>{KEYFRAMES}</style>"));
        }
        output.push_str(&tag);
        if !self_closing {
            stack.push((name.to_string(), part));
        }
    }
    output.push_str(&svg[last..]);
    Ok(output)
}

pub fn collect(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let options = entry
        .get("adapterOptions")
        .and_then(Value::as_object)
        .ok_or_else(|| "struq: adapterOptions with accentOpacity are required".to_string())?;
    let accent_opacity = options
        .get("accentOpacity")
        .and_then(Value::as_f64)
        .filter(|&v| v.is_finite() && (0.0..=1.0).contains(&v))
        .ok_or_else(|| {
            "struq: adapterOptions.accentOpacity must be a number between 0 and 1".to_string()
        })?;
    let catalog_text = String::from_utf8(access.read(CATALOG_FILE)?)
        .map_err(|e| format!("struq: {CATALOG_FILE}: {e}"))?;
    let draw_text = String::from_utf8(access.read(DRAW_FILE)?)
        .map_err(|e| format!("struq: {DRAW_FILE}: {e}"))?;
    let items = read_catalog(&catalog_text)?;
    let draw = read_draw(&draw_text)?;

    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for file in access.list(&format!("{NEUTRAL_PREFIX}*.svg"), &[])? {
        if !file.starts_with(NEUTRAL_PREFIX) {
            return Err(format!("struq: unexpected neutral publisher input {file}"));
        }
        let name = &file[NEUTRAL_PREFIX.len()..file.len() - ".svg".len()];
        if !name_re().is_match(name) {
            return Err(format!("struq: invalid publisher icon name {name:?}"));
        }
        if files.contains_key(name) {
            return Err(format!("struq: duplicate publisher SVG name {name}"));
        }
        files.insert(name.to_string(), file);
    }

    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    for item in items {
        let file = files
            .remove(&item.name)
            .ok_or_else(|| format!("struq: {} has no neutral publisher SVG", item.name))?;
        let source = String::from_utf8(access.read(&file)?)
            .map_err(|e| format!("struq: {file}: {e}"))?;
        if !(source.contains("<svg ") || source.contains("<svg>")) {
            return Err(format!("struq: {file} is not a complete SVG document"));
        }
        let opacity = if item.tier == "icon" {
            Some(accent_opacity)
        } else {
            None
        };
        let svg_base = rewrite(&source, opacity, None)?;
        if icons.contains_key(&item.name) {
            return Err(format!("struq: duplicate icon name {}", item.name));
        }
        icons.insert(
            item.name.clone(),
            ExtractedIcon {
                svg: svg_base,
                source_file: file.clone(),
                source_files: vec![CATALOG_FILE.to_string(), DRAW_FILE.to_string()],
            },
        );
        if let Some(cat) = &item.category {
            categories
                .entry(cat.clone())
                .or_default()
                .push(item.name.clone());
        }
        if item.tier == "icon" {
            let drawn = format!("{}-draw", item.name);
            let svg_draw = rewrite(&source, Some(accent_opacity), Some(&draw))?;
            if icons.contains_key(&drawn) {
                return Err(format!("struq: duplicate icon name {drawn}"));
            }
            icons.insert(
                drawn.clone(),
                ExtractedIcon {
                    svg: svg_draw,
                    source_file: file,
                    source_files: vec![CATALOG_FILE.to_string(), DRAW_FILE.to_string()],
                },
            );
            if let Some(cat) = &item.category {
                categories.entry(cat.clone()).or_default().push(drawn);
            }
        }
    }
    if let Some(extra) = files.values().next() {
        return Err(format!(
            "struq: catalog does not name neutral publisher input {extra}"
        ));
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}
