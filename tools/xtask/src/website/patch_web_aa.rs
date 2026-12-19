use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::util::repo_root;
use nsh_icons_collections_tool::deterministic_gzip::sha256_hex;

const SITE_TITLE: &str = "NSH Icons";
// Pure-vector 4x GPU supersampling with a DPR-matched 1-device-px Nyquist prefilter
// on the child `<img>` before `transform: scale(0.25)` downsampling. Prevents Chrome
// Skia Graphite 4x MSAA quantization AND unprefiltered `scale(0.25)` decimation aliasing
// while preserving full sharpness on analytic-AA engines (Safari/Firefox).
const RULE: &str = concat!(
    r#"[data-testid="nsh-aa-svg"]{will-change:transform;}"#,
    "\n",
    r#"[data-testid="nsh-aa-svg"]>img{filter:blur(1px);}"#,
    "\n",
    r#"@media (-webkit-min-device-pixel-ratio:1.5),(min-resolution:1.5dppx){[data-testid="nsh-aa-svg"]>img{filter:blur(0.5px);}}"#,
    "\n",
    r#"@media (-webkit-min-device-pixel-ratio:2.5),(min-resolution:2.5dppx){[data-testid="nsh-aa-svg"]>img{filter:blur(0.33px);}}"#,
);
const FAVICON_FILES: &[&str] = &[
    "favicon.ico",
    "favicon-16.png",
    "favicon-32.png",
    "favicon.png",
    "apple-touch-icon.png",
];
const FAVICON_LINKS: &str = concat!(
    "  <link rel=\"icon\" type=\"image/x-icon\" href=\"./favicon.ico\">\n",
    "  <link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"./favicon-32.png\">\n",
    "  <link rel=\"icon\" type=\"image/png\" sizes=\"16x16\" href=\"./favicon-16.png\">\n",
    "  <link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"./apple-touch-icon.png\">\n",
);

fn patch_css(target_dir: &Path) -> Result<(), String> {
    let css_re = Regex::new(r"(?i)^nsh-page(?:\.([0-9a-f]+))?\.css$").unwrap();
    let mut css_files: Vec<String> = fs::read_dir(target_dir)
        .map_err(|e| format!("read {}: {e}", target_dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| css_re.is_match(name))
        .collect();
    css_files.sort();

    if css_files.is_empty() {
        return Err(format!("No nsh-page*.css found in {}", target_dir.display()));
    }

    let index_path = target_dir.join("index.html");
    for file in css_files {
        let full_path = target_dir.join(&file);
        let current = fs::read_to_string(&full_path)
            .map_err(|e| format!("read {}: {e}", full_path.display()))?;
        let patched = if current.contains(RULE) {
            current.clone()
        } else {
            let sep = if current.ends_with('\n') { "" } else { "\n" };
            format!("{current}{sep}{RULE}\n")
        };

        // Re-hash fingerprinted `nsh-page.<hash>.css` filenames when content changes
        // so browsers and CDNs never serve stale un-prefiltered CSS under the old hash.
        let new_file = if let Some(caps) = css_re.captures(&file)
            && let Some(old_hash) = caps.get(1)
        {
            let hash_len = old_hash.as_str().len().min(64);
            let digest = sha256_hex(patched.as_bytes());
            format!("nsh-page.{}.css", &digest[..hash_len])
        } else {
            file.clone()
        };

        if patched != current {
            fs::write(&full_path, &patched)
                .map_err(|e| format!("write {}: {e}", full_path.display()))?;
            println!("Patched {file} with pure-vector 4x Nyquist AA rules");
        }

        if new_file != file {
            let new_path = target_dir.join(&new_file);
            fs::rename(&full_path, &new_path).map_err(|e| {
                format!("rename {} -> {}: {e}", full_path.display(), new_path.display())
            })?;
            if index_path.exists() {
                let html = fs::read_to_string(&index_path)
                    .map_err(|e| format!("read {}: {e}", index_path.display()))?;
                if html.contains(&file) {
                    let updated = html.replace(&file, &new_file);
                    fs::write(&index_path, updated)
                        .map_err(|e| format!("write {}: {e}", index_path.display()))?;
                }
            }
            println!("Re-hashed {file} -> {new_file}");
        }
    }
    Ok(())
}

fn install_favicons(brand_dir: &Path, target_dir: &Path) -> Result<(), String> {
    for name in FAVICON_FILES {
        let src = brand_dir.join(name);
        if !src.exists() {
            return Err(format!("Missing brand asset: {}", src.display()));
        }
        let dst = target_dir.join(name);
        fs::copy(&src, &dst)
            .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dst.display()))?;
    }

    let index_path = target_dir.join("index.html");
    if index_path.exists() {
        let html = fs::read_to_string(&index_path)
            .map_err(|e| format!("read {}: {e}", index_path.display()))?;
        let mut updated = html.clone();
        let title_re = Regex::new(r"(?is)<title>.*?</title>").unwrap();
        let expected_title = format!("<title>{SITE_TITLE}</title>");
        if title_re.is_match(&updated) {
            updated = title_re.replace(&updated, expected_title.as_str()).into_owned();
        }
        if !updated.contains("href=\"./favicon.ico\"") {
            let Some(pos) = updated.rfind("</head>") else {
                return Err(format!(
                    "No </head> tag found in {}",
                    index_path.display()
                ));
            };
            let mut with_links = String::with_capacity(updated.len() + FAVICON_LINKS.len());
            with_links.push_str(&updated[..pos]);
            with_links.push_str(FAVICON_LINKS);
            with_links.push_str(&updated[pos..]);
            updated = with_links;
        }
        if updated != html {
            fs::write(&index_path, updated)
                .map_err(|e| format!("write {}: {e}", index_path.display()))?;
            println!("Patched index.html title and favicon links");
        }
    }

    let manifest_path = target_dir.join("manifest.webmanifest");
    if manifest_path.exists() {
        let raw = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("read {}: {e}", manifest_path.display()))?;
        if let Ok(mut manifest) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(obj) = manifest.as_object_mut()
        {
            let mut changed = false;
            if obj.get("name").and_then(|v| v.as_str()) != Some(SITE_TITLE) {
                obj.insert("name".to_string(), serde_json::json!(SITE_TITLE));
                changed = true;
            }
            if obj.get("short_name").and_then(|v| v.as_str()) != Some(SITE_TITLE) {
                obj.insert("short_name".to_string(), serde_json::json!(SITE_TITLE));
                changed = true;
            }
            if obj
                .get("icons")
                .and_then(|v| v.as_array())
                .is_none_or(|arr| arr.is_empty())
            {
                obj.insert(
                    "icons".to_string(),
                    serde_json::json!([
                        { "src": "./favicon-32.png", "sizes": "32x32", "type": "image/png" },
                        { "src": "./favicon.png", "sizes": "64x64", "type": "image/png" },
                        { "src": "./apple-touch-icon.png", "sizes": "180x180", "type": "image/png" }
                    ]),
                );
                changed = true;
            }
            if changed {
                let mut out = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
                out.push('\n');
                fs::write(&manifest_path, out)
                    .map_err(|e| format!("write {}: {e}", manifest_path.display()))?;
                println!("Updated manifest.webmanifest title and brand icons");
            }
        }
    }

    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let target_dir = match args.first() {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from("dist/nsh-icons"),
    };
    if !target_dir.exists() {
        return Err(format!(
            "Web package directory not found: {}",
            target_dir.display()
        ));
    }

    patch_css(&target_dir)?;
    let brand_dir = repo_root().join("website/native/assets/brand");
    install_favicons(&brand_dir, &target_dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_css_and_install_favicons_are_idempotent() {
        let tmp = std::env::temp_dir().join(format!(
            "nsh-patch-web-aa-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("nsh-page.abc123.css"), "body{margin:0}\n").unwrap();
        fs::write(
            tmp.join("index.html"),
            "<!doctype html><html><head><title>nsh-icons</title><link rel=\"stylesheet\" href=\"nsh-page.abc123.css\"></head><body></body></html>",
        )
        .unwrap();
        fs::write(
            tmp.join("manifest.webmanifest"),
            "{\"name\":\"nsh-icons\",\"short_name\":\"nsh-icons\",\"icons\":[]}\n",
        )
        .unwrap();

        let brand_dir = repo_root().join("website/native/assets/brand");
        patch_css(&tmp).unwrap();
        install_favicons(&brand_dir, &tmp).unwrap();
        // Second invocation must be idempotent
        patch_css(&tmp).unwrap();
        install_favicons(&brand_dir, &tmp).unwrap();

        let expected_css = format!("body{{margin:0}}\n{RULE}\n");
        let expected_hash = &sha256_hex(expected_css.as_bytes())[..6];
        let expected_name = format!("nsh-page.{expected_hash}.css");
        assert!(!tmp.join("nsh-page.abc123.css").exists());
        let css = fs::read_to_string(tmp.join(&expected_name)).unwrap();
        assert_eq!(css.matches(RULE).count(), 1);
        assert!(css.contains("filter:blur(0.5px)"));
        let html = fs::read_to_string(tmp.join("index.html")).unwrap();
        assert!(html.contains(&format!("href=\"{expected_name}\"")));
        assert!(!html.contains("nsh-page.abc123.css"));
        assert!(html.contains("<title>NSH Icons</title>"));
        assert_eq!(html.matches("href=\"./favicon.ico\"").count(), 1);
        assert!(html.contains("href=\"./apple-touch-icon.png\""));
        for name in FAVICON_FILES {
            assert!(tmp.join(name).is_file(), "missing {name}");
        }
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(tmp.join("manifest.webmanifest")).unwrap())
                .unwrap();
        assert_eq!(manifest["name"], SITE_TITLE);
        assert_eq!(manifest["short_name"], SITE_TITLE);
        assert_eq!(manifest["icons"].as_array().unwrap().len(), 3);

        let _ = fs::remove_dir_all(&tmp);
    }
}
