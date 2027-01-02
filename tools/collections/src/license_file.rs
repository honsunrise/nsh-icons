//! Resolves policy license files against the project's `collections/licenses` directory
//! with strict real-path containment verification.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::deterministic_gzip::sha256_hex;

#[derive(Clone, Debug)]
pub struct ResolvedLicenseFile {
    pub bytes: Vec<u8>,
    pub path: PathBuf,
    pub relative: String,
    pub sha256: String,
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn within(base: &Path, candidate: &Path) -> bool {
    candidate == base || candidate.starts_with(base)
}

pub fn resolve_license_file(license_file: &str, roots: &[&Path]) -> Option<ResolvedLicenseFile> {
    if license_file.trim().is_empty() {
        return None;
    }
    let requested = license_file.replace('\\', "/");
    for root in roots {
        if root.as_os_str().is_empty() {
            continue;
        }
        let base = if root.is_absolute() {
            normalize_lexical(root)
        } else {
            let cwd = std::env::current_dir().ok()?;
            normalize_lexical(&cwd.join(root))
        };
        let license_dir = normalize_lexical(&base.join("collections").join("licenses"));
        let candidate = normalize_lexical(&base.join(&requested));
        if !within(&license_dir, &candidate) {
            continue;
        }
        let real_base = fs::canonicalize(&base).ok()?;
        let real_license_dir = fs::canonicalize(&license_dir).ok()?;
        let real_candidate = fs::canonicalize(&candidate).ok()?;
        if real_candidate == real_license_dir
            || !within(&real_license_dir, &real_candidate)
            || !within(&real_base, &real_candidate)
        {
            continue;
        }
        let meta = fs::metadata(&real_candidate).ok()?;
        if !meta.is_file() {
            continue;
        }
        let bytes = fs::read(&real_candidate).ok()?;
        if bytes.is_empty() {
            continue;
        }
        let relative = candidate
            .strip_prefix(&base)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let digest = sha256_hex(&bytes);
        return Some(ResolvedLicenseFile {
            bytes,
            path: real_candidate,
            relative,
            sha256: digest,
        });
    }
    None
}

fn is_readme_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    lower == "readme" || lower.starts_with("readme.")
}

fn is_dedicated_license_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    [
        "license",
        "licence",
        "copying",
        "unlicense",
        "cc0",
        "legal",
        "notice",
        "disclaimer",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn extract_readme_license_lines(text: &str) -> String {
    let heading_re = regex::Regex::new(r"^(#{1,6})\s+(.*)$").unwrap();
    let lic_heading_re = regex::Regex::new(
        r"(?i)\b(licen[cs]e|licensing|copyright|legal|attribution|disclaimer|terms)\b",
    )
    .unwrap();
    let lic_line_re = regex::Regex::new(
        r"(?i)\b(spdx|mit license|apache license|creative commons|cc[- ]by|isc license|bsd[- ]|ofl[- ]|gpl|lgpl|mpl[- ]|unlicense|cc0|public domain|licensed under)\b",
    )
    .unwrap();

    let mut out = Vec::new();
    let mut in_lic_section = false;
    let mut section_level = 0usize;
    for raw in text.replace("\r\n", "\n").lines() {
        let line = raw.trim();
        if let Some(caps) = heading_re.captures(line) {
            let level = caps[1].len();
            let title = &caps[2];
            if lic_heading_re.is_match(title) {
                in_lic_section = true;
                section_level = level;
                out.push(line.to_string());
                continue;
            }
            if in_lic_section && level <= section_level {
                in_lic_section = false;
            }
        }
        if in_lic_section {
            if !line.is_empty() {
                out.push(line.to_string());
            }
        } else if lic_line_re.is_match(line) {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

/// Verifies that every upstream license evidence file matched by `recipe["licenseFiles"]`
/// is unchanged between `old_snapshot` and `new_snapshot`.
///
/// For `package.json`, only `"license"` and `"licenses"` fields are compared so routine
/// version bumps do not block automated revision updates. For `README*` files, only the
/// license/legal headings, their body sections, and SPDX/license lines are compared so
/// icon-count badge or sponsor edits do not block automated updates (README-only recipes
/// still require non-empty extracted license evidence). All dedicated license files must
/// match verbatim (ignoring CRLF vs LF line endings).
pub fn verify_license_files_unchanged(
    old_snapshot: &serde_json::Value,
    new_snapshot: &serde_json::Value,
    recipe: &serde_json::Value,
) -> Result<(), String> {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use std::collections::BTreeMap;

    let patterns: Vec<String> = recipe
        .get("licenseFiles")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if patterns.is_empty() {
        return Err("recipe declares no licenseFiles; manual policy review required".to_string());
    }

    let old_inputs = old_snapshot
        .get("inputs")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "previous snapshot missing inputs map".to_string())?;
    let new_inputs = new_snapshot
        .get("inputs")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "updated snapshot missing inputs map".to_string())?;

    let collect_matched = |inputs: &serde_json::Map<String, serde_json::Value>| {
        let mut out = BTreeMap::new();
        for (path, val) in inputs {
            if patterns
                .iter()
                .any(|p| crate::sources::matches_glob_with_excludes(path, p, &[]))
                && let Some(b64) = val.as_str()
            {
                out.insert(path.clone(), b64.to_string());
            }
        }
        out
    };

    let old_matched = collect_matched(old_inputs);
    let new_matched = collect_matched(new_inputs);
    if old_matched.is_empty() || new_matched.is_empty() {
        return Err(
            "no upstream licenseFiles matched snapshot inputs; manual policy review required"
                .to_string(),
        );
    }
    if old_matched.keys().collect::<Vec<_>>() != new_matched.keys().collect::<Vec<_>>() {
        return Err(
            "upstream licenseFiles set changed (file added or removed); manual policy review required"
                .to_string(),
        );
    }

    for (path, old_b64) in &old_matched {
        let new_b64 = &new_matched[path];
        if old_b64 == new_b64 {
            continue;
        }
        let old_bytes = BASE64
            .decode(old_b64)
            .map_err(|e| format!("decode old license file {path}: {e}"))?;
        let new_bytes = BASE64
            .decode(new_b64)
            .map_err(|e| format!("decode new license file {path}: {e}"))?;

        let is_package_json = path == "package.json" || path.ends_with("/package.json");
        if is_package_json {
            let old_pkg: serde_json::Value =
                serde_json::from_slice(&old_bytes).map_err(|e| format!("parse old {path}: {e}"))?;
            let new_pkg: serde_json::Value =
                serde_json::from_slice(&new_bytes).map_err(|e| format!("parse new {path}: {e}"))?;
            let old_lic = (old_pkg.get("license"), old_pkg.get("licenses"));
            let new_lic = (new_pkg.get("license"), new_pkg.get("licenses"));
            if old_lic == new_lic && (old_lic.0.is_some() || old_lic.1.is_some()) {
                continue;
            }
            return Err(format!(
                "upstream license metadata in '{path}' changed; manual policy review required"
            ));
        }

        if is_readme_path(path) {
            let has_dedicated = old_matched.keys().any(|k| is_dedicated_license_path(k));
            let old_lic = extract_readme_license_lines(&String::from_utf8_lossy(&old_bytes));
            let new_lic = extract_readme_license_lines(&String::from_utf8_lossy(&new_bytes));
            if old_lic == new_lic && (!old_lic.is_empty() || has_dedicated) {
                continue;
            }
            return Err(format!(
                "upstream license section in '{path}' changed; manual policy review required"
            ));
        }

        let norm = |b: &[u8]| -> String {
            String::from_utf8_lossy(b)
                .replace("\r\n", "\n")
                .trim_end()
                .to_string()
        };
        if norm(&old_bytes) != norm(&new_bytes) {
            return Err(format!(
                "upstream license file '{path}' changed; manual policy review required"
            ));
        }
    }

    verify_per_icon_license_metadata(old_inputs, new_inputs, recipe)?;
    Ok(())
}

fn simple_icons_meta_slug(title: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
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

fn parse_per_icon_license_map(
    adapter: &str,
    bytes: &[u8],
) -> Result<std::collections::BTreeMap<String, String>, String> {
    let items: Vec<serde_json::Value> =
        serde_json::from_slice(bytes).map_err(|e| format!("parse {adapter} metadata: {e}"))?;
    let mut map = std::collections::BTreeMap::new();
    match adapter {
        "simple-icons-json" => {
            for item in items {
                let slug = item
                    .get("slug")
                    .and_then(serde_json::Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| {
                        simple_icons_meta_slug(
                            item.get("title")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or(""),
                        )
                    });
                if slug.is_empty() {
                    continue;
                }
                let lic = match item.get("license") {
                    None | Some(serde_json::Value::Null) => "CC0-1.0".to_string(),
                    Some(serde_json::Value::String(s)) => s.trim().to_string(),
                    Some(serde_json::Value::Object(m)) => m
                        .get("type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                    Some(serde_json::Value::Array(arr)) => {
                        let mut parts: Vec<String> = arr
                            .iter()
                            .filter_map(|v| match v {
                                serde_json::Value::String(s) => Some(s.trim().to_string()),
                                serde_json::Value::Object(m) => m
                                    .get("type")
                                    .and_then(serde_json::Value::as_str)
                                    .map(|s| s.trim().to_string()),
                                _ => None,
                            })
                            .filter(|s| !s.is_empty())
                            .collect();
                        parts.sort();
                        parts.dedup();
                        if parts.is_empty() {
                            "CC0-1.0".to_string()
                        } else {
                            parts.join(" AND ")
                        }
                    }
                    Some(_) => String::new(),
                };
                map.insert(slug, lic);
            }
        }
        "thesvg-json" => {
            for item in items {
                let Some(slug) = item
                    .get("slug")
                    .and_then(serde_json::Value::as_str)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let lic = item
                    .get("license")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                map.insert(slug.to_string(), lic);
            }
        }
        _ => {}
    }
    Ok(map)
}

fn verify_per_icon_license_metadata(
    old_inputs: &serde_json::Map<String, serde_json::Value>,
    new_inputs: &serde_json::Map<String, serde_json::Value>,
    recipe: &serde_json::Value,
) -> Result<(), String> {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64;

    let Some(adapter) = recipe.get("adapter").and_then(serde_json::Value::as_str) else {
        return Ok(());
    };
    if !matches!(adapter, "simple-icons-json" | "thesvg-json") {
        return Ok(());
    }
    let meta_path = recipe
        .get("adapterOptions")
        .and_then(|o| o.get("metadata"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("{adapter}: missing adapterOptions.metadata"))?;
    let old_b64 = old_inputs
        .get(meta_path)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            format!("previous snapshot missing per-icon license metadata '{meta_path}'")
        })?;
    let new_b64 = new_inputs
        .get(meta_path)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            format!("updated snapshot missing per-icon license metadata '{meta_path}'")
        })?;
    if old_b64 == new_b64 {
        return Ok(());
    }
    let old_bytes = BASE64
        .decode(old_b64)
        .map_err(|e| format!("decode old {meta_path}: {e}"))?;
    let new_bytes = BASE64
        .decode(new_b64)
        .map_err(|e| format!("decode new {meta_path}: {e}"))?;
    let old_map = parse_per_icon_license_map(adapter, &old_bytes)?;
    let new_map = parse_per_icon_license_map(adapter, &new_bytes)?;

    for (slug, new_lic) in &new_map {
        match old_map.get(slug) {
            Some(old_lic) if old_lic != new_lic => {
                return Err(format!(
                    "per-icon license for '{slug}' in '{meta_path}' changed ({old_lic:?} -> {new_lic:?}); manual policy review required"
                ));
            }
            None if new_lic != "CC0-1.0" => {
                return Err(format!(
                    "new icon '{slug}' in '{meta_path}' introduces non-CC0 license {new_lic:?}; manual policy review required"
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::verify_license_files_unchanged;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use serde_json::json;

    #[test]
    fn verify_license_files_accepts_identical_license_and_package_version_bump() {
        let recipe = json!({ "licenseFiles": ["LICENSE", "package.json"] });
        let old = json!({
            "inputs": {
                "LICENSE": BASE64.encode(b"MIT License\r\n"),
                "package.json": BASE64.encode(br#"{"name":"demo","version":"1.0.0","license":"MIT"}"#)
            }
        });
        let new = json!({
            "inputs": {
                "LICENSE": BASE64.encode(b"MIT License\n"),
                "package.json": BASE64.encode(br#"{"name":"demo","version":"1.0.1","license":"MIT"}"#)
            }
        });
        assert!(verify_license_files_unchanged(&old, &new, &recipe).is_ok());
    }

    #[test]
    fn verify_license_files_rejects_license_change() {
        let recipe = json!({ "licenseFiles": ["LICENSE"] });
        let old = json!({ "inputs": { "LICENSE": BASE64.encode(b"MIT License\n") } });
        let new = json!({ "inputs": { "LICENSE": BASE64.encode(b"GPL-3.0\n") } });
        assert!(verify_license_files_unchanged(&old, &new, &recipe).is_err());
    }

    #[test]
    fn verify_license_files_guards_per_icon_metadata_license_changes() {
        let recipe = json!({
            "adapter": "simple-icons-json",
            "adapterOptions": { "metadata": "data/simple-icons.json" },
            "licenseFiles": ["LICENSE.md"]
        });
        let lic = BASE64.encode(b"CC0-1.0\n");
        let old_meta = serde_json::to_vec(&json!([
            { "slug": "rust" },
            { "slug": "jpeg", "license": { "type": "CC-BY-ND-4.0" } }
        ]))
        .unwrap();
        let new_cc0_only = serde_json::to_vec(&json!([
            { "slug": "rust" },
            { "slug": "jpeg", "license": { "type": "CC-BY-ND-4.0" } },
            { "slug": "brandnew" }
        ]))
        .unwrap();
        let old = json!({ "inputs": { "LICENSE.md": lic, "data/simple-icons.json": BASE64.encode(&old_meta) } });
        let ok_new = json!({ "inputs": { "LICENSE.md": lic, "data/simple-icons.json": BASE64.encode(&new_cc0_only) } });
        assert!(verify_license_files_unchanged(&old, &ok_new, &recipe).is_ok());

        // Removing ND field from an existing icon must be rejected.
        let dropped_nd = serde_json::to_vec(&json!([
            { "slug": "rust" },
            { "slug": "jpeg" }
        ]))
        .unwrap();
        let bad_drop = json!({ "inputs": { "LICENSE.md": lic, "data/simple-icons.json": BASE64.encode(&dropped_nd) } });
        assert!(verify_license_files_unchanged(&old, &bad_drop, &recipe).is_err());

        // Adding a new ND icon must be rejected for manual policy review.
        let added_nd = serde_json::to_vec(&json!([
            { "slug": "rust" },
            { "slug": "jpeg", "license": { "type": "CC-BY-ND-4.0" } },
            { "slug": "newnd", "license": { "type": "CC-BY-ND-4.0" } }
        ]))
        .unwrap();
        let bad_add = json!({ "inputs": { "LICENSE.md": lic, "data/simple-icons.json": BASE64.encode(&added_nd) } });
        assert!(verify_license_files_unchanged(&old, &bad_add, &recipe).is_err());
    }

    #[test]
    fn verify_license_files_compares_readme_license_section_only() {
        let recipe = json!({ "licenseFiles": ["README.md"] });
        let old = json!({
            "inputs": {
                "README.md": BASE64.encode(b"# Icons\n\n5,000 icons.\n\n## License\n\nMIT License.\n")
            }
        });
        let count_only = json!({
            "inputs": {
                "README.md": BASE64.encode(b"# Icons\n\n5,250 icons.\n\n## License\n\nMIT License.\n")
            }
        });
        assert!(verify_license_files_unchanged(&old, &count_only, &recipe).is_ok());

        let lic_changed = json!({
            "inputs": {
                "README.md": BASE64.encode(b"# Icons\n\n5,250 icons.\n\n## License\n\nProprietary.\n")
            }
        });
        assert!(verify_license_files_unchanged(&old, &lic_changed, &recipe).is_err());

        // README-only recipe with no extracted license lines must not bypass review.
        let empty_old =
            json!({ "inputs": { "README.md": BASE64.encode(b"# Icons\n\n5,000 icons.\n") } });
        let empty_new =
            json!({ "inputs": { "README.md": BASE64.encode(b"# Icons\n\n5,100 icons.\n") } });
        assert!(verify_license_files_unchanged(&empty_old, &empty_new, &recipe).is_err());

        // README paired with a dedicated LICENSE file allows README updates when LICENSE is unchanged.
        let paired_recipe = json!({ "licenseFiles": ["LICENSE", "README.md"] });
        let paired_old = json!({
            "inputs": {
                "LICENSE": BASE64.encode(b"MIT License\n"),
                "README.md": BASE64.encode(b"# Icons\n\n5,000 icons.\n")
            }
        });
        let paired_new = json!({
            "inputs": {
                "LICENSE": BASE64.encode(b"MIT License\n"),
                "README.md": BASE64.encode(b"# Icons\n\n5,250 icons.\n")
            }
        });
        assert!(verify_license_files_unchanged(&paired_old, &paired_new, &paired_recipe).is_ok());
    }
}
