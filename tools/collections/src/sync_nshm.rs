//! Syncs NSH 0.12 `nshm`, flattened `collections/licenses/<prefix>.txt`,
//! and simplified SPDX license upgrades across checked-in collection packages.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde_json::{Value, json};

use crate::deterministic_gzip::sha256_hex;
use crate::generator::{compare_names, license_expression};

fn is_gpl_family(license: &str) -> bool {
    Regex::new(r"(?i)(?:^|[\s(])(?:A|L)?GPL-")
        .unwrap()
        .is_match(license)
}

fn is_custom_license(license: &str) -> bool {
    Regex::new(r"(?i)(?:^|[\s(])LicenseRef-")
        .unwrap()
        .is_match(license)
}

fn package_license(license: &str) -> String {
    if is_gpl_family(license) || is_custom_license(license) {
        license.to_string()
    } else {
        license_expression(license)
    }
}

fn nshm_module_source(package_name: &str) -> String {
    let mod_name = serde_json::to_string(&format!("{package_name}/native")).unwrap();
    format!(
        "\n#[cfg(feature = \"nsh\")]\n#[nsh_core::prelude::native_module({mod_name})]\nfn native(_registry: &mut nsh_core::prelude::Registry) {{\n    nsh_icons_core::register_collection(&COLLECTION);\n}}\n"
    )
}

fn nshm_manifest_source(package_name: &str) -> String {
    let val = json!({
        "nsh": ">=0.12",
        "exports": {
            package_name: "tsx/index.ts",
        },
        "dependencies": {
            "nsh-icons-core": "^0.3",
        },
    });
    let mut out = serde_json::to_string_pretty(&val).unwrap();
    out.push('\n');
    out
}

fn nshm_tsx_source(col: &Value, count: u64) -> String {
    let prefix = col["prefix"].as_str().unwrap_or("");
    let name = col["name"].as_str().unwrap_or("");
    let author = col["author"].as_str().unwrap_or("");
    let license = col["license"].as_str().unwrap_or("");
    format!(
        concat!(
            "// Generated NSH module (nshm) entry for `{}`.\n",
            "// Usage:\n",
            "//   import {{ Icon }} from \"nsh-icons-core\";\n",
            "//   import {{ icon }} from \"nsh-icons-{}\";\n",
            "//   <Icon icon={{icon(\"home\")}} size={{20}} class=\"text-foreground\" />\n",
            "\n",
            "export const prefix = {} as const;\n",
            "\n",
            "export const meta = {{\n",
            "  prefix: {},\n",
            "  name: {},\n",
            "  author: {},\n",
            "  license: {},\n",
            "  count: {count},\n",
            "}} as const;\n",
            "\n",
            "/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */\n",
            "export function icon(name: string): string {{\n",
            "  return `nsh-icon://${{prefix}}/${{name}}`;\n",
            "}}\n",
        ),
        prefix,
        prefix,
        serde_json::to_string(prefix).unwrap(),
        serde_json::to_string(prefix).unwrap(),
        serde_json::to_string(name).unwrap(),
        serde_json::to_string(author).unwrap(),
        serde_json::to_string(license).unwrap(),
        count = count,
    )
}

pub fn run_cli(_args: &[String], project_root: &Path) -> Result<(), String> {
    let licenses_dir = project_root.join("collections/licenses");
    let mut flattened_licenses = 0usize;
    for entry in fs::read_dir(&licenses_dir).map_err(|e| format!("read licenses/: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let full = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" {
            let _ = fs::remove_file(&full);
            continue;
        }
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            let inner = full.join("LICENSE");
            let target = licenses_dir.join(format!("{name}.txt"));
            if inner.exists() {
                fs::rename(&inner, &target).map_err(|e| e.to_string())?;
                flattened_licenses += 1;
            }
            fs::remove_dir_all(&full).map_err(|e| e.to_string())?;
        }
    }

    let lic_path_re = Regex::new(r#""collections/licenses/([a-z0-9-]+)/LICENSE""#).unwrap();
    let mut policy_files = vec![project_root.join("collections/policy.json")];
    if let Ok(entries) = fs::read_dir(project_root.join("collections/policies")) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("json") {
                policy_files.push(p);
            }
        }
    }
    for file in policy_files {
        let before = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let after = lic_path_re
            .replace_all(&before, "\"collections/licenses/$1.txt\"")
            .into_owned();
        if after != before {
            fs::write(&file, after).map_err(|e| e.to_string())?;
        }
    }

    let manifest_path = project_root.join("tools/collections/generated/manifest.json");
    let mut manifest: Value =
        serde_json::from_str(&fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;

    let flat_re = Regex::new(r"^collections/licenses/([a-z0-9-]+)/LICENSE$").unwrap();
    let mut col_by_prefix: HashMap<String, Value> = HashMap::new();
    if let Some(cols) = manifest["collections"].as_array_mut() {
        for col in cols {
            if let Some(lf) = col.get("licenseFile").and_then(Value::as_str) {
                let updated = flat_re
                    .replace(lf, "collections/licenses/$1.txt")
                    .into_owned();
                col["licenseFile"] = Value::String(updated);
            }
            if let Some(p) = col.get("prefix").and_then(Value::as_str) {
                col_by_prefix.insert(p.to_string(), col.clone());
            }
        }
    }
    if let Some(pkgs) = manifest["packages"].as_array_mut() {
        for pkg in pkgs {
            let prefix = pkg["prefix"].as_str().unwrap_or("");
            if let Some(col) = col_by_prefix.get(prefix) {
                pkg["licenseFile"] = col["licenseFile"].clone();
                let lic = col["license"].as_str().unwrap_or("");
                pkg["packageLicense"] = Value::String(package_license(lic));
            }
        }
    }
    let policy_bytes =
        fs::read(project_root.join("collections/policy.json")).map_err(|e| e.to_string())?;
    manifest["policySha256"] = Value::String(sha256_hex(&policy_bytes));
    let mut manifest_out = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    manifest_out.push('\n');
    fs::write(&manifest_path, manifest_out).map_err(|e| e.to_string())?;

    let old_imports = "pub use nsh_icons_core::{Collection, CollectionMeta, Icon, Rgb};\n\n#[cfg(feature = \"nsh\")]\npub use nsh_icons_core::{icon, icon_with};";
    let new_imports = "pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};\n\n#[cfg(feature = \"nsh\")]\npub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};";
    let lib_lic_re =
        Regex::new(r#"license_file: "collections/licenses/([a-z0-9-]+)/LICENSE""#).unwrap();
    let old_nshm_re =
        Regex::new(r#"(?s)\n#\[cfg\(feature = "nsh"\)\]\nmod nshm \{.*?\n\}\n?$"#).unwrap();
    let notice_re = Regex::new(r"\(from collections/licenses/([a-z0-9-]+)/LICENSE,").unwrap();
    let lic_line_re = Regex::new(r#"(?m)^license = ".*"$"#).unwrap();
    let nsh_opt_re =
        Regex::new(r#"nsh-core = \{ version = "[^"]+", features = \["svg"\], optional = true \}"#)
            .unwrap();
    let nsh_dev_re = Regex::new(
        r#"nsh-core = \{ version = "[^"]+"(?:, git = "https://github\.com/longbridge/nsh", rev = "[^"]+")?, features = \["svg"\] \}"#,
    )
    .unwrap();

    let mut updated_crates = 0usize;
    for pkg in manifest["packages"].as_array().unwrap() {
        let embedded = pkg.get("existingPackage").and_then(Value::as_bool) == Some(true);
        let is_part = pkg.get("kind").and_then(Value::as_str) == Some("part");
        let prefix = pkg["prefix"].as_str().unwrap_or("");
        let pkg_name = pkg["package"].as_str().unwrap_or("");
        let col = &col_by_prefix[prefix];
        let dir = if embedded {
            project_root.join(pkg["directory"].as_str().unwrap())
        } else {
            project_root.join("crates").join(pkg_name)
        };

        let lib_path = dir.join("src/lib.rs");
        let mut lib_src = fs::read_to_string(&lib_path).map_err(|e| e.to_string())?;
        lib_src = lib_lic_re
            .replace(&lib_src, "license_file: \"collections/licenses/$1.txt\"")
            .into_owned();
        if !is_part {
            if lib_src.contains(old_imports) {
                lib_src = lib_src.replace(old_imports, new_imports);
            }
            if !embedded {
                lib_src = old_nshm_re.replace(&lib_src, "").into_owned();
                if !lib_src.contains("#[nsh_core::prelude::native_module(") {
                    lib_src = format!("{}\n{}", lib_src.trim_end(), nshm_module_source(pkg_name));
                }
            }
        }
        fs::write(&lib_path, lib_src).map_err(|e| e.to_string())?;

        let notice_path = dir.join("NOTICE");
        if notice_path.exists() {
            let before = fs::read_to_string(&notice_path).map_err(|e| e.to_string())?;
            let after = notice_re
                .replace(&before, "(from collections/licenses/$1.txt,")
                .into_owned();
            if after != before {
                fs::write(&notice_path, after).map_err(|e| e.to_string())?;
            }
        }

        if !embedded {
            let cargo_path = dir.join("Cargo.toml");
            let mut cargo = fs::read_to_string(&cargo_path).map_err(|e| e.to_string())?;
            let col_lic = col["license"].as_str().unwrap_or("");
            if !is_custom_license(col_lic) {
                let pl = serde_json::to_string(&package_license(col_lic)).unwrap();
                cargo = lic_line_re
                    .replace(&cargo, format!("license = {pl}"))
                    .into_owned();
            }
            cargo = cargo.replace(
                "keywords = [\"nsh\", \"icons\", \"svg\", \"native\"]",
                "keywords = [\"nsh\", \"nshm\", \"icons\", \"svg\", \"native\"]",
            );
            if !is_part {
                cargo = cargo.replace(
                    "nsh = [\"nsh-icons-core/nsh\"]",
                    "nsh = [\"dep:nsh-core\", \"nsh-icons-core/nsh\"]",
                );
                cargo = nsh_opt_re
                    .replace(
                        &cargo,
                        "nsh-core = { version = \"0.12.0\", features = [\"svg\"], optional = true }",
                    )
                    .into_owned();
                if !cargo.contains(
                    "nsh-core = { version = \"0.12.0\", features = [\"svg\"], optional = true }",
                ) {
                    cargo = cargo.replace(
                        "nsh-icons-core = { path = \"../nsh-icons-core\", version = \"0.3.0\", default-features = false }\n",
                        "nsh-icons-core = { path = \"../nsh-icons-core\", version = \"0.3.0\", default-features = false }\nnsh-core = { version = \"0.12.0\", features = [\"svg\"], optional = true }\n",
                    );
                }
                cargo = nsh_dev_re
                    .replace(
                        &cargo,
                        "nsh-core = { version = \"0.12.0\", features = [\"svg\"] }",
                    )
                    .into_owned();
            }
            fs::write(&cargo_path, cargo).map_err(|e| e.to_string())?;
        }

        if !embedded && !is_part {
            fs::write(dir.join("nsh.json"), nshm_manifest_source(pkg_name))
                .map_err(|e| e.to_string())?;
            fs::create_dir_all(dir.join("tsx")).map_err(|e| e.to_string())?;
            fs::write(
                dir.join("tsx/index.ts"),
                nshm_tsx_source(col, pkg["icons"].as_u64().unwrap_or(0)),
            )
            .map_err(|e| e.to_string())?;
        }
        updated_crates += 1;
    }

    let umbrella_cargo = project_root.join("crates/nsh-icons-catalog/Cargo.toml");
    let mut all_prefixes: Vec<String> = manifest["collections"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["prefix"].as_str().map(String::from))
        .collect();
    all_prefixes.sort_by(|a, b| compare_names(a, b));
    let mut nsh_forwards = vec!["\"nsh-icons-core/nsh\"".to_string()];
    for p in &all_prefixes {
        let name = format!("nsh-icons-{p}");
        nsh_forwards.push(serde_json::to_string(&format!("{name}?/nsh")).unwrap());
    }
    let mut umbrella_text = fs::read_to_string(&umbrella_cargo)
        .map_err(|e| e.to_string())?
        .replace(
            "keywords = [\"nsh\", \"icons\", \"svg\", \"native\"]",
            "keywords = [\"nsh\", \"nshm\", \"icons\", \"svg\", \"native\"]",
        );
    let nsh_line_re = Regex::new(r"(?m)^nsh = \[[^\]]*\]$").unwrap();
    umbrella_text = nsh_line_re
        .replace(
            &umbrella_text,
            format!("nsh = [{}]", nsh_forwards.join(", ")),
        )
        .into_owned();
    fs::write(&umbrella_cargo, umbrella_text).map_err(|e| e.to_string())?;

    println!(
        "Flattened {flattened_licenses} license directories and synced nshm + SPDX licenses across {updated_crates} collection packages."
    );
    Ok(())
}
