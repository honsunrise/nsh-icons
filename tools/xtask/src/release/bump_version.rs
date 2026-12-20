use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::release::publish_crates::{WorkspaceCrate, crates_from_summary, load_workspace_crates};
use crate::util::{repo_root, run_cmd_inherit, write_file_creating_parents};
use nsh_icons_collections_tool::generate::{
    GENERATOR_ARCHIVE_REL, build_generator_archive, replace_reproduce_generator_section,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BumpedCrate {
    pub name: String,
    pub old_version: String,
    pub new_version: String,
}

fn semver_tuple(ver: &str) -> Option<(u64, u64, u64)> {
    let re = Regex::new(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$").unwrap();
    let caps = re.captures(ver)?;
    Some((
        caps[1].parse().ok()?,
        caps[2].parse().ok()?,
        caps[3].parse().ok()?,
    ))
}

fn semver_caret_compatible(req_ver: &str, actual_ver: &str) -> bool {
    if let Some(exact) = req_ver.strip_prefix('=') {
        return exact.trim() == actual_ver;
    }
    let (Some((rmaj, rmin, rpat)), Some((amaj, amin, apat))) =
        (semver_tuple(req_ver), semver_tuple(actual_ver))
    else {
        return req_ver == actual_ver;
    };
    if rmaj > 0 {
        amaj == rmaj && (amin, apat) >= (rmin, rpat)
    } else if rmin > 0 {
        amaj == 0 && amin == rmin && apat >= rpat
    } else {
        amaj == 0 && amin == 0 && apat == rpat
    }
}

fn validate_selective_bump_target(
    name: &str,
    old_ver: &str,
    new_ver: &str,
) -> Result<(), String> {
    let old_t = semver_tuple(old_ver)
        .ok_or_else(|| format!("Crate {name} has invalid current version: {old_ver}"))?;
    let new_t = semver_tuple(new_ver)
        .ok_or_else(|| format!("Invalid target version for {name}: {new_ver}"))?;
    if new_t < old_t {
        return Err(format!(
            "Explicit version {new_ver} would downgrade {name} from {old_ver}"
        ));
    }
    if new_t == old_t {
        return Err(format!(
            "Target version {new_ver} for {name} is not greater than current version {old_ver}"
        ));
    }
    if name == "nsh-icons-core" && !semver_caret_compatible(old_ver, new_ver) {
        return Err(format!(
            "SemVer-breaking nsh-icons-core bump ({old_ver} -> {new_ver}) requires a workspace-wide bump (omit --crates) so all dependent crates update their nsh-icons-core requirement"
        ));
    }
    Ok(())
}

fn format_dep_version_preserving_op(old_ver: &str, new_ver: &str) -> String {
    if old_ver.starts_with('=') {
        format!("={new_ver}")
    } else {
        new_ver.to_string()
    }
}

fn resolve_global_bump_version(
    root_version: &str,
    crate_versions: &[(&str, &str)],
    bump: Option<&str>,
    explicit: Option<&str>,
) -> Result<String, String> {
    let mut highest_ver = root_version;
    let mut highest_tuple = semver_tuple(root_version)
        .ok_or_else(|| format!("Current workspace version is not valid semver: {root_version}"))?;
    for &(name, ver) in crate_versions {
        let tup = semver_tuple(ver)
            .ok_or_else(|| format!("Crate {name} has invalid semver version: {ver}"))?;
        if tup > highest_tuple {
            highest_tuple = tup;
            highest_ver = ver;
        }
    }

    if let Some(exp) = explicit {
        let target = compute_next_version(highest_ver, None, Some(exp))?;
        let target_tuple = semver_tuple(&target)
            .ok_or_else(|| format!("Invalid explicit semver version: {exp}"))?;
        if target_tuple < highest_tuple {
            let ahead: Vec<String> = crate_versions
                .iter()
                .filter(|&&(_, v)| semver_tuple(v).is_some_and(|t| t > target_tuple))
                .map(|&(n, v)| format!("{n}@{v}"))
                .collect();
            return Err(format!(
                "Explicit global version {target} would downgrade crates already ahead ({})",
                if ahead.is_empty() {
                    format!("workspace@{highest_ver}")
                } else {
                    ahead.join(", ")
                }
            ));
        }
        return Ok(target);
    }

    compute_next_version(highest_ver, bump, None)
}

pub fn expand_per_crate_targets(
    crate_map: &HashMap<String, WorkspaceCrate>,
    requested: &[String],
) -> Result<Vec<String>, String> {
    let mut selected = BTreeSet::new();
    let explicit_core = requested.iter().any(|n| n == "nsh-icons-core");
    let mut stack: Vec<String> = Vec::new();
    for name in requested {
        if !crate_map.contains_key(name) {
            return Err(format!("Unknown workspace crate: {name}"));
        }
        if selected.insert(name.clone()) {
            stack.push(name.clone());
        }
    }
    while let Some(cur) = stack.pop() {
        for dep in &crate_map[&cur].deps {
            if dep == "nsh-icons-core" && !explicit_core {
                continue;
            }
            if selected.insert(dep.clone()) {
                stack.push(dep.clone());
            }
        }
        // Pull in any non-catalog workspace crate that depends on `cur` (when `cur` is not
        // `nsh-icons-core`): this keeps exact-pinned pairs (Kubai + Motion) and sharded
        // merged/part families (e.g. thesvg-color + part1..4) in lockstep.
        if cur != "nsh-icons-core" {
            for (rev_name, rev_crate) in crate_map {
                if rev_name == "nsh-icons-catalog" {
                    continue;
                }
                if (rev_crate.exact_deps.iter().any(|d| d == &cur)
                    || rev_crate.deps.iter().any(|d| d == &cur))
                    && selected.insert(rev_name.clone())
                {
                    stack.push(rev_name.clone());
                }
            }
        }
    }
    Ok(selected.into_iter().collect())
}

fn update_cargo_manifest_selective(
    file_path: &Path,
    new_pkg_version: Option<&str>,
    bumped_deps: &BTreeMap<String, String>,
) -> Result<bool, String> {
    let before = fs::read_to_string(file_path)
        .map_err(|e| format!("read {}: {e}", file_path.display()))?;
    let step1 = if let Some(ver) = new_pkg_version {
        let pkg_ver_re = Regex::new(r#"(?ms)(^\[package\].*?^version\s*=\s*)"[^"]+""#).unwrap();
        pkg_ver_re
            .replace(&before, format!("${{1}}\"{ver}\""))
            .into_owned()
    } else {
        before.clone()
    };
    let dep_re = Regex::new(
        r#"(?m)^((nsh-icons-[a-z0-9-]+)\s*=\s*\{[^}]*path\s*=\s*"[^"]+"[^}]*version\s*=\s*)"([^"]+)""#,
    )
    .unwrap();
    let after = dep_re
        .replace_all(&step1, |caps: &regex::Captures<'_>| {
            let prefix = &caps[1];
            let dep_name = &caps[2];
            let old_ver = &caps[3];
            if let Some(new_ver) = bumped_deps.get(dep_name) {
                let formatted = format_dep_version_preserving_op(old_ver, new_ver);
                format!("{prefix}\"{formatted}\"")
            } else {
                format!("{prefix}\"{old_ver}\"")
            }
        })
        .into_owned();
    if after != before {
        fs::write(file_path, &after)
            .map_err(|e| format!("write {}: {e}", file_path.display()))?;
        return Ok(true);
    }
    Ok(false)
}

fn update_catalog_for_incompatible_bumps(
    catalog_manifest: &Path,
    bumped_versions: &BTreeMap<String, String>,
) -> Result<bool, String> {
    let before = fs::read_to_string(catalog_manifest)
        .map_err(|e| format!("read {}: {e}", catalog_manifest.display()))?;
    let dep_re = Regex::new(
        r#"(?m)^((nsh-icons-[a-z0-9-]+)\s*=\s*\{[^}]*path\s*=\s*"[^"]+"[^}]*version\s*=\s*)"([^"]+)""#,
    )
    .unwrap();
    let after = dep_re
        .replace_all(&before, |caps: &regex::Captures<'_>| {
            let prefix = &caps[1];
            let dep_name = &caps[2];
            let req_ver = &caps[3];
            if let Some(new_ver) = bumped_versions.get(dep_name)
                && !semver_caret_compatible(req_ver, new_ver)
            {
                return format!("{prefix}\"{new_ver}\"");
            }
            format!("{prefix}\"{req_ver}\"")
        })
        .into_owned();
    if after != before {
        fs::write(catalog_manifest, &after)
            .map_err(|e| format!("write {}: {e}", catalog_manifest.display()))?;
        return Ok(true);
    }
    Ok(false)
}

fn refresh_lockfiles(root: &Path) -> Result<(), String> {
    println!("Refreshing Cargo.lock files...");
    run_cmd_inherit("cargo", &["update", "--workspace"], root)?;
    for manifest in [
        "tools/collections/Cargo.toml",
        "tools/xtask/Cargo.toml",
        "website/native/Cargo.toml",
        "examples/rust-app/native/Cargo.toml",
    ] {
        run_cmd_inherit(
            "cargo",
            &["update", "--manifest-path", manifest, "--workspace"],
            root,
        )?;
    }
    Ok(())
}

fn refresh_gpl_generator_archives(
    root: &Path,
    rewrite_download_version: Option<&str>,
) -> Result<usize, String> {
    let generator_archive = build_generator_archive(root)?;
    let crates_dir = root.join("crates");
    let download_ver_re = Regex::new(r"(/crates/\$\{name\}/)[^/]+(/download)").unwrap();
    let mut updated_gpl_bundles = 0usize;
    for entry in fs::read_dir(&crates_dir).map_err(|e| format!("read crates/: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let source_dir = entry.path().join("source");
        if !source_dir.exists() {
            continue;
        }
        let archive_path = source_dir.join(GENERATOR_ARCHIVE_REL);
        fs::write(&archive_path, &generator_archive.bytes)
            .map_err(|e| format!("write {}: {e}", archive_path.display()))?;
        let reproduce_path = source_dir.join("REPRODUCE.txt");
        if reproduce_path.exists() {
            let reproduce = fs::read_to_string(&reproduce_path)
                .map_err(|e| format!("read {}: {e}", reproduce_path.display()))?;
            let mut reproduce = replace_reproduce_generator_section(&reproduce, &generator_archive)?;
            if let Some(new_ver) = rewrite_download_version {
                reproduce = download_ver_re
                    .replace_all(&reproduce, format!("${{1}}{new_ver}${{2}}"))
                    .into_owned();
            }
            fs::write(&reproduce_path, reproduce)
                .map_err(|e| format!("write {}: {e}", reproduce_path.display()))?;
        }
        updated_gpl_bundles += 1;
    }
    Ok(updated_gpl_bundles)
}

pub fn compute_next_version(
    current: &str,
    bump: Option<&str>,
    explicit: Option<&str>,
) -> Result<String, String> {
    let semver_re = Regex::new(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$").unwrap();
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
        r#"(nsh-icons-[a-z0-9-]+\s*=\s*\{[^}]*path\s*=\s*"[^"]+"[^}]*version\s*=\s*)"([^"]+)""#,
    )
    .unwrap();
    let after = dep_ver_re
        .replace_all(&step1, |caps: &regex::Captures<'_>| {
            let prefix = &caps[1];
            let old_ver = &caps[2];
            let formatted = format_dep_version_preserving_op(old_ver, new_version);
            format!("{prefix}\"{formatted}\"")
        })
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
    let mut explicit_crates: Vec<String> = Vec::new();
    let mut has_crates_flag = false;
    let mut from_summary: Option<PathBuf> = None;
    let mut report_file: Option<PathBuf> = None;
    let mut skip_lock = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!(
                    "Usage: cargo xtask release bump-version [options]\n\
  --bump patch|minor|major   SemVer bump level (default: patch)\n\
  --version X.Y.Z            Explicit target version\n\
  --crates NAME,...          Bump only the named crates (and their private family deps)\n\
  --from-summary PATH        Bump only crates updated in an update-icons JSON report\n\
  --report-file PATH         Write JSON report of bumped crates\n\
  --skip-lock                Skip refreshing Cargo.lock files"
                );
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
            "--crates" => {
                has_crates_flag = true;
                i += 1;
                let val = args.get(i).ok_or("--crates requires a value")?;
                for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    explicit_crates.push(part.to_string());
                }
            }
            "--from-summary" => {
                i += 1;
                from_summary = Some(PathBuf::from(
                    args.get(i).ok_or("--from-summary requires a value")?,
                ));
            }
            "--report-file" => {
                i += 1;
                report_file = Some(PathBuf::from(
                    args.get(i).ok_or("--report-file requires a value")?,
                ));
            }
            "--skip-lock" => skip_lock = true,
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    let root = repo_root();
    if has_crates_flag && explicit_crates.is_empty() && from_summary.is_none() {
        return Err("--crates was passed with no crate names; omit --crates for a workspace-wide bump".to_string());
    }
    if has_crates_flag || from_summary.is_some() {
        let crate_map = load_workspace_crates(&root)?;
        let mut requested = explicit_crates;
        if let Some(path) = &from_summary {
            let raw = fs::read_to_string(path)
                .map_err(|e| format!("read {}: {e}", path.display()))?;
            let summary: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            requested.extend(crates_from_summary(&crate_map, &summary));
        }
        if requested.is_empty() {
            println!("No target crates to bump.");
            if let Some(rf) = &report_file {
                let mut out = serde_json::to_string_pretty(&json!({ "bumped": [] })).unwrap();
                out.push('\n');
                write_file_creating_parents(rf, out.as_bytes())?;
            }
            return Ok(());
        }
        let targets = expand_per_crate_targets(&crate_map, &requested)?;
        let mut bumped_versions: BTreeMap<String, String> = BTreeMap::new();
        let mut bumped_list: Vec<BumpedCrate> = Vec::new();
        for name in &targets {
            let old_ver = crate_map[name].version.clone();
            let new_ver = compute_next_version(&old_ver, Some(&bump), explicit.as_deref())?;
            validate_selective_bump_target(name, &old_ver, &new_ver)?;
            bumped_versions.insert(name.clone(), new_ver.clone());
            bumped_list.push(BumpedCrate {
                name: name.clone(),
                old_version: old_ver,
                new_version: new_ver,
            });
        }

        let download_ver_re = Regex::new(r"(/crates/\$\{name\}/)[^/]+(/download)").unwrap();
        for item in &bumped_list {
            let dir = &crate_map[&item.name].dir;
            update_cargo_manifest_selective(
                &dir.join("Cargo.toml"),
                Some(&item.new_version),
                &bumped_versions,
            )?;
            let reproduce_path = dir.join("source/REPRODUCE.txt");
            if reproduce_path.exists() {
                let reproduce = fs::read_to_string(&reproduce_path)
                    .map_err(|e| format!("read {}: {e}", reproduce_path.display()))?;
                let updated = download_ver_re
                    .replace_all(&reproduce, format!("${{1}}{}${{2}}", item.new_version))
                    .into_owned();
                if updated != reproduce {
                    fs::write(&reproduce_path, updated)
                        .map_err(|e| format!("write {}: {e}", reproduce_path.display()))?;
                }
            }
            println!(
                "Bumped {}: {} -> {}",
                item.name, item.old_version, item.new_version
            );
        }

        // If any bumped crate broke SemVer compatibility with nsh-icons-catalog's pinned
        // requirement (e.g. minor/major bump on 0.x), update catalog too.
        if !bumped_versions.contains_key("nsh-icons-catalog")
            && let Some(catalog) = crate_map.get("nsh-icons-catalog")
            && update_catalog_for_incompatible_bumps(
                &catalog.dir.join("Cargo.toml"),
                &bumped_versions,
            )?
        {
            let next_cat =
                compute_next_version(&catalog.version, Some(&bump), explicit.as_deref())?;
            update_cargo_manifest_selective(
                &catalog.dir.join("Cargo.toml"),
                Some(&next_cat),
                &BTreeMap::new(),
            )?;
            println!(
                "Bumped nsh-icons-catalog (SemVer dep update): {} -> {}",
                catalog.version, next_cat
            );
            bumped_list.push(BumpedCrate {
                name: "nsh-icons-catalog".to_string(),
                old_version: catalog.version.clone(),
                new_version: next_cat,
            });
        }

        // Update nsh.json only for crates actually bumped in this per-crate run.
        let effective_core_ver = bumped_versions
            .get("nsh-icons-core")
            .cloned()
            .or_else(|| crate_map.get("nsh-icons-core").map(|c| c.version.clone()))
            .unwrap_or_else(|| "0.1.0".to_string());
        let core_req = caret_core_requirement(&effective_core_ver)?;
        for item in &bumped_list {
            if let Some(krate) = crate_map.get(&item.name) {
                update_nsh_json_version(&krate.dir.join("nsh.json"), &item.new_version, &core_req)?;
            }
        }

        if let Some(rf) = &report_file {
            let mut out =
                serde_json::to_string_pretty(&json!({ "bumped": bumped_list })).unwrap();
            out.push('\n');
            write_file_creating_parents(rf, out.as_bytes())?;
        }

        if !skip_lock {
            refresh_lockfiles(&root)?;
        }
        return Ok(());
    }

    let root_cargo_path = root.join("Cargo.toml");
    let old_version = read_current_version(&root_cargo_path)?;
    let crate_map = load_workspace_crates(&root)?;
    let crate_versions: Vec<(&str, &str)> = crate_map
        .values()
        .map(|c| (c.name.as_str(), c.version.as_str()))
        .collect();
    let new_version = resolve_global_bump_version(
        &old_version,
        &crate_versions,
        Some(&bump),
        explicit.as_deref(),
    )?;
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
    // 3. All crates under `crates/*`
    let crates_dir = root.join("crates");
    let mut updated_manifests = 0usize;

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

    if !skip_lock {
        refresh_lockfiles(&root)?;
    }

    // 5. Rebuild GPL generator archives AFTER manifests and tools/collections/Cargo.lock are updated.
    let updated_gpl_bundles = refresh_gpl_generator_archives(&root, Some(&new_version))?;

    println!(
        "Updated {updated_manifests} crate manifests and {updated_gpl_bundles} GPL source bundles."
    );

    if let Some(rf) = &report_file {
        let mut out = serde_json::to_string_pretty(&json!({
            "workspaceVersion": new_version,
            "bumped": []
        }))
        .unwrap();
        out.push('\n');
        write_file_creating_parents(rf, out.as_bytes())?;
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
        assert!(compute_next_version("0.1.0", None, Some("0.1.02")).is_err());
        assert!(semver_tuple("0.1.02").is_none());
        assert_eq!(caret_core_requirement("0.1.4").unwrap(), "^0.1");
        assert_eq!(caret_core_requirement("1.2.0").unwrap(), "^1.2");
    }

    #[test]
    fn expand_per_crate_targets_includes_family_deps_without_core() {
        let root = repo_root();
        let crate_map = load_workspace_crates(&root).unwrap();

        let kubai =
            expand_per_crate_targets(&crate_map, &["nsh-icons-kubai".to_string()]).unwrap();
        assert_eq!(kubai, vec!["nsh-icons-kubai", "nsh-icons-kubai-motion"]);

        // Reverse exact-pin expansion: bumping motion alone must include kubai.
        let kubai_from_motion =
            expand_per_crate_targets(&crate_map, &["nsh-icons-kubai-motion".to_string()]).unwrap();
        assert_eq!(
            kubai_from_motion,
            vec!["nsh-icons-kubai", "nsh-icons-kubai-motion"]
        );

        assert!(validate_selective_bump_target("nsh-icons-simple-icons", "0.1.1", "0.1.0").is_err());
        assert!(validate_selective_bump_target("nsh-icons-simple-icons", "0.1.1", "0.1.1").is_err());
        assert!(validate_selective_bump_target("nsh-icons-simple-icons", "0.1.1", "0.1.2").is_ok());
        assert!(validate_selective_bump_target("nsh-icons-core", "0.1.1", "0.2.0").is_err());

        let lucide =
            expand_per_crate_targets(&crate_map, &["nsh-icons-lucide".to_string()]).unwrap();
        assert_eq!(lucide, vec!["nsh-icons-lucide"]);

        let sharded =
            expand_per_crate_targets(&crate_map, &["nsh-icons-thesvg-color".to_string()]).unwrap();
        assert!(sharded.contains(&"nsh-icons-thesvg-color".to_string()));
        assert!(sharded.contains(&"nsh-icons-thesvg-color-part1".to_string()));
        assert!(!sharded.contains(&"nsh-icons-core".to_string()));

        // Selecting any part shard must expand to its merged parent and all sibling parts.
        let from_part =
            expand_per_crate_targets(&crate_map, &["nsh-icons-thesvg-color-part1".to_string()])
                .unwrap();
        assert_eq!(from_part, sharded);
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

    #[test]
    fn exact_pin_prefix_preserved_and_global_bump_monotonic() {
        assert_eq!(format_dep_version_preserving_op("=0.1.1", "0.1.2"), "=0.1.2");
        assert_eq!(format_dep_version_preserving_op("0.1.1", "0.1.2"), "0.1.2");
        assert!(semver_caret_compatible("=0.1.1", "0.1.1"));
        assert!(!semver_caret_compatible("=0.1.1", "0.1.2"));

        let crates = vec![("nsh-icons-core", "0.1.0"), ("nsh-icons-kubai", "0.1.1")];
        assert_eq!(
            resolve_global_bump_version("0.1.0", &crates, Some("patch"), None).unwrap(),
            "0.1.2"
        );
        assert!(resolve_global_bump_version("0.1.0", &crates, None, Some("0.1.0")).is_err());
        assert_eq!(
            resolve_global_bump_version("0.1.0", &crates, None, Some("0.1.1")).unwrap(),
            "0.1.1"
        );
    }
}
