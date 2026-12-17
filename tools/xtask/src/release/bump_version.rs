use std::fs;
use std::path::Path;

use regex::Regex;
use serde_json::Value;

use crate::util::{repo_root, run_cmd_inherit};
use nsh_icons_collections_tool::generate::{
    GENERATOR_ARCHIVE_REL, build_generator_archive, replace_reproduce_generator_section,
};

pub fn compute_next_version(
    current: &str,
    bump: Option<&str>,
    explicit: Option<&str>,
) -> Result<String, String> {
    let semver_re = Regex::new(r"^(\d+)\.(\d+)\.(\d+)$").unwrap();
    if let Some(exp) = explicit {
        let clean = exp.strip_prefix('v').unwrap_or(exp);
        if !semver_re.is_match(clean) {
            return Err(format!("Invalid explicit semver version: {exp}"));
        }
        return Ok(clean.to_string());
    }
    let caps = semver_re
        .captures(current)
        .ok_or_else(|| format!("Current workspace version is not valid semver: {current}"))?;
    let mut major: u64 = caps[1].parse().unwrap();
    let mut minor: u64 = caps[2].parse().unwrap();
    let mut patch: u64 = caps[3].parse().unwrap();
    match bump.unwrap_or("patch") {
        "major" => {
            major += 1;
            minor = 0;
            patch = 0;
        }
        "minor" => {
            minor += 1;
            patch = 0;
        }
        "patch" => {
            patch += 1;
        }
        other => {
            return Err(format!(
                "Unsupported --bump mode: {other} (expected patch|minor|major)"
            ));
        }
    }
    Ok(format!("{major}.{minor}.{patch}"))
}

pub fn caret_core_requirement(version: &str) -> Result<String, String> {
    let semver_re = Regex::new(r"^(\d+)\.(\d+)\.(\d+)$").unwrap();
    let caps = semver_re
        .captures(version)
        .ok_or_else(|| format!("Invalid semver: {version}"))?;
    let major = &caps[1];
    let minor = &caps[2];
    if major == "0" {
        Ok(format!("^0.{minor}"))
    } else {
        Ok(format!("^{major}.{minor}"))
    }
}

pub fn read_current_version(root_cargo_path: &Path) -> Result<String, String> {
    let text = fs::read_to_string(root_cargo_path)
        .map_err(|e| format!("read {}: {e}", root_cargo_path.display()))?;
    let re = Regex::new(r#"(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)""#).unwrap();
    let caps = re.captures(&text).ok_or_else(|| {
        format!(
            "Could not find [workspace.package] version in {}",
            root_cargo_path.display()
        )
    })?;
    Ok(caps[1].to_string())
}

fn update_cargo_manifest(file_path: &Path, new_version: &str) -> Result<bool, String> {
    let before = fs::read_to_string(file_path)
        .map_err(|e| format!("read {}: {e}", file_path.display()))?;
    let pkg_ver_re = Regex::new(r#"(?ms)(^\[package\].*?^version\s*=\s*)"[^"]+""#).unwrap();
    let step1 = pkg_ver_re
        .replace(&before, format!("${{1}}\"{new_version}\""))
        .into_owned();
    let dep_ver_re = Regex::new(
        r#"(nsh-icons-[a-z0-9-]+\s*=\s*\{[^}]*path\s*=\s*"[^"]+"[^}]*version\s*=\s*)"[^"]+""#,
    )
    .unwrap();
    let after = dep_ver_re
        .replace_all(&step1, format!("${{1}}\"{new_version}\""))
        .into_owned();
    if after != before {
        fs::write(file_path, &after)
            .map_err(|e| format!("write {}: {e}", file_path.display()))?;
        return Ok(true);
    }
    Ok(false)
}

fn update_nsh_json_version(
    file_path: &Path,
    new_version: &str,
    core_req: &str,
) -> Result<bool, String> {
    if !file_path.exists() {
        return Ok(false);
    }
    let before = fs::read_to_string(file_path)
        .map_err(|e| format!("read {}: {e}", file_path.display()))?;
    let mut data: Value =
        serde_json::from_str(&before).map_err(|e| format!("parse {}: {e}", file_path.display()))?;
    let mut changed = false;
    if let Some(obj) = data.as_object_mut() {
        if obj
            .get("version")
            .and_then(Value::as_str)
            .is_some_and(|v| v != new_version)
        {
            obj.insert("version".to_string(), Value::String(new_version.to_string()));
            changed = true;
        }
        if let Some(deps) = obj.get_mut("dependencies").and_then(Value::as_object_mut)
            && deps
                .get("nsh-icons-core")
                .and_then(Value::as_str)
                .is_some_and(|v| v != core_req)
        {
            deps.insert(
                "nsh-icons-core".to_string(),
                Value::String(core_req.to_string()),
            );
            changed = true;
        }
    }
    if changed {
        let mut out = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
        out.push('\n');
        fs::write(file_path, out).map_err(|e| format!("write {}: {e}", file_path.display()))?;
    }
    Ok(changed)
}

fn update_sync_nshm_source(text: &str, old_version: &str, new_version: &str, core_req: &str) -> String {
    let re_core = Regex::new(r#""nsh-icons-core": "\^[^"]+""#).unwrap();
    let step1 = re_core
        .replace_all(text, format!("\"nsh-icons-core\": \"{core_req}\""))
        .into_owned();
    let step2 = step1.replace(
        &format!("version = \\\"{old_version}\\\", default-features = false"),
        &format!("version = \\\"{new_version}\\\", default-features = false"),
    );
    step2.replace(
        &format!("version = \"{old_version}\", default-features = false"),
        &format!("version = \"{new_version}\", default-features = false"),
    )
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut bump = "patch".to_string();
    let mut explicit: Option<String> = None;
    let mut skip_lock = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("Usage: cargo xtask release bump-version [--bump patch|minor|major | --version X.Y.Z] [--skip-lock]");
                return Ok(());
            }
            "--bump" => {
                i += 1;
                bump = args
                    .get(i)
                    .ok_or("--bump requires a value")?
                    .clone();
            }
            "--version" => {
                i += 1;
                explicit = Some(
                    args.get(i)
                        .ok_or("--version requires a value")?
                        .clone(),
                );
            }
            "--skip-lock" => skip_lock = true,
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    let root = repo_root();
    let root_cargo_path = root.join("Cargo.toml");
    let old_version = read_current_version(&root_cargo_path)?;
    let new_version = compute_next_version(&old_version, Some(&bump), explicit.as_deref())?;
    let core_req = caret_core_requirement(&new_version)?;

    println!(
        "Bumping workspace version: {old_version} -> {new_version} (nsh-icons-core req: {core_req})"
    );

    // 1. Root Cargo.toml
    let root_before = fs::read_to_string(&root_cargo_path)
        .map_err(|e| format!("read {}: {e}", root_cargo_path.display()))?;
    let ws_ver_re = Regex::new(r#"(?ms)(^\[workspace\.package\].*?^version\s*=\s*)"[^"]+""#).unwrap();
    let root_after = ws_ver_re
        .replace(&root_before, format!("${{1}}\"{new_version}\""))
        .into_owned();
    fs::write(&root_cargo_path, root_after)
        .map_err(|e| format!("write {}: {e}", root_cargo_path.display()))?;

    // 2. Collections generator sources (generate.rs + sync_nshm.rs)
    let rust_gen_path = root.join("tools/collections/src/generate.rs");
    if rust_gen_path.exists() {
        let mut text = fs::read_to_string(&rust_gen_path)
            .map_err(|e| format!("read {}: {e}", rust_gen_path.display()))?;
        let re_pkg = Regex::new(r#"(?m)^pub const PACKAGE_VERSION: &str = "[^"]+";$"#).unwrap();
        text = re_pkg
            .replace(
                &text,
                format!("pub const PACKAGE_VERSION: &str = \"{new_version}\";"),
            )
            .into_owned();
        let re_core = Regex::new(r#""nsh-icons-core": "\^[^"]+""#).unwrap();
        text = re_core
            .replace_all(&text, format!("\"nsh-icons-core\": \"{core_req}\""))
            .into_owned();
        fs::write(&rust_gen_path, &text)
            .map_err(|e| format!("write {}: {e}", rust_gen_path.display()))?;
    }
    let rust_sync_path = root.join("tools/collections/src/sync_nshm.rs");
    if rust_sync_path.exists() {
        let text = fs::read_to_string(&rust_sync_path)
            .map_err(|e| format!("read {}: {e}", rust_sync_path.display()))?;
        let updated = update_sync_nshm_source(&text, &old_version, &new_version, &core_req);
        fs::write(&rust_sync_path, &updated)
            .map_err(|e| format!("write {}: {e}", rust_sync_path.display()))?;
    }
    let generator_archive = build_generator_archive(&root)?;

    // 3. All crates under `crates/*`
    let crates_dir = root.join("crates");
    let mut updated_manifests = 0usize;
    let mut updated_gpl_bundles = 0usize;
    let download_ver_re = Regex::new(r"(/crates/\$\{name\}/)[^/]+(/download)").unwrap();

    for entry in fs::read_dir(&crates_dir).map_err(|e| format!("read crates/: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let cargo_path = dir.join("Cargo.toml");
        if cargo_path.exists() && update_cargo_manifest(&cargo_path, &new_version)? {
            updated_manifests += 1;
        }
        update_nsh_json_version(&dir.join("nsh.json"), &new_version, &core_req)?;

        let source_dir = dir.join("source");
        if source_dir.exists() {
            let archive_path = source_dir.join(GENERATOR_ARCHIVE_REL);
            fs::write(&archive_path, &generator_archive.bytes)
                .map_err(|e| format!("write {}: {e}", archive_path.display()))?;
            let reproduce_path = source_dir.join("REPRODUCE.txt");
            if reproduce_path.exists() {
                let reproduce = fs::read_to_string(&reproduce_path)
                    .map_err(|e| format!("read {}: {e}", reproduce_path.display()))?;
                let reproduce = replace_reproduce_generator_section(&reproduce, &generator_archive)?;
                let reproduce = download_ver_re
                    .replace_all(&reproduce, format!("${{1}}{new_version}${{2}}"))
                    .into_owned();
                fs::write(&reproduce_path, reproduce)
                    .map_err(|e| format!("write {}: {e}", reproduce_path.display()))?;
            }
            updated_gpl_bundles += 1;
        }
    }

    // 4. Website & example apps
    for rel in [
        "website/native/Cargo.toml",
        "examples/rust-app/native/Cargo.toml",
    ] {
        update_cargo_manifest(&root.join(rel), &new_version)?;
    }
    for rel in [
        "website/nsh.json",
        "examples/rust-app/nsh.json",
        "examples/tsx-app/nsh.json",
    ] {
        update_nsh_json_version(&root.join(rel), &new_version, &core_req)?;
    }

    println!(
        "Updated {updated_manifests} crate manifests and {updated_gpl_bundles} GPL source bundles."
    );

    if !skip_lock {
        println!("Refreshing Cargo.lock files...");
        run_cmd_inherit("cargo", &["update", "--workspace"], &root)?;
        run_cmd_inherit(
            "cargo",
            &[
                "update",
                "--manifest-path",
                "website/native/Cargo.toml",
                "--workspace",
            ],
            &root,
        )?;
        run_cmd_inherit(
            "cargo",
            &[
                "update",
                "--manifest-path",
                "examples/rust-app/native/Cargo.toml",
                "--workspace",
            ],
            &root,
        )?;
    }

    println!("Version bumped cleanly to {new_version}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_version_and_caret_req() {
        assert_eq!(compute_next_version("0.1.0", Some("patch"), None).unwrap(), "0.1.1");
        assert_eq!(compute_next_version("0.1.9", Some("minor"), None).unwrap(), "0.2.0");
        assert_eq!(compute_next_version("0.2.3", Some("major"), None).unwrap(), "1.0.0");
        assert_eq!(compute_next_version("0.1.0", None, Some("v0.3.0")).unwrap(), "0.3.0");
        assert_eq!(caret_core_requirement("0.1.4").unwrap(), "^0.1");
        assert_eq!(caret_core_requirement("1.2.0").unwrap(), "^1.2");
    }

    #[test]
    fn update_sync_nshm_source_handles_escaped_quotes() {
        let sample = r#"
        "nsh-icons-core": "^0.1",
        "nsh-icons-core = { path = \"../nsh-icons-core\", version = \"0.1.0\", default-features = false }\n"
        "#;
        let updated = update_sync_nshm_source(sample, "0.1.0", "0.2.0", "^0.2");
        assert!(updated.contains(r#""nsh-icons-core": "^0.2""#));
        assert!(updated.contains(r#"version = \"0.2.0\", default-features = false"#));
        assert!(!updated.contains("0.1.0"));
    }
}
