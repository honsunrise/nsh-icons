//! CLI for fetching locked publisher repositories and writing snapshots & lockfile.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::generator::compare_names;
use crate::sources::{acquire_publisher, collect_publisher, validate_source, write_snapshot};

pub fn run_cli(args: &[String], default_root: &Path) -> Result<(), String> {
    let mut manifest_path = default_root.join("collections/sources.json");
    let mut cache_dir = default_root.join("tools/collections/.cache");
    let mut lock_path = default_root.join("collections/sources.lock.json");
    let mut only: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage: collections fetch [options]\n\n\
Fetch locked publisher repositories and preserve their original SVG and license inputs.\n\n\
  --manifest FILE    Publisher recipes (default: collections/sources.json)\n\
  --cache DIR        Owned Git and compressed snapshot cache\n\
  --lock FILE        Output source-content lock (default: collections/sources.lock.json)\n\
  --only PREFIX,...  Explicitly fetch only the named collections"
                );
                return Ok(());
            }
            "--manifest" => {
                i += 1;
                manifest_path = PathBuf::from(args.get(i).ok_or("--manifest needs a value")?);
            }
            "--cache" => {
                i += 1;
                cache_dir = PathBuf::from(args.get(i).ok_or("--cache needs a value")?);
            }
            "--lock" => {
                i += 1;
                lock_path = PathBuf::from(args.get(i).ok_or("--lock needs a value")?);
            }
            "--only" => {
                i += 1;
                let val = args.get(i).ok_or("--only needs a value")?;
                only.extend(val.split(',').filter(|s| !s.is_empty()).map(String::from));
            }
            other => return Err(format!("Unknown option or missing value: {other}")),
        }
        i += 1;
    }

    let manifest: Value = serde_json::from_str(
        &fs::read_to_string(&manifest_path)
            .map_err(|e| format!("read {}: {e}", manifest_path.display()))?,
    )
    .map_err(|e| e.to_string())?;
    if manifest.get("schema").and_then(Value::as_i64) != Some(1)
        || !manifest.get("collections").is_some_and(Value::is_object)
    {
        return Err("Expected a version-1 publisher source manifest".to_string());
    }

    let collections = manifest["collections"].as_object().unwrap();
    let mut prefixes: Vec<String> = if only.is_empty() {
        collections.keys().cloned().collect()
    } else {
        only.into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    prefixes.sort_by(|a, b| compare_names(a, b));
    for prefix in &prefixes {
        let entry = collections.get(prefix).unwrap_or(&Value::Null);
        validate_source(prefix, entry)?;
    }

    let mut lock: Value = if lock_path.exists() {
        let parsed: Value = serde_json::from_str(
            &fs::read_to_string(&lock_path)
                .map_err(|e| format!("read {}: {e}", lock_path.display()))?,
        )
        .map_err(|e| e.to_string())?;
        if parsed.get("schema").and_then(Value::as_i64) != Some(1)
            || !parsed.get("collections").is_some_and(Value::is_object)
        {
            return Err("Expected a version-1 publisher source lock".to_string());
        }
        parsed
    } else {
        json!({ "schema": 1, "collections": {} })
    };

    let final_snapshots = cache_dir.join("snapshots");
    let staging_snapshots = cache_dir.join(format!("snapshots.staging-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging_snapshots);
    fs::create_dir_all(&staging_snapshots).map_err(|e| e.to_string())?;

    let mut staged: Vec<PathBuf> = Vec::new();
    let mut failures: Vec<String> = Vec::new();

    for prefix in &prefixes {
        let entry = &collections[prefix];
        let repo = entry["source"]["repository"].as_str().unwrap_or("");
        let rev = entry["source"]["revision"].as_str().unwrap_or("");
        println!("{prefix}: {repo} @ {rev}");
        let attempt = (|| -> Result<(), String> {
            let checkout = acquire_publisher(entry, &cache_dir)?;
            let snapshot = collect_publisher(prefix, entry, &checkout)?;
            let result = write_snapshot(&staging_snapshots, &snapshot)?;
            staged.push(result.file);
            let files_len = snapshot["source"]["files"]
                .as_array()
                .map_or(0, Vec::len);
            lock["collections"][prefix] = json!({
                "repository": snapshot["source"]["repository"],
                "revision": snapshot["source"]["revision"],
                "recipeSha256": snapshot["source"]["recipeSha256"],
                "snapshotSha256": result.sha256,
                "icons": result.icons,
            });
            println!("{prefix}: {} publisher icons, {files_len} recorded source files", result.icons);
            Ok(())
        })();
        if let Err(err) = attempt {
            let msg = format!("{prefix}: {err}");
            eprintln!("{msg}");
            failures.push(msg);
        }
    }

    if !failures.is_empty() {
        let _ = fs::remove_dir_all(&staging_snapshots);
        return Err(format!(
            "Publisher acquisition failed; source lock was not changed:\n{}",
            failures.join("\n")
        ));
    }

    fs::create_dir_all(&final_snapshots).map_err(|e| e.to_string())?;
    for file in staged {
        let dest = final_snapshots.join(file.file_name().unwrap());
        let _ = fs::remove_file(&dest);
        fs::rename(&file, &dest).map_err(|e| e.to_string())?;
    }
    let _ = fs::remove_dir_all(&staging_snapshots);

    if let Some(obj) = lock["collections"].as_object() {
        let mut keys: Vec<String> = obj.keys().cloned().collect();
        keys.sort_by(|a, b| compare_names(a, b));
        let mut sorted = Map::new();
        for k in keys {
            sorted.insert(k.clone(), obj[&k].clone());
        }
        lock["collections"] = Value::Object(sorted);
    }

    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = PathBuf::from(format!("{}.tmp-{}", lock_path.display(), std::process::id()));
    let mut out = serde_json::to_string_pretty(&lock).map_err(|e| e.to_string())?;
    out.push('\n');
    fs::write(&temp, out).map_err(|e| e.to_string())?;
    fs::rename(&temp, &lock_path).map_err(|e| e.to_string())?;

    println!(
        "Locked {} direct publisher snapshots in {}",
        prefixes.len(),
        lock_path.display()
    );
    Ok(())
}
