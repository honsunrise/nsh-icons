use std::collections::BTreeMap;
use std::sync::OnceLock;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BindingPattern, ExportDefaultDeclarationKind, Expression, ObjectPropertyKind, PropertyKey,
    Statement,
};
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::{Map, Value};
use ttf_parser::{Face, OutlineBuilder};

use crate::adapters::common::{camel_to_kebab_attr, escape_xml_attr, format_js_number, kebab_basic};
use crate::sources::{ExtractedCollection, ExtractedIcon, InsertionMap, PublisherAccess};

fn is_svg_camel_case(name: &str) -> bool {
    matches!(
        name,
        "viewBox"
            | "preserveAspectRatio"
            | "gradientUnits"
            | "gradientTransform"
            | "patternUnits"
            | "patternContentUnits"
            | "patternTransform"
            | "clipPathUnits"
            | "maskUnits"
            | "maskContentUnits"
            | "markerHeight"
            | "markerWidth"
            | "markerUnits"
            | "refX"
            | "refY"
            | "textLength"
            | "lengthAdjust"
            | "startOffset"
            | "filterUnits"
            | "primitiveUnits"
            | "pathLength"
            | "spreadMethod"
            | "xChannelSelector"
            | "yChannelSelector"
            | "baseFrequency"
            | "diffuseConstant"
            | "specularConstant"
            | "specularExponent"
            | "surfaceScale"
            | "kernelMatrix"
            | "kernelUnitLength"
            | "stdDeviation"
            | "stitchTiles"
            | "tableValues"
            | "edgeMode"
    )
}

fn attribute_name(name: &str) -> String {
    if is_svg_camel_case(name) {
        return name.to_string();
    }
    if name == "xlinkHref" {
        return "xlink:href".to_string();
    }
    camel_to_kebab_attr(name)
}

fn literal_str(expr: &Expression<'_>, context: &str) -> Result<String, String> {
    match expr {
        Expression::StringLiteral(s) => Ok(s.value.display().to_string()),
        Expression::NumericLiteral(n) => Ok(format_js_number(n.value)),
        Expression::BooleanLiteral(b) => Ok(if b.value { "true" } else { "false" }.to_string()),
        Expression::TemplateLiteral(t) if t.expressions.is_empty() => {
            let mut out = String::new();
            for q in &t.quasis {
                if let Some(c) = q.value.cooked {
                    out.push_str(&c.display().to_string());
                } else {
                    out.push_str(q.value.raw.as_str());
                }
            }
            Ok(out)
        }
        _ => Err(format!("{context}: unsupported JSX attribute value")),
    }
}

fn render_jsx_runtime(expr: &Expression<'_>, context: &str) -> Result<String, String> {
    if let Expression::ArrayExpression(arr) = expr {
        let mut out = String::new();
        for el in &arr.elements {
            let Some(e) = el.as_expression() else {
                return Err(format!("{context}: unsupported sparse array element"));
            };
            out.push_str(&render_jsx_runtime(e, context)?);
        }
        return Ok(out);
    }
    let Expression::CallExpression(call) = expr else {
        return Err(format!("{context}: unsupported JSX expression"));
    };
    let Expression::Identifier(callee) = &call.callee else {
        return Err(format!("{context}: unsupported JSX callee"));
    };
    if callee.name != "jsx" {
        return Err(format!("{context}: unsupported JSX callee {}", callee.name));
    }
    if call.arguments.len() < 2 {
        return Err(format!("{context}: malformed JSX call"));
    }
    let tag_expr = call.arguments[0]
        .as_expression()
        .ok_or_else(|| format!("{context}: malformed JSX call"))?;
    let props_expr = call.arguments[1]
        .as_expression()
        .ok_or_else(|| format!("{context}: malformed JSX call"))?;
    let Expression::ObjectExpression(props) = props_expr else {
        return Err(format!("{context}: malformed JSX call"));
    };
    let tag = literal_str(tag_expr, context)?;
    let mut children: Option<&Expression<'_>> = None;
    let mut attrs: Vec<String> = Vec::new();
    for prop in &props.properties {
        let ObjectPropertyKind::ObjectProperty(p) = prop else {
            return Err(format!("{context}: unsupported JSX spread"));
        };
        let key = match &p.key {
            PropertyKey::StaticIdentifier(id) => id.name.to_string(),
            PropertyKey::StaticStringLiteral(s) => s.value.display().to_string(),
            _ => return Err(format!("{context}: unsupported JSX property key")),
        };
        if matches!(key.as_str(), "children" | "className" | "key") {
            if key == "children" {
                children = Some(&p.value);
            }
            continue;
        }
        let val = literal_str(&p.value, context)?;
        attrs.push(format!(
            r#" {}="{}""#,
            attribute_name(&key),
            escape_xml_attr(&val)
        ));
    }
    if tag == "svg" && !attrs.iter().any(|a| a.starts_with(" xmlns=")) {
        attrs.insert(0, r#" xmlns="http://www.w3.org/2000/svg""#.to_string());
    }
    match children {
        None => Ok(format!("<{tag}{}/>", attrs.join(""))),
        Some(ch) => Ok(format!(
            "<{tag}{}>{}</{tag}>",
            attrs.join(""),
            render_jsx_runtime(ch, context)?
        )),
    }
}

fn collect_formkit(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let glob = entry["adapterOptions"]["glob"]
        .as_str()
        .ok_or_else(|| "formkit: missing adapterOptions.glob".to_string())?;
    let files = access.list(glob, &[])?;
    if files.is_empty() {
        return Err(format!("formkit: no publisher modules match {glob}"));
    }
    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    for file in files {
        let source = String::from_utf8(access.read(&file)?)
            .map_err(|e| format!("formkit: {file}: {e}"))?;
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, &source, SourceType::ts()).parse();
        if !parsed.diagnostics.is_empty() {
            return Err(format!("formkit: {file}: {}", parsed.diagnostics[0]));
        }
        let mut tpl_expr: Option<&oxc_ast::ast::TemplateLiteral<'_>> = None;
        for stmt in &parsed.program.body {
            if let Statement::ExportDefaultDeclaration(exp) = stmt {
                if let ExportDefaultDeclarationKind::TemplateLiteral(t) = &exp.declaration {
                    tpl_expr = Some(t);
                }
                break;
            }
        }
        let Some(template) = tpl_expr else {
            continue;
        };
        if !template.expressions.is_empty() {
            return Err(format!("formkit: {file}: interpolated SVG template"));
        }
        let mut svg = String::new();
        for q in &template.quasis {
            if let Some(c) = q.value.cooked {
                svg.push_str(&c.display().to_string());
            } else {
                svg.push_str(q.value.raw.as_str());
            }
        }
        if !(svg.starts_with("<svg ") || svg.starts_with("<svg>")) || !svg.ends_with("</svg>") {
            return Err(format!(
                "formkit: {file}: export is not a complete SVG document"
            ));
        }
        let segs: Vec<&str> = file.split('/').collect();
        let file_stem = segs.last().copied().unwrap_or("");
        let stem = file_stem.strip_suffix(".ts").unwrap_or(file_stem);
        let name = kebab_basic(stem);
        let category = segs
            .len()
            .checked_sub(2)
            .map(|i| segs[i].to_string())
            .unwrap_or_default();
        if icons.contains_key(&name) {
            return Err(format!("formkit: duplicate icon name {name} ({file})"));
        }
        icons.insert(
            name.clone(),
            ExtractedIcon {
                svg,
                source_file: file,
                source_files: Vec::new(),
            },
        );
        if !category.is_empty() {
            categories
                .entry(category.to_string())
                .or_default()
                .push(name);
        }
    }
    if icons.is_empty() {
        return Err("formkit: no icon modules were decoded".to_string());
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

struct SvgPathBuilder {
    out: String,
    commands: usize,
    start: Option<(f32, f32)>,
    pending_close_line: Option<(f32, f32)>,
}

impl SvgPathBuilder {
    fn new() -> Self {
        Self {
            out: String::new(),
            commands: 0,
            start: None,
            pending_close_line: None,
        }
    }
    fn fmt_num(v: f32) -> String {
        let v = if v == 0.0 { 0.0 } else { v as f64 };
        format_js_number(v)
    }
    fn flush_pending(&mut self) {
        if let Some((x, y)) = self.pending_close_line.take() {
            self.commands += 1;
            self.out
                .push_str(&format!("L{} {}", Self::fmt_num(x), Self::fmt_num(y)));
        }
    }
}

impl OutlineBuilder for SvgPathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush_pending();
        self.commands += 1;
        self.start = Some((x, y));
        self.out
            .push_str(&format!("M{} {}", Self::fmt_num(x), Self::fmt_num(y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.flush_pending();
        // fontkit closes TrueType contours with `Z` without emitting a redundant final `L` to start.
        if self.start == Some((x, y)) {
            self.pending_close_line = Some((x, y));
            return;
        }
        self.commands += 1;
        self.out
            .push_str(&format!("L{} {}", Self::fmt_num(x), Self::fmt_num(y)));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.flush_pending();
        self.commands += 1;
        self.out.push_str(&format!(
            "Q{} {} {} {}",
            Self::fmt_num(x1),
            Self::fmt_num(y1),
            Self::fmt_num(x),
            Self::fmt_num(y)
        ));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.flush_pending();
        self.commands += 1;
        self.out.push_str(&format!(
            "C{} {} {} {} {} {}",
            Self::fmt_num(x1),
            Self::fmt_num(y1),
            Self::fmt_num(x2),
            Self::fmt_num(y2),
            Self::fmt_num(x),
            Self::fmt_num(y)
        ));
    }
    fn close(&mut self) {
        self.pending_close_line = None;
        self.commands += 1;
        self.start = None;
        self.out.push('Z');
    }
}

fn collect_foundation(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    static CLASS_RE: OnceLock<Regex> = OnceLock::new();
    let re = CLASS_RE
        .get_or_init(|| Regex::new(r#"(?i)\.([a-z0-9-]+):before\s*\{\s*content:\s*"\\([0-9a-f]+)""#).unwrap());
    let sets = entry["adapterOptions"]["sets"]
        .as_array()
        .ok_or_else(|| "foundation: missing adapterOptions.sets".to_string())?;
    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    for set in sets {
        let font_path = set["font"].as_str().unwrap_or("");
        let css_path = set["css"].as_str().unwrap_or("");
        let prefix = set["prefix"].as_str().unwrap_or("");
        let category = set["category"].as_str().unwrap_or("");
        let font_bytes = access.read(font_path)?;
        let css = String::from_utf8(access.read(css_path)?)
            .map_err(|e| format!("foundation: {css_path}: {e}"))?;
        let face = Face::parse(&font_bytes, 0)
            .map_err(|e| format!("foundation: {font_path}: {e}"))?;
        let units_per_em = face.units_per_em() as u32;
        let ascent = face.ascender();
        let mut matched = 0usize;
        for cap in re.captures_iter(&css) {
            let selector = &cap[1];
            let cp = u32::from_str_radix(&cap[2], 16).unwrap_or(0);
            let Some(ch) = char::from_u32(cp) else {
                continue;
            };
            let Some(gid) = face.glyph_index(ch) else {
                continue;
            };
            let mut builder = SvgPathBuilder::new();
            let _ = face.outline_glyph(gid, &mut builder);
            if builder.commands == 0 {
                continue;
            }
            let stripped = selector.strip_prefix("foundicon-").unwrap_or(selector);
            let name = format!("{prefix}{stripped}");
            let width = face
                .glyph_hor_advance(gid)
                .filter(|&w| w > 0)
                .map(|w| w as u32)
                .unwrap_or(units_per_em);
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {units_per_em}"><g transform="translate(0 {ascent}) scale(1 -1)"><path fill="currentColor" d="{}"/></g></svg>"#,
                builder.out
            );
            if icons.contains_key(&name) {
                return Err(format!("foundation: duplicate icon name {name}"));
            }
            icons.insert(
                name.clone(),
                ExtractedIcon {
                    svg,
                    source_file: font_path.to_string(),
                    source_files: vec![css_path.to_string()],
                },
            );
            if !category.is_empty() {
                categories
                    .entry(category.to_string())
                    .or_default()
                    .push(name);
            }
            matched += 1;
        }
        if matched == 0 {
            return Err(format!(
                "foundation: {font_path}: no glyphs matched {css_path}"
            ));
        }
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

fn collect_dinkie(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    static NAME_RE: OnceLock<Regex> = OnceLock::new();
    let name_re = NAME_RE.get_or_init(|| Regex::new(r"^DinkieIcon(.+?)(10|12)$").unwrap());
    let module = entry["adapterOptions"]["module"]
        .as_str()
        .ok_or_else(|| "dinkie: missing adapterOptions.module".to_string())?;
    let source = String::from_utf8(access.read(module)?)
        .map_err(|e| format!("dinkie: {module}: {e}"))?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &source, SourceType::mjs()).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(format!("dinkie: {module}: {}", parsed.diagnostics[0]));
    }
    let mut icons = BTreeMap::new();
    for stmt in &parsed.program.body {
        let Statement::VariableDeclaration(vd) = stmt else {
            continue;
        };
        for decl in &vd.declarations {
            let BindingPattern::BindingIdentifier(id) = &decl.id else {
                continue;
            };
            let Some(Expression::ArrowFunctionExpression(arrow)) = &decl.init else {
                continue;
            };
            let Some(cap) = name_re.captures(id.name.as_str()) else {
                continue;
            };
            let body_expr = match &arrow.body {
                oxc_ast::ast::ArrowFunctionBody::FunctionBody(b) => {
                    b.statements.first().and_then(|s| match s {
                        Statement::ExpressionStatement(e) => Some(&e.expression),
                        Statement::ReturnStatement(r) => r.argument.as_ref(),
                        _ => None,
                    })
                }
                other => other.as_expression(),
            }
            .ok_or_else(|| format!("{module}:{}: missing arrow body", id.name))?;
            let svg = render_jsx_runtime(body_expr, &format!("{module}:{}", id.name))?;
            if !(svg.starts_with("<svg ") || svg.starts_with("<svg>")) || !svg.ends_with("</svg>") {
                return Err(format!(
                    "dinkie: {}: did not render a complete SVG document",
                    id.name
                ));
            }
            let suffix = if &cap[2] == "10" { "-10" } else { "" };
            let name = format!("{}{suffix}", kebab_basic(&cap[1]));
            if icons.contains_key(&name) {
                return Err(format!("dinkie: duplicate icon name {name}"));
            }
            icons.insert(
                name,
                ExtractedIcon {
                    svg,
                    source_file: module.to_string(),
                    source_files: Vec::new(),
                },
            );
        }
    }
    if icons.is_empty() {
        return Err("dinkie: no icon components were decoded".to_string());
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
    match entry
        .get("adapterOptions")
        .and_then(|o| o.get("kind"))
        .and_then(Value::as_str)
    {
        Some("formkit") => collect_formkit(entry, access),
        Some("foundation") => collect_foundation(entry, access),
        Some("dinkie") => collect_dinkie(entry, access),
        other => Err(format!("af: unknown adapter kind {other:?}")),
    }
}
