use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::{Compression, write::GzEncoder};
use regex::Regex;

use crate::util::repo_root;
use nsh_icons_collections_tool::deterministic_gzip::sha256_hex;

const SITE_TITLE: &str = "NSH Icons";
// Selective 2x supersampling (`scale(0.5)`) stays inside the 2x2 bilinear Nyquist band
// so Retina displays render without GPU `filter: blur(...)` offscreen passes while preserving
// crisp vector sampling on standard 1x displays. Promote Kubai Layered cells as a single
// compositor layer so dock transitions translate pre-rasterized SVG filters without nested
// thumbnail layers inflating Blink Layerize.
// Semantic view, demo window, and docked inspector scope
// `will-change` strictly to active transition windows. Typography rules enable macOS
// antialiased smoothing, optical kerning, CJK-Latin auto-spacing, balanced headings,
// and orphan-resistant prose wrapping.
const RULE: &str = concat!(
    r#"html,body{-webkit-font-smoothing:antialiased;-moz-osx-font-smoothing:grayscale;font-kerning:normal;text-autospace:normal;text-rendering:optimizeLegibility;}"#,
    "\n",
    r#"[role="heading"]{text-wrap:balance;}"#,
    "\n",
    r#":is([data-testid="semantic-subtitle"],[data-testid="empty-state"],[data-testid="license-reader"]){text-wrap:pretty;}"#,
    "\n",
    r#"[data-testid="grid-panel"]:has(>[data-testid="nsh-kubai-layered-grid"]) [data-testid="catalog-cell"]{will-change:transform;}"#,
    "\n",
    r#"[data-testid="semantic-view"]:has(>[data-testid="nsh-style-switching"]) [data-testid="nsh-aa-svg"],[data-testid="demo-studio-window"]:has(>[data-testid="demo-animating"]) [data-testid="nsh-aa-svg"]{will-change:opacity;}"#,
    "\n",
    r#":is([data-testid="demo-sidebar-shell"],[data-testid="demo-tab-indicator"],[data-testid="demo-quick-tools"],[data-testid="inspector-dock-shell"],[data-testid="inspector-dock"]){will-change:transform,opacity;}"#,
    "\n",
    r#"[data-testid="nsh-aa-svg"]>img[src]:not([src=""]){image-rendering:auto;}"#,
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

fn sidecar_path(path: &Path, ext: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(ext);
    PathBuf::from(os)
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_file(path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    }
    Ok(())
}

fn compress_brotli(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut writer = brotli::CompressorWriter::new(&mut out, 4096, 11, 22);
        writer
            .write_all(data)
            .map_err(|e| format!("brotli compress: {e}"))?;
    }
    Ok(out)
}

fn compress_gzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(data)
        .map_err(|e| format!("gzip compress: {e}"))?;
    encoder.finish().map_err(|e| format!("gzip finish: {e}"))
}

fn sync_sidecars(
    path: &Path,
    content: &[u8],
    ensure_br: bool,
    ensure_gz: bool,
) -> Result<(), String> {
    let br_path = sidecar_path(path, ".br");
    if ensure_br || br_path.exists() {
        let compressed = compress_brotli(content)?;
        fs::write(&br_path, compressed).map_err(|e| format!("write {}: {e}", br_path.display()))?;
    }
    let gz_path = sidecar_path(path, ".gz");
    if ensure_gz || gz_path.exists() {
        let compressed = compress_gzip(content)?;
        fs::write(&gz_path, compressed).map_err(|e| format!("write {}: {e}", gz_path.display()))?;
    }
    Ok(())
}

fn patch_css(target_dir: &Path) -> Result<(), String> {
    let css_re = Regex::new(r"(?i)^nsh-page(?:\.([0-9a-f]+))?\.css$").unwrap();
    let css_sidecar_re = Regex::new(r"(?i)^(nsh-page(?:\.[0-9a-f]+)?\.css)\.(br|gz)$").unwrap();
    let mut css_files: Vec<String> = fs::read_dir(target_dir)
        .map_err(|e| format!("read {}: {e}", target_dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| css_re.is_match(name))
        .collect();
    css_files.sort();

    if css_files.is_empty() {
        return Err(format!(
            "No nsh-page*.css found in {}",
            target_dir.display()
        ));
    }

    let index_path = target_dir.join("index.html");
    let mut live_css_files: Vec<String> = Vec::with_capacity(css_files.len());
    for file in css_files {
        let full_path = target_dir.join(&file);
        let had_br = sidecar_path(&full_path, ".br").exists();
        let had_gz = sidecar_path(&full_path, ".gz").exists();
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
            println!("Patched {file} with selective 2x AA rules");
        }

        let final_path = if new_file != file {
            let new_path = target_dir.join(&new_file);
            fs::rename(&full_path, &new_path).map_err(|e| {
                format!(
                    "rename {} -> {}: {e}",
                    full_path.display(),
                    new_path.display()
                )
            })?;
            remove_if_exists(&sidecar_path(&full_path, ".br"))?;
            remove_if_exists(&sidecar_path(&full_path, ".gz"))?;
            if index_path.exists() {
                let html = fs::read_to_string(&index_path)
                    .map_err(|e| format!("read {}: {e}", index_path.display()))?;
                if html.contains(&file) {
                    let updated = html.replace(&file, &new_file);
                    fs::write(&index_path, &updated)
                        .map_err(|e| format!("write {}: {e}", index_path.display()))?;
                    sync_sidecars(&index_path, updated.as_bytes(), false, false)?;
                }
            }
            println!("Re-hashed {file} -> {new_file}");
            new_path
        } else {
            full_path
        };

        // Keep precompressed `.br`/`.gz` sidecars synchronized with the patched CSS.
        let orphaned_sidecar_exists = fs::read_dir(target_dir)
            .map_err(|e| format!("read {}: {e}", target_dir.display()))?
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .any(|name| {
                css_sidecar_re
                    .captures(&name)
                    .is_some_and(|c| c.get(1).is_some_and(|b| b.as_str() != new_file))
            });
        sync_sidecars(
            &final_path,
            patched.as_bytes(),
            had_br || orphaned_sidecar_exists,
            had_gz || orphaned_sidecar_exists,
        )?;
        live_css_files.push(new_file);
    }

    // Remove any orphaned `nsh-page.*.css.{br,gz}` sidecars left over from renamed CSS files.
    for entry in fs::read_dir(target_dir)
        .map_err(|e| format!("read {}: {e}", target_dir.display()))?
        .filter_map(|e| e.ok())
    {
        if let Ok(name) = entry.file_name().into_string()
            && let Some(caps) = css_sidecar_re.captures(&name)
            && let Some(base) = caps.get(1)
            && !live_css_files.iter().any(|live| live == base.as_str())
        {
            remove_if_exists(&entry.path())?;
        }
    }

    // Always re-sync `index.html` precompressed sidecars if they exist so CDN/HTTP servers
    // serving `.br`/`.gz` never hand out stale HTML pointing at the pre-patch CSS hash.
    if index_path.exists() {
        let html =
            fs::read(&index_path).map_err(|e| format!("read {}: {e}", index_path.display()))?;
        sync_sidecars(&index_path, &html, false, false)?;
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
            updated = title_re
                .replace(&updated, expected_title.as_str())
                .into_owned();
        }
        if !updated.contains("href=\"./favicon.ico\"") {
            let Some(pos) = updated.rfind("</head>") else {
                return Err(format!("No </head> tag found in {}", index_path.display()));
            };
            let mut with_links = String::with_capacity(updated.len() + FAVICON_LINKS.len());
            with_links.push_str(&updated[..pos]);
            with_links.push_str(FAVICON_LINKS);
            with_links.push_str(&updated[pos..]);
            updated = with_links;
        }
        if updated != html {
            fs::write(&index_path, &updated)
                .map_err(|e| format!("write {}: {e}", index_path.display()))?;
            sync_sidecars(&index_path, updated.as_bytes(), false, false)?;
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
                fs::write(&manifest_path, &out)
                    .map_err(|e| format!("write {}: {e}", manifest_path.display()))?;
                sync_sidecars(&manifest_path, out.as_bytes(), false, false)?;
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
    use std::io::Read;

    fn decompress_brotli(data: &[u8]) -> String {
        let mut out = String::new();
        let mut reader = brotli::Decompressor::new(data, 4096);
        reader.read_to_string(&mut out).unwrap();
        out
    }

    fn decompress_gzip(data: &[u8]) -> String {
        let mut out = String::new();
        let mut decoder = flate2::read::GzDecoder::new(data);
        decoder.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn patch_css_and_install_favicons_are_idempotent() {
        let tmp =
            std::env::temp_dir().join(format!("nsh-patch-web-aa-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let raw_css = "body{margin:0}\n";
        let raw_html = "<!doctype html><html><head><title>nsh-icons</title><link rel=\"stylesheet\" href=\"nsh-page.abc123.css\"></head><body></body></html>";
        let raw_manifest = "{\"name\":\"nsh-icons\",\"short_name\":\"nsh-icons\",\"icons\":[]}\n";
        fs::write(tmp.join("nsh-page.abc123.css"), raw_css).unwrap();
        fs::write(
            tmp.join("nsh-page.abc123.css.br"),
            compress_brotli(raw_css.as_bytes()).unwrap(),
        )
        .unwrap();
        fs::write(
            tmp.join("nsh-page.abc123.css.gz"),
            compress_gzip(raw_css.as_bytes()).unwrap(),
        )
        .unwrap();
        fs::write(tmp.join("index.html"), raw_html).unwrap();
        fs::write(
            tmp.join("index.html.br"),
            compress_brotli(raw_html.as_bytes()).unwrap(),
        )
        .unwrap();
        fs::write(
            tmp.join("index.html.gz"),
            compress_gzip(raw_html.as_bytes()).unwrap(),
        )
        .unwrap();
        fs::write(tmp.join("manifest.webmanifest"), raw_manifest).unwrap();
        fs::write(
            tmp.join("manifest.webmanifest.br"),
            compress_brotli(raw_manifest.as_bytes()).unwrap(),
        )
        .unwrap();
        fs::write(
            tmp.join("manifest.webmanifest.gz"),
            compress_gzip(raw_manifest.as_bytes()).unwrap(),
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
        assert!(!tmp.join("nsh-page.abc123.css.br").exists());
        assert!(!tmp.join("nsh-page.abc123.css.gz").exists());
        let css = fs::read_to_string(tmp.join(&expected_name)).unwrap();
        assert_eq!(css.matches(RULE).count(), 1);
        assert!(css.contains("image-rendering:auto"));
        assert_eq!(
            decompress_brotli(&fs::read(tmp.join(format!("{expected_name}.br"))).unwrap()),
            css
        );
        assert_eq!(
            decompress_gzip(&fs::read(tmp.join(format!("{expected_name}.gz"))).unwrap()),
            css
        );
        let html = fs::read_to_string(tmp.join("index.html")).unwrap();
        assert!(html.contains(&format!("href=\"{expected_name}\"")));
        assert!(!html.contains("nsh-page.abc123.css"));
        assert!(html.contains("<title>NSH Icons</title>"));
        assert_eq!(html.matches("href=\"./favicon.ico\"").count(), 1);
        assert!(html.contains("href=\"./apple-touch-icon.png\""));
        assert_eq!(
            decompress_brotli(&fs::read(tmp.join("index.html.br")).unwrap()),
            html
        );
        assert_eq!(
            decompress_gzip(&fs::read(tmp.join("index.html.gz")).unwrap()),
            html
        );
        for name in FAVICON_FILES {
            assert!(tmp.join(name).is_file(), "missing {name}");
        }
        let manifest_raw = fs::read_to_string(tmp.join("manifest.webmanifest")).unwrap();
        assert_eq!(
            decompress_brotli(&fs::read(tmp.join("manifest.webmanifest.br")).unwrap()),
            manifest_raw
        );
        assert_eq!(
            decompress_gzip(&fs::read(tmp.join("manifest.webmanifest.gz")).unwrap()),
            manifest_raw
        );
        let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
        assert_eq!(manifest["name"], SITE_TITLE);
        assert_eq!(manifest["short_name"], SITE_TITLE);
        assert_eq!(manifest["icons"].as_array().unwrap().len(), 3);

        let _ = fs::remove_dir_all(&tmp);
    }
}
