use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::GzEncoder;
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::util::{repo_root, run_cmd_capture, write_file_creating_parents};

pub const CRATES_IO_MAX_PACKAGE_BYTES: usize = 10 * 1024 * 1024;
pub const CRATES_IO_MAX_KEYWORDS: usize = 5;
pub const CRATES_IO_MAX_KEYWORD_LEN: usize = 20;
pub const CRATES_IO_MAX_CATEGORIES: usize = 5;
pub const CRATES_IO_MAX_FEATURES: usize = 300;
const RAW_SIZE_MEASURE_THRESHOLD: u64 = 2 * 1024 * 1024;
const ALWAYS_MEASURE_CRATES: &[&str] = &[
    "nsh-icons-core",
    "nsh-icons-semantic",
    "nsh-icons-lucide",
    "nsh-icons-kubai",
    "nsh-icons-kubai-motion",
    "nsh-icons-catalog",
];

const FEATURED_PUBLISH_PRIORITY: &[&str] = &[
    "nsh-icons-tabler",
    "nsh-icons-line-md",
    "nsh-icons-lucide-animated",
    "nsh-icons-heroicons-animated",
    "nsh-icons-animateicons",
    "nsh-icons-svg-loaders",
    "nsh-icons-svg-spinners",
    "nsh-icons-meteocons",
    "nsh-icons-heroicons",
    "nsh-icons-phosphor",
    "nsh-icons-remix-icon",
    "nsh-icons-simple-icons",
    "nsh-icons-mdi",
];

fn sparse_index_url(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let path = match lower.len() {
        1 => format!("1/{lower}"),
        2 => format!("2/{lower}"),
        3 => format!("3/{}/{lower}", &lower[..1]),
        _ => format!("{}/{}/{lower}", &lower[..2], &lower[2..4]),
    };
    format!("https://index.crates.io/{path}")
}

fn new_index_agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .http_status_as_error(false)
            .build(),
    )
}

#[derive(Clone, Debug)]
pub struct WorkspaceCrate {
    pub name: String,
    pub version: String,
    pub dir: PathBuf,
    pub rel_dir: String,
    pub deps: Vec<String>,
    pub exact_deps: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackedCrateInfo {
    pub name: String,
    pub file_count: usize,
    pub raw_bytes: usize,
    pub crate_bytes: usize,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreflightFailure {
    pub crate_name: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreflightResult {
    pub checked: usize,
    pub measured: Vec<PackedCrateInfo>,
    pub failures: Vec<PreflightFailure>,
}

fn parse_string_array(text: &str, key: &str) -> Vec<String> {
    let re = Regex::new(&format!(r"(?m)^{key}\s*=\s*\[([\s\S]*?)\]")).unwrap();
    let Some(caps) = re.captures(text) else {
        return Vec::new();
    };
    let str_re = Regex::new(r#""((?:\\.|[^"\\])*)""#).unwrap();
    str_re
        .captures_iter(&caps[1])
        .filter_map(|c| serde_json::from_str::<String>(&format!("\"{}\"", &c[1])).ok())
        .collect()
}

fn count_toml_section_keys(text: &str, section: &str) -> usize {
    let header = format!("[{section}]");
    let mut in_section = false;
    let key_re = Regex::new(r#"^[A-Za-z0-9_"-]+\s*="#).unwrap();
    let mut count = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == header;
            continue;
        }
        if !in_section || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if key_re.is_match(trimmed) {
            count += 1;
        }
    }
    count
}

fn dir_raw_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == "target" || name == ".git" {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file()
                && let Ok(meta) = entry.metadata()
            {
                total += meta.len();
            }
        }
    }
    total
}

fn build_tar_header(name: &str, size: usize) -> [u8; 512] {
    let mut header = [0u8; 512];
    let mut prefix = "";
    let mut base = name;
    if name.len() > 100 {
        if let Some(slash) = name[..name.len().min(100)].rfind('/')
            && slash > 0
            && name[..slash].len() <= 155
        {
            prefix = &name[..slash];
            base = &name[slash + 1..];
        } else {
            let start = name.len().saturating_sub(100);
            base = &name[start..];
        }
    }
    let base_bytes = base.as_bytes();
    let base_len = base_bytes.len().min(100);
    header[..base_len].copy_from_slice(&base_bytes[..base_len]);
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    let size_oct = format!("{size:011o}\0");
    header[124..136].copy_from_slice(size_oct.as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        let pbytes = prefix.as_bytes();
        let plen = pbytes.len().min(155);
        header[345..345 + plen].copy_from_slice(&pbytes[..plen]);
    }
    let sum: u32 = header.iter().map(|&b| b as u32).sum();
    let cksum = format!("{sum:06o}\0 ");
    header[148..156].copy_from_slice(cksum.as_bytes());
    header
}

pub fn measure_packed_crate_bytes(
    krate: &WorkspaceCrate,
    root_dir: &Path,
) -> Result<PackedCrateInfo, String> {
    let stdout = run_cmd_capture(
        "cargo",
        &["package", "--list", "--allow-dirty", "-p", &krate.name],
        root_dir,
    )?;
    let files: Vec<String> = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    let mut enc = GzEncoder::new(Vec::new(), Compression::best());
    let mut raw_bytes = 0usize;
    let zero_pad = [0u8; 512];
    for rel in &files {
        let full = krate.dir.join(rel);
        let Ok(meta) = fs::metadata(&full) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let data = fs::read(&full).map_err(|e| format!("read {}: {e}", full.display()))?;
        raw_bytes += data.len();
        let hdr = build_tar_header(
            &format!("{}-{}/{rel}", krate.name, krate.version),
            data.len(),
        );
        enc.write_all(&hdr).map_err(|e| e.to_string())?;
        enc.write_all(&data).map_err(|e| e.to_string())?;
        let rem = data.len() % 512;
        if rem != 0 {
            enc.write_all(&zero_pad[..512 - rem])
                .map_err(|e| e.to_string())?;
        }
    }
    enc.write_all(&[0u8; 1024]).map_err(|e| e.to_string())?;
    let gz_buf = enc.finish().map_err(|e| e.to_string())?;
    Ok(PackedCrateInfo {
        name: krate.name.clone(),
        file_count: files.len(),
        raw_bytes,
        crate_bytes: gz_buf.len(),
        files,
    })
}

pub fn is_user_facing_nshm_crate(name: &str) -> bool {
    let part_re = Regex::new(r"-part\d+$").unwrap();
    name != "nsh-icons-catalog" && !part_re.is_match(name) && !name.ends_with("-motion")
}

fn extract_package_section(text: &str) -> String {
    let mut in_pkg = false;
    let mut out = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if trimmed == "[package]" {
                in_pkg = true;
            } else if in_pkg {
                break;
            }
        }
        if in_pkg {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn validate_crate_manifest(krate: &WorkspaceCrate) -> Result<Vec<String>, String> {
    let mut errors = Vec::new();
    let cargo_path = krate.dir.join("Cargo.toml");
    let text = fs::read_to_string(&cargo_path)
        .map_err(|e| format!("read {}: {e}", cargo_path.display()))?;
    let pkg_section = extract_package_section(&text);

    let lic_re = Regex::new(r"(?m)^license(?:-file)?\s*=").unwrap();
    let desc_re = Regex::new(r"(?m)^description\s*=").unwrap();
    if !lic_re.is_match(&pkg_section) {
        errors.push("missing package.license or package.license-file".to_string());
    }
    if !desc_re.is_match(&pkg_section) {
        errors.push("missing package.description".to_string());
    }
    let keywords = parse_string_array(&pkg_section, "keywords");
    if keywords.len() > CRATES_IO_MAX_KEYWORDS {
        errors.push(format!(
            "too many keywords ({} > {CRATES_IO_MAX_KEYWORDS})",
            keywords.len()
        ));
    }
    for kw in &keywords {
        if kw.len() > CRATES_IO_MAX_KEYWORD_LEN {
            errors.push(format!(
                "keyword \"{kw}\" exceeds {CRATES_IO_MAX_KEYWORD_LEN} chars"
            ));
        }
    }
    let categories = parse_string_array(&pkg_section, "categories");
    if categories.len() > CRATES_IO_MAX_CATEGORIES {
        errors.push(format!(
            "too many categories ({} > {CRATES_IO_MAX_CATEGORIES})",
            categories.len()
        ));
    }
    let feature_count = count_toml_section_keys(&text, "features");
    if feature_count > CRATES_IO_MAX_FEATURES {
        errors.push(format!(
            "too many features ({feature_count} > {CRATES_IO_MAX_FEATURES})"
        ));
    }
    let ws_dep_re =
        Regex::new(r#"(?m)^([a-z0-9_-]+)\s*=\s*\{([^}]*path\s*=\s*"\.\./[^"]+"[^}]*)\}"#).unwrap();
    let ver_re = Regex::new(r#"\bversion\s*=\s*"[^"]+""#).unwrap();
    for cap in ws_dep_re.captures_iter(&text) {
        if !ver_re.is_match(&cap[2]) {
            errors.push(format!(
                "workspace dependency \"{}\" is missing version",
                &cap[1]
            ));
        }
    }
    if is_user_facing_nshm_crate(&krate.name) {
        let nsh_json_path = krate.dir.join("nsh.json");
        if !nsh_json_path.exists() {
            errors.push("missing nsh.json for nshm crate".to_string());
        } else {
            match fs::read_to_string(&nsh_json_path)
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| e.to_string()))
            {
                Ok(parsed) => {
                    let valid = parsed
                        .get("nsh")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty());
                    if !valid {
                        errors.push(
                            "nsh.json is missing non-empty \"nsh\" compatibility range".to_string(),
                        );
                    }
                }
                Err(e) => errors.push(format!("invalid nsh.json: {e}")),
            }
        }
    }
    Ok(errors)
}

pub fn run_preflight(
    plan: &[WorkspaceCrate],
    root_dir: &Path,
    all_sizes: bool,
) -> Result<PreflightResult, String> {
    let mut failures = Vec::new();
    let mut measured = Vec::new();
    for krate in plan {
        for err in validate_crate_manifest(krate)? {
            failures.push(PreflightFailure {
                crate_name: krate.name.clone(),
                error: err,
            });
        }
        let has_source_bundle = krate.dir.join("source").is_dir();
        let should_measure = all_sizes
            || has_source_bundle
            || ALWAYS_MEASURE_CRATES.contains(&krate.name.as_str())
            || dir_raw_bytes(&krate.dir) >= RAW_SIZE_MEASURE_THRESHOLD;
        if should_measure {
            let info = measure_packed_crate_bytes(krate, root_dir)?;
            if info.crate_bytes > CRATES_IO_MAX_PACKAGE_BYTES {
                failures.push(PreflightFailure {
                    crate_name: krate.name.clone(),
                    error: format!(
                        ".crate size {:.2} MiB exceeds crates.io 10 MiB limit",
                        info.crate_bytes as f64 / 1_048_576.0
                    ),
                });
            }
            if is_user_facing_nshm_crate(&krate.name) && !info.files.iter().any(|f| f == "nsh.json")
            {
                failures.push(PreflightFailure {
                    crate_name: krate.name.clone(),
                    error: "nsh.json is excluded from cargo package --list".to_string(),
                });
            }
            if has_source_bundle {
                for required in [
                    "source/REPRODUCE.txt",
                    "source/manifest.json.gz",
                    "source/tools-collections.tar.gz",
                ] {
                    if !info.files.iter().any(|f| f == required) {
                        failures.push(PreflightFailure {
                            crate_name: krate.name.clone(),
                            error: format!("{required} is excluded from cargo package --list"),
                        });
                    }
                }
            }
            measured.push(info);
        }
    }
    measured.sort_by(|a, b| b.crate_bytes.cmp(&a.crate_bytes));
    Ok(PreflightResult {
        checked: plan.len(),
        measured,
        failures,
    })
}

pub fn load_workspace_crates(root_dir: &Path) -> Result<HashMap<String, WorkspaceCrate>, String> {
    let crates_dir = root_dir.join("crates");
    let mut map = HashMap::new();
    let name_re = Regex::new(r#"(?m)^name\s*=\s*"([^"]+)""#).unwrap();
    let ver_re = Regex::new(r#"(?m)^version\s*=\s*"([^"]+)""#).unwrap();
    let dep_re =
        Regex::new(r#"(?m)^([a-z0-9_-]+)\s*=\s*\{[^}]*path\s*=\s*"\.\./([^"]+)""#).unwrap();
    let exact_dep_re = Regex::new(
        r#"(?m)^([a-z0-9_-]+)\s*=\s*\{[^}]*path\s*=\s*"\.\./[^"]+"[^}]*version\s*=\s*"=[^"]+""#,
    )
    .unwrap();

    for entry in fs::read_dir(&crates_dir).map_err(|e| format!("read crates/: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let cargo_path = dir.join("Cargo.toml");
        if !cargo_path.exists() {
            continue;
        }
        let text = fs::read_to_string(&cargo_path)
            .map_err(|e| format!("read {}: {e}", cargo_path.display()))?;
        let pkg = extract_package_section(&text);
        let (Some(name_m), Some(ver_m)) = (name_re.captures(&pkg), ver_re.captures(&pkg)) else {
            continue;
        };
        let name = name_m[1].to_string();
        let version = ver_m[1].to_string();
        let mut deps_set = BTreeSet::new();
        for cap in dep_re.captures_iter(&text) {
            deps_set.insert(cap[1].to_string());
        }
        let mut exact_deps_set = BTreeSet::new();
        for cap in exact_dep_re.captures_iter(&text) {
            exact_deps_set.insert(cap[1].to_string());
        }
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        map.insert(
            name.clone(),
            WorkspaceCrate {
                name,
                version,
                dir,
                rel_dir: format!("crates/{dir_name}"),
                deps: deps_set.into_iter().collect(),
                exact_deps: exact_deps_set.into_iter().collect(),
            },
        );
    }
    let workspace_names: HashSet<String> = map.keys().cloned().collect();
    for krate in map.values_mut() {
        krate.deps.retain(|d| workspace_names.contains(d));
        krate.exact_deps.retain(|d| workspace_names.contains(d));
    }
    Ok(map)
}

pub fn topo_sort_crates(
    crate_map: &HashMap<String, WorkspaceCrate>,
    selected_names: &[String],
) -> Result<Vec<WorkspaceCrate>, String> {
    let unknown: Vec<&str> = selected_names
        .iter()
        .map(String::as_str)
        .filter(|name| !crate_map.contains_key(*name))
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "Unknown workspace crate(s): {}",
            unknown.join(", ")
        ));
    }
    let mut needed = HashSet::new();
    fn visit_need(
        name: &str,
        crate_map: &HashMap<String, WorkspaceCrate>,
        needed: &mut HashSet<String>,
    ) {
        if needed.contains(name) || !crate_map.contains_key(name) {
            return;
        }
        needed.insert(name.to_string());
        for dep in &crate_map[name].deps {
            visit_need(dep, crate_map, needed);
        }
    }
    for name in selected_names {
        visit_need(name, crate_map, &mut needed);
    }

    let part_re = Regex::new(r"-part\d+$").unwrap();
    let rank = |n: &str| -> (u8, usize) {
        if n == "nsh-icons-core" {
            (0, 0)
        } else if n == "nsh-icons-semantic" {
            (0, 1)
        } else if n == "nsh-icons-lucide" {
            (1, 0)
        } else if n == "nsh-icons-kubai" {
            (2, 0)
        } else if let Some(pos) = FEATURED_PUBLISH_PRIORITY.iter().position(|&f| f == n) {
            (3, pos)
        } else if n == "nsh-icons-catalog" {
            (7, 0)
        } else if part_re.is_match(n) {
            (6, 0)
        } else if crate_map
            .get(n)
            .is_some_and(|c| c.deps.iter().any(|d| part_re.is_match(d)))
        {
            (5, 0)
        } else {
            (4, 0)
        }
    };

    let mut sorted_names: Vec<String> = needed.iter().cloned().collect();
    sorted_names.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.cmp(b)));

    let mut ordered = Vec::with_capacity(needed.len());
    let mut state: HashMap<String, u8> = HashMap::new();

    fn dfs(
        name: &str,
        crate_map: &HashMap<String, WorkspaceCrate>,
        needed: &HashSet<String>,
        state: &mut HashMap<String, u8>,
        ordered: &mut Vec<WorkspaceCrate>,
    ) -> Result<(), String> {
        match state.get(name).copied().unwrap_or(0) {
            2 => return Ok(()),
            1 => return Err(format!("Dependency cycle detected at {name}")),
            _ => {}
        }
        state.insert(name.to_string(), 1);
        for dep in &crate_map[name].deps {
            if needed.contains(dep) {
                dfs(dep, crate_map, needed, state, ordered)?;
            }
        }
        state.insert(name.to_string(), 2);
        ordered.push(crate_map[name].clone());
        Ok(())
    }

    for name in &sorted_names {
        dfs(name, crate_map, &needed, &mut state, &mut ordered)?;
    }
    Ok(ordered)
}

pub fn crates_from_summary(
    crate_map: &HashMap<String, WorkspaceCrate>,
    summary: &Value,
) -> Vec<String> {
    let mut names = BTreeSet::new();
    if let Some(updated) = summary.get("updated").and_then(Value::as_array) {
        for item in updated {
            let Some(prefix) = item.get("prefix").and_then(Value::as_str) else {
                continue;
            };
            let candidate = match prefix {
                "kubai" => "nsh-icons-kubai".to_string(),
                p => format!("nsh-icons-{p}"),
            };
            if crate_map.contains_key(&candidate) {
                names.insert(candidate);
            }
        }
    }
    names.into_iter().collect()
}

fn detect_changed_crates(
    crate_map: &HashMap<String, WorkspaceCrate>,
    since_ref: Option<&str>,
    include_working_tree: bool,
    root_dir: &Path,
) -> Result<Vec<String>, String> {
    let range = match (since_ref, include_working_tree) {
        (Some(r), true) => r.to_string(),
        (Some(r), false) => format!("{r}..HEAD"),
        (None, true) => "HEAD~1".to_string(),
        (None, false) => "HEAD~1..HEAD".to_string(),
    };
    let stdout = run_cmd_capture(
        "git",
        &["diff", "--name-only", &range, "--", "crates/"],
        root_dir,
    )
    .map_err(|e| format!("failed to compute changed crates for '{range}': {e}"))?;
    let by_rel_dir: HashMap<&str, &str> = crate_map
        .values()
        .map(|c| (c.rel_dir.as_str(), c.name.as_str()))
        .collect();
    let mut changed = BTreeSet::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.trim().split('/').collect();
        if parts.len() >= 2 && parts[0] == "crates" {
            let key = format!("crates/{}", parts[1]);
            if let Some(&name) = by_rel_dir.get(key.as_str()) {
                changed.insert(name.to_string());
            }
        }
    }
    Ok(changed.into_iter().collect())
}

fn is_published_on_crates_io(
    agent: &ureq::Agent,
    name: &str,
    version: &str,
) -> Result<bool, String> {
    let url = sparse_index_url(name);
    let mut resp = agent
        .get(&url)
        .header(
            "User-Agent",
            "nsh-icons-release-bot (https://github.com/honsunrise/nsh-icons)",
        )
        .call()
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if status == 404 {
        return Ok(false);
    }
    if status != 200 {
        return Err(format!("sparse index HTTP {status} for {name}"));
    }
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<Value>(trimmed)
            && entry.get("vers").and_then(Value::as_str) == Some(version)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn wait_for_deps_indexed(
    agent: &ureq::Agent,
    crate_map: &HashMap<String, WorkspaceCrate>,
    krate: &WorkspaceCrate,
    newly_published: &HashSet<String>,
    timeout: Duration,
) {
    let pending: Vec<&String> = krate
        .deps
        .iter()
        .filter(|d| newly_published.contains(*d))
        .collect();
    if pending.is_empty() {
        return;
    }
    let deadline = Instant::now() + timeout;
    for dep in pending {
        let dep_ver = crate_map
            .get(dep)
            .map(|c| c.version.as_str())
            .unwrap_or(krate.version.as_str());
        while Instant::now() < deadline {
            if is_published_on_crates_io(agent, dep, dep_ver).unwrap_or(false) {
                break;
            }
            thread::sleep(Duration::from_secs(3));
        }
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn parse_retry_after_secs(output: &str, now_unix: i64) -> Option<u64> {
    let re = Regex::new(
        r"(?i)try again after\s+[A-Za-z]{3},\s+(\d{1,2})\s+([A-Za-z]{3})\s+(\d{4})\s+(\d{2}):(\d{2}):(\d{2})\s+(?:GMT|UTC)",
    )
    .unwrap();
    let caps = re.captures(output)?;
    let day: u32 = caps[1].parse().ok()?;
    let month: u32 = match caps[2].to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };
    let year: i64 = caps[3].parse().ok()?;
    let hour: i64 = caps[4].parse().ok()?;
    let min: i64 = caps[5].parse().ok()?;
    let sec: i64 = caps[6].parse().ok()?;
    if day == 0 || day > 31 || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let target = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + min * 60 + sec;
    let delta = target - now_unix;
    if delta <= 0 {
        return Some(15);
    }
    Some(delta as u64)
}

fn rate_limit_wait_duration(output: &str, now_unix: i64) -> Duration {
    let secs = parse_retry_after_secs(output, now_unix)
        .map(|s| s.clamp(15, 900) + 10)
        .unwrap_or(615);
    Duration::from_secs(secs)
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut mode = "changed";
    let mut changed_since: Option<String> = None;
    let mut summary_file: Option<PathBuf> = None;
    let mut explicit_crates: Vec<String> = Vec::new();
    let mut dry_run = false;
    let mut preflight = false;
    let mut all_sizes = false;
    let mut max_publishes: usize = 30;
    let mut index_delay_ms: u64 = 8000;
    let mut wait_on_rate_limit = false;
    let mut max_runtime_mins: Option<u64> = None;
    let mut report_file: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!(
                    "Usage: cargo xtask release publish-crates [options]\n\
  --changed-since REF     Publish crates modified since git REF\n\
  --from-summary PATH     Publish crates for updated prefixes in JSON report\n\
  --all                   Publish all unpublished workspace crates\n\
  --crates NAME,...       Publish only the named crates (and workspace deps)\n\
  --max-publishes N       Maximum crates to publish in one run (default: 30)\n\
  --index-delay-ms MS     Delay after publishing a crate before its dependents (default: 8000)\n\
  --wait-on-rate-limit    Sleep and retry when crates.io returns 429 within --max-runtime-mins\n\
  --max-runtime-mins N    Runtime budget in minutes for --wait-on-rate-limit (default: 280)\n\
  --dry-run               Check crates.io status & run cargo package --list\n\
  --preflight             Validate crates.io metadata, nsh.json inclusion, and 10 MiB limits\n\
  --all-sizes             With --preflight, measure compressed .crate size for every crate\n\
  --report-file PATH      Write JSON publish report"
                );
                return Ok(());
            }
            "--all" => mode = "all",
            "--changed-since" => {
                mode = "changed";
                i += 1;
                changed_since = Some(args.get(i).ok_or("--changed-since needs value")?.clone());
            }
            "--from-summary" => {
                mode = "summary";
                i += 1;
                summary_file = Some(PathBuf::from(
                    args.get(i).ok_or("--from-summary needs value")?,
                ));
            }
            "--crates" => {
                mode = "explicit";
                i += 1;
                let val = args.get(i).ok_or("--crates needs value")?;
                for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    explicit_crates.push(part.to_string());
                }
            }
            "--dry-run" => dry_run = true,
            "--preflight" => preflight = true,
            "--all-sizes" => all_sizes = true,
            "--wait-on-rate-limit" => wait_on_rate_limit = true,
            "--max-runtime-mins" => {
                i += 1;
                let mins = args
                    .get(i)
                    .ok_or("--max-runtime-mins needs value")?
                    .parse::<u64>()
                    .map_err(|e| format!("invalid --max-runtime-mins: {e}"))?
                    .max(1);
                max_runtime_mins = Some(mins);
            }
            "--max-publishes" => {
                i += 1;
                max_publishes = args
                    .get(i)
                    .ok_or("--max-publishes needs value")?
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --max-publishes: {e}"))?
                    .max(1);
            }
            "--index-delay-ms" => {
                i += 1;
                index_delay_ms = args
                    .get(i)
                    .ok_or("--index-delay-ms needs value")?
                    .parse::<u64>()
                    .map_err(|e| format!("invalid --index-delay-ms: {e}"))?;
            }
            "--report-file" => {
                i += 1;
                report_file = Some(PathBuf::from(
                    args.get(i).ok_or("--report-file needs value")?,
                ));
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    let root = repo_root();
    let crate_map = load_workspace_crates(&root)?;
    let target_names: Vec<String> = match mode {
        "all" => crate_map.keys().cloned().collect(),
        "summary" => {
            let path = summary_file.ok_or("--from-summary path missing")?;
            let raw =
                fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            let summary: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            crates_from_summary(&crate_map, &summary)
        }
        "explicit" => explicit_crates,
        _ => detect_changed_crates(&crate_map, changed_since.as_deref(), dry_run, &root)?,
    };

    let plan = topo_sort_crates(&crate_map, &target_names)?;

    if preflight {
        let result = run_preflight(&plan, &root, all_sizes)?;
        println!(
            "Preflight checked {} crates ({} package sizes measured); failures={}",
            result.checked,
            result.measured.len(),
            result.failures.len()
        );
        for top in result.measured.iter().take(8) {
            println!(
                "  {:<34} files={:>5} raw={:.2} MiB .crate={:.2} MiB",
                top.name,
                top.file_count,
                top.raw_bytes as f64 / 1_048_576.0,
                top.crate_bytes as f64 / 1_048_576.0
            );
        }
        if let Some(rf) = &report_file {
            let mut json = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
            json.push('\n');
            write_file_creating_parents(rf, json.as_bytes())?;
        }
        if !result.failures.is_empty() {
            for f in &result.failures {
                eprintln!("Preflight FAIL [{}]: {}", f.crate_name, f.error);
            }
            return Err(format!(
                "preflight failed with {} errors",
                result.failures.len()
            ));
        }
        return Ok(());
    }

    let has_token = std::env::var("CARGO_REGISTRY_TOKEN")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if !dry_run && !has_token {
        println!("CARGO_REGISTRY_TOKEN is not set; skipping crates.io publish.");
        if let Some(rf) = &report_file {
            let skipped = json!({
                "skippedReason": "CARGO_REGISTRY_TOKEN not configured",
                "published": [],
                "alreadyPublished": [],
                "deferred": [],
            });
            let mut out = serde_json::to_string_pretty(&skipped).unwrap();
            out.push('\n');
            write_file_creating_parents(rf, out.as_bytes())?;
        }
        return Ok(());
    }

    let max_runtime = Duration::from_secs(max_runtime_mins.unwrap_or(280) * 60);
    let run_start = Instant::now();
    println!(
        "Publish plan: {} crates (mode={mode}, dryRun={dry_run}, cap={max_publishes}, waitOnRateLimit={wait_on_rate_limit}, maxRuntimeMins={}).",
        plan.len(),
        max_runtime.as_secs() / 60
    );

    let mut published: Vec<String> = Vec::new();
    let mut would_publish: Vec<String> = Vec::new();
    let mut already_published: Vec<String> = Vec::new();
    let mut rate_limited: Vec<String> = Vec::new();
    let mut deferred: Vec<String> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();

    let mut processed_this_run = 0usize;
    let mut hit_rate_limit = false;
    let mut newly_published: HashSet<String> = HashSet::new();

    let already_re = Regex::new(r"(?i)already exists on crates\.io").unwrap();
    let rate_re = Regex::new(r"(?i)429|Too Many Requests|rate limit").unwrap();

    let index_agent = new_index_agent();
    for krate in &plan {
        let label = format!("{}@{}", krate.name, krate.version);
        let budget_exhausted = wait_on_rate_limit
            && !dry_run
            && run_start.elapsed() + Duration::from_secs(60) >= max_runtime;
        if hit_rate_limit || processed_this_run >= max_publishes || budget_exhausted {
            deferred.push(label);
            continue;
        }
        match is_published_on_crates_io(&index_agent, &krate.name, &krate.version) {
            Ok(true) => {
                already_published.push(label);
                continue;
            }
            Ok(false) => {}
            Err(err) => {
                eprintln!(
                    "Could not query crates.io sparse index for {}: {err}",
                    krate.name
                );
            }
        }

        if !dry_run && krate.deps.iter().any(|d| newly_published.contains(d)) {
            println!(
                "Waiting for crates.io index to publish dependencies of {}...",
                krate.name
            );
            wait_for_deps_indexed(
                &index_agent,
                &crate_map,
                krate,
                &newly_published,
                Duration::from_secs(60),
            );
            if index_delay_ms > 0 {
                thread::sleep(Duration::from_millis(index_delay_ms));
            }
        }

        let cargo_args: Vec<&str> = if dry_run {
            vec!["package", "--list", "-p", &krate.name, "--allow-dirty"]
        } else {
            vec!["publish", "-p", &krate.name, "--locked"]
        };

        let mut attempts = 0u8;
        loop {
            attempts += 1;
            println!(
                "{}cargo {}",
                if dry_run { "[dry-run] " } else { "" },
                cargo_args.join(" ")
            );
            let output = Command::new("cargo")
                .args(&cargo_args)
                .current_dir(&root)
                .output()
                .map_err(|e| format!("spawn cargo: {e}"))?;

            if output.status.success() {
                if dry_run {
                    would_publish.push(label);
                } else {
                    published.push(label);
                    newly_published.insert(krate.name.clone());
                }
                processed_this_run += 1;
                break;
            }

            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if already_re.is_match(&combined) {
                already_published.push(label);
                break;
            }
            if rate_re.is_match(&combined) {
                if wait_on_rate_limit && !dry_run && attempts < 3 {
                    let wait = rate_limit_wait_duration(&combined, now_unix_secs());
                    if run_start.elapsed() + wait + Duration::from_secs(60) <= max_runtime {
                        println!(
                            "Rate-limited on {label}; waiting {}s before retry ({attempts}/2)...",
                            wait.as_secs()
                        );
                        thread::sleep(wait);
                        continue;
                    }
                }
                eprintln!("Rate-limited on {label}; deferring remaining crates to next run.");
                rate_limited.push(label);
                hit_rate_limit = true;
                break;
            }
            let lines: Vec<&str> = combined.trim().lines().collect();
            let start = lines.len().saturating_sub(6);
            let snippet = lines[start..].join(" | ");
            eprintln!("Failed publishing {label}: {snippet}");
            failed.push(json!({ "crate": label, "error": snippet }));
            break;
        }
    }

    if let Some(rf) = &report_file {
        let report = build_publish_report(
            dry_run,
            &published,
            &would_publish,
            &already_published,
            &rate_limited,
            &deferred,
            &failed,
        );
        let mut out = serde_json::to_string_pretty(&report).unwrap();
        out.push('\n');
        write_file_creating_parents(rf, out.as_bytes())?;
    }

    println!(
        "Publish summary: dryRun={dry_run}, published={}, wouldPublish={}, alreadyPublished={}, deferred={}, rateLimited={}, failed={}",
        published.len(),
        would_publish.len(),
        already_published.len(),
        deferred.len(),
        rate_limited.len(),
        failed.len()
    );
    if !failed.is_empty() {
        return Err(format!("{} crate publishes failed", failed.len()));
    }
    Ok(())
}

fn build_publish_report(
    dry_run: bool,
    published: &[String],
    would_publish: &[String],
    already_published: &[String],
    rate_limited: &[String],
    deferred: &[String],
    failed: &[Value],
) -> Value {
    json!({
        "dryRun": dry_run,
        "published": published,
        "wouldPublish": would_publish,
        "alreadyPublished": already_published,
        "rateLimited": rate_limited,
        "deferred": deferred,
        "failed": failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topo_sort_orders_core_parts_and_dependents() {
        let root = repo_root();
        let crate_map = load_workspace_crates(&root).unwrap();
        assert!(crate_map.contains_key("nsh-icons-core"));
        assert!(crate_map.contains_key("nsh-icons-lucide"));
        assert!(crate_map.contains_key("nsh-icons-kubai"));
        assert!(crate_map.contains_key("nsh-icons-kubai-motion"));
        assert!(crate_map.contains_key("nsh-icons-simple-icons"));

        let plan = topo_sort_crates(
            &crate_map,
            &[
                "nsh-icons-simple-icons".to_string(),
                "nsh-icons-kubai".to_string(),
            ],
        )
        .unwrap();
        let names: Vec<&str> = plan.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names[0], "nsh-icons-core");
        let idx_motion = names
            .iter()
            .position(|&n| n == "nsh-icons-kubai-motion")
            .unwrap();
        let idx_kubai = names.iter().position(|&n| n == "nsh-icons-kubai").unwrap();
        assert!(idx_motion < idx_kubai);

        let index_of: HashMap<&str, usize> =
            names.iter().enumerate().map(|(i, &n)| (n, i)).collect();
        for krate in &plan {
            for dep in &krate.deps {
                assert!(
                    index_of[dep.as_str()] < index_of[krate.name.as_str()],
                    "expected {dep} before {}",
                    krate.name
                );
            }
        }
    }

    #[test]
    fn summary_maps_prefixes_to_crates() {
        let root = repo_root();
        let crate_map = load_workspace_crates(&root).unwrap();
        let selected = crates_from_summary(
            &crate_map,
            &json!({ "updated": [{ "prefix": "lucide" }, { "prefix": "kubai" }, { "prefix": "tabler" }] }),
        );
        assert_eq!(
            selected,
            vec!["nsh-icons-kubai", "nsh-icons-lucide", "nsh-icons-tabler"]
        );
    }

    #[test]
    fn sparse_index_url_matches_cargo_layout() {
        assert_eq!(sparse_index_url("a"), "https://index.crates.io/1/a");
        assert_eq!(sparse_index_url("ab"), "https://index.crates.io/2/ab");
        assert_eq!(sparse_index_url("abc"), "https://index.crates.io/3/a/abc");
        assert_eq!(
            sparse_index_url("nsh-icons-core"),
            "https://index.crates.io/ns/h-/nsh-icons-core"
        );
    }

    #[test]
    fn parses_crates_io_retry_after_timestamp_and_fallback() {
        // 2026-12-18 04:00:00 GMT == 1797566400
        let now = days_from_civil(2026, 12, 18) * 86_400 + 4 * 3_600;
        let msg = "error: the remote server responded with an error (status 429 Too Many Requests): \
                   You have published too many new crates in a short period of time. \
                   Please try again after Fri, 18 Dec 2026 04:08:30 GMT or email help@crates.io";
        assert_eq!(parse_retry_after_secs(msg, now), Some(510));
        assert_eq!(rate_limit_wait_duration(msg, now), Duration::from_secs(520));
        assert_eq!(
            rate_limit_wait_duration("status 429 Too Many Requests", now),
            Duration::from_secs(615)
        );
    }

    #[test]
    fn topo_sort_prioritizes_featured_and_keeps_sharded_sets_contiguous() {
        let root = repo_root();
        let crate_map = load_workspace_crates(&root).unwrap();
        let all_names: Vec<String> = crate_map.keys().cloned().collect();
        let plan = topo_sort_crates(&crate_map, &all_names).unwrap();
        let idx = |name: &str| plan.iter().position(|c| c.name == name).unwrap();

        assert_eq!(plan[0].name, "nsh-icons-core");
        assert!(idx("nsh-icons-lucide") < idx("nsh-icons-tabler"));
        assert!(idx("nsh-icons-kubai") < idx("nsh-icons-tabler"));
        assert!(idx("nsh-icons-tabler") < idx("nsh-icons-academicons"));
        assert!(idx("nsh-icons-academicons") < idx("nsh-icons-thesvg-color-part1"));
        // Every merged sharded crate immediately follows its contiguous part shards.
        let part_re = Regex::new(r"-part\d+$").unwrap();
        let mut sharded_checked = 0usize;
        for (i, krate) in plan.iter().enumerate() {
            let part_deps: Vec<&str> = krate
                .deps
                .iter()
                .map(String::as_str)
                .filter(|d| part_re.is_match(d))
                .collect();
            if part_deps.is_empty() {
                continue;
            }
            sharded_checked += 1;
            let part_indices: Vec<usize> = part_deps.iter().map(|d| idx(d)).collect();
            let min_i = *part_indices.iter().min().unwrap();
            let max_i = *part_indices.iter().max().unwrap();
            assert_eq!(
                max_i - min_i + 1,
                part_deps.len(),
                "parts of {} must be contiguous",
                krate.name
            );
            assert_eq!(
                i,
                max_i + 1,
                "merged crate {} must immediately follow its parts",
                krate.name
            );
        }
        assert!(sharded_checked > 0);
        assert_eq!(plan.last().unwrap().name, "nsh-icons-catalog");
    }

    #[test]
    fn all_workspace_crates_pass_manifest_and_nsh_json_validation() {
        let root = repo_root();
        let crate_map = load_workspace_crates(&root).unwrap();
        let mut failures = Vec::new();
        for krate in crate_map.values() {
            let errs = validate_crate_manifest(krate).unwrap();
            if !errs.is_empty() {
                failures.push(format!("{}: {}", krate.name, errs.join("; ")));
            }
        }
        assert!(failures.is_empty(), "validation failures: {failures:?}");
    }

    #[test]
    fn detect_changed_crates_errors_on_invalid_git_ref() {
        let root = repo_root();
        let crate_map = load_workspace_crates(&root).unwrap();
        let err = detect_changed_crates(
            &crate_map,
            Some("nonexistent-review-ref-0000"),
            false,
            &root,
        );
        assert!(
            err.is_err(),
            "invalid git ref must error instead of expanding to all crates"
        );

        let unknown = topo_sort_crates(&crate_map, &["nsh-icons-lucidee".to_string()]);
        assert!(
            unknown.is_err(),
            "unknown explicit crate must error instead of succeeding empty"
        );
    }

    #[test]
    fn dry_run_report_keeps_published_empty_and_records_would_publish() {
        let report = build_publish_report(
            true,
            &[],
            &["nsh-icons-core@0.1.0".to_string()],
            &["nsh-icons-lucide@0.1.0".to_string()],
            &[],
            &[],
            &[],
        );
        assert_eq!(report["dryRun"], Value::Bool(true));
        assert!(report["published"].as_array().unwrap().is_empty());
        assert_eq!(
            report["wouldPublish"].as_array().unwrap(),
            &[json!("nsh-icons-core@0.1.0")]
        );
    }
}
