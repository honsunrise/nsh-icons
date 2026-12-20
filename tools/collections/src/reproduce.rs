//! Offline verifier for GPL source-bearing collection packages.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::deterministic_gzip::{gunzip, sha256_hex};
use crate::generator::{
    CollectionRecord, RECORD_LEN, build_collection_data, category_sets_source, compare_names,
    ident, pack_shard, partition_records,
};
use crate::shard_verify::shard_matches_records;
use crate::sources::{PublisherAccess, extract_publisher, matches_glob_with_excludes};

const DATA_FILES: [&str; 3] = ["data/index.bin", "data/names.bin", "data/payload.bin"];

fn read_bytes(file: &Path, description: &str) -> Result<Vec<u8>, String> {
    fs::read(file).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("{description} is missing: {}", file.display())
        } else {
            format!("read {}: {e}", file.display())
        }
    })
}

fn read_text(file: &Path, description: &str) -> Result<String, String> {
    let bytes = read_bytes(file, description)?;
    String::from_utf8(bytes).map_err(|e| format!("{description} invalid UTF-8: {e}"))
}

fn package_fields(directory: &Path) -> Option<(Option<String>, Option<String>)> {
    let manifest = directory.join("Cargo.toml");
    let source = fs::read_to_string(&manifest).ok()?;
    let name_re = Regex::new(r#"(?m)^name\s*=\s*"([^"]+)"\s*$"#).unwrap();
    let ver_re = Regex::new(r#"(?m)^version\s*=\s*"([^"]+)"\s*$"#).unwrap();
    let name = name_re.captures(&source).map(|c| c[1].to_string());
    let ver = ver_re.captures(&source).map(|c| c[1].to_string());
    Some((name, ver))
}

fn category_sets_declaration(source: &str, file: &Path) -> Result<String, String> {
    let re = Regex::new(r"(?m)^const CATEGORY_SETS: &\[&\[&str\]\] = &\[.*\];$").unwrap();
    let decls: Vec<&str> = re.find_iter(source).map(|m| m.as_str()).collect();
    if decls.len() != 1 {
        return Err(format!(
            "{}: expected exactly one CATEGORY_SETS declaration, found {}",
            file.display(),
            decls.len()
        ));
    }
    Ok(decls[0].to_string())
}

fn verify_category_sets(
    directory: &Path,
    label: &str,
    category_sets: &[Vec<String>],
) -> Result<(), String> {
    let file = directory.join("src/lib.rs");
    let source = read_text(&file, &format!("{label} src/lib.rs"))?;
    if category_sets_declaration(&source, &file)? != category_sets_source(category_sets) {
        return Err(format!(
            "{label}: {} category sets do not match the publisher-source reproduction",
            file.display()
        ));
    }
    Ok(())
}

fn verify_data(
    directory: &Path,
    label: &str,
    records: &[CollectionRecord],
    category_sets: &[Vec<String>],
) -> Result<(), String> {
    let packed = pack_shard(records, category_sets)?;
    let actual_index = read_bytes(&directory.join(DATA_FILES[0]), &format!("{label} {}", DATA_FILES[0]))?;
    let actual_names = read_bytes(&directory.join(DATA_FILES[1]), &format!("{label} {}", DATA_FILES[1]))?;
    let actual_payload = read_bytes(&directory.join(DATA_FILES[2]), &format!("{label} {}", DATA_FILES[2]))?;

    let exact = actual_index == packed.index
        && actual_names == packed.names
        && actual_payload == packed.payload;
    if !exact && !shard_matches_records(&actual_index, &actual_names, &actual_payload, records) {
        if actual_names != packed.names {
            return Err(format!(
                "{label}: {} does not match the publisher-source reproduction",
                DATA_FILES[1]
            ));
        }
        return Err(format!(
            "{label}: {} does not match the publisher-source reproduction",
            DATA_FILES[2]
        ));
    }
    verify_category_sets(directory, label, category_sets)
}

fn part_references(source: &str, file: &Path) -> Result<Vec<String>, String> {
    let re = Regex::new(r"(?s)const PARTS: &\[&Collection\] = &\[(.*?)\];").unwrap();
    let blocks: Vec<regex::Captures> = re.captures_iter(source).collect();
    if blocks.len() != 1 {
        return Err(format!(
            "{}: expected exactly one PARTS declaration, found {}",
            file.display(),
            blocks.len()
        ));
    }
    let entry_re = Regex::new(r"^&::([A-Za-z_][A-Za-z0-9_]*)::COLLECTION,?$").unwrap();
    let mut out = Vec::new();
    for line in blocks[0][1].lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cap = entry_re
            .captures(trimmed)
            .ok_or_else(|| format!("{}: unexpected PARTS entry {trimmed:?}", file.display()))?;
        out.push(cap[1].to_string());
    }
    Ok(out)
}

fn find_package_directory(name: &str, roots: &[PathBuf]) -> Result<Option<PathBuf>, String> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            if dir_name != name && !dir_name.starts_with(&format!("{name}-")) {
                continue;
            }
            let path = entry.path();
            if seen.insert(path.clone()) {
                candidates.push(path);
            }
        }
    }
    let matching: Vec<PathBuf> = candidates
        .into_iter()
        .filter(|dir| {
            package_fields(dir)
                .and_then(|(n, _)| n)
                .as_deref()
                == Some(name)
        })
        .collect();
    let exact: Vec<PathBuf> = matching
        .iter()
        .filter(|dir| dir.file_name().and_then(|n| n.to_str()) == Some(name))
        .cloned()
        .collect();
    let selected = if !exact.is_empty() { exact } else { matching };
    if selected.len() > 1 {
        let joined = selected
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!("Multiple directories claim to contain {name}: {joined}"));
    }
    Ok(selected.into_iter().next())
}

struct OfflineAccess {
    source_root: PathBuf,
    files: HashMap<String, String>,
    links: HashMap<String, String>,
}

impl OfflineAccess {
    fn read_checked(&self, file: &str, seen: &mut HashSet<String>) -> Result<Vec<u8>, String> {
        let Some(expected) = self.files.get(file) else {
            return Err(format!("Unrecorded publisher input: {file}"));
        };
        if !seen.insert(file.to_string()) {
            return Err(format!("Cyclic publisher reference: {file}"));
        }
        let bytes = read_bytes(
            &self.source_root.join("publisher").join(file),
            &format!("publisher input {file}"),
        )?;
        if sha256_hex(&bytes) != *expected {
            return Err(format!("Changed publisher input: {file}"));
        }
        if let Some(target) = self.links.get(file) {
            return self.read_checked(target, seen);
        }
        Ok(bytes)
    }
}

impl PublisherAccess for OfflineAccess {
    fn list(&self, pattern: &str, exclude: &[String]) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = self
            .files
            .keys()
            .filter(|f| matches_glob_with_excludes(f, pattern, exclude))
            .cloned()
            .collect();
        out.sort_by(|a, b| compare_names(a, b));
        Ok(out)
    }

    fn read(&mut self, relative: &str) -> Result<Vec<u8>, String> {
        let mut seen = HashSet::new();
        self.read_checked(relative, &mut seen)
    }
}

pub fn run_cli(args: &[String]) -> Result<(), String> {
    let mut root_arg: Option<String> = None;
    let mut parts_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage: cargo run --manifest-path source/tools/collections/Cargo.toml --locked -- reproduce [ROOT] [--parts DIR]\n\n\
Verify generated collection data against the bundled publisher inputs.\n\n\
  ROOT        Unpacked package directory (default: .)\n\
  --parts DIR Directory containing the extracted data packages of a merged collection\n\
  -h, --help  Show this help."
                );
                return Ok(());
            }
            "--parts" => {
                i += 1;
                let v = args.get(i).ok_or("--parts needs a directory")?;
                if v.starts_with('-') {
                    return Err("--parts needs a directory".to_string());
                }
                parts_arg = Some(v.clone());
            }
            other if other.starts_with('-') => return Err(format!("unknown argument: {other}")),
            other => {
                if root_arg.is_none() {
                    root_arg = Some(other.to_string());
                } else {
                    return Err(format!("unexpected argument: {other}"));
                }
            }
        }
        i += 1;
    }

    let root = {
        let p = PathBuf::from(root_arg.as_deref().unwrap_or("."));
        if p.is_absolute() {
            p
        } else {
            std::env::current_dir().map_err(|e| e.to_string())?.join(p)
        }
    };
    let parts_root = parts_arg.map(|p| {
        let pb = PathBuf::from(p);
        if pb.is_absolute() {
            pb
        } else {
            std::env::current_dir().unwrap().join(pb)
        }
    });

    let source_root = root.join("source");
    let settings: Value = serde_json::from_str(&read_text(
        &source_root.join("reproduction.json"),
        "reproduction.json (is this an extracted generated package?)",
    )?)
    .map_err(|e| e.to_string())?;

    let part_index: Option<usize> = match settings.get("part") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64() {
            Some(n) if n >= 1 => Some(n as usize),
            _ => return Err(format!("Invalid recorded part index: {v}")),
        },
    };

    let snap_rel = settings["snapshot"]
        .as_str()
        .ok_or("reproduction.json missing snapshot")?;
    let snap_sha = settings["snapshotSha256"]
        .as_str()
        .ok_or("reproduction.json missing snapshotSha256")?;
    let max_data_bytes = settings["maxDataBytes"]
        .as_u64()
        .ok_or("reproduction.json missing maxDataBytes")? as usize;

    let compressed = read_bytes(&source_root.join(snap_rel), "source snapshot")?;
    if sha256_hex(&compressed) != snap_sha {
        return Err("Source snapshot hash mismatch".to_string());
    }
    let snapshot: Value =
        serde_json::from_slice(&gunzip(&compressed)?).map_err(|e| e.to_string())?;
    let files_arr = snapshot["source"]["files"]
        .as_array()
        .ok_or("Source snapshot has no publisher file list")?;

    let mut files: HashMap<String, String> = HashMap::new();
    for entry in files_arr {
        if let (Some(f), Some(s)) = (entry["file"].as_str(), entry["sha256"].as_str()) {
            files.insert(f.to_string(), s.to_string());
        }
    }
    let mut links: HashMap<String, String> = HashMap::new();
    if let Some(link_obj) = snapshot["source"].get("links").and_then(Value::as_object) {
        for (k, v) in link_obj {
            if let Some(target) = v.as_str() {
                links.insert(k.clone(), target.to_string());
            }
        }
    }

    let mut access = OfflineAccess {
        source_root: source_root.clone(),
        files,
        links,
    };
    let all_files: Vec<String> = access.files.keys().cloned().collect();
    for file in &all_files {
        access.read(file)?;
    }

    let prefix = snapshot["prefix"].as_str().ok_or("snapshot missing prefix")?;
    let extracted = extract_publisher(prefix, &snapshot["recipe"], &mut access)?;

    let mut icons_obj = Map::new();
    for (name, icon) in extracted.icons {
        let mut obj = Map::new();
        obj.insert("svg".to_string(), Value::String(icon.svg));
        obj.insert("sourceFile".to_string(), Value::String(icon.source_file));
        if !icon.source_files.is_empty() {
            obj.insert(
                "sourceFiles".to_string(),
                Value::Array(icon.source_files.into_iter().map(Value::String).collect()),
            );
        }
        icons_obj.insert(name, Value::Object(obj));
    }
    let mut info_obj = snapshot["recipe"]
        .get("info")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (k, v) in extracted.info {
        info_obj.insert(k, v);
    }
    let mut inputs_obj = Map::new();
    for meta_file in ["data/simple-icons.json", "src/data/icons.json"] {
        if access.files.contains_key(meta_file) {
            let bytes = access.read(meta_file)?;
            inputs_obj.insert(meta_file.to_string(), Value::String(BASE64.encode(&bytes)));
        }
    }
    let rebuilt = json!({
        "schema": snapshot["schema"],
        "prefix": prefix,
        "recipe": snapshot["recipe"],
        "source": snapshot["source"],
        "info": Value::Object(info_obj),
        "inputs": Value::Object(inputs_obj),
        "icons": Value::Object(icons_obj),
        "aliases": Value::Object(extracted.aliases.into_iter().collect()),
        "categories": Value::Object(
            extracted
                .categories
                .into_iter()
                .map(|(k, v)| (k, Value::Array(v.into_iter().map(Value::String).collect())))
                .collect()
        ),
    });

    let mut excluded_icons = BTreeMap::new();
    if let Some(ex) = settings.get("excludedIcons").and_then(Value::as_object) {
        for (k, v) in ex {
            excluded_icons.insert(k.clone(), v.clone());
        }
    }
    let data = build_collection_data(&rebuilt, &excluded_icons)?;
    let shards = partition_records(&data.records, max_data_bytes)?;
    let fields = package_fields(&root);
    let package_name = fields.as_ref().and_then(|(n, _)| n.clone());

    if let Some(part) = part_index {
        let Some(records) = shards.get(part - 1) else {
            return Err(format!(
                "Recorded data shard {part} does not exist; the publisher source produced {}",
                shards.len()
            ));
        };
        let label = package_name.as_deref().unwrap_or(prefix);
        verify_data(&root, label, records, &data.category_sets)?;
    } else {
        if shards.len() < 2 {
            return Err(format!(
                "Merged package reproduction produced {} data shard(s); expected at least two",
                shards.len()
            ));
        }
        let pkg_name = package_name
            .ok_or_else(|| format!("{}: merged package Cargo.toml needs a package name", root.display()))?;
        let pkg_version = fields
            .as_ref()
            .and_then(|(_, v)| v.clone())
            .ok_or_else(|| format!("{}: merged package Cargo.toml needs a version", root.display()))?;

        let part_names: Vec<String> = (1..=shards.len())
            .map(|idx| format!("{pkg_name}-part{idx}"))
            .collect();
        let expected: Vec<String> = (1..=shards.len())
            .map(|idx| format!("nsh_icons_{}_part{idx}", ident(prefix)))
            .collect();
        let lib_path = root.join("src/lib.rs");
        let actual = part_references(&read_text(&lib_path, "merged src/lib.rs")?, &lib_path)?;
        if expected != actual {
            let exp_s = expected
                .iter()
                .map(|r| format!("&::{r}::COLLECTION"))
                .collect::<Vec<_>>()
                .join(", ");
            let act_s = if actual.is_empty() {
                "(none)".to_string()
            } else {
                actual
                    .iter()
                    .map(|r| format!("&::{r}::COLLECTION"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            return Err(format!(
                "Merged package PARTS references do not match the reproduced shard order.\nExpected: {exp_s}\nActual:   {act_s}"
            ));
        }

        let search_roots: Vec<PathBuf> = match parts_root {
            Some(pr) => vec![pr],
            None => {
                let parent = root.parent().unwrap_or(&root);
                vec![
                    parent.to_path_buf(),
                    parent.join(format!("{pkg_name}-parts")),
                    root.join("parts"),
                    root.join("source/parts"),
                ]
            }
        };

        let mut directories: Vec<Option<PathBuf>> = Vec::with_capacity(part_names.len());
        for name in &part_names {
            directories.push(find_package_directory(name, &search_roots)?);
        }
        let missing: Vec<&str> = part_names
            .iter()
            .enumerate()
            .filter(|(i, _)| directories[*i].is_none())
            .map(|(_, n)| n.as_str())
            .collect();
        if !missing.is_empty() {
            let sibling = root
                .parent()
                .unwrap_or(&root)
                .join(&part_names[0]);
            let searched = search_roots
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let part_nums = (1..=part_names.len())
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            return Err(format!(
                "Merged package verification needs its generated part packages.\n\
Missing: {}\n\
Expected part packages: {}\n\
Searched: {}\n\n\
A merged package contains no icon data of its own, so reporting success without\n\
the data packages would not verify any icon data.\n\
In a repository checkout the part packages are sibling directories, for example\n\
{}.\n\
For an independently unpacked published crate, extract every part .crate into one\n\
directory and pass it with --parts:\n\
  mkdir -p ../{pkg_name}-parts\n\
  for part in {part_nums}; do\n\
    name=\"{pkg_name}-part${{part}}\"\n\
    curl -fsSL \"https://crates.io/api/v1/crates/${{name}}/{pkg_version}/download\" -o \"../{pkg_name}-parts/${{name}}.crate\"\n\
    tar -xzf \"../{pkg_name}-parts/${{name}}.crate\" -C \"../{pkg_name}-parts\"\n\
  done\n\
  cargo run --manifest-path source/tools/collections/Cargo.toml --locked -- reproduce . --parts ../{pkg_name}-parts",
                missing.join(", "),
                part_names.join(", "),
                if searched.is_empty() { "(none)" } else { &searched },
                sibling.display(),
            ));
        }

        let dirs: Vec<PathBuf> = directories.into_iter().map(Option::unwrap).collect();
        let mut offset = 0usize;
        let mut part_slices: Vec<Option<Vec<CollectionRecord>>> = Vec::with_capacity(dirs.len());
        for (idx, dir) in dirs.iter().enumerate() {
            let i_bytes = read_bytes(&dir.join(DATA_FILES[0]), &format!("{} {}", part_names[idx], DATA_FILES[0]))?;
            let n_bytes = read_bytes(&dir.join(DATA_FILES[1]), &format!("{} {}", part_names[idx], DATA_FILES[1]))?;
            let p_bytes = read_bytes(&dir.join(DATA_FILES[2]), &format!("{} {}", part_names[idx], DATA_FILES[2]))?;
            if i_bytes.len() % RECORD_LEN != 0
                || i_bytes.len() + n_bytes.len() + p_bytes.len() > max_data_bytes
            {
                part_slices.push(None);
                continue;
            }
            let count = i_bytes.len() / RECORD_LEN;
            if offset + count > data.records.len() {
                part_slices.push(None);
                continue;
            }
            part_slices.push(Some(data.records[offset..offset + count].to_vec()));
            offset += count;
        }
        let use_committed =
            part_slices.iter().all(Option::is_some) && offset == data.records.len();
        let expected_shards: Vec<Vec<CollectionRecord>> = if use_committed {
            part_slices.into_iter().map(Option::unwrap).collect()
        } else {
            shards.clone()
        };
        for (idx, records) in expected_shards.iter().enumerate() {
            verify_data(&dirs[idx], &part_names[idx], records, &data.category_sets)?;
        }
    }

    let shard_summary = match part_index {
        None => format!("{} data shards in part packages", shards.len()),
        Some(p) => format!("data shard {p} of {}", shards.len()),
    };
    println!(
        "Verified {prefix}: {} icons from {} original publisher files; {shard_summary}",
        data.stats.icons,
        access.files.len()
    );
    Ok(())
}
