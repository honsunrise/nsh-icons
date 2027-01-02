use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::util::{repo_root, run_cmd_capture, write_file_creating_parents};

const KUBAI_REPO: &str = "https://github.com/kubai087/kubai-icons";

/// Collections intentionally pinned to legacy major versions within a shared
/// upstream repository whose default branch has moved to a newer major release.
const FROZEN_LEGACY_PREFIXES: &[&str] = &[
    "ci",
    "fa",
    "fa-brands",
    "fa-regular",
    "fa-solid",
    "fa6-brands",
    "fa6-regular",
    "fa6-solid",
    "noto-v1",
];

fn is_frozen_collection(prefix: &str, entry: &Value) -> bool {
    entry["source"]["frozen"].as_bool() == Some(true) || FROZEN_LEGACY_PREFIXES.contains(&prefix)
}

fn parse_clean_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let re = Regex::new(r"^\d+\.\d+(?:\.\d+)?(?:-[0-9A-Za-z.-]+)?$").unwrap();
    if re.is_match(trimmed) && trimmed != "0.0.0" {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn parse_version_from_ls_remote_tags(stdout: &str, target_sha: &str) -> Option<String> {
    let mut best: Option<(Vec<u64>, String)> = None;
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let (Some(sha), Some(refname)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !sha.eq_ignore_ascii_case(target_sha) {
            continue;
        }
        let Some(tag) = refname.strip_prefix("refs/tags/") else {
            continue;
        };
        let tag = tag.strip_suffix("^{}").unwrap_or(tag);
        let Some(ver) = parse_clean_version(tag) else {
            continue;
        };
        let key: Vec<u64> = ver
            .split(['.', '-'])
            .take(3)
            .filter_map(|s| s.parse::<u64>().ok())
            .collect();
        if best.as_ref().is_none_or(|(bk, _)| key > *bk) {
            best = Some((key, ver));
        }
    }
    best.map(|(_, v)| v)
}

fn github_owner_repo(repository: &str) -> Option<(&str, &str)> {
    let rest = repository
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .strip_prefix("https://github.com/")?;
    let mut segs = rest.split('/');
    let owner = segs.next().filter(|s| !s.is_empty())?;
    let name = segs.next().filter(|s| !s.is_empty())?;
    if segs.next().is_some() {
        return None;
    }
    Some((owner, name))
}

fn resolve_upstream_version(
    repository: &str,
    revision: &str,
    cwd: &Path,
    tags_cache: &mut HashMap<String, String>,
) -> Option<String> {
    let tags_out = tags_cache.entry(repository.to_string()).or_insert_with(|| {
        run_cmd_capture("git", &["ls-remote", "--tags", repository], cwd).unwrap_or_default()
    });
    if let Some(ver) = parse_version_from_ls_remote_tags(tags_out, revision) {
        return Some(ver);
    }
    let (owner, repo) = github_owner_repo(repository)?;
    for rel_path in ["package.json", "packages/core/package.json"] {
        let url = format!("https://raw.githubusercontent.com/{owner}/{repo}/{revision}/{rel_path}");
        let Ok(mut resp) = ureq::get(&url).call() else {
            continue;
        };
        let Ok(body) = resp.body_mut().read_to_string() else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        if let Some(raw_ver) = json.get("version").and_then(Value::as_str)
            && let Some(ver) = parse_clean_version(raw_ver)
        {
            return Some(ver);
        }
    }
    None
}

fn parse_npm_archive_url(url: &str) -> Option<(String, String)> {
    let re = Regex::new(
        r"^https://registry\.npmjs\.org/(@[^/]+/[^/]+|[^/]+)/-/[^/]+-(\d+\.\d+\.\d+(?:-[^/]+)?)\.tgz$",
    )
    .unwrap();
    let caps = re.captures(url)?;
    Some((caps[1].to_string(), caps[2].to_string()))
}

fn parse_semver_key(raw: &str) -> Option<(u64, u64, u64, bool, Vec<(bool, u64, String)>)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let pre_parts = pre
        .map(|p| {
            p.split('.')
                .map(|seg| match seg.parse::<u64>() {
                    Ok(n) => (false, n, String::new()),
                    Err(_) => (true, 0, seg.to_string()),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some((major, minor, patch, pre.is_none(), pre_parts))
}

fn semver_is_newer(candidate: &str, current: &str) -> bool {
    match (parse_semver_key(candidate), parse_semver_key(current)) {
        (Some(cand), Some(cur)) => cand > cur,
        _ => false,
    }
}

fn resolve_npm_latest(
    pkg: &str,
    current_version: &str,
) -> Result<Option<(String, String)>, String> {
    let encoded = pkg.replace('/', "%2f");
    let url = format!("https://registry.npmjs.org/{encoded}");
    let agent = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(120)))
            .build(),
    );
    let mut last_err = String::new();
    let mut body = None;
    for attempt in 0..3u64 {
        let fetched: Result<String, String> = (|| {
            let resp = agent.get(&url).call().map_err(|e| e.to_string())?;
            let mut text = String::new();
            resp.into_body()
                .into_reader()
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            Ok(text)
        })();
        match fetched {
            Ok(b) => {
                body = Some(b);
                break;
            }
            Err(e) => {
                last_err = format!("GET {url}: {e}");
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(300 * (attempt + 1)));
                }
            }
        }
    }
    let body = body.ok_or(last_err)?;
    let json: Value = serde_json::from_str(&body).map_err(|e| format!("parse {url}: {e}"))?;
    let dist_tags = json
        .get("dist-tags")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{pkg}: npm response missing dist-tags"))?;

    let mut tags_to_check: Vec<&str> = vec!["latest"];
    if let Some((_, pre)) = current_version.split_once('-')
        && let Some(channel) = pre.split('.').next()
        && !channel.is_empty()
        && channel != "latest"
    {
        tags_to_check.push(channel);
    }

    let mut best_ver: Option<String> = None;
    for tag in tags_to_check {
        let Some(ver) = dist_tags.get(tag).and_then(Value::as_str) else {
            continue;
        };
        if !semver_is_newer(ver, current_version) {
            continue;
        }
        if best_ver
            .as_deref()
            .is_none_or(|prev| semver_is_newer(ver, prev))
        {
            best_ver = Some(ver.to_string());
        }
    }

    let Some(new_ver) = best_ver else {
        return Ok(None);
    };
    let tarball = json
        .get("versions")
        .and_then(|v| v.get(&new_ver))
        .and_then(|v| v.get("dist"))
        .and_then(|d| d.get("tarball"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{pkg}@{new_ver}: missing dist.tarball"))?;
    Ok(Some((new_ver, tarball.to_string())))
}

fn fetch_url_sha256(url: &str) -> Result<String, String> {
    let agent = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(600)))
            .build(),
    );
    let mut last_err = String::new();
    for attempt in 0..3u64 {
        let fetched: Result<Vec<u8>, String> = (|| {
            let resp = agent.get(url).call().map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            resp.into_body()
                .into_reader()
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            Ok(bytes)
        })();
        match fetched {
            Ok(bytes) => {
                return Ok(nsh_icons_collections_tool::deterministic_gzip::sha256_hex(
                    &bytes,
                ));
            }
            Err(e) => {
                last_err = format!("GET {url}: {e}");
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(300 * (attempt + 1)));
                }
            }
        }
    }
    Err(last_err)
}

#[derive(Clone, Debug)]
enum CandidateSourceUpdate {
    Git,
    NpmArchive { tarball_url: String },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatedItem {
    pub prefix: String,
    pub repo: String,
    pub old_revision: String,
    pub new_revision: String,
    pub old_version: Option<String>,
    pub new_version: Option<String>,
    pub old_icons: Option<u64>,
    pub new_icons: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SkippedItem {
    pub prefix: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub checked_repos: usize,
    pub updated: Vec<UpdatedItem>,
    pub skipped: Vec<SkippedItem>,
    pub unchanged: usize,
    pub dry_run: bool,
}

pub fn format_release_notes(report: &UpdateReport) -> String {
    let mut lines: Vec<String> = Vec::new();
    if !report.updated.is_empty() {
        lines.push("### Updated Icon Collections".to_string());
        lines.push(String::new());
        lines.push("| Collection | Previous | Updated | Icons |".to_string());
        lines.push("| --- | --- | --- | --- |".to_string());
        for item in &report.updated {
            let old_short = &item.old_revision[..item.old_revision.len().min(7)];
            let new_short = &item.new_revision[..item.new_revision.len().min(7)];
            let prev = match &item.old_version {
                Some(v) if !v.is_empty() => format!("{v} (`{old_short}`)"),
                _ => format!("`{old_short}`"),
            };
            let next = match &item.new_version {
                Some(v) if !v.is_empty() => format!("{v} (`{new_short}`)"),
                _ => format!("`{new_short}`"),
            };
            let delta = match (item.old_icons, item.new_icons) {
                (Some(old), Some(new)) if new == old => format!("{new}"),
                (Some(old), Some(new)) => {
                    let diff = new as i64 - old as i64;
                    format!("{new} ({}{diff})", if diff > 0 { "+" } else { "" })
                }
                (None, Some(new)) => format!("{new}"),
                _ => "-".to_string(),
            };
            lines.push(format!("| `{}` | {prev} | {next} | {delta} |", item.prefix));
        }
        lines.push(String::new());
    } else {
        lines.push("No upstream icon collections changed.".to_string());
        lines.push(String::new());
    }

    if !report.skipped.is_empty() {
        lines.push("### Skipped (Requires Manual Review)".to_string());
        lines.push(String::new());
        for item in &report.skipped {
            lines.push(format!("- `{}`: {}", item.prefix, item.reason));
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

fn resolve_remote_head(repository: &str, cwd: &Path) -> Result<String, String> {
    let sha_re = Regex::new(r"(?i)^[0-9a-f]{40}$").unwrap();
    let mut last_err = String::new();
    for attempt in 0..3u64 {
        match run_cmd_capture("git", &["ls-remote", repository, "HEAD"], cwd) {
            Ok(stdout) => {
                let first = stdout.trim().lines().next().unwrap_or("");
                let sha = first.split_whitespace().next().unwrap_or("");
                if sha_re.is_match(sha) {
                    return Ok(sha.to_lowercase());
                }
                return Err(format!("could not resolve HEAD commit from {repository}"));
            }
            Err(err) => {
                last_err = err;
                if attempt < 2 {
                    thread::sleep(std::time::Duration::from_millis(300 * (attempt + 1)));
                }
            }
        }
    }
    Err(last_err)
}

fn shallow_checkout(repository: &str, commit: &str, dest: &Path, cwd: &Path) -> Result<(), String> {
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(|e| format!("rm {}: {e}", dest.display()))?;
    }
    fs::create_dir_all(dest).map_err(|e| format!("mkdir {}: {e}", dest.display()))?;
    let dest_s = dest.to_string_lossy().into_owned();
    run_cmd_capture("git", &["-C", &dest_s, "init", "-q"], cwd)?;
    run_cmd_capture(
        "git",
        &["-C", &dest_s, "remote", "add", "origin", repository],
        cwd,
    )?;
    run_cmd_capture(
        "git",
        &["-C", &dest_s, "fetch", "--depth", "1", "origin", commit],
        cwd,
    )?;
    run_cmd_capture("git", &["-C", &dest_s, "checkout", "-q", "FETCH_HEAD"], cwd)?;
    Ok(())
}

fn check_clean_paths(rel_paths: &[&str], root: &Path) -> Result<(), String> {
    let mut args = vec!["status", "--porcelain", "--"];
    args.extend_from_slice(rel_paths);
    let out = run_cmd_capture("git", &args, root)?;
    let dirty: Vec<&str> = out.lines().filter(|l| !l.trim().is_empty()).collect();
    if !dirty.is_empty() {
        return Err(format!(
            "refusing to update dirty paths (commit or stash local edits first): {}",
            dirty.join(", ")
        ));
    }
    Ok(())
}

fn snapshots_dir(root: &Path) -> PathBuf {
    root.join("tools/collections/.cache/snapshots")
}

fn verify_kubai_license_unchanged(
    upstream_dir: &Path,
    approved_license_path: &Path,
) -> Result<(), String> {
    let candidate_path = ["licenses/LICENSE-ICONS", "LICENSE-ICONS"]
        .into_iter()
        .map(|rel| upstream_dir.join(rel))
        .find(|p| p.exists())
        .ok_or_else(|| {
            "upstream Kubai repository is missing licenses/LICENSE-ICONS; manual license review required"
                .to_string()
        })?;
    let approved = fs::read_to_string(approved_license_path)
        .map_err(|e| format!("read {}: {e}", approved_license_path.display()))?;
    let upstream = fs::read_to_string(&candidate_path)
        .map_err(|e| format!("read {}: {e}", candidate_path.display()))?;
    let norm = |s: &str| s.replace("\r\n", "\n").trim_end().to_string();
    if norm(&approved) != norm(&upstream) {
        return Err(
            "upstream Kubai LICENSE-ICONS changed; manual license review required".to_string(),
        );
    }
    Ok(())
}

fn restore_paths(rel_paths: &[&str], root: &Path) -> Result<(), String> {
    let tracked: Vec<&str> = rel_paths
        .iter()
        .copied()
        .filter(|rel| {
            run_cmd_capture("git", &["ls-files", "--error-unmatch", "--", rel], root).is_ok()
        })
        .collect();
    if !tracked.is_empty() {
        let mut args = vec!["checkout", "--"];
        args.extend(tracked);
        run_cmd_capture("git", &args, root)?;
    }
    Ok(())
}

fn write_reports(
    summary_file: Option<&Path>,
    notes_file: Option<&Path>,
    report: &UpdateReport,
) -> Result<(), String> {
    if let Some(sf) = summary_file {
        let mut out = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
        out.push('\n');
        write_file_creating_parents(sf, out.as_bytes())?;
    }
    if let Some(nf) = notes_file {
        write_file_creating_parents(nf, format_release_notes(report).as_bytes())?;
    }
    Ok(())
}

fn run_self_subcommand(args: &[&str], root: &Path) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe_s = exe.to_string_lossy().into_owned();
    run_cmd_capture(&exe_s, args, root)
}

fn validate_only_filter(
    has_only_flag: bool,
    only: &[String],
    sources: &Value,
) -> Result<Option<HashSet<String>>, String> {
    if !has_only_flag {
        return Ok(None);
    }
    if only.is_empty() {
        return Err("--only was passed with no collection prefixes".to_string());
    }
    let collections = sources["collections"]
        .as_object()
        .ok_or("sources.json missing collections object")?;
    let mut unknown: Vec<String> = only
        .iter()
        .filter(|prefix| prefix.as_str() != "kubai" && !collections.contains_key(prefix.as_str()))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        unknown.sort();
        unknown.dedup();
        return Err(format!("unknown --only prefix(es): {}", unknown.join(", ")));
    }
    Ok(Some(only.iter().cloned().collect()))
}

fn extract_prefix_icon_count(estimated: &Value, prefix: &str) -> Option<u64> {
    let packages = estimated.get("packages")?.as_array()?;
    let mut sum = 0u64;
    let mut found = false;
    for pkg in packages {
        if pkg.get("prefix").and_then(Value::as_str) != Some(prefix) {
            continue;
        }
        if pkg.get("kind").and_then(Value::as_str) == Some("merged") {
            continue;
        }
        if let Some(icons) = pkg.get("icons").and_then(Value::as_u64) {
            sum += icons;
            found = true;
        }
    }
    found.then_some(sum)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut only: Vec<String> = Vec::new();
    let mut has_only_flag = false;
    let mut skip_kubai = false;
    let mut allow_dirty = false;
    let mut dry_run = false;
    let mut summary_file: Option<PathBuf> = None;
    let mut notes_file: Option<PathBuf> = None;
    let mut concurrency: usize = 8;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!(
                    "Usage: cargo xtask release update-icons [options]\n\
  --only PREFIX,...    Restrict update checks to named prefixes\n\
  --skip-kubai         Skip checking/updating Kubai (publisher sets only)\n\
  --allow-dirty        Allow updating when crates/ or collections/ have local edits\n\
  --dry-run            Check upstream revisions only; do not modify files\n\
  --summary-file PATH  Write machine-readable JSON update report\n\
  --notes-file PATH    Write Markdown release notes summary\n\
  --concurrency N      Concurrent remote lookups (default: 8)"
                );
                return Ok(());
            }
            "--dry-run" => dry_run = true,
            "--skip-kubai" => skip_kubai = true,
            "--allow-dirty" => allow_dirty = true,
            "--only" => {
                has_only_flag = true;
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--only requires a comma-separated list")?;
                for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    only.push(part.to_string());
                }
            }
            "--summary-file" => {
                i += 1;
                summary_file = Some(PathBuf::from(
                    args.get(i).ok_or("--summary-file needs value")?,
                ));
            }
            "--notes-file" => {
                i += 1;
                notes_file = Some(PathBuf::from(
                    args.get(i).ok_or("--notes-file needs value")?,
                ));
            }
            "--concurrency" => {
                i += 1;
                concurrency = args
                    .get(i)
                    .ok_or("--concurrency needs value")?
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --concurrency: {e}"))?
                    .max(1);
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    let root = repo_root();
    let sources_path = root.join("collections/sources.json");
    let lock_path = root.join("collections/sources.lock.json");
    let kubai_prov_path = root.join("crates/nsh-icons-kubai/data/provenance.json");

    let sources: Value = serde_json::from_str(
        &fs::read_to_string(&sources_path).map_err(|e| format!("read sources.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    let lock: Value = serde_json::from_str(
        &fs::read_to_string(&lock_path).map_err(|e| format!("read sources.lock.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    let kubai_prov: Value = serde_json::from_str(
        &fs::read_to_string(&kubai_prov_path).map_err(|e| format!("read provenance.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;

    let only_set = validate_only_filter(has_only_flag, &only, &sources)?;

    let mut git_prefixes: Vec<String> = sources["collections"]
        .as_object()
        .ok_or("sources.json missing collections object")?
        .iter()
        .filter(|(_, entry)| entry["source"]["type"].as_str() == Some("git"))
        .filter(|(prefix, entry)| {
            only_set
                .as_ref()
                .map_or(!is_frozen_collection(prefix, entry), |set| {
                    set.contains(*prefix)
                })
        })
        .map(|(prefix, _)| prefix.clone())
        .collect();
    git_prefixes.sort();

    let mut npm_prefixes: Vec<(String, String, String)> = sources["collections"]
        .as_object()
        .ok_or("sources.json missing collections object")?
        .iter()
        .filter(|(_, entry)| entry["source"]["type"].as_str() == Some("archive"))
        .filter(|(prefix, entry)| {
            only_set
                .as_ref()
                .map_or(!is_frozen_collection(prefix, entry), |set| {
                    set.contains(*prefix)
                })
        })
        .filter_map(|(prefix, entry)| {
            let url = entry["source"]["url"].as_str()?;
            let (pkg, cur_ver) = parse_npm_archive_url(url)?;
            Some((prefix.clone(), pkg, cur_ver))
        })
        .collect();
    npm_prefixes.sort_by(|a, b| a.0.cmp(&b.0));

    let check_kubai = !skip_kubai && only_set.as_ref().is_none_or(|set| set.contains("kubai"));

    let mut repo_set = BTreeSet::new();
    for prefix in &git_prefixes {
        if let Some(repo) = sources["collections"][prefix]["source"]["repository"].as_str() {
            repo_set.insert(repo.to_string());
        }
    }
    if check_kubai {
        repo_set.insert(KUBAI_REPO.to_string());
    }
    let repos: Vec<String> = repo_set.into_iter().collect();

    let mut npm_pkg_set: BTreeSet<(String, String)> = BTreeSet::new();
    for (_, pkg, cur_ver) in &npm_prefixes {
        npm_pkg_set.insert((pkg.clone(), cur_ver.clone()));
    }
    let npm_pkgs: Vec<(String, String)> = npm_pkg_set.into_iter().collect();

    println!(
        "Checking {} upstream Git repositories and {} npm packages ({} Git sets, {} npm archive sets{})...",
        repos.len(),
        npm_pkgs.len(),
        git_prefixes.len(),
        npm_prefixes.len(),
        if check_kubai { " + kubai" } else { "" }
    );

    let cursor = Mutex::new(0usize);
    let remote_heads: Mutex<HashMap<String, String>> = Mutex::new(HashMap::new());
    let repo_errors: Mutex<HashMap<String, String>> = Mutex::new(HashMap::new());

    let workers = concurrency.min(repos.len().max(1));
    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let idx = {
                        let mut c = cursor.lock().unwrap();
                        if *c >= repos.len() {
                            return;
                        }
                        let cur = *c;
                        *c += 1;
                        cur
                    };
                    let repo = &repos[idx];
                    match resolve_remote_head(repo, &root) {
                        Ok(sha) => {
                            remote_heads.lock().unwrap().insert(repo.clone(), sha);
                        }
                        Err(err) => {
                            repo_errors.lock().unwrap().insert(repo.clone(), err);
                        }
                    }
                }
            });
        }
    });

    let npm_cursor = Mutex::new(0usize);
    let npm_updates: Mutex<HashMap<(String, String), (String, String)>> =
        Mutex::new(HashMap::new());
    let npm_errors: Mutex<HashMap<(String, String), String>> = Mutex::new(HashMap::new());
    let npm_workers = concurrency.min(npm_pkgs.len().max(1));
    if !npm_pkgs.is_empty() {
        thread::scope(|s| {
            for _ in 0..npm_workers {
                s.spawn(|| {
                    loop {
                        let idx = {
                            let mut c = npm_cursor.lock().unwrap();
                            if *c >= npm_pkgs.len() {
                                return;
                            }
                            let cur = *c;
                            *c += 1;
                            cur
                        };
                        let (pkg, cur_ver) = &npm_pkgs[idx];
                        match resolve_npm_latest(pkg, cur_ver) {
                            Ok(Some(found)) => {
                                npm_updates
                                    .lock()
                                    .unwrap()
                                    .insert((pkg.clone(), cur_ver.clone()), found);
                            }
                            Ok(None) => {}
                            Err(err) => {
                                npm_errors
                                    .lock()
                                    .unwrap()
                                    .insert((pkg.clone(), cur_ver.clone()), err);
                            }
                        }
                    }
                });
            }
        });
    }

    let remote_heads = remote_heads.into_inner().unwrap();
    let repo_errors = repo_errors.into_inner().unwrap();
    let npm_updates = npm_updates.into_inner().unwrap();
    let npm_errors = npm_errors.into_inner().unwrap();

    let mut report = UpdateReport {
        checked_repos: repos.len() + npm_pkgs.len(),
        updated: Vec::new(),
        skipped: Vec::new(),
        unchanged: 0,
        dry_run,
    };

    let mut candidate_publishers: Vec<(UpdatedItem, CandidateSourceUpdate)> = Vec::new();
    for prefix in &git_prefixes {
        let entry = &sources["collections"][prefix];
        let repo = entry["source"]["repository"].as_str().unwrap_or("");
        if let Some(err) = repo_errors.get(repo) {
            report.skipped.push(SkippedItem {
                prefix: prefix.clone(),
                reason: format!("remote lookup failed: {err}"),
            });
            continue;
        }
        let old_rev = entry["source"]["revision"].as_str().unwrap_or("");
        let Some(latest) = remote_heads.get(repo) else {
            report.unchanged += 1;
            continue;
        };
        if latest.eq_ignore_ascii_case(old_rev) {
            report.unchanged += 1;
            continue;
        }
        candidate_publishers.push((
            UpdatedItem {
                prefix: prefix.clone(),
                repo: repo.to_string(),
                old_revision: old_rev.to_string(),
                new_revision: latest.clone(),
                old_version: entry["info"]["version"].as_str().map(String::from),
                new_version: None,
                old_icons: lock["collections"][prefix]["icons"].as_u64(),
                new_icons: None,
            },
            CandidateSourceUpdate::Git,
        ));
    }

    for (prefix, pkg, cur_ver) in &npm_prefixes {
        let key = (pkg.clone(), cur_ver.clone());
        if let Some(err) = npm_errors.get(&key) {
            report.skipped.push(SkippedItem {
                prefix: prefix.clone(),
                reason: format!("npm lookup failed: {err}"),
            });
            continue;
        }
        let Some((new_ver, tarball_url)) = npm_updates.get(&key) else {
            report.unchanged += 1;
            continue;
        };
        let entry = &sources["collections"][prefix];
        candidate_publishers.push((
            UpdatedItem {
                prefix: prefix.clone(),
                repo: format!("https://www.npmjs.com/package/{pkg}"),
                old_revision: cur_ver.clone(),
                new_revision: new_ver.clone(),
                old_version: entry["info"]["version"]
                    .as_str()
                    .map(String::from)
                    .or_else(|| Some(cur_ver.clone())),
                new_version: Some(new_ver.clone()),
                old_icons: lock["collections"][prefix]["icons"].as_u64(),
                new_icons: None,
            },
            CandidateSourceUpdate::NpmArchive {
                tarball_url: tarball_url.clone(),
            },
        ));
    }
    candidate_publishers.sort_by(|a, b| a.0.prefix.cmp(&b.0.prefix));

    let mut candidate_kubai: Option<UpdatedItem> = None;
    if check_kubai {
        if let Some(err) = repo_errors.get(KUBAI_REPO) {
            report.skipped.push(SkippedItem {
                prefix: "kubai".to_string(),
                reason: format!("remote lookup failed: {err}"),
            });
        } else {
            let old_rev = kubai_prov["commit"].as_str().unwrap_or("");
            if let Some(latest) = remote_heads.get(KUBAI_REPO)
                && !latest.eq_ignore_ascii_case(old_rev)
            {
                candidate_kubai = Some(UpdatedItem {
                    prefix: "kubai".to_string(),
                    repo: KUBAI_REPO.to_string(),
                    old_revision: old_rev.to_string(),
                    new_revision: latest.clone(),
                    old_version: kubai_prov["version"].as_str().map(String::from),
                    new_version: None,
                    old_icons: kubai_prov["totalCount"].as_u64(),
                    new_icons: None,
                });
            } else {
                report.unchanged += 1;
            }
        }
    }

    println!(
        "Found {} publisher updates and {} Kubai update ({} unchanged, {} lookup errors).",
        candidate_publishers.len(),
        usize::from(candidate_kubai.is_some()),
        report.unchanged,
        report.skipped.len()
    );

    if dry_run {
        println!(
            "  [dry-run] Note: remote updates detected; upstream license-file verification and policy-binding checks run only without --dry-run."
        );
        if let Some(c) = candidate_kubai {
            println!(
                "  [dry-run] {}: {} -> {}",
                c.prefix,
                &c.old_revision[..7.min(c.old_revision.len())],
                &c.new_revision[..7.min(c.new_revision.len())]
            );
            report.updated.push(c);
        }
        for (c, _) in candidate_publishers {
            println!(
                "  [dry-run] {}: {} -> {}",
                c.prefix,
                &c.old_revision[..14.min(c.old_revision.len())],
                &c.new_revision[..14.min(c.new_revision.len())]
            );
            report.updated.push(c);
        }
        write_reports(summary_file.as_deref(), notes_file.as_deref(), &report)?;
        return Ok(());
    }

    if !allow_dirty && (!candidate_publishers.is_empty() || candidate_kubai.is_some()) {
        check_clean_paths(&["crates", "collections"], &root)?;
    }

    let policy_path = root.join("collections/policy.json");
    let source_snapshots_dir = snapshots_dir(&root);
    let tmp_root = std::env::temp_dir().join(format!("nsh-icons-update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    fs::create_dir_all(&tmp_root).map_err(|e| format!("mkdir tmp: {e}"))?;

    let result: Result<(), String> = (|| {
        let mut verified_publisher_prefixes: Vec<String> = Vec::new();
        let mut tags_cache: HashMap<String, String> = HashMap::new();
        let mut tarball_sha_cache: HashMap<String, String> = HashMap::new();
        for (mut candidate, source_kind) in candidate_publishers {
            let prefix = candidate.prefix.clone();
            let saved_sources = fs::read_to_string(&sources_path).map_err(|e| e.to_string())?;
            let saved_lock = fs::read_to_string(&lock_path).map_err(|e| e.to_string())?;
            let saved_policy = fs::read_to_string(&policy_path).map_err(|e| e.to_string())?;
            let snap_path = source_snapshots_dir.join(format!("{prefix}.json.gz"));
            let saved_snapshot = fs::read(&snap_path).ok();
            let attempt: Result<(), String> = (|| {
                let old_sources_json: Value =
                    serde_json::from_str(&saved_sources).map_err(|e| e.to_string())?;
                let old_lock_json: Value =
                    serde_json::from_str(&saved_lock).map_err(|e| e.to_string())?;
                let mut next_policy: Value =
                    serde_json::from_str(&saved_policy).map_err(|e| e.to_string())?;

                let old_recipe = old_sources_json["collections"]
                    .get(&prefix)
                    .ok_or_else(|| format!("missing recipe for {prefix}"))?;
                let old_recipe_sha = nsh_icons_collections_tool::deterministic_gzip::sha256_hex(
                    serde_json::to_string(old_recipe)
                        .map_err(|e| e.to_string())?
                        .as_bytes(),
                );
                let approved_sha = next_policy["collections"]
                    .get(&prefix)
                    .and_then(|e| e.get("source_recipe_sha256"))
                    .and_then(Value::as_str);
                if approved_sha != Some(old_recipe_sha.as_str()) {
                    return Err(format!(
                        "{prefix}: pre-update policy source_recipe_sha256 mismatch; manual policy review required"
                    ));
                }

                // Ensure the baseline snapshot at old_revision is available so we can verify
                // upstream license files did not change before refreshing policy binding.
                let (old_snapshot, _) = match nsh_icons_collections_tool::sources::read_snapshot(
                    &source_snapshots_dir,
                    &prefix,
                    old_recipe,
                    old_lock_json["collections"].get(&prefix),
                ) {
                    Ok(snap) => snap,
                    Err(_) => {
                        run_self_subcommand(&["collections", "fetch", "--only", &prefix], &root)?;
                        let refreshed_lock: Value = serde_json::from_str(
                            &fs::read_to_string(&lock_path).map_err(|e| e.to_string())?,
                        )
                        .map_err(|e| e.to_string())?;
                        nsh_icons_collections_tool::sources::read_snapshot(
                            &source_snapshots_dir,
                            &prefix,
                            old_recipe,
                            refreshed_lock["collections"].get(&prefix),
                        )?
                    }
                };

                let mut next_sources = old_sources_json;
                let resolved_version = match &source_kind {
                    CandidateSourceUpdate::Git => {
                        next_sources["collections"][&prefix]["source"]["revision"] =
                            Value::String(candidate.new_revision.clone());
                        resolve_upstream_version(
                            &candidate.repo,
                            &candidate.new_revision,
                            &root,
                            &mut tags_cache,
                        )
                    }
                    CandidateSourceUpdate::NpmArchive { tarball_url } => {
                        let sha256 = if let Some(cached) = tarball_sha_cache.get(tarball_url) {
                            cached.clone()
                        } else {
                            let computed = fetch_url_sha256(tarball_url)?;
                            tarball_sha_cache.insert(tarball_url.clone(), computed.clone());
                            computed
                        };
                        let src_obj = next_sources["collections"][&prefix]["source"]
                            .as_object_mut()
                            .ok_or_else(|| format!("{prefix}: source must be an object"))?;
                        src_obj.insert("url".to_string(), Value::String(tarball_url.clone()));
                        src_obj.insert("sha256".to_string(), Value::String(sha256));
                        src_obj.insert(
                            "revision".to_string(),
                            Value::String(candidate.new_revision.clone()),
                        );
                        Some(candidate.new_revision.clone())
                    }
                };
                if let Some(ref ver) = resolved_version
                    && let Some(info_obj) =
                        next_sources["collections"][&prefix]["info"].as_object_mut()
                {
                    info_obj.insert("version".to_string(), Value::String(ver.clone()));
                }
                let new_recipe = next_sources["collections"][&prefix].clone();
                let mut out =
                    serde_json::to_string_pretty(&next_sources).map_err(|e| e.to_string())?;
                out.push('\n');
                fs::write(&sources_path, out).map_err(|e| e.to_string())?;

                println!(
                    "Updating publisher set {prefix}: {} -> {}",
                    &candidate.old_revision[..14.min(candidate.old_revision.len())],
                    &candidate.new_revision[..14.min(candidate.new_revision.len())]
                );
                run_self_subcommand(&["collections", "fetch", "--only", &prefix], &root)?;

                let cur_lock: Value = serde_json::from_str(
                    &fs::read_to_string(&lock_path).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                if cur_lock["collections"].get(&prefix).is_none() {
                    return Err(format!("lock entry missing for {prefix} after fetch"));
                }

                let (new_snapshot, _) = nsh_icons_collections_tool::sources::read_snapshot(
                    &source_snapshots_dir,
                    &prefix,
                    &new_recipe,
                    cur_lock["collections"].get(&prefix),
                )?;
                nsh_icons_collections_tool::license_file::verify_license_files_unchanged(
                    &old_snapshot,
                    &new_snapshot,
                    &new_recipe,
                )?;

                // Refresh the policy binding for the updated revision only after verifying
                // upstream license files did not change.
                let new_recipe_sha = nsh_icons_collections_tool::deterministic_gzip::sha256_hex(
                    serde_json::to_string(&new_recipe)
                        .map_err(|e| e.to_string())?
                        .as_bytes(),
                );
                next_policy["collections"][&prefix]["source_recipe_sha256"] =
                    Value::String(new_recipe_sha);
                let mut policy_out =
                    serde_json::to_string_pretty(&next_policy).map_err(|e| e.to_string())?;
                policy_out.push('\n');
                fs::write(&policy_path, policy_out).map_err(|e| e.to_string())?;

                let estimate_out = run_self_subcommand(
                    &["collections", "generate", "--only", &prefix, "--estimate"],
                    &root,
                )?;
                let estimated: Value =
                    serde_json::from_str(&estimate_out).map_err(|e| e.to_string())?;
                candidate.new_icons = extract_prefix_icon_count(&estimated, &prefix)
                    .or_else(|| cur_lock["collections"][&prefix]["icons"].as_u64());
                candidate.new_version = resolved_version.or_else(|| candidate.old_version.clone());

                Ok(())
            })();

            match attempt {
                Ok(()) => {
                    verified_publisher_prefixes.push(prefix);
                    report.updated.push(candidate);
                }
                Err(err) => {
                    let lines: Vec<&str> = err.trim().lines().collect();
                    let start = lines.len().saturating_sub(3);
                    let msg = lines[start..].join(" | ");
                    eprintln!("Skipping {prefix}: {msg}");
                    fs::write(&sources_path, &saved_sources)
                        .map_err(|e| format!("restore sources.json: {e}"))?;
                    fs::write(&lock_path, &saved_lock)
                        .map_err(|e| format!("restore sources.lock.json: {e}"))?;
                    fs::write(&policy_path, &saved_policy)
                        .map_err(|e| format!("restore policy.json: {e}"))?;
                    match saved_snapshot {
                        Some(bytes) => {
                            fs::write(&snap_path, bytes)
                                .map_err(|e| format!("restore {}: {e}", snap_path.display()))?;
                        }
                        None => {
                            let _ = fs::remove_file(&snap_path);
                        }
                    }
                    report.skipped.push(SkippedItem {
                        prefix,
                        reason: msg,
                    });
                }
            }
        }

        if !verified_publisher_prefixes.is_empty() {
            println!(
                "Regenerating publisher packages ({} updated)...",
                verified_publisher_prefixes.len()
            );
            let only_csv = verified_publisher_prefixes.join(",");
            run_self_subcommand(&["collections", "fetch", "--only", &only_csv], &root)?;
            run_self_subcommand(&["collections", "generate", "--only", &only_csv], &root)?;
            run_self_subcommand(&["website", "sync-icon-licenses"], &root)?;
        }

        if let Some(mut candidate) = candidate_kubai {
            println!(
                "Updating kubai: {} -> {}",
                &candidate.old_revision[..7.min(candidate.old_revision.len())],
                &candidate.new_revision[..7.min(candidate.new_revision.len())]
            );
            let kubai_dir = tmp_root.join("kubai-icons");
            let mut generation_started = false;
            let attempt: Result<(), String> = (|| {
                shallow_checkout(KUBAI_REPO, &candidate.new_revision, &kubai_dir, &root)?;
                verify_kubai_license_unchanged(
                    &kubai_dir,
                    &root.join("crates/nsh-icons-kubai/LICENSE-ICONS"),
                )?;
                let kubai_s = kubai_dir.to_string_lossy().into_owned();
                generation_started = true;
                run_self_subcommand(&["kubai", "generate", &kubai_s], &root)?;
                let next_prov: Value = serde_json::from_str(
                    &fs::read_to_string(&kubai_prov_path).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                candidate.new_version = next_prov["version"].as_str().map(String::from);
                candidate.new_icons = next_prov["totalCount"].as_u64();
                Ok(())
            })();
            match attempt {
                Ok(()) => report.updated.push(candidate),
                Err(err) => {
                    let lines: Vec<&str> = err.trim().lines().collect();
                    let start = lines.len().saturating_sub(3);
                    let msg = lines[start..].join(" | ");
                    eprintln!("Skipping kubai: {msg}");
                    if generation_started {
                        restore_paths(
                            &["crates/nsh-icons-kubai", "crates/nsh-icons-kubai-motion"],
                            &root,
                        )?;
                    }
                    report.skipped.push(SkippedItem {
                        prefix: "kubai".to_string(),
                        reason: msg,
                    });
                }
            }
        }

        if !report.updated.is_empty() {
            println!("Rebuilding website static packs and embedded manifest...");
            run_self_subcommand(&["website", "build-packs"], &root)?;
        }
        Ok(())
    })();

    let _ = fs::remove_dir_all(&tmp_root);
    result?;

    write_reports(summary_file.as_deref(), notes_file.as_deref(), &report)?;
    println!(
        "Done: {} updated, {} unchanged, {} skipped.",
        report.updated.len(),
        report.unchanged,
        report.skipped.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_notes_render_updated_and_skipped() {
        let md = format_release_notes(&UpdateReport {
            checked_repos: 1,
            updated: vec![UpdatedItem {
                prefix: "lucide".to_string(),
                repo: "https://github.com/lucide-icons/lucide.git".to_string(),
                old_revision: "1111111111111111111111111111111111111111".to_string(),
                new_revision: "2222222222222222222222222222222222222222".to_string(),
                old_version: Some("0.500.0".to_string()),
                new_version: Some("0.501.0".to_string()),
                old_icons: Some(2046),
                new_icons: Some(2052),
            }],
            skipped: vec![SkippedItem {
                prefix: "example".to_string(),
                reason: "license hash mismatch".to_string(),
            }],
            unchanged: 0,
            dry_run: false,
        });
        assert!(md.contains("`lucide`"));
        assert!(md.contains("2052 (+6)"));
        assert!(md.contains("Skipped (Requires Manual Review)"));
        assert!(md.contains("license hash mismatch"));
    }

    #[test]
    fn snapshots_dir_points_to_snapshots_subdir_and_kubai_license_check_guards_changes() {
        let root = repo_root();
        let snap_dir = snapshots_dir(&root);
        assert!(snap_dir.ends_with("tools/collections/.cache/snapshots"));

        let tmp = tempfile::tempdir().unwrap();
        let approved = tmp.path().join("approved-LICENSE-ICONS");
        fs::write(&approved, "MIT License\nCopyright Kubai\n").unwrap();

        let upstream = tmp.path().join("upstream");
        fs::create_dir_all(upstream.join("licenses")).unwrap();
        fs::write(
            upstream.join("licenses/LICENSE-ICONS"),
            "MIT License\r\nCopyright Kubai\r\n",
        )
        .unwrap();
        assert!(verify_kubai_license_unchanged(&upstream, &approved).is_ok());

        fs::write(
            upstream.join("licenses/LICENSE-ICONS"),
            "Proprietary License\n",
        )
        .unwrap();
        assert!(verify_kubai_license_unchanged(&upstream, &approved).is_err());

        fs::remove_file(upstream.join("licenses/LICENSE-ICONS")).unwrap();
        assert!(verify_kubai_license_unchanged(&upstream, &approved).is_err());
    }

    #[test]
    fn validate_only_filter_rejects_empty_and_unknown_prefixes() {
        let sources = serde_json::json!({
            "collections": {
                "lucide": {},
                "thesvg-color": {}
            }
        });
        assert_eq!(validate_only_filter(false, &[], &sources).unwrap(), None);
        assert!(validate_only_filter(true, &[], &sources).is_err());
        assert!(
            validate_only_filter(true, &["nonexistent".to_string()], &sources)
                .unwrap_err()
                .contains("nonexistent")
        );
        let valid =
            validate_only_filter(true, &["lucide".to_string(), "kubai".to_string()], &sources)
                .unwrap()
                .unwrap();
        assert!(valid.contains("lucide"));
        assert!(valid.contains("kubai"));
    }

    #[test]
    fn extract_prefix_icon_count_sums_non_merged_packages_only() {
        let estimated = serde_json::json!({
            "totals": { "icons": 470_179 },
            "packages": [
                { "prefix": "lucide", "kind": "collection", "icons": 2046 },
                { "prefix": "thesvg-color", "kind": "part", "icons": 1200 },
                { "prefix": "thesvg-color", "kind": "part", "icons": 1300 },
                { "prefix": "thesvg-color", "kind": "merged", "icons": 2500 }
            ]
        });
        assert_eq!(extract_prefix_icon_count(&estimated, "lucide"), Some(2046));
        assert_eq!(
            extract_prefix_icon_count(&estimated, "thesvg-color"),
            Some(2500)
        );
        assert_eq!(extract_prefix_icon_count(&estimated, "missing"), None);
    }

    #[test]
    fn upstream_version_parsing_and_frozen_filter() {
        let tags = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\trefs/tags/v3.52.0\n\
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\trefs/tags/v3.52.0^{}\n\
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\trefs/tags/not-a-ver\n";
        assert_eq!(
            parse_version_from_ls_remote_tags(tags, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
                .as_deref(),
            Some("3.52.0")
        );
        assert_eq!(parse_clean_version("0.0.0"), None);
        assert_eq!(parse_clean_version("v16.40.0").as_deref(), Some("16.40.0"));
        assert_eq!(
            github_owner_repo("https://github.com/tabler/tabler-icons.git"),
            Some(("tabler", "tabler-icons"))
        );
        assert!(is_frozen_collection(
            "ci",
            &serde_json::json!({"source": {}})
        ));
        assert!(is_frozen_collection(
            "fa",
            &serde_json::json!({"source": {}})
        ));
        assert!(is_frozen_collection(
            "custom",
            &serde_json::json!({"source": {"frozen": true}})
        ));
        assert!(!is_frozen_collection(
            "lucide",
            &serde_json::json!({"source": {}})
        ));
    }

    #[test]
    fn npm_archive_url_parsing_and_semver_ordering() {
        assert_eq!(
            parse_npm_archive_url("https://registry.npmjs.org/@withicons/core/-/core-0.6.0.tgz"),
            Some(("@withicons/core".to_string(), "0.6.0".to_string()))
        );
        assert_eq!(
            parse_npm_archive_url("https://registry.npmjs.org/teenyicons/-/teenyicons-0.4.1.tgz"),
            Some(("teenyicons".to_string(), "0.4.1".to_string()))
        );
        assert_eq!(
            parse_npm_archive_url(
                "https://registry.npmjs.org/@meteocons/svg/-/svg-3.0.0-next.10.tgz"
            ),
            Some(("@meteocons/svg".to_string(), "3.0.0-next.10".to_string()))
        );
        assert_eq!(
            parse_npm_archive_url("https://www.elegantthemes.com/icons/line-icons.zip"),
            None
        );

        assert!(semver_is_newer("0.7.3", "0.6.0"));
        assert!(semver_is_newer("3.0.0", "3.0.0-next.10"));
        assert!(semver_is_newer("3.0.0-next.11", "3.0.0-next.10"));
        assert!(!semver_is_newer("0.1.0", "3.0.0-next.10"));
        assert!(!semver_is_newer("0.6.0", "0.6.0"));
    }
}
