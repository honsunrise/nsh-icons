use std::collections::HashSet;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::util::{repo_root, rust_string_literal};

const DEFAULT_SIMPLE_ICONS_LICENSE: &str = "CC0-1.0";
const DEFAULT_THESVG_LICENSE: &str = "CC0-1.0";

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

fn license_value(entry: &Value, prefix: &str) -> Option<String> {
    let raw = entry.get("license");
    if raw.is_none() || raw.is_some_and(Value::is_null) {
        return if prefix == "simple-icons" {
            Some(DEFAULT_SIMPLE_ICONS_LICENSE.to_string())
        } else {
            None
        };
    }
    let raw = raw.unwrap();
    let list: Vec<&Value> = match raw {
        Value::Array(arr) => arr.iter().collect(),
        other => vec![other],
    };
    let mut seen = HashSet::new();
    let mut values = Vec::new();
    for item in list {
        let s = match item {
            Value::String(s) => Some(s.as_str()),
            Value::Object(map) => map.get("type").and_then(Value::as_str),
            _ => None,
        };
        if let Some(v) = s.map(str::trim).filter(|v| !v.is_empty())
            && seen.insert(v.to_string())
        {
            values.push(v.to_string());
        }
    }
    if values.is_empty() {
        None
    } else {
        Some(values.join(" AND "))
    }
}

fn extract_overrides(
    entries: &Value,
    prefix: &str,
    default_license: &str,
) -> Result<(Vec<(String, String)>, usize), String> {
    let arr = entries
        .as_array()
        .ok_or_else(|| format!("{prefix}: expected an array"))?;
    let custom_re = Regex::new(r"(?i)(?:^|[\s(])custom(?:$|[\s)])").unwrap();
    let mut seen = HashSet::new();
    let mut overrides = Vec::new();
    let mut total = 0usize;

    for entry in arr {
        let name = if prefix == "simple-icons" {
            match entry.get("slug").and_then(Value::as_str) {
                Some(s) => s.to_string(),
                None => {
                    let title = entry.get("title").and_then(Value::as_str).unwrap_or("");
                    simple_icons_slug(title)
                }
            }
        } else {
            match entry.get("slug").and_then(Value::as_str) {
                Some(s) => s.to_string(),
                None => continue,
            }
        };
        if name.is_empty() {
            continue;
        }
        if !seen.insert(name.clone()) {
            return Err(format!("{prefix}: duplicate per-icon licence entry for {name}"));
        }
        total += 1;
        match license_value(entry, prefix) {
            None => overrides.push((name, String::new())),
            Some(lic) if custom_re.is_match(&lic) => overrides.push((name, String::new())),
            Some(lic) if lic != default_license => overrides.push((name, lic)),
            Some(_) => {}
        }
    }

    overrides.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Ok((overrides, total))
}

pub fn generate_source(root: &Path) -> Result<(String, usize, usize, usize, usize), String> {
    let simple_icons_raw = fs::read_to_string(
        root.join("crates/nsh-icons-simple-icons/source/publisher/data/simple-icons.json"),
    )
    .map_err(|e| format!("read simple-icons.json: {e}"))?;
    let thesvg_raw = fs::read_to_string(
        root.join("crates/nsh-icons-thesvg/source/publisher/src/data/icons.json"),
    )
    .map_err(|e| format!("read thesvg icons.json: {e}"))?;
    let thesvg_color_raw = fs::read_to_string(
        root.join("crates/nsh-icons-thesvg-color/source/publisher/src/data/icons.json"),
    )
    .map_err(|e| format!("read thesvg-color icons.json: {e}"))?;

    if thesvg_raw != thesvg_color_raw {
        return Err(
            "thesvg and thesvg-color publisher metadata diverged; update sync-icon-licenses"
                .to_string(),
        );
    }

    let simple_icons_json: Value =
        serde_json::from_str(&simple_icons_raw).map_err(|e| e.to_string())?;
    let thesvg_json: Value = serde_json::from_str(&thesvg_raw).map_err(|e| e.to_string())?;

    let (si_overrides, si_total) =
        extract_overrides(&simple_icons_json, "simple-icons", DEFAULT_SIMPLE_ICONS_LICENSE)?;
    let (ts_overrides, ts_total) =
        extract_overrides(&thesvg_json, "thesvg", DEFAULT_THESVG_LICENSE)?;

    let manifest_raw = fs::read_to_string(root.join("tools/collections/generated/manifest.json"))
        .map_err(|e| format!("read manifest.json: {e}"))?;
    let manifest: Value = serde_json::from_str(&manifest_raw).map_err(|e| e.to_string())?;

    let mut bundled: Vec<String> = manifest["packages"]
        .as_array()
        .ok_or("manifest.json missing packages array")?
        .iter()
        .filter(|p| {
            p.get("kind").and_then(Value::as_str) != Some("part")
                && p.get("sourceBundle").and_then(Value::as_str) == Some("source/")
        })
        .filter_map(|p| p.get("prefix").and_then(Value::as_str).map(String::from))
        .collect();
    bundled.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));

    let format_table = |rows: &[(String, String)]| -> String {
        rows.iter()
            .map(|(name, lic)| {
                format!(
                    "    ({}, {}),",
                    rust_string_literal(name),
                    rust_string_literal(lic)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let bundled_list = bundled
        .iter()
        .map(|s| rust_string_literal(s))
        .collect::<Vec<_>>()
        .join(", ");

    let source = format!(
        concat!(
            "// Generated by cargo xtask website sync-icon-licenses; do not edit by hand.\n",
            "// Compact override-only per-icon licences for mixed-licence collections.\n",
            "// Entries matching the collection default (\"CC0-1.0\") are omitted; an empty\n",
            "// string sentinel (\"\") preserves fallback to the collection-level expression.\n",
            "\n",
            "const SIMPLE_ICONS_DEFAULT: &str = {si_default};\n",
            "const THESVG_DEFAULT: &str = {ts_default};\n",
            "\n",
            "/// Collection packages with an actual corresponding-source directory.\n",
            "pub(crate) const BUNDLED_SOURCE: &[&str] = &[{bundled_list}];\n",
            "\n",
            "const SIMPLE_ICONS_OVERRIDES: &[(&str, &str)] = &[\n",
            "{si_table}\n",
            "];\n",
            "\n",
            "const THESVG_OVERRIDES: &[(&str, &str)] = &[\n",
            "{ts_table}\n",
            "];\n",
            "\n",
            "fn lookup(overrides: &[(&str, &'static str)], default: &'static str, name: &str) -> Option<&'static str> {{\n",
            "    match overrides.binary_search_by(|entry| entry.0.cmp(name)) {{\n",
            "        Ok(index) => {{\n",
            "            let value = overrides[index].1;\n",
            "            if value.is_empty() {{ None }} else {{ Some(value) }}\n",
            "        }}\n",
            "        Err(_) => Some(default),\n",
            "    }}\n",
            "}}\n",
            "\n",
            "/// The licence recorded for one publisher icon, when the collection has mixed\n",
            "/// per-icon metadata. Falls back to the collection's own expression otherwise.\n",
            "pub fn license(prefix: &str, name: &str) -> Option<&'static str> {{\n",
            "    match prefix {{\n",
            "        \"simple-icons\" => lookup(SIMPLE_ICONS_OVERRIDES, SIMPLE_ICONS_DEFAULT, name),\n",
            "        \"thesvg\" | \"thesvg-color\" => lookup(THESVG_OVERRIDES, THESVG_DEFAULT, name),\n",
            "        _ => None,\n",
            "    }}\n",
            "}}\n",
        ),
        si_default = rust_string_literal(DEFAULT_SIMPLE_ICONS_LICENSE),
        ts_default = rust_string_literal(DEFAULT_THESVG_LICENSE),
        bundled_list = bundled_list,
        si_table = format_table(&si_overrides),
        ts_table = format_table(&ts_overrides),
    );

    Ok((source, si_overrides.len(), ts_overrides.len(), si_total, ts_total))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let check = args.iter().any(|a| a == "--check");
    let root = repo_root();
    let destination = root.join("website/native/src/icon_licenses.rs");
    let (source, si_count, ts_count, si_total, ts_total) = generate_source(&root)?;

    let current = match fs::read_to_string(&destination) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("read {}: {e}", destination.display())),
    };

    if current.as_deref() == Some(source.as_str()) {
        println!(
            "Verified compact per-icon licences ({si_count} simple-icons + {ts_count} shared thesvg overrides covering {} icons) at {}",
            si_total + ts_total * 2,
            destination.display()
        );
        return Ok(());
    }
    if check {
        return Err(format!(
            "Out of date: {}; run cargo xtask website sync-icon-licenses",
            destination.display()
        ));
    }
    fs::write(&destination, &source)
        .map_err(|e| format!("write {}: {e}", destination.display()))?;
    println!(
        "Wrote compact per-icon licences ({si_count} simple-icons + {ts_count} shared thesvg overrides covering {} icons) to {}",
        si_total + ts_total * 2,
        destination.display()
    );
    Ok(())
}
