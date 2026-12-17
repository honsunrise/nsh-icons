mod choreography;
mod geometry;
mod render;
mod smil;
mod value;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::{Map, Value};

use crate::adapters::motion_tsx::choreography::{extract_choreography, scan_return_choreography};
use crate::adapters::motion_tsx::render::{RenderCtx, render_jsx_elem};
use crate::adapters::motion_tsx::value::{collect_decls, find_first_svg};
use crate::sources::{ExtractedCollection, ExtractedIcon, InsertionMap, PublisherAccess};

pub fn convert_tsx_to_svg(source: &str, filename: &str) -> Result<Option<String>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::tsx()).parse();
    let Some(svg_node) = find_first_svg(&parsed.program.body) else {
        return Ok(None);
    };
    let env = collect_decls(&parsed.program.body);
    let return_plan = scan_return_choreography(svg_node, &env);
    let choreography = extract_choreography(&parsed.program.body, svg_node, &env);
    let svg = render_jsx_elem(
        svg_node,
        &env,
        [0.0, 0.0, 24.0, 24.0],
        true,
        RenderCtx {
            return_plan: return_plan.as_ref(),
            choreography: Some(&choreography),
            inherited_ctrl: None,
            parent_stagger: None,
            stagger_index: -1,
            stagger_count: 0,
            in_text: false,
            in_animate_presence: false,
        },
    );
    if !svg.starts_with("<svg") {
        return Err(format!("{filename}: failed to extract <svg>"));
    }
    Ok(Some(svg))
}

pub fn collect(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    static EXT_RE: OnceLock<Regex> = OnceLock::new();
    static CAMEL_RE: OnceLock<Regex> = OnceLock::new();
    static NON_ALNUM_RE: OnceLock<Regex> = OnceLock::new();
    let ext_re = EXT_RE.get_or_init(|| Regex::new(r"(?i)\.(?:tsx|jsx|ts|js)$").unwrap());
    let camel_re = CAMEL_RE.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let non_alnum_re = NON_ALNUM_RE.get_or_init(|| Regex::new(r"[^a-zA-Z0-9-]+").unwrap());

    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    let assets = entry["assets"]
        .as_array()
        .ok_or_else(|| "motion-tsx: missing assets".to_string())?;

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
            return Err(format!("motion-tsx: no files match {glob}"));
        }
        for relative in files {
            let mut base = relative.as_str();
            if let Some(strip) = rule.get("stripPrefix").and_then(Value::as_str)
                && let Some(rest) = base.strip_prefix(strip)
            {
                base = rest;
            }
            if rule.get("basename").and_then(Value::as_bool).unwrap_or(false)
                && let Some(pos) = base.rfind('/')
            {
                base = &base[pos + 1..];
            }
            let mut base_owned = ext_re.replace(base, "").into_owned();
            if let Some(strip_suf) = rule.get("stripSuffix").and_then(Value::as_str)
                && let Some(rest) = base_owned.strip_suffix(strip_suf)
            {
                base_owned = rest.to_string();
            }
            let kebab = camel_re.replace_all(&base_owned, "$1-$2");
            let cleaned = non_alnum_re.replace_all(&kebab, "-");
            let trimmed = cleaned.trim_matches('-').to_ascii_lowercase();
            let prefix = rule.get("prefix").and_then(Value::as_str).unwrap_or("");
            let name = format!("{prefix}{trimmed}");
            if name.is_empty() || icons.contains_key(&name) {
                continue;
            }
            let source = String::from_utf8(access.read(&relative)?)
                .map_err(|e| format!("motion-tsx: {relative}: {e}"))?;
            let Some(svg) = convert_tsx_to_svg(&source, &relative)? else {
                continue;
            };
            icons.insert(
                name.clone(),
                ExtractedIcon {
                    svg,
                    source_file: relative,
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
