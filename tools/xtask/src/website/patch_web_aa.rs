use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::util::repo_root;

const SITE_TITLE: &str = "NSH Icons";
const RULE: &str = r#"[data-testid="nsh-aa-svg"]{will-change:transform;}"#;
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
    let css_re = Regex::new(r"(?i)^nsh-page(?:\.[0-9a-f]+)?\.css$").unwrap();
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

    for file in css_files {
        let full_path = target_dir.join(&file);
        let current = fs::read_to_string(&full_path)
            .map_err(|e| format!("read {}: {e}", full_path.display()))?;
        if current.contains(RULE) {
            continue;
        }
        let sep = if current.ends_with('\n') { "" } else { "\n" };
        let patched = format!("{current}{sep}{RULE}\n");
        fs::write(&full_path, patched)
            .map_err(|e| format!("write {}: {e}", full_path.display()))?;
        println!("Patched {file} with pure-vector GPU AA compositing rule");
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
            "<!doctype html><html><head><title>nsh-icons</title></head><body></body></html>",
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

        let css = fs::read_to_string(tmp.join("nsh-page.abc123.css")).unwrap();
        assert_eq!(css.matches(RULE).count(), 1);
        let html = fs::read_to_string(tmp.join("index.html")).unwrap();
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
