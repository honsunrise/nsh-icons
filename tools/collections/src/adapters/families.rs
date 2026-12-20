use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use base64::Engine;
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BinaryOperator, CallExpression, ExportDefaultDeclarationKind, Expression, ObjectPropertyKind,
    PropertyKey, Statement,
};
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::{Map, Value};

use crate::adapters::common::{
    camel_to_kebab_attr, escape_xml_attr, format_js_number, kebab_acronyms, parse_svg_font,
};
use crate::sources::{ExtractedCollection, ExtractedIcon, InsertionMap, PublisherAccess};

fn is_svg_camel_attr(name: &str) -> bool {
    matches!(
        name,
        "viewBox"
            | "preserveAspectRatio"
            | "gradientUnits"
            | "gradientTransform"
            | "patternUnits"
            | "patternContentUnits"
            | "patternTransform"
            | "spreadMethod"
    )
}

fn attr_name(name: &str) -> String {
    if name.contains('-') || is_svg_camel_attr(name) {
        return name.to_string();
    }
    camel_to_kebab_attr(name)
}

fn assert_svg(svg: &str, source: &str, name: &str) -> Result<(), String> {
    let trimmed = svg.trim();
    if !(svg.contains("<svg ") || svg.contains("<svg>"))
        || !(trimmed.ends_with("</svg>") || trimmed.ends_with("/>"))
    {
        return Err(format!("{source}: {name} is not a complete SVG document"));
    }
    Ok(())
}

fn add_icon(
    icons: &mut BTreeMap<String, ExtractedIcon>,
    name: String,
    icon: ExtractedIcon,
    source: &str,
) -> Result<(), String> {
    if icons.contains_key(&name) {
        return Err(format!("{source}: duplicate converted icon name {name}"));
    }
    icons.insert(name, icon);
    Ok(())
}

fn add_category(
    categories: &mut InsertionMap<Vec<String>>,
    category: Option<&str>,
    name: &str,
) {
    if let Some(cat) = category
        && !cat.is_empty()
    {
        categories
            .entry(cat.to_string())
            .or_default()
            .push(name.to_string());
    }
}

fn publisher_list(block: &str, key: &str) -> Vec<String> {
    let heading = Regex::new(&format!(r"^[ \t]*{}:[ \t]*$", regex::escape(key))).unwrap();
    static ITEM_RE: OnceLock<Regex> = OnceLock::new();
    static COMMENT_RE: OnceLock<Regex> = OnceLock::new();
    let item_re = ITEM_RE.get_or_init(|| Regex::new(r"^[ \t]*-[ \t]*(.*)$").unwrap());
    let comment_re = COMMENT_RE.get_or_init(|| Regex::new(r"(?:^|[ \t])#.*$").unwrap());
    let mut values = Vec::new();
    let mut in_list = false;
    for raw in block.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if !in_list {
            in_list = heading.is_match(line);
            continue;
        }
        let Some(cap) = item_re.captures(line) else {
            break;
        };
        let value = comment_re.replace(&cap[1], "").trim().to_string();
        if !value.is_empty() {
            values.push(value);
        }
    }
    values
}

fn list_required(
    access: &dyn PublisherAccess,
    pattern: &str,
    source: &str,
) -> Result<Vec<String>, String> {
    let files = access.list(pattern, &[])?;
    if files.is_empty() {
        return Err(format!("{source}: no publisher assets match {pattern}"));
    }
    Ok(files)
}

fn collect_codicon(access: &mut dyn PublisherAccess) -> Result<ExtractedCollection, String> {
    let mut icons = BTreeMap::new();
    let mut aliases = InsertionMap::new();
    let mut categories = InsertionMap::new();
    let mapping: Value = serde_json::from_str(
        &String::from_utf8(access.read("src/template/mapping.json")?)
            .map_err(|e| format!("codicon: {e}"))?,
    )
    .map_err(|e| format!("codicon: {e}"))?;
    let metadata: Value = serde_json::from_str(
        &String::from_utf8(access.read("src/template/metadata.json")?)
            .map_err(|e| format!("codicon: {e}"))?,
    )
    .map_err(|e| format!("codicon: {e}"))?;

    for file in list_required(access, "src/icons/*.svg", "codicon")? {
        let base = file.rsplit_once('/').map_or(file.as_str(), |(_, f)| f);
        let name = base.strip_suffix(".svg").unwrap_or(base).to_string();
        let svg =
            String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
        assert_svg(&svg, &file, &name)?;
        add_icon(
            &mut icons,
            name,
            ExtractedIcon {
                svg,
                source_file: file.clone(),
                source_files: Vec::new(),
            },
            &file,
        )?;
    }

    if let Some(map_obj) = mapping.as_object() {
        for (cp, val) in map_obj {
            let names = val
                .as_array()
                .filter(|a| !a.is_empty())
                .ok_or_else(|| format!("codicon: empty mapping for U+{cp}"))?;
            let parent = names[0].as_str().unwrap_or("");
            if !icons.contains_key(parent) {
                return Err(format!(
                    "codicon: alias parent {parent} is not a publisher icon"
                ));
            }
            for item in names.iter().skip(1) {
                let alias = item.as_str().unwrap_or("");
                if icons.contains_key(alias) {
                    return Err(format!(
                        "codicon: alias {alias} collides with a publisher icon"
                    ));
                }
                if aliases.contains_key(alias) {
                    return Err(format!("codicon: duplicate publisher alias {alias}"));
                }
                aliases.insert(alias.to_string(), serde_json::json!({ "parent": parent }));
            }
        }
    }

    if let Some(meta_obj) = metadata.as_object() {
        for (name, info) in meta_obj {
            if icons.contains_key(name) {
                add_category(
                    &mut categories,
                    info.get("category").and_then(Value::as_str),
                    name,
                );
            }
        }
    }

    Ok(ExtractedCollection {
        icons,
        aliases,
        categories,
        info: Map::new(),
    })
}

fn collect_font_awesome_4(access: &mut dyn PublisherAccess) -> Result<ExtractedCollection, String> {
    let mut icons = BTreeMap::new();
    let mut aliases = InsertionMap::new();
    let mut categories = InsertionMap::new();
    let metadata = String::from_utf8(access.read("src/icons.yml")?)
        .map_err(|e| format!("font-awesome-4: {e}"))?;
    static SPLIT_RE: OnceLock<Regex> = OnceLock::new();
    static ID_RE: OnceLock<Regex> = OnceLock::new();
    static UNI_RE: OnceLock<Regex> = OnceLock::new();
    let split_re = SPLIT_RE.get_or_init(|| Regex::new(r"(?m)^  - name:").unwrap());
    let id_re = ID_RE.get_or_init(|| Regex::new(r"(?m)^\s*id:\s*(\S+)").unwrap());
    let uni_re = UNI_RE.get_or_init(|| Regex::new(r"(?m)^\s*unicode:\s*([0-9a-fA-F]+)").unwrap());

    struct FaEntry {
        id: String,
        codepoint: u32,
        category: Vec<String>,
        alias: Vec<String>,
    }
    let mut entries = Vec::new();
    for block in split_re.split(&metadata).skip(1) {
        let id = id_re
            .captures(block)
            .map(|c| c[1].to_string())
            .ok_or_else(|| "font-awesome-4: malformed publisher icons.yml entry".to_string())?;
        let uni = uni_re
            .captures(block)
            .and_then(|c| u32::from_str_radix(&c[1], 16).ok())
            .ok_or_else(|| "font-awesome-4: malformed publisher icons.yml entry".to_string())?;
        entries.push(FaEntry {
            id,
            codepoint: uni,
            category: publisher_list(block, "categories"),
            alias: publisher_list(block, "aliases"),
        });
    }

    let font_xml = String::from_utf8(access.read("fonts/fontawesome-webfont.svg")?)
        .map_err(|e| format!("font-awesome-4: {e}"))?;
    let parsed = parse_svg_font(&font_xml, "fonts/fontawesome-webfont.svg")?;
    let mut glyphs: HashMap<u32, (String, Option<f64>)> = HashMap::new();
    for g in parsed.glyphs {
        let (Some(unicode), Some(d)) = (g.get("unicode"), g.get("d")) else {
            continue;
        };
        let mut chars = unicode.chars();
        let cp = match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c as u32),
            _ => None,
        };
        if let Some(cp) = cp {
            let adv = g.get("horiz-adv-x").and_then(|v| v.parse::<f64>().ok());
            glyphs.insert(cp, (d.clone(), adv));
        }
    }

    for entry in &entries {
        let Some((d, adv)) = glyphs.get(&entry.codepoint) else {
            return Err(format!(
                "font-awesome-4: no publisher glyph outline for {} (U+{:x})",
                entry.id, entry.codepoint
            ));
        };
        if d.is_empty() {
            return Err(format!(
                "font-awesome-4: no publisher glyph outline for {} (U+{:x})",
                entry.id, entry.codepoint
            ));
        }
        let width = adv.unwrap_or(1536.0);
        let w_str = format_js_number(width);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w_str}" height="1792" viewBox="0 0 {w_str} 1792"><path fill="currentColor" transform="translate(0 1536) scale(1 -1)" d="{}"/></svg>"#,
            escape_xml_attr(d)
        );
        add_icon(
            &mut icons,
            entry.id.clone(),
            ExtractedIcon {
                svg,
                source_file: "fonts/fontawesome-webfont.svg".to_string(),
                source_files: vec!["src/icons.yml".to_string()],
            },
            &entry.id,
        )?;
        for cat in &entry.category {
            add_category(&mut categories, Some(cat), &entry.id);
        }
    }

    for entry in &entries {
        for alias in &entry.alias {
            if icons.contains_key(alias) {
                return Err(format!(
                    "font-awesome-4: alias {alias:?} collides with a publisher icon"
                ));
            }
            if aliases.contains_key(alias) {
                return Err(format!(
                    "font-awesome-4: duplicate publisher alias {alias:?}"
                ));
            }
            aliases.insert(alias.clone(), serde_json::json!({ "parent": entry.id }));
            for cat in &entry.category {
                add_category(&mut categories, Some(cat), alias);
            }
        }
    }

    Ok(ExtractedCollection {
        icons,
        aliases,
        categories,
        info: Map::new(),
    })
}

fn png_dimensions(bytes: &[u8], source: &str) -> Result<(u32, u32), String> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(format!("{source}: not a PNG"));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Ok((width, height))
}

fn collect_fluent_emoji(
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let mut icons = BTreeMap::new();
    let mut categories = InsertionMap::new();
    let variant = options["variant"].as_str().unwrap_or("");
    let glob = options["glob"].as_str().unwrap_or("");
    let format = options.get("format").and_then(Value::as_str).unwrap_or("svg");
    let variant_re = Regex::new(&format!("{}(?:_|$)", regex::escape(variant)))
        .map_err(|e| format!("fluent-emoji: invalid variant {variant:?}: {e}"))?;

    let mut groups: HashMap<String, String> = HashMap::new();
    for file in access.list("assets/*/metadata.json", &[])? {
        let meta: Value = serde_json::from_str(
            &String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?,
        )
        .map_err(|e| format!("{file}: {e}"))?;
        if let (Some(asset), Some(group)) = (
            file.split('/').nth(1),
            meta.get("group").and_then(Value::as_str),
        ) {
            groups.insert(asset.to_string(), group.to_string());
        }
    }

    for file in list_required(access, glob, "fluent-emoji")? {
        let filename = file.rsplit_once('/').map_or(file.as_str(), |(_, f)| f);
        let stem_no_ext = if filename.len() >= 4
            && (filename.as_bytes()[filename.len() - 4..].eq_ignore_ascii_case(b".svg")
                || filename.as_bytes()[filename.len() - 4..].eq_ignore_ascii_case(b".png"))
        {
            &filename[..filename.len() - 4]
        } else {
            filename
        };
        // Strip variant only when followed by `_` or end-of-string (preserving the trailing `_` like JS lookahead)
        let mut stripped = String::new();
        let mut cursor = 0usize;
        while let Some(m) = variant_re.find(&stem_no_ext[cursor..]) {
            let start = cursor + m.start();
            stripped.push_str(&stem_no_ext[cursor..start]);
            cursor = start + variant.len();
        }
        stripped.push_str(&stem_no_ext[cursor..]);
        let name = kebab_acronyms(&stripped);

        let svg = if format == "png" {
            let bytes = access.read(&file)?;
            let (width, height) = png_dimensions(&bytes, &file)?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><image href="data:image/png;base64,{b64}" width="{width}" height="{height}"/></svg>"#
            )
        } else {
            let s = String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
            assert_svg(&s, &file, &name)?;
            s
        };
        add_icon(
            &mut icons,
            name.clone(),
            ExtractedIcon {
                svg,
                source_file: file.clone(),
                source_files: Vec::new(),
            },
            &file,
        )?;
        if let Some(asset) = file.split('/').nth(1) {
            add_category(&mut categories, groups.get(asset).map(String::as_str), &name);
        }
    }

    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

fn collect_material_symbols(
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let target_weight = options["weight"].as_i64().unwrap_or(400);
    let mut icons = BTreeMap::new();
    const SHAPES: &[(&str, &str)] = &[
        ("materialsymbolsoutlined", ""),
        ("materialsymbolsrounded", "-rounded"),
        ("materialsymbolssharp", "-sharp"),
    ];
    for &(shape, shape_suffix) in SHAPES {
        for file in access.list(&format!("symbols/web/*/{shape}/*_24px.svg"), &[])? {
            let parts: Vec<&str> = file.split('/').collect();
            if parts.len() != 5 {
                return Err(format!("material-symbols: unexpected publisher layout {file}"));
            }
            let name = parts[2];
            let dir = parts[3];
            let filename = parts[4];
            if dir != shape {
                continue;
            }
            let Some(stem) = filename
                .strip_suffix(".svg")
                .and_then(|s| s.strip_suffix("_24px"))
            else {
                continue;
            };
            let wght200 = format!("{name}_wght200");
            let fill1 = format!("{name}_fill1");
            let wght200_fill1 = format!("{name}_wght200fill1");
            if stem != name && stem != fill1 && stem != wght200 && stem != wght200_fill1 {
                continue;
            }
            let weight = if stem.starts_with(&wght200) { 200 } else { 400 };
            if weight != target_weight {
                continue;
            }
            let filled = stem == fill1 || stem == wght200_fill1;
            let output = format!("{name}{shape_suffix}{}", if filled { "" } else { "-outline" });
            let svg =
                String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
            assert_svg(&svg, &file, &output)?;
            add_icon(
                &mut icons,
                output,
                ExtractedIcon {
                    svg,
                    source_file: file.clone(),
                    source_files: Vec::new(),
                },
                &file,
            )?;
        }
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories: InsertionMap::new(),
        info: Map::new(),
    })
}

fn collect_streamline(
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let mut icons = BTreeMap::new();
    let mut categories = InsertionMap::new();
    let styles = options["styles"]
        .as_array()
        .ok_or_else(|| "streamline: missing adapterOptions.styles".to_string())?;
    for style in styles {
        let dir = style["dir"].as_str().unwrap_or("");
        let suffix = style.get("suffix").and_then(Value::as_str).unwrap_or("");
        for file in list_required(access, &format!("{dir}/**/*.svg"), "streamline")? {
            let rel = &file[dir.len() + 1..file.len() - ".svg".len()];
            let (category, stem) = match rel.rfind('/') {
                None => (String::new(), rel),
                Some(pos) => (rel[..pos].replace('/', "-"), &rel[pos + 1..]),
            };
            let mut name = format!("{stem}{suffix}");
            if icons.contains_key(&name) {
                let cat_label = if category.is_empty() {
                    "uncategorised"
                } else {
                    category.as_str()
                };
                name = format!("{stem}-{cat_label}{suffix}");
                let mut idx = 2usize;
                while icons.contains_key(&name) {
                    name = format!("{stem}-{cat_label}-{idx}{suffix}");
                    idx += 1;
                }
            }
            let svg =
                String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
            assert_svg(&svg, &file, &name)?;
            add_icon(
                &mut icons,
                name.clone(),
                ExtractedIcon {
                    svg,
                    source_file: file.clone(),
                    source_files: Vec::new(),
                },
                &file,
            )?;
            add_category(&mut categories, Some(&category), &name);
        }
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

fn eval_icon_park_expr(
    expr: &Expression<'_>,
    source: &str,
    colors: &[&str; 4],
    id: &str,
) -> Result<String, String> {
    match expr {
        Expression::StringLiteral(s) => Ok(s.value.display().to_string()),
        Expression::BinaryExpression(b) if b.operator == BinaryOperator::Addition => Ok(format!(
            "{}{}",
            eval_icon_park_expr(&b.left, source, colors, id)?,
            eval_icon_park_expr(&b.right, source, colors, id)?
        )),
        Expression::ParenthesizedExpression(p) => {
            eval_icon_park_expr(&p.expression, source, colors, id)
        }
        Expression::StaticMemberExpression(m) => {
            if let Expression::Identifier(obj) = &m.object
                && obj.name == "props"
            {
                return match m.property.name.as_str() {
                    "size" => Ok("48".to_string()),
                    "strokeWidth" => Ok("4".to_string()),
                    "strokeLinecap" | "strokeLinejoin" => Ok("round".to_string()),
                    "id" => Ok(format!("icon-park-{id}")),
                    other => Err(format!(
                        "{source}: unsupported publisher icon expression props.{other}"
                    )),
                };
            }
            Err(format!("{source}: unsupported publisher icon expression"))
        }
        Expression::ComputedMemberExpression(m) => {
            if let (
                Expression::StaticMemberExpression(inner),
                Expression::NumericLiteral(idx),
            ) = (&m.object, &m.expression)
                && let Expression::Identifier(obj) = &inner.object
                && obj.name == "props"
                && inner.property.name == "colors"
            {
                let i = idx.value as usize;
                if i < colors.len() {
                    return Ok(colors[i].to_string());
                }
                return Err(format!(
                    "{source}: publisher icon references an unknown theme colour"
                ));
            }
            Err(format!("{source}: unsupported publisher icon expression"))
        }
        _ => Err(format!("{source}: unsupported publisher icon expression")),
    }
}

fn collect_icon_park(
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let theme = options.get("theme").and_then(Value::as_str).unwrap_or("");
    let colors: [&str; 4] = match theme {
        "outline" => ["currentColor", "none", "currentColor", "none"],
        "filled" => ["currentColor", "currentColor", "#FFF", "#FFF"],
        "two-tone" => ["currentColor", "#2F88FF", "currentColor", "#2F88FF"],
        _ => {
            return Err(format!(
                "icon-park: unsupported publisher theme {theme:?}"
            ));
        }
    };
    let mut icons = BTreeMap::new();
    let mut categories = InsertionMap::new();
    let meta_arr: Vec<Value> = serde_json::from_str(
        &String::from_utf8(access.read("icons.json")?)
            .map_err(|e| format!("icon-park: {e}"))?,
    )
    .map_err(|e| format!("icon-park: {e}"))?;
    let mut cat_by_name: HashMap<String, String> = HashMap::new();
    for item in meta_arr {
        if let (Some(n), Some(c)) = (
            item.get("name").and_then(Value::as_str),
            item.get("category").and_then(Value::as_str),
        ) {
            cat_by_name.insert(n.to_string(), c.to_string());
        }
    }
    static XML_DECL: OnceLock<Regex> = OnceLock::new();
    let xml_decl = XML_DECL.get_or_init(|| Regex::new(r"^\s*<\?xml[^>]*\?>\s*").unwrap());

    for file in list_required(access, "es/icons/*.js", "icon-park")? {
        if file.ends_with("/DEFAULT_ICON_CONFIGS.js") {
            continue;
        }
        let code = String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, &code, SourceType::mjs()).parse();
        if !parsed.diagnostics.is_empty() {
            return Err(format!(
                "{file}: cannot parse publisher JavaScript: {}",
                parsed.diagnostics[0]
            ));
        }
        let mut exported_call: Option<&CallExpression<'_>> = None;
        for stmt in &parsed.program.body {
            if let Statement::ExportDefaultDeclaration(exp) = stmt {
                if let ExportDefaultDeclarationKind::CallExpression(c) = &exp.declaration {
                    exported_call = Some(c);
                }
                break;
            }
        }
        let Some(call) = exported_call else {
            return Err(format!("{file}: unexpected publisher icon component"));
        };
        let is_wrapper = matches!(&call.callee, Expression::Identifier(id) if id.name == "IconWrapper");
        if !is_wrapper || call.arguments.len() < 2 {
            return Err(format!("{file}: unexpected publisher icon component"));
        }
        let Some(Expression::StringLiteral(name_lit)) = call.arguments[0].as_expression() else {
            return Err(format!("{file}: unexpected publisher icon component"));
        };
        let name = name_lit.value.display().to_string();
        let body_expr = match call.arguments[1].as_expression() {
            Some(Expression::ArrowFunctionExpression(f)) => match &f.body {
                oxc_ast::ast::ArrowFunctionBody::FunctionBody(b) => {
                    b.statements.iter().find_map(|s| match s {
                        Statement::ReturnStatement(r) => r.argument.as_ref(),
                        _ => None,
                    })
                }
                other => other.as_expression(),
            },
            Some(Expression::FunctionExpression(f)) => f.body.as_ref().and_then(|b| {
                b.statements.iter().find_map(|s| match s {
                    Statement::ReturnStatement(r) => r.argument.as_ref(),
                    _ => None,
                })
            }),
            _ => return Err(format!("{file}: publisher icon has no render function")),
        }
        .ok_or_else(|| format!("{file}: publisher icon has no static SVG expression"))?;

        let raw_svg = eval_icon_park_expr(body_expr, &file, &colors, &name)?;
        let svg = xml_decl.replace(&raw_svg, "").into_owned();
        assert_svg(&svg, &file, &name)?;
        add_icon(
            &mut icons,
            name.clone(),
            ExtractedIcon {
                svg,
                source_file: file.clone(),
                source_files: Vec::new(),
            },
            &file,
        )?;
        add_category(
            &mut categories,
            cat_by_name.get(&name).map(String::as_str),
            &name,
        );
    }

    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

fn is_create_element_call<'a>(expr: &'a Expression<'a>) -> Option<&'a CallExpression<'a>> {
    let Expression::CallExpression(call) = expr else {
        return None;
    };
    let is_ce = match &call.callee {
        Expression::StaticMemberExpression(m) => m.property.name == "createElement",
        _ => false,
    };
    if is_ce { Some(call) } else { None }
}

fn find_svg_create_element_in_stmts<'a>(stmts: &'a [Statement<'a>]) -> Option<&'a CallExpression<'a>> {
    for stmt in stmts {
        if let Some(found) = find_svg_create_element_in_stmt(stmt) {
            return Some(found);
        }
    }
    None
}

fn find_svg_create_element_in_stmt<'a>(stmt: &'a Statement<'a>) -> Option<&'a CallExpression<'a>> {
    match stmt {
        Statement::ReturnStatement(r) => r
            .argument
            .as_ref()
            .and_then(find_svg_create_element_in_expr),
        Statement::ExpressionStatement(e) => find_svg_create_element_in_expr(&e.expression),
        Statement::BlockStatement(b) => find_svg_create_element_in_stmts(&b.body),
        Statement::VariableDeclaration(v) => v
            .declarations
            .iter()
            .filter_map(|d| d.init.as_ref())
            .find_map(find_svg_create_element_in_expr),
        Statement::FunctionDeclaration(f) => f
            .body
            .as_ref()
            .and_then(|b| find_svg_create_element_in_stmts(&b.statements)),
        Statement::ExportDefaultDeclaration(e) => match &e.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(f) => f
                .body
                .as_ref()
                .and_then(|b| find_svg_create_element_in_stmts(&b.statements)),
            other => other
                .as_expression()
                .and_then(find_svg_create_element_in_expr),
        },
        Statement::ExportDeclaration(e) => match &e.declaration {
            oxc_ast::ast::Declaration::VariableDeclaration(v) => v
                .declarations
                .iter()
                .filter_map(|decl| decl.init.as_ref())
                .find_map(find_svg_create_element_in_expr),
            oxc_ast::ast::Declaration::FunctionDeclaration(f) => f
                .body
                .as_ref()
                .and_then(|b| find_svg_create_element_in_stmts(&b.statements)),
            _ => None,
        },
        _ => None,
    }
}

fn find_svg_create_element_in_expr<'a>(expr: &'a Expression<'a>) -> Option<&'a CallExpression<'a>> {
    if let Some(call) = is_create_element_call(expr)
        && let Some(Expression::StringLiteral(tag)) = call.arguments.first().and_then(|a| a.as_expression())
        && tag.value.as_str() == Some("svg")
    {
        return Some(call);
    }
    match expr {
        Expression::CallExpression(c) => find_svg_create_element_in_expr(&c.callee).or_else(|| {
            c.arguments
                .iter()
                .filter_map(|a| a.as_expression())
                .find_map(find_svg_create_element_in_expr)
        }),
        Expression::ParenthesizedExpression(p) => find_svg_create_element_in_expr(&p.expression),
        Expression::ArrowFunctionExpression(f) => match &f.body {
            oxc_ast::ast::ArrowFunctionBody::FunctionBody(b) => {
                find_svg_create_element_in_stmts(&b.statements)
            }
            other => other
                .as_expression()
                .and_then(find_svg_create_element_in_expr),
        },
        Expression::FunctionExpression(f) => f
            .body
            .as_ref()
            .and_then(|b| find_svg_create_element_in_stmts(&b.statements)),
        Expression::ObjectExpression(o) => o.properties.iter().find_map(|p| match p {
            ObjectPropertyKind::ObjectProperty(prop) => {
                find_svg_create_element_in_expr(&prop.value)
            }
            _ => None,
        }),
        Expression::ArrayExpression(a) => a
            .elements
            .iter()
            .filter_map(|e| e.as_expression())
            .find_map(find_svg_create_element_in_expr),
        Expression::AssignmentExpression(a) => find_svg_create_element_in_expr(&a.right),
        Expression::SequenceExpression(s) => s
            .expressions
            .iter()
            .find_map(find_svg_create_element_in_expr),
        Expression::ConditionalExpression(c) => find_svg_create_element_in_expr(&c.consequent)
            .or_else(|| find_svg_create_element_in_expr(&c.alternate)),
        _ => None,
    }
}

fn static_js_value(expr: &Expression<'_>, source: &str) -> Result<Option<String>, String> {
    match expr {
        Expression::StringLiteral(s) => Ok(Some(s.value.display().to_string())),
        Expression::NumericLiteral(n) => Ok(Some(format_js_number(n.value))),
        Expression::BooleanLiteral(b) => Ok(Some(if b.value { "true" } else { "false" }.to_string())),
        Expression::NullLiteral(_) => Ok(None),
        _ => Err(format!("{source}: non-static publisher element attribute")),
    }
}

fn serialize_create_element(call: &CallExpression<'_>, source: &str) -> Result<String, String> {
    let is_ce = matches!(
        &call.callee,
        Expression::StaticMemberExpression(m) if m.property.name == "createElement"
    );
    let Some(Expression::StringLiteral(tag_lit)) =
        call.arguments.first().and_then(|a| a.as_expression())
    else {
        return Err(format!("{source}: unsupported publisher element expression"));
    };
    if !is_ce {
        return Err(format!("{source}: unsupported publisher element expression"));
    }
    let tag = tag_lit.value.display().to_string();
    let mut attributes = String::new();
    if let Some(props_expr) = call.arguments.get(1).and_then(|a| a.as_expression())
        && !matches!(props_expr, Expression::NullLiteral(_))
    {
        let Expression::ObjectExpression(obj) = props_expr else {
            return Err(format!("{source}: non-static publisher element properties"));
        };
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                return Err(format!("{source}: unsupported publisher property spread"));
            };
            let key = match &p.key {
                PropertyKey::StaticStringLiteral(s) => s.value.display().to_string(),
                PropertyKey::StaticIdentifier(id) => id.name.to_string(),
                _ => return Err(format!("{source}: non-static property name")),
            };
            if key == "className" || key == "focusable" {
                continue;
            }
            if let Some(val) = static_js_value(&p.value, source)? {
                attributes.push_str(&format!(
                    r#" {}="{}""#,
                    attr_name(&key),
                    escape_xml_attr(&val)
                ));
            }
        }
    }
    let mut children = String::new();
    for arg in call.arguments.iter().skip(2) {
        let Some(expr) = arg.as_expression() else {
            return Err(format!("{source}: unsupported publisher element child"));
        };
        match expr {
            Expression::NullLiteral(_) => {}
            Expression::CallExpression(c) => children.push_str(&serialize_create_element(c, source)?),
            Expression::ArrayExpression(arr) => {
                for el in &arr.elements {
                    let Some(Expression::CallExpression(c)) = el.as_expression() else {
                        return Err(format!("{source}: unsupported publisher element child"));
                    };
                    children.push_str(&serialize_create_element(c, source)?);
                }
            }
            _ => return Err(format!("{source}: unsupported publisher element child")),
        }
    }
    if children.is_empty() {
        Ok(format!("<{tag}{attributes}/>"))
    } else {
        Ok(format!("<{tag}{attributes}>{children}</{tag}>"))
    }
}

fn collect_fluent_mdl2(access: &mut dyn PublisherAccess) -> Result<ExtractedCollection, String> {
    let mut icons = BTreeMap::new();
    for file in list_required(access, "lib/components/*.js", "fluent-mdl2")? {
        let code = String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, &code, SourceType::mjs()).parse();
        if !parsed.diagnostics.is_empty() {
            return Err(format!(
                "{file}: cannot parse publisher JavaScript: {}",
                parsed.diagnostics[0]
            ));
        }
        let Some(svg_call) = find_svg_create_element_in_stmts(&parsed.program.body) else {
            return Err(format!(
                "{file}: publisher component has no static svg element"
            ));
        };
        let base = file.rsplit_once('/').map_or(file.as_str(), |(_, f)| f);
        let stem = base.strip_suffix(".js").unwrap_or(base);
        let Some(stripped) = stem.strip_suffix("Icon") else {
            return Err(format!("{file}: unexpected publisher component name"));
        };
        let name = kebab_acronyms(stripped);
        let svg = serialize_create_element(svg_call, &file)?;
        assert_svg(&svg, &file, &name)?;
        add_icon(
            &mut icons,
            name,
            ExtractedIcon {
                svg,
                source_file: file.clone(),
                source_files: Vec::new(),
            },
            &file,
        )?;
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
    match options.get("kind").and_then(Value::as_str) {
        Some("codicon") => collect_codicon(access),
        Some("font-awesome-4") => collect_font_awesome_4(access),
        Some("emoji") => collect_fluent_emoji(&options, access),
        Some("material-symbols") => collect_material_symbols(&options, access),
        Some("streamline") => collect_streamline(&options, access),
        Some("icon-park") => collect_icon_park(&options, access),
        Some("fluent-mdl2") => collect_fluent_mdl2(access),
        other => Err(format!("families: unknown adapter kind {other:?}")),
    }
}
