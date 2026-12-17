use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::util::{repo_root, run_cmd_capture, write_file_creating_parents};

const KUBAI_REPO: &str = "https://github.com/kubai087/kubai-icons";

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
    let stdout = run_cmd_capture("git", &["ls-remote", repository, "HEAD"], cwd)?;
    let first = stdout.trim().lines().next().unwrap_or("");
    let sha = first.split_whitespace().next().unwrap_or("");
    let sha_re = Regex::new(r"(?i)^[0-9a-f]{40}$").unwrap();
    if !sha_re.is_match(sha) {
        return Err(format!("could not resolve HEAD commit from {repository}"));
    }
    Ok(sha.to_lowercase())
}

fn shallow_checkout(repository: &str, commit: &str, dest: &Path, cwd: &Path) -> Result<(), String> {
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(|e| format!("rm {}: {e}", dest.display()))?;
    }
    fs::create_dir_all(dest).map_err(|e| format!("mkdir {}: {e}", dest.display()))?;
    let dest_s = dest.to_string_lossy().into_owned();
    run_cmd_capture("git", &["-C", &dest_s, "init", "-q"], cwd)?;
    run_cmd_capture("git", &["-C", &dest_s, "remote", "add", "origin", repository], cwd)?;
    run_cmd_capture("git", &["-C", &dest_s, "fetch", "--depth", "1", "origin", commit], cwd)?;
    run_cmd_capture("git", &["-C", &dest_s, "checkout", "-q", "FETCH_HEAD"], cwd)?;
    Ok(())
}

fn restore_paths(rel_paths: &[&str], root: &Path) {
    let tracked: Vec<&str> = rel_paths
        .iter()
        .copied()
        .filter(|rel| run_cmd_capture("git", &["ls-files", "--error-unmatch", "--", rel], root).is_ok())
        .collect();
    if !tracked.is_empty() {
        let mut args = vec!["checkout", "--"];
        args.extend(tracked);
        let _ = run_cmd_capture("git", &args, root);
    }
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

pub fn run(args: &[String]) -> Result<(), String> {
    let mut only: Vec<String> = Vec::new();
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
  --dry-run            Check upstream revisions only; do not modify files\n\
  --summary-file PATH  Write machine-readable JSON update report\n\
  --notes-file PATH    Write Markdown release notes summary\n\
  --concurrency N      Concurrent git ls-remote lookups (default: 8)"
                );
                return Ok(());
            }
            "--dry-run" => dry_run = true,
            "--only" => {
                i += 1;
                let val = args.get(i).ok_or("--only requires a comma-separated list")?;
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

    let only_set: Option<HashSet<String>> = if only.is_empty() {
        None
    } else {
        Some(only.into_iter().collect())
    };

    let mut git_prefixes: Vec<String> = sources["collections"]
        .as_object()
        .ok_or("sources.json missing collections object")?
        .iter()
        .filter(|(_, entry)| entry["source"]["type"].as_str() == Some("git"))
        .map(|(prefix, _)| prefix.clone())
        .filter(|prefix| only_set.as_ref().is_none_or(|set| set.contains(prefix)))
        .collect();
    git_prefixes.sort();

    let check_kubai = only_set.as_ref().is_none_or(|set| set.contains("kubai"));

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
    println!(
        "Checking {} upstream Git repositories ({} publisher sets{})...",
        repos.len(),
        git_prefixes.len(),
        if check_kubai { " + kubai" } else { "" }
    );

    let cursor = Mutex::new(0usize);
    let remote_heads: Mutex<HashMap<String, String>> = Mutex::new(HashMap::new());
    let repo_errors: Mutex<HashMap<String, String>> = Mutex::new(HashMap::new());

    let workers = concurrency.min(repos.len().max(1));
    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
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
            });
        }
    });

    let remote_heads = remote_heads.into_inner().unwrap();
    let repo_errors = repo_errors.into_inner().unwrap();

    let mut report = UpdateReport {
        checked_repos: repos.len(),
        updated: Vec::new(),
        skipped: Vec::new(),
        unchanged: 0,
        dry_run,
    };

    let mut candidate_git: Vec<UpdatedItem> = Vec::new();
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
        candidate_git.push(UpdatedItem {
            prefix: prefix.clone(),
            repo: repo.to_string(),
            old_revision: old_rev.to_string(),
            new_revision: latest.clone(),
            old_version: entry["info"]["version"].as_str().map(String::from),
            new_version: None,
            old_icons: lock["collections"][prefix]["icons"].as_u64(),
            new_icons: None,
        });
    }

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
        candidate_git.len(),
        usize::from(candidate_kubai.is_some()),
        report.unchanged,
        report.skipped.len()
    );

    if dry_run {
        if let Some(c) = candidate_kubai {
            println!(
                "  [dry-run] {}: {} -> {}",
                c.prefix,
                &c.old_revision[..7.min(c.old_revision.len())],
                &c.new_revision[..7.min(c.new_revision.len())]
            );
            report.updated.push(c);
        }
        for c in candidate_git {
            println!(
                "  [dry-run] {}: {} -> {}",
                c.prefix,
                &c.old_revision[..7.min(c.old_revision.len())],
                &c.new_revision[..7.min(c.new_revision.len())]
            );
            report.updated.push(c);
        }
        write_reports(summary_file.as_deref(), notes_file.as_deref(), &report)?;
        return Ok(());
    }

    let tmp_root = std::env::temp_dir().join(format!("nsh-icons-update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    fs::create_dir_all(&tmp_root).map_err(|e| format!("mkdir tmp: {e}"))?;

    let result: Result<(), String> = (|| {
        let mut verified_publisher_prefixes: Vec<String> = Vec::new();
        for mut candidate in candidate_git {
            let prefix = candidate.prefix.clone();
            let saved_sources = fs::read_to_string(&sources_path).map_err(|e| e.to_string())?;
            let saved_lock = fs::read_to_string(&lock_path).map_err(|e| e.to_string())?;
            let attempt: Result<(), String> = (|| {
                let mut next_sources: Value =
                    serde_json::from_str(&saved_sources).map_err(|e| e.to_string())?;
                next_sources["collections"][&prefix]["source"]["revision"] =
                    Value::String(candidate.new_revision.clone());
                let mut out =
                    serde_json::to_string_pretty(&next_sources).map_err(|e| e.to_string())?;
                out.push('\n');
                fs::write(&sources_path, out).map_err(|e| e.to_string())?;

                println!(
                    "Updating publisher set {prefix}: {} -> {}",
                    &candidate.old_revision[..7.min(candidate.old_revision.len())],
                    &candidate.new_revision[..7.min(candidate.new_revision.len())]
                );
                run_self_subcommand(&["collections", "fetch", "--only", &prefix], &root)?;

                let cur_lock: Value = serde_json::from_str(
                    &fs::read_to_string(&lock_path).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                if cur_lock["collections"].get(&prefix).is_none() {
                    return Err(format!("lock entry missing for {prefix} after fetch"));
                }
                let estimate_out = run_self_subcommand(
                    &["collections", "generate", "--only", &prefix, "--estimate"],
                    &root,
                )?;
                let estimated: Value =
                    serde_json::from_str(&estimate_out).map_err(|e| e.to_string())?;
                candidate.new_icons = estimated["totals"]["icons"]
                    .as_u64()
                    .or_else(|| cur_lock["collections"][&prefix]["icons"].as_u64());
                candidate.new_version = candidate.old_version.clone();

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
                    let _ = fs::write(&sources_path, &saved_sources);
                    let _ = fs::write(&lock_path, &saved_lock);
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
            run_self_subcommand(&["collections", "fetch"], &root)?;
            run_self_subcommand(&["collections", "generate"], &root)?;
            run_self_subcommand(&["website", "sync-icon-licenses"], &root)?;
        }

        if let Some(mut candidate) = candidate_kubai {
            println!(
                "Updating kubai: {} -> {}",
                &candidate.old_revision[..7.min(candidate.old_revision.len())],
                &candidate.new_revision[..7.min(candidate.new_revision.len())]
            );
            let kubai_dir = tmp_root.join("kubai-icons");
            let attempt: Result<(), String> = (|| {
                shallow_checkout(KUBAI_REPO, &candidate.new_revision, &kubai_dir, &root)?;
                let kubai_s = kubai_dir.to_string_lossy().into_owned();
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
                    restore_paths(
                        &["crates/nsh-icons-kubai", "crates/nsh-icons-kubai-motion"],
                        &root,
                    );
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
}
