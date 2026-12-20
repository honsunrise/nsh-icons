//! Direct publisher acquisition, verification, snapshot I/O, and extraction dispatcher.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flate2::Compression;
use globset::{GlobBuilder, GlobMatcher};
use regex::Regex;
use serde_json::{Map, Value, json};
use sha1::{Digest as _, Sha1};
use ureq::ResponseExt;
use walkdir::WalkDir;

use crate::adapters;
use crate::deterministic_gzip::{gunzip, gzip_deterministic, sha256_hex};
use crate::generator::compare_names;
use crate::unpack::unpack_archive;

const RESERVED_CACHE_PATHS: &[&str] = &[".publisher-files.json", ".publisher-cache.json"];

/// ECMA-262 array index (canonical integer `0..=4294967294`, no leading zeros except `"0"`).
fn parse_js_array_index(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    let bytes = key.as_bytes();
    if bytes.is_empty() || bytes[0] == b'0' || !bytes.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = key.parse().ok()?;
    if n < u32::MAX as u64 {
        Some(n as u32)
    } else {
        None
    }
}

/// Orders object keys like ECMA-262 `OwnPropertyKeys` after a `compare_names` sort:
/// canonical array indices in ascending numeric order first, then remaining keys by `compare_names`.
pub fn compare_js_object_keys(a: &str, b: &str) -> Ordering {
    match (parse_js_array_index(a), parse_js_array_index(b)) {
        (Some(ia), Some(ib)) => ia.cmp(&ib),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => compare_names(a, b),
    }
}

/// Insertion-ordered string map matching JavaScript plain object property order.
#[derive(Clone, Debug)]
pub struct InsertionMap<V> {
    entries: Vec<(String, V)>,
    index: HashMap<String, usize>,
}

impl<V> Default for InsertionMap<V> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct InsertionEntry<'a, V> {
    map: &'a mut InsertionMap<V>,
    key: String,
}

impl<'a, V: Default> InsertionEntry<'a, V> {
    pub fn or_default(self) -> &'a mut V {
        if let Some(&idx) = self.map.index.get(&self.key) {
            return &mut self.map.entries[idx].1;
        }
        let idx = self.map.entries.len();
        self.map.index.insert(self.key.clone(), idx);
        self.map.entries.push((self.key, V::default()));
        &mut self.map.entries[idx].1
    }
}

impl<V> InsertionMap<V> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }

    pub fn insert(&mut self, key: String, value: V) -> Option<V> {
        if let Some(&idx) = self.index.get(&key) {
            return Some(std::mem::replace(&mut self.entries[idx].1, value));
        }
        let idx = self.entries.len();
        self.index.insert(key.clone(), idx);
        self.entries.push((key, value));
        None
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        self.index.get(key).map(|&idx| &self.entries[idx].1)
    }

    pub fn entry(&mut self, key: String) -> InsertionEntry<'_, V> {
        InsertionEntry { map: self, key }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    /// Reorders keys per ECMA-262 `OwnPropertyKeys`: array indices ascending, then insertion order.
    pub fn into_js_ordered_vec(self) -> Vec<(String, V)> {
        let mut numeric: Vec<(u32, String, V)> = Vec::new();
        let mut other: Vec<(String, V)> = Vec::new();
        for (k, v) in self.entries {
            if let Some(n) = parse_js_array_index(&k) {
                numeric.push((n, k, v));
            } else {
                other.push((k, v));
            }
        }
        numeric.sort_by_key(|(n, _, _)| *n);
        let mut out = Vec::with_capacity(numeric.len() + other.len());
        for (_, k, v) in numeric {
            out.push((k, v));
        }
        out.extend(other);
        out
    }
}

impl<V> IntoIterator for InsertionMap<V> {
    type Item = (String, V);
    type IntoIter = std::vec::IntoIter<(String, V)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<V> std::ops::Index<&str> for InsertionMap<V> {
    type Output = V;

    fn index(&self, key: &str) -> &Self::Output {
        let idx = self.index[key];
        &self.entries[idx].1
    }
}

#[derive(Clone, Debug)]
pub struct ExtractedIcon {
    pub svg: String,
    pub source_file: String,
    pub source_files: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ExtractedCollection {
    pub icons: BTreeMap<String, ExtractedIcon>,
    pub aliases: InsertionMap<Value>,
    pub categories: InsertionMap<Vec<String>>,
    pub info: Map<String, Value>,
}

pub trait PublisherAccess {
    fn list(&self, pattern: &str, exclude: &[String]) -> Result<Vec<String>, String>;
    fn read(&mut self, relative: &str) -> Result<Vec<u8>, String>;
}

pub fn expand_braces(pattern: &str) -> Vec<String> {
    static BRACE_RE: OnceLock<Regex> = OnceLock::new();
    let re = BRACE_RE.get_or_init(|| Regex::new(r"\{([^{}]+)\}").unwrap());
    let Some(cap) = re.captures(pattern) else {
        return vec![pattern.to_string()];
    };
    let m = cap.get(0).unwrap();
    let mut out = Vec::new();
    for part in cap[1].split(',') {
        let next = format!("{}{part}{}", &pattern[..m.start()], &pattern[m.end()..]);
        out.extend(expand_braces(&next));
    }
    out
}

fn compile_glob(pattern: &str) -> Result<Vec<GlobMatcher>, String> {
    let mut matchers = Vec::new();
    for expanded in expand_braces(pattern) {
        let glob = GlobBuilder::new(&expanded)
            .literal_separator(true)
            .build()
            .map_err(|e| format!("invalid glob {expanded:?}: {e}"))?;
        matchers.push(glob.compile_matcher());
    }
    Ok(matchers)
}

pub fn matches_glob(path: &str, pattern: &str) -> bool {
    compile_glob(pattern)
        .map(|ms| ms.iter().any(|m| m.is_match(path)))
        .unwrap_or(false)
}

pub fn matches_glob_with_excludes(path: &str, pattern: &str, exclude: &[String]) -> bool {
    matches_glob(path, pattern) && !exclude.iter().any(|ex| matches_glob(path, ex))
}

fn checked_url(value: &str) -> Result<(), String> {
    if !value.starts_with("https://") {
        return Err(format!("Not a direct HTTPS publisher URL: {value}"));
    }
    let after_scheme = &value["https://".len()..];
    let authority = after_scheme.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(format!("Not a direct HTTPS publisher URL: {value}"));
    }
    Ok(())
}

fn normalize_posix(value: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in value.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.last().is_none_or(|&x| x == "..") {
                    parts.push("..");
                } else {
                    parts.pop();
                }
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn check_publisher_path(prefix: &str, value: &str, label: &str) -> Result<(), String> {
    if value.is_empty()
        || value == "."
        || value.starts_with('/')
        || value.contains("..")
        || value.contains('\\')
    {
        return Err(format!("{prefix}: unsafe or unhashed {label}"));
    }
    let normalized = normalize_posix(value).to_lowercase();
    if normalized == ".git"
        || normalized.starts_with(".git/")
        || RESERVED_CACHE_PATHS.contains(&normalized.as_str())
    {
        return Err(format!("{prefix}: reserved {label} path: {value}"));
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct EvidenceEntry {
    path: String,
    url: String,
    sha256: String,
}

fn evidence_files(prefix: &str, source: &Value) -> Result<Vec<EvidenceEntry>, String> {
    let hex64 = Regex::new(r"^[0-9a-f]{64}$").unwrap();
    let mut files: BTreeMap<String, EvidenceEntry> = BTreeMap::new();
    if let Some(arr) = source.get("evidence").and_then(Value::as_array) {
        for file in arr {
            let url = file.get("url").and_then(Value::as_str).unwrap_or("");
            checked_url(url)?;
            let digest = file.get("sha256").and_then(Value::as_str).unwrap_or("");
            if !hex64.is_match(digest) {
                return Err(format!("{prefix}: unsafe or unhashed publisher grant file"));
            }
            let rel = file.get("path").and_then(Value::as_str).unwrap_or("");
            check_publisher_path(prefix, rel, "publisher grant file")?;
            if let Some(prev) = files.get(rel)
                && (prev.sha256 != digest || prev.url != url)
            {
                return Err(format!(
                    "{prefix}: conflicting publisher evidence for {rel}"
                ));
            }
            files.insert(
                rel.to_string(),
                EvidenceEntry {
                    path: rel.to_string(),
                    url: url.to_string(),
                    sha256: digest.to_string(),
                },
            );
        }
    }
    Ok(files.into_values().collect())
}

fn strip_non_elements(markup: &str) -> String {
    static NON_EL: OnceLock<Regex> = OnceLock::new();
    let re = NON_EL.get_or_init(|| {
        Regex::new(r"(?s)<!--.*?-->|<!\[CDATA\[.*?\]\]>|<\?.*?\?>").unwrap()
    });
    let mut value = re.replace_all(markup, "").into_owned();
    static DOCTYPE: OnceLock<Regex> = OnceLock::new();
    let dt_re = DOCTYPE.get_or_init(|| Regex::new(r"(?i)<!DOCTYPE\b").unwrap());
    if let Some(m) = dt_re.find(&value) {
        let start = m.start();
        let bytes = value.as_bytes();
        let mut idx = m.end();
        let mut subset = 0usize;
        while idx < bytes.len() {
            match bytes[idx] {
                b'[' => subset += 1,
                b']' => subset = subset.saturating_sub(1),
                b'>' if subset == 0 => {
                    idx += 1;
                    break;
                }
                _ => {}
            }
            idx += 1;
        }
        value = format!("{}{}", &value[..start], &value[idx..]);
    }
    value
}

pub fn assert_svg_document(svg: &str, source: &str) -> Result<(), String> {
    static STRUCTURAL_TAG: OnceLock<Regex> = OnceLock::new();
    let tag_re = STRUCTURAL_TAG.get_or_init(|| {
        Regex::new(r#"<(\/?)([A-Za-z][A-Za-z0-9:_.-]*)((?:[^>"']|"[^"]*"|'[^']*')*?)(\/?)>"#)
            .unwrap()
    });
    let markup = strip_non_elements(svg);
    let mut stack: Vec<String> = Vec::new();
    let mut roots = 0usize;
    let mut last = 0usize;

    for cap in tag_re.captures_iter(&markup) {
        let m = cap.get(0).unwrap();
        let outside = &markup[last..m.start()];
        if stack.is_empty() && !outside.trim().is_empty() {
            return Err(format!(
                "{source}: invalid SVG document: text outside the SVG root"
            ));
        }
        last = m.end();
        let closing = &cap[1] == "/";
        let name = &cap[2];
        let self_closing = &cap[4] == "/";
        if closing {
            if stack.pop().as_deref() != Some(name) {
                return Err(format!(
                    "{source}: invalid SVG document: mismatched </{name}>"
                ));
            }
            continue;
        }
        if stack.is_empty() {
            roots += 1;
            if name != "svg" && !name.ends_with(":svg") {
                return Err(format!(
                    "{source}: invalid SVG document: root element is <{name}>, not <svg>"
                ));
            }
        }
        if !self_closing {
            stack.push(name.to_string());
        }
    }
    if let Some(unclosed) = stack.last() {
        return Err(format!(
            "{source}: invalid SVG document: unclosed <{unclosed}>"
        ));
    }
    if !markup[last..].trim().is_empty() {
        return Err(format!(
            "{source}: invalid SVG document: text outside the SVG root"
        ));
    }
    if roots != 1 {
        return Err(format!(
            "{source}: invalid SVG document: expected one SVG root"
        ));
    }
    Ok(())
}

pub fn validate_source(prefix: &str, entry: &Value) -> Result<(), String> {
    let prefix_re = Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").unwrap();
    if !prefix_re.is_match(prefix) {
        return Err(format!("Invalid collection prefix: {prefix}"));
    }
    let source = entry
        .get("source")
        .filter(|v| v.is_object())
        .ok_or_else(|| format!("{prefix}: a publisher source is required"))?;
    let repo = source
        .get("repository")
        .and_then(Value::as_str)
        .unwrap_or("");
    checked_url(repo)?;

    let hex64 = Regex::new(r"^[0-9a-f]{64}$").unwrap();
    let hex40 = Regex::new(r"^[0-9a-f]{40}$").unwrap();
    let src_type = source
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("git");

    match src_type {
        "archive" => {
            let url = source.get("url").and_then(Value::as_str).unwrap_or("");
            checked_url(url)?;
            let digest = source.get("sha256").and_then(Value::as_str).unwrap_or("");
            let rev = source
                .get("revision")
                .and_then(Value::as_str)
                .unwrap_or("");
            let strip_ok = match source.get("stripComponents") {
                None | Some(Value::Null) => true,
                Some(v) => v.as_i64().is_some_and(|n| n >= 0),
            };
            if !hex64.is_match(digest) || rev.is_empty() || !strip_ok {
                return Err(format!(
                    "{prefix}: an archive needs its SHA-256, release identity and valid stripComponents"
                ));
            }
        }
        "files" => {
            let rev = source
                .get("revision")
                .and_then(Value::as_str)
                .unwrap_or("");
            let files = source
                .get("files")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty());
            if rev.is_empty() || files.is_none() {
                return Err(format!(
                    "{prefix}: direct files need a release identity and locked input list"
                ));
            }
            for file in files.unwrap() {
                checked_url(file.get("url").and_then(Value::as_str).unwrap_or(""))?;
                let digest = file.get("sha256").and_then(Value::as_str).unwrap_or("");
                if !hex64.is_match(digest) {
                    return Err(format!("{prefix}: unsafe or unhashed publisher file"));
                }
                check_publisher_path(
                    prefix,
                    file.get("path").and_then(Value::as_str).unwrap_or(""),
                    "publisher file",
                )?;
            }
        }
        "git" => {
            let rev = source
                .get("revision")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !hex40.is_match(rev) {
                return Err(format!(
                    "{prefix}: pin the publisher's full Git commit, not a branch or tag"
                ));
            }
        }
        _ => {
            return Err(format!(
                "{prefix}: pin the publisher's full Git commit, not a branch or tag"
            ));
        }
    }

    let evidence = evidence_files(prefix, source)?;
    if src_type == "files" {
        let mut locked: HashMap<&str, &str> = HashMap::new();
        for f in source["files"].as_array().unwrap() {
            if let (Some(p), Some(s)) = (f["path"].as_str(), f["sha256"].as_str()) {
                locked.insert(p, s);
            }
        }
        for file in &evidence {
            if let Some(&prev) = locked.get(file.path.as_str())
                && prev != file.sha256
            {
                return Err(format!(
                    "{prefix}: publisher evidence collides with a locked publisher file: {}",
                    file.path
                ));
            }
        }
    }

    if let Some(adapter) = entry.get("adapter").and_then(Value::as_str) {
        let adapter_re = Regex::new(r"^[a-z0-9-]+$").unwrap();
        if !adapter_re.is_match(adapter) {
            return Err(format!("{prefix}: invalid adapter name"));
        }
    }

    let assets = entry
        .get("assets")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| format!("{prefix}: explicit publisher asset rules are required"))?;
    let license_files = entry
        .get("licenseFiles")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| format!("{prefix}: publisher license or grant files are required"))?;

    let mut patterns: Vec<Option<&str>> = Vec::new();
    for rule in assets {
        patterns.push(rule.get("glob").and_then(Value::as_str));
    }
    for lf in license_files {
        patterns.push(lf.as_str());
    }
    if let Some(mf) = entry.get("metadataFiles").and_then(Value::as_array) {
        for f in mf {
            patterns.push(f.as_str());
        }
    }
    for pat in patterns {
        let Some(p) = pat else {
            return Err(format!("{prefix}: unsafe or missing publisher path null"));
        };
        if p.starts_with('/') || p.contains("..") || p.contains('\\') {
            return Err(format!("{prefix}: unsafe or missing publisher path {p:?}"));
        }
    }

    for file in &evidence {
        for rule in assets {
            if let Some(glob) = rule.get("glob").and_then(Value::as_str)
                && !glob.starts_with('!')
            {
                let excludes: Vec<String> = rule
                    .get("exclude")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                if matches_glob_with_excludes(&file.path, glob, &excludes) {
                    return Err(format!(
                        "{prefix}: publisher evidence collides with an asset rule: {}",
                        file.path
                    ));
                }
            }
        }
    }
    Ok(())
}

fn git_cmd(root: &Path, args: &[&str], stdin_data: Option<&str>) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(args).env("GIT_TERMINAL_PROMPT", "0");
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("spawn git: {e}"))?;
    if let Some(input) = stdin_data
        && let Some(mut stdin) = child.stdin.take()
    {
        use std::io::Write as _;
        stdin
            .write_all(input.as_bytes())
            .map_err(|e| format!("git stdin write: {e}"))?;
    }
    let output = child.wait_with_output().map_err(|e| format!("git wait: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("git {} failed ({})", args.join(" "), output.status)
        } else {
            stderr
        });
    }
    Ok(output.stdout)
}

fn git_text(root: &Path, args: &[&str], stdin_data: Option<&str>) -> Result<String, String> {
    let out = git_cmd(root, args, stdin_data)?;
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

struct TrackedBlob {
    mode: String,
    hash: String,
}

fn tracked_blob(root: &Path, revision: &str, relative: &str) -> Result<Option<TrackedBlob>, String> {
    let literal = format!(":(literal){relative}");
    let stdout = git_cmd(root, &["ls-tree", "-r", "-z", revision, "--", &literal], None)?;
    let text = String::from_utf8_lossy(&stdout);
    let re = Regex::new(r"(?s)^(\d{6}) (\w+) ([0-9a-f]+)\t(.*)$").unwrap();
    for record in text.split('\0') {
        if let Some(cap) = re.captures(record)
            && &cap[4] == relative
        {
            return Ok(Some(TrackedBlob {
                mode: cap[1].to_string(),
                hash: cap[3].to_string(),
            }));
        }
    }
    Ok(None)
}

fn tracked_evidence_bytes(root: &Path, tracked: &TrackedBlob, hash: &str) -> Result<bool, String> {
    if tracked.mode != "100644" && tracked.mode != "100755" {
        return Ok(false);
    }
    let bytes = git_cmd(root, &["cat-file", "blob", &tracked.hash], None)?;
    if bytes.starts_with(b"version https://git-lfs.github.com/spec/v1\n") {
        return Ok(false);
    }
    Ok(sha256_hex(&bytes) == hash)
}

fn check_evidence_target(root: &Path, relative: &str) -> Result<(), String> {
    let base = fs::canonicalize(root).map_err(|e| format!("canonicalize {}: {e}", root.display()))?;
    let mut current = base;
    let parts: Vec<&str> = relative.split('/').collect();
    if parts.len() <= 1 {
        return Ok(());
    }
    for part in &parts[..parts.len() - 1] {
        current.push(part);
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return Ok(());
        };
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Publisher evidence path crosses a symbolic link: {relative}"
            ));
        }
        if !meta.is_dir() {
            return Err(format!(
                "Publisher evidence path has a non-directory parent: {relative}"
            ));
        }
    }
    Ok(())
}

fn download(url: &str, file: &Path, expected: &str) -> Result<(), String> {
    checked_url(url)?;
    if file.exists()
        && let Ok(existing) = fs::read(file)
        && sha256_hex(&existing) == expected
    {
        return Ok(());
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let temporary = PathBuf::from(format!("{}.tmp-{}", file.display(), std::process::id()));
    let _ = fs::remove_file(&temporary);

    let agent = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(600)))
            .build(),
    );
    let result: Result<(), String> = (|| {
        let resp = agent
            .get(url)
            .call()
            .map_err(|e| format!("{url}: HTTP error: {e}"))?;
        let final_uri = resp.get_uri().to_string();
        checked_url(&final_uri)?;
        let mut data = Vec::new();
        resp.into_body()
            .into_reader()
            .read_to_end(&mut data)
            .map_err(|e| format!("{url}: read error: {e}"))?;
        if sha256_hex(&data) != expected {
            return Err(format!("{url}: publisher download hash mismatch"));
        }
        fs::write(&temporary, &data)
            .map_err(|e| format!("write {}: {e}", temporary.display()))?;
        fs::rename(&temporary, file).map_err(|e| format!("rename {}: {e}", file.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn sparse_checkout_patterns(entry: &Value) -> Vec<String> {
    let mut inputs: Vec<String> = Vec::new();
    if let Some(assets) = entry.get("assets").and_then(Value::as_array) {
        for rule in assets {
            if let Some(g) = rule.get("glob").and_then(Value::as_str) {
                inputs.push(g.to_string());
            }
        }
    }
    if let Some(lf) = entry.get("licenseFiles").and_then(Value::as_array) {
        for f in lf {
            if let Some(s) = f.as_str() {
                inputs.push(s.to_string());
            }
        }
    }
    if let Some(mf) = entry.get("metadataFiles").and_then(Value::as_array) {
        for f in mf {
            if let Some(s) = f.as_str() {
                inputs.push(s.to_string());
            }
        }
    }
    if let Some(ev) = entry["source"].get("evidence").and_then(Value::as_array) {
        for f in ev {
            if let Some(p) = f.get("path").and_then(Value::as_str) {
                inputs.push(p.to_string());
            }
        }
    }

    // Preserve first-seen declaration order: Git non-cone sparse-checkout evaluates
    // rules top-to-bottom where later `!` exclusions override earlier inclusions.
    let mut seen = HashSet::new();
    let mut ordered = Vec::new();
    for pat in inputs {
        for exp in expand_braces(&pat) {
            let line = if let Some(rest) = exp.strip_prefix('!') {
                format!("!/{}", rest.trim_start_matches('/'))
            } else {
                format!("/{exp}")
            };
            if seen.insert(line.clone()) {
                ordered.push(line);
            }
        }
    }
    ordered
}

pub fn select_publisher_inputs(root: &Path, entry: &Value) -> Result<(), String> {
    let ordered = sparse_checkout_patterns(entry);
    let mut stdin_text = ordered.join("\n");
    stdin_text.push('\n');
    git_cmd(
        root,
        &["sparse-checkout", "set", "--no-cone", "--stdin"],
        Some(&stdin_text),
    )?;
    Ok(())
}

fn checkout_publisher(entry: &Value, cache_root: &Path) -> Result<PathBuf, String> {
    let repository = entry["source"]["repository"]
        .as_str()
        .ok_or("missing source.repository")?;
    let revision = entry["source"]["revision"]
        .as_str()
        .ok_or("missing source.revision")?;
    let key = sha256_hex(format!("{repository}\n{revision}").as_bytes());
    let root = cache_root.join("repositories").join(key);
    if let Some(parent) = root.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    if !root.exists() {
        let status = Command::new("git")
            .args([
                "clone",
                "--filter=blob:none",
                "--no-checkout",
                "--depth=1",
                "--",
                repository,
            ])
            .arg(&root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("spawn git clone: {e}"))?;
        if !status.status.success() {
            return Err(format!(
                "git clone {repository} failed: {}",
                String::from_utf8_lossy(&status.stderr).trim()
            ));
        }
    }
    if git_text(&root, &["remote", "get-url", "origin"], None)? != repository {
        return Err(format!("Publisher cache origin mismatch: {}", root.display()));
    }
    let present = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["cat-file", "-t", revision])
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("spawn git cat-file: {e}"))?;
    if !present.status.success() {
        git_cmd(
            &root,
            &["fetch", "--depth=1", "--filter=blob:none", "origin", revision],
            None,
        )?;
    } else if String::from_utf8_lossy(&present.stdout).trim() != "commit" {
        return Err(format!(
            "Publisher revision must be a commit, not an annotated tag object: {revision}"
        ));
    }
    select_publisher_inputs(&root, entry)?;
    git_cmd(&root, &["checkout", "--detach", "--force", revision], None)?;
    if git_text(&root, &["rev-parse", "HEAD"], None)? != revision {
        return Err(format!(
            "Publisher checkout did not resolve the locked revision: {repository}"
        ));
    }
    Ok(root)
}

pub fn acquire_publisher(entry: &Value, cache_root: &Path) -> Result<PathBuf, String> {
    let source = &entry["source"];
    let evidence = evidence_files("publisher", source)?;
    let src_type = source.get("type").and_then(Value::as_str).unwrap_or("git");
    if src_type == "git" {
        let root = checkout_publisher(entry, cache_root)?;
        let revision = source["revision"].as_str().unwrap_or("");
        for file in &evidence {
            if let Some(tracked) = tracked_blob(&root, revision, &file.path)? {
                if !tracked_evidence_bytes(&root, &tracked, &file.sha256)? {
                    return Err(format!(
                        "Publisher evidence collides with a pinned Git file: {}",
                        file.path
                    ));
                }
                continue;
            }
            check_evidence_target(&root, &file.path)?;
            download(&file.url, &root.join(&file.path), &file.sha256)?;
        }
        return Ok(root);
    }

    let source_key = sha256_hex(serde_json::to_string(source).unwrap().as_bytes());
    let root = cache_root.join("downloads").join(source_key);

    if src_type == "files" {
        let mut index = BTreeMap::new();
        for file in source["files"].as_array().unwrap() {
            let rel = file["path"].as_str().unwrap();
            let url = file["url"].as_str().unwrap();
            let digest = file["sha256"].as_str().unwrap();
            download(url, &root.join(rel), digest)?;
            index.insert(rel.to_string(), digest.to_string());
        }
        for file in &evidence {
            if let Some(prev) = index.get(&file.path)
                && prev != &file.sha256
            {
                return Err(format!(
                    "Publisher evidence collides with a direct publisher file: {}",
                    file.path
                ));
            }
            download(&file.url, &root.join(&file.path), &file.sha256)?;
            index.insert(file.path.clone(), file.sha256.clone());
        }
        fs::write(
            root.join(".publisher-files.json"),
            serde_json::to_string(&index).unwrap(),
        )
        .map_err(|e| e.to_string())?;
        return Ok(root);
    }

    // Archive source
    let archive_sha = source["sha256"].as_str().unwrap();
    let archive_url = source["url"].as_str().unwrap();
    let strip = source
        .get("stripComponents")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let archive = cache_root.join("archives").join(archive_sha);
    download(archive_url, &archive, archive_sha)?;

    let meta_file = root.join(".publisher-cache.json");
    let unpacker_tag = "rust-unpack-v1";
    let reusable = fs::read_to_string(&meta_file)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .is_some_and(|m| {
            root.join(".publisher-files.json").exists()
                && m.get("archiveSha256").and_then(Value::as_str) == Some(archive_sha)
                && m.get("unpackerSha256").and_then(Value::as_str) == Some(unpacker_tag)
        });
    if !reusable {
        if root.exists() {
            fs::remove_dir_all(&root).map_err(|e| e.to_string())?;
        }
        if let Some(parent) = root.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let temp = PathBuf::from(format!("{}.tmp-{}", root.display(), std::process::id()));
        let _ = fs::remove_dir_all(&temp);
        let unpack_res = unpack_archive(&archive, &temp, strip);
        match unpack_res {
            Ok(_) => {
                if root.exists() {
                    let _ = fs::remove_dir_all(&temp);
                    return Err(format!("Incomplete publisher cache exists: {}", root.display()));
                }
                fs::rename(&temp, &root).map_err(|e| e.to_string())?;
            }
            Err(err) => {
                let _ = fs::remove_dir_all(&temp);
                return Err(err);
            }
        }
    }

    let index_file = root.join(".publisher-files.json");
    let mut index: BTreeMap<String, String> = serde_json::from_str(
        &fs::read_to_string(&index_file).map_err(|e| format!("read .publisher-files.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    for file in &evidence {
        if let Some(prev) = index.get(&file.path)
            && prev != &file.sha256
        {
            return Err(format!(
                "Publisher evidence collides with an archive member: {}",
                file.path
            ));
        }
        download(&file.url, &root.join(&file.path), &file.sha256)?;
        index.insert(file.path.clone(), file.sha256.clone());
    }
    fs::write(&index_file, serde_json::to_string(&index).unwrap()).map_err(|e| e.to_string())?;
    fs::write(
        &meta_file,
        serde_json::to_string(&json!({
            "archiveSha256": archive_sha,
            "unpackerSha256": unpacker_tag,
        }))
        .unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(root)
}

fn publisher_file(root: &Path, relative: &str) -> Result<Vec<u8>, String> {
    let base = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let file = fs::canonicalize(root.join(relative))
        .map_err(|_| format!("Publisher input escapes the checkout or is not a file: {relative}"))?;
    if !file.starts_with(&base) || !fs::metadata(&file).is_ok_and(|m| m.is_file()) {
        return Err(format!(
            "Publisher input escapes the checkout or is not a file: {relative}"
        ));
    }
    fs::read(&file).map_err(|e| format!("read {relative}: {e}"))
}

fn walk_matches(root: &Path, pattern: &str, exclude: &[String]) -> Result<Vec<String>, String> {
    let inc = compile_glob(pattern)?;
    let mut exc = Vec::new();
    for ex in exclude {
        exc.extend(compile_glob(ex)?);
    }
    let mut out = Vec::new();
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if entry.path() == root {
            continue;
        }
        let ft = entry.file_type();
        if !ft.is_file() && !ft.is_symlink() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str == ".git" || rel_str.starts_with(".git/") {
            continue;
        }
        if inc.iter().any(|m| m.is_match(&rel_str)) && !exc.iter().any(|m| m.is_match(&rel_str)) {
            out.push(rel_str);
        }
    }
    out.sort_by(|a, b| compare_names(a, b));
    Ok(out)
}

fn icon_name(relative: &str, rule: &Value) -> Result<String, String> {
    let mut name = relative.to_string();
    if let Some(strip) = rule.get("stripPrefix").and_then(Value::as_str)
        && !strip.is_empty()
    {
        if !name.starts_with(strip) {
            return Err(format!(
                "{relative}: does not start with declared prefix {strip}"
            ));
        }
        name = name[strip.len()..].to_string();
    }
    if rule.get("basename").and_then(Value::as_bool) == Some(true)
        && let Some(pos) = name.rfind('/')
    {
        name = name[pos + 1..].to_string();
    }
    if name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".svg") {
        name.truncate(name.len() - 4);
    }
    if let Some(renames) = rule.get("rename").and_then(Value::as_array) {
        for r in renames {
            let pat = r["pattern"].as_str().unwrap_or("");
            let rep = r["replacement"].as_str().unwrap_or("");
            let re = Regex::new(pat).map_err(|e| format!("invalid rename regex {pat:?}: {e}"))?;
            name = re.replace_all(&name, rep).into_owned();
        }
    }
    name = name.replace('/', "-");
    if rule.get("kebabCase").and_then(Value::as_bool) == Some(true) {
        static CAMEL: OnceLock<Regex> = OnceLock::new();
        static SEP: OnceLock<Regex> = OnceLock::new();
        let camel = CAMEL.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
        let sep = SEP.get_or_init(|| Regex::new(r"[_\s]+").unwrap());
        let s = camel.replace_all(&name, "$1-$2");
        let s = sep.replace_all(&s, "-");
        name = s.to_lowercase();
    }
    let pref = rule.get("prefix").and_then(Value::as_str).unwrap_or("");
    let suff = rule.get("suffix").and_then(Value::as_str).unwrap_or("");
    name = format!("{pref}{name}{suff}");
    if name.is_empty() || name.bytes().any(|b| b <= 0x20 || b == b'/' || b == b'\\') {
        return Err(format!("{relative}: invalid output icon name {name:?}"));
    }
    Ok(name)
}

fn sha1_git_blob_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("blob {}\0", bytes.len()).as_bytes());
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(40);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn extract_publisher(
    prefix: &str,
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    if let Some(adapter) = entry.get("adapter").and_then(Value::as_str) {
        let result = adapters::collect(adapter, entry, access)?;
        for (name, icon) in &result.icons {
            let label = if icon.source_file.is_empty() {
                name.as_str()
            } else {
                icon.source_file.as_str()
            };
            assert_svg_document(&icon.svg, &format!("{prefix}: {label}"))?;
        }
        return Ok(result);
    }

    let mut icons: BTreeMap<String, ExtractedIcon> = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    static SVG_OPEN: OnceLock<Regex> = OnceLock::new();
    let svg_open = SVG_OPEN.get_or_init(|| Regex::new(r"<svg(?:\s|>)").unwrap());

    for rule in entry["assets"].as_array().ok_or("missing assets")? {
        let glob = rule["glob"].as_str().unwrap_or("");
        let excludes: Vec<String> = rule
            .get("exclude")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let files = access.list(glob, &excludes)?;
        if files.is_empty() {
            return Err(format!("{prefix}: no publisher assets match {glob}"));
        }
        for relative in files {
            let bytes = access.read(&relative)?;
            let svg = String::from_utf8(bytes)
                .map_err(|e| format!("{prefix}: {relative}: invalid UTF-8: {e}"))?;
            if !svg_open.is_match(&svg) {
                return Err(format!(
                    "{prefix}: {relative} needs an explicit source-format adapter"
                ));
            }
            assert_svg_document(&svg, &format!("{prefix}: {relative}"))?;
            let name = icon_name(&relative, rule)?;
            if icons.contains_key(&name) {
                return Err(format!(
                    "{prefix}: duplicate source icon name {name} ({relative})"
                ));
            }
            icons.insert(
                name.clone(),
                ExtractedIcon {
                    svg,
                    source_file: relative,
                    source_files: Vec::new(),
                },
            );
            if let Some(cat) = rule.get("category").and_then(Value::as_str)
                && !cat.is_empty()
            {
                categories.entry(cat.to_string()).or_default().push(name);
            }
        }
    }

    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

struct CheckoutAccess<'a> {
    prefix: &'a str,
    root: &'a Path,
    git_source: bool,
    evidence: HashMap<String, String>,
    tracked_evidence: HashSet<String>,
    expected: HashMap<String, String>,
    symbolic: HashSet<String>,
    inputs: HashMap<String, Vec<u8>>,
    resolved: HashMap<String, Vec<u8>>,
    resolving: HashSet<String>,
    links: InsertionMap<String>,
}

impl<'a> CheckoutAccess<'a> {
    fn load_index(&mut self, specs: &[String]) -> Result<(), String> {
        let mut args: Vec<&str> = vec!["ls-files", "--stage", "-z", "--"];
        args.extend(specs.iter().map(String::as_str));
        let raw = git_cmd(self.root, &args, None)?;
        let text = String::from_utf8_lossy(&raw);
        let re = Regex::new(r"(?s)^(100644|100755|120000) ([0-9a-f]{40}) 0\t(.*)$").unwrap();
        for record in text.split('\0') {
            if let Some(cap) = re.captures(record) {
                let mode = &cap[1];
                let hash = cap[2].to_string();
                let path = cap[3].to_string();
                if mode == "120000" {
                    self.symbolic.insert(path.clone());
                }
                self.expected.insert(path, hash);
            }
        }
        Ok(())
    }

    fn include(&mut self, relative: &str, referenced: bool) -> Result<Vec<u8>, String> {
        if let Some(cached) = self.resolved.get(relative) {
            return Ok(cached.clone());
        }
        if let Some(ev_sha) = self.evidence.get(relative).cloned()
            && !self.tracked_evidence.contains(relative)
        {
            let bytes = publisher_file(self.root, relative)
                .map_err(|_| format!("{}: publisher evidence is missing: {relative}", self.prefix))?;
            if sha256_hex(&bytes) != ev_sha {
                return Err(format!(
                    "{}: modified publisher evidence: {relative}",
                    self.prefix
                ));
            }
            self.inputs.insert(relative.to_string(), bytes.clone());
            self.resolved.insert(relative.to_string(), bytes.clone());
            return Ok(bytes);
        }

        if self.git_source && referenced && !self.expected.contains_key(relative) {
            self.load_index(&[format!(":(literal){relative}")])?;
        }
        let Some(expected_hash) = self.expected.get(relative).cloned() else {
            return Err(format!(
                "{}: untracked publisher input: {relative}",
                self.prefix
            ));
        };
        if !self.resolving.insert(relative.to_string()) {
            return Err(format!(
                "{}: cyclic publisher file reference: {relative}",
                self.prefix
            ));
        }

        let res = (|| -> Result<Vec<u8>, String> {
            let file = self.root.join(relative);
            let is_sym = self.symbolic.contains(relative);
            let bytes = if is_sym {
                if fs::symlink_metadata(&file)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false)
                {
                    fs::read_link(&file)
                        .map_err(|e| format!("readlink {relative}: {e}"))?
                        .to_string_lossy()
                        .as_bytes()
                        .to_vec()
                } else {
                    fs::read(&file).map_err(|e| format!("read {relative}: {e}"))?
                }
            } else if referenced && !file.exists() {
                git_cmd(self.root, &["cat-file", "blob", &expected_hash], None)?
            } else {
                publisher_file(self.root, relative)?
            };

            let actual_hash = if self.git_source {
                sha1_git_blob_hex(&bytes)
            } else {
                sha256_hex(&bytes)
            };
            if expected_hash != actual_hash {
                let mut lfs_ok = false;
                if self.git_source
                    && let Ok(pointer) = git_text(self.root, &["cat-file", "blob", &expected_hash], None)
                {
                    let lfs_re = Regex::new(
                        r"^version https://git-lfs\.github\.com/spec/v1\noid sha256:([0-9a-f]{64})\nsize (\d+)$",
                    )
                    .unwrap();
                    if let Some(cap) = lfs_re.captures(&pointer)
                        && sha256_hex(&bytes) == &cap[1]
                        && bytes.len() == cap[2].parse::<usize>().unwrap_or(usize::MAX)
                    {
                        lfs_ok = true;
                    }
                }
                if !lfs_ok {
                    return Err(format!("{}: modified publisher input: {relative}", self.prefix));
                }
            }

            self.inputs.insert(relative.to_string(), bytes.clone());
            let mut content = bytes.clone();
            if is_sym {
                let pointer = String::from_utf8_lossy(&bytes).into_owned();
                let parent = match relative.rfind('/') {
                    Some(pos) => &relative[..pos],
                    None => "",
                };
                let joined = if parent.is_empty() {
                    pointer.clone()
                } else {
                    format!("{parent}/{pointer}")
                };
                let target = normalize_posix(&joined);
                if pointer.starts_with('/')
                    || pointer.contains('\\')
                    || target == ".."
                    || target.starts_with("../")
                {
                    return Err(format!(
                        "{}: publisher symlink escapes the repository: {relative}",
                        self.prefix
                    ));
                }
                self.links.insert(relative.to_string(), target.clone());
                content = self.include(&target, true)?;
            }
            self.resolved.insert(relative.to_string(), content.clone());
            Ok(content)
        })();

        self.resolving.remove(relative);
        res
    }
}

impl PublisherAccess for CheckoutAccess<'_> {
    fn list(&self, pattern: &str, exclude: &[String]) -> Result<Vec<String>, String> {
        walk_matches(self.root, pattern, exclude)
    }

    fn read(&mut self, relative: &str) -> Result<Vec<u8>, String> {
        self.include(relative, false)
    }
}

pub fn collect_publisher(prefix: &str, entry: &Value, root: &Path) -> Result<Value, String> {
    validate_source(prefix, entry)?;
    let src_type = entry["source"]
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("git");
    let git_source = src_type == "git";
    let evidence_vec = evidence_files(prefix, &entry["source"])?;
    let evidence: HashMap<String, String> = evidence_vec
        .iter()
        .map(|e| (e.path.clone(), e.sha256.clone()))
        .collect();

    let mut access = CheckoutAccess {
        prefix,
        root,
        git_source,
        evidence: evidence.clone(),
        tracked_evidence: HashSet::new(),
        expected: HashMap::new(),
        symbolic: HashSet::new(),
        inputs: HashMap::new(),
        resolved: HashMap::new(),
        resolving: HashSet::new(),
        links: InsertionMap::new(),
    };

    if git_source {
        let revision = entry["source"]["revision"].as_str().unwrap_or("");
        if git_text(root, &["rev-parse", "HEAD"], None)? != revision {
            return Err(format!("{prefix}: wrong publisher checkout"));
        }
        let unchanged = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["diff", "--cached", "--quiet", revision])
            .env("GIT_TERMINAL_PROMPT", "0")
            .status()
            .map_err(|e| format!("spawn git diff: {e}"))?;
        if !unchanged.success() {
            return Err(format!("{prefix}: publisher index differs from the pinned commit"));
        }

        let mut patterns: Vec<String> = Vec::new();
        for rule in entry["assets"].as_array().unwrap() {
            if let Some(g) = rule["glob"].as_str() {
                patterns.push(g.to_string());
            }
        }
        for lf in entry["licenseFiles"].as_array().unwrap() {
            if let Some(s) = lf.as_str() {
                patterns.push(s.to_string());
            }
        }
        if let Some(mf) = entry.get("metadataFiles").and_then(Value::as_array) {
            for f in mf {
                if let Some(s) = f.as_str() {
                    patterns.push(s.to_string());
                }
            }
        }
        let specs: Vec<String> = patterns
            .iter()
            .flat_map(|p| expand_braces(p))
            .map(|p| {
                if let Some(rest) = p.strip_prefix('!') {
                    format!(":(exclude,glob){}", rest.trim_start_matches('/'))
                } else {
                    format!(":(glob){p}")
                }
            })
            .collect();
        access.load_index(&specs)?;

        for (rel, hash) in &evidence {
            if let Some(tracked) = tracked_blob(root, revision, rel)? {
                if !tracked_evidence_bytes(root, &tracked, hash)? {
                    return Err(format!(
                        "{prefix}: publisher evidence collides with a pinned Git file: {rel}"
                    ));
                }
                access.load_index(&[format!(":(literal){rel}")])?;
                access.tracked_evidence.insert(rel.clone());
            }
        }

        let require_complete = |pattern: &str, exclude: &[String]| -> Result<(), String> {
            let mut matched = BTreeSet::new();
            for file in access.expected.keys().chain(access.evidence.keys()) {
                if matches_glob_with_excludes(file, pattern, exclude) {
                    matched.insert(file.clone());
                }
            }
            for rel in matched {
                let meta = fs::symlink_metadata(root.join(&rel))
                    .map_err(|_| format!("{prefix}: publisher input is missing: {rel}"))?;
                let ft = meta.file_type();
                if !ft.is_file() && !ft.is_symlink() {
                    return Err(format!("{prefix}: publisher input is not a file: {rel}"));
                }
            }
            Ok(())
        };

        for rule in entry["assets"].as_array().unwrap() {
            let glob = rule["glob"].as_str().unwrap_or("");
            if glob.starts_with('!') {
                continue;
            }
            let excludes: Vec<String> = rule
                .get("exclude")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            require_complete(glob, &excludes)?;
        }
        for lf in entry["licenseFiles"].as_array().unwrap() {
            require_complete(lf.as_str().unwrap_or(""), &[])?;
        }
        if let Some(mf) = entry.get("metadataFiles").and_then(Value::as_array) {
            for f in mf {
                require_complete(f.as_str().unwrap_or(""), &[])?;
            }
        }
    } else {
        let index: BTreeMap<String, String> = serde_json::from_str(
            &fs::read_to_string(root.join(".publisher-files.json"))
                .map_err(|e| format!("{prefix}: read .publisher-files.json: {e}"))?,
        )
        .map_err(|e| e.to_string())?;
        for (file, hash) in &index {
            let cached = root.join(file);
            if !cached.exists() {
                return Err(format!("{prefix}: cached publisher input is missing: {file}"));
            }
            let bytes = fs::read(&cached).map_err(|e| e.to_string())?;
            if sha256_hex(&bytes) != *hash {
                return Err(format!("{prefix}: cached publisher input changed: {file}"));
            }
            access.expected.insert(file.clone(), hash.clone());
        }
    }

    let result = extract_publisher(prefix, entry, &mut access)?;
    if result.icons.is_empty() {
        return Err(format!("{prefix}: publisher produced no icons"));
    }
    for (name, icon) in &result.icons {
        if name.is_empty() || name.bytes().any(|b| b <= 0x20 || b == b'/' || b == b'\\') {
            return Err(format!("{prefix}: invalid converted publisher icon {name:?}"));
        }
        if !access.inputs.contains_key(&icon.source_file) {
            return Err(format!("{prefix}: {name} has an unrecorded publisher input"));
        }
        for sf in &icon.source_files {
            if !access.inputs.contains_key(sf) {
                return Err(format!("{prefix}: {name} has an unrecorded publisher input"));
            }
        }
    }

    let mut extra_patterns: Vec<String> = entry["licenseFiles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect();
    if let Some(mf) = entry.get("metadataFiles").and_then(Value::as_array) {
        extra_patterns.extend(mf.iter().filter_map(Value::as_str).map(String::from));
    }
    for pat in extra_patterns {
        let files = walk_matches(root, &pat, &[])?;
        if files.is_empty() {
            return Err(format!("{prefix}: missing declared publisher input {pat}"));
        }
        for rel in files {
            access.include(&rel, false)?;
        }
    }

    let mut ev_keys: Vec<String> = evidence.keys().cloned().collect();
    ev_keys.sort_by(|a, b| compare_names(a, b));
    for rel in ev_keys {
        let tracked = access.tracked_evidence.contains(&rel);
        access.include(&rel, tracked)?;
    }

    let mut ordered_inputs: Vec<(String, Vec<u8>)> = access.inputs.into_iter().collect();
    ordered_inputs.sort_by(|a, b| compare_names(&a.0, &b.0));

    let mut info_obj = entry
        .get("info")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("name".to_string(), Value::String(prefix.to_string()));
            m
        });
    for (k, v) in result.info {
        info_obj.insert(k, v);
    }

    let mut source_obj = entry["source"].as_object().cloned().unwrap_or_default();
    let recipe_sha = sha256_hex(serde_json::to_string(entry).unwrap().as_bytes());
    source_obj.insert("recipeSha256".to_string(), Value::String(recipe_sha));
    let files_json: Vec<Value> = ordered_inputs
        .iter()
        .map(|(file, bytes)| {
            json!({
                "file": file,
                "sha256": sha256_hex(bytes),
                "bytes": bytes.len(),
            })
        })
        .collect();
    source_obj.insert("files".to_string(), Value::Array(files_json));
    if !access.links.is_empty() {
        let links_map: Map<String, Value> = access
            .links
            .into_js_ordered_vec()
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        source_obj.insert("links".to_string(), Value::Object(links_map));
    }

    let mut icons_sorted: Vec<(&String, &ExtractedIcon)> = result.icons.iter().collect();
    icons_sorted.sort_by(|a, b| compare_js_object_keys(a.0, b.0));
    let mut icons_obj = Map::new();
    for (name, icon) in icons_sorted {
        let mut obj = Map::new();
        obj.insert("svg".to_string(), Value::String(icon.svg.clone()));
        obj.insert(
            "sourceFile".to_string(),
            Value::String(icon.source_file.clone()),
        );
        if !icon.source_files.is_empty() {
            obj.insert(
                "sourceFiles".to_string(),
                Value::Array(
                    icon.source_files
                        .iter()
                        .map(|s| Value::String(s.clone()))
                        .collect(),
                ),
            );
        }
        icons_obj.insert(name.clone(), Value::Object(obj));
    }

    let aliases_obj: Map<String, Value> = result.aliases.into_js_ordered_vec().into_iter().collect();
    let cats_obj: Map<String, Value> = result
        .categories
        .into_js_ordered_vec()
        .into_iter()
        .map(|(k, v)| (k, Value::Array(v.into_iter().map(Value::String).collect())))
        .collect();
    let inputs_obj: Map<String, Value> = ordered_inputs
        .into_iter()
        .map(|(file, bytes)| (file, Value::String(BASE64.encode(&bytes))))
        .collect();

    Ok(json!({
        "schema": 1,
        "prefix": prefix,
        "recipe": entry,
        "info": Value::Object(info_obj),
        "source": Value::Object(source_obj),
        "icons": Value::Object(icons_obj),
        "aliases": Value::Object(aliases_obj),
        "categories": Value::Object(cats_obj),
        "inputs": Value::Object(inputs_obj),
    }))
}

pub struct SnapshotWriteResult {
    pub file: PathBuf,
    pub sha256: String,
    pub icons: usize,
}

pub fn write_snapshot(directory: &Path, snapshot: &Value) -> Result<SnapshotWriteResult, String> {
    fs::create_dir_all(directory).map_err(|e| format!("mkdir {}: {e}", directory.display()))?;
    let prefix = snapshot["prefix"].as_str().ok_or("snapshot missing prefix")?;
    let file = directory.join(format!("{prefix}.json.gz"));
    let mut raw = serde_json::to_string(snapshot).map_err(|e| e.to_string())?;
    raw.push('\n');
    let raw_bytes = raw.into_bytes();
    let gz = gzip_deterministic(&raw_bytes, Compression::best())?;
    let temporary = PathBuf::from(format!("{}.tmp-{}", file.display(), std::process::id()));
    fs::write(&temporary, &gz).map_err(|e| format!("write {}: {e}", temporary.display()))?;
    fs::rename(&temporary, &file).map_err(|e| format!("rename {}: {e}", file.display()))?;
    let icons = snapshot["icons"].as_object().map_or(0, |m| m.len());
    Ok(SnapshotWriteResult {
        file,
        sha256: sha256_hex(&raw_bytes),
        icons,
    })
}

pub fn read_snapshot(
    directory: &Path,
    prefix: &str,
    entry: &Value,
    lock: Option<&Value>,
) -> Result<(Value, Vec<u8>), String> {
    let gz_path = directory.join(format!("{prefix}.json.gz"));
    let gz_bytes = fs::read(&gz_path).map_err(|e| format!("read {}: {e}", gz_path.display()))?;
    let raw = gunzip(&gz_bytes)?;
    let recipe_sha = sha256_hex(serde_json::to_string(entry).unwrap().as_bytes());
    let lock_snap_sha = lock
        .and_then(|l| l.get("snapshotSha256"))
        .and_then(Value::as_str);
    let lock_recipe_sha = lock
        .and_then(|l| l.get("recipeSha256"))
        .and_then(Value::as_str);
    if lock_snap_sha != Some(sha256_hex(&raw).as_str()) || lock_recipe_sha != Some(recipe_sha.as_str())
    {
        return Err(format!(
            "{prefix}: publisher snapshot does not match its source-content lock"
        ));
    }

    let snapshot: Value =
        serde_json::from_slice(&raw).map_err(|e| format!("{prefix}: invalid snapshot JSON: {e}"))?;
    if snapshot.get("schema").and_then(Value::as_i64) != Some(1)
        || snapshot.get("prefix").and_then(Value::as_str) != Some(prefix)
        || snapshot["source"].get("repository") != entry["source"].get("repository")
        || snapshot["source"].get("revision") != entry["source"].get("revision")
        || snapshot["source"].get("recipeSha256").and_then(Value::as_str)
            != Some(recipe_sha.as_str())
    {
        return Err(format!(
            "{prefix}: publisher snapshot does not match the locked source recipe"
        ));
    }

    let inputs = snapshot["inputs"]
        .as_object()
        .ok_or_else(|| format!("{prefix}: snapshot missing inputs"))?;
    for file_entry in snapshot["source"]["files"]
        .as_array()
        .ok_or_else(|| format!("{prefix}: snapshot missing source.files"))?
    {
        let file = file_entry["file"].as_str().unwrap_or("");
        let expected = file_entry["sha256"].as_str().unwrap_or("");
        let b64 = inputs.get(file).and_then(Value::as_str).unwrap_or("");
        let bytes = BASE64
            .decode(b64)
            .map_err(|e| format!("{prefix}: invalid base64 for {file}: {e}"))?;
        if sha256_hex(&bytes) != expected {
            return Err(format!("{prefix}: publisher input hash mismatch: {file}"));
        }
    }

    if let Some(ev_arr) = entry["source"].get("evidence").and_then(Value::as_array) {
        let files_arr = snapshot["source"]["files"].as_array().unwrap();
        for ev in ev_arr {
            let path = ev["path"].as_str().unwrap_or("");
            let expected = ev["sha256"].as_str().unwrap_or("");
            let recorded = files_arr
                .iter()
                .find(|f| f.get("file").and_then(Value::as_str) == Some(path));
            let b64 = inputs.get(path).and_then(Value::as_str).unwrap_or("");
            let bytes = BASE64.decode(b64).unwrap_or_default();
            if recorded.and_then(|r| r["sha256"].as_str()) != Some(expected)
                || sha256_hex(&bytes) != expected
            {
                return Err(format!("{prefix}: publisher evidence is not recorded: {path}"));
            }
        }
    }

    if let Some(icons) = snapshot["icons"].as_object() {
        for (name, icon) in icons {
            if let Some(sf) = icon.get("sourceFile").and_then(Value::as_str)
                && !inputs.contains_key(sf)
            {
                return Err(format!("{prefix}: {name} has no recorded publisher input"));
            }
            if let Some(sfs) = icon.get("sourceFiles").and_then(Value::as_array) {
                for sf in sfs {
                    if let Some(s) = sf.as_str()
                        && !inputs.contains_key(s)
                    {
                        return Err(format!("{prefix}: {name} has no recorded publisher input"));
                    }
                }
            }
        }
    }

    Ok((snapshot, raw))
}
