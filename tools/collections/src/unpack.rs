//! Safe, deterministic unpacker for publisher archives (`.zip`, `.tar.gz`/`.tgz`, `.tar`).
//! Rejects symlinks, hardlinks, device nodes, absolute paths, `..` traversal,
//! reserved cache metadata names, and duplicate members. Writes `.publisher-files.json`.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

use crate::deterministic_gzip::sha256_hex;

const RESERVED: &[&str] = &[".publisher-files.json", ".publisher-cache.json"];

fn clean_member(name: &str, strip: usize) -> Result<Option<String>, String> {
    if name.contains('\0') {
        return Err(format!("unsafe archive member path: {name:?}"));
    }
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(format!("unsafe archive member path: {name:?}"));
    }
    let raw_parts: Vec<&str> = normalized
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if raw_parts.contains(&"..") {
        return Err(format!("unsafe archive member path: {name:?}"));
    }
    if raw_parts.len() <= strip {
        return Ok(None);
    }
    let parts = &raw_parts[strip..];
    if parts.is_empty() {
        return Ok(None);
    }
    let joined = parts.join("/");
    let lower = joined.to_lowercase();
    if lower == ".git" || lower.starts_with(".git/") || RESERVED.contains(&lower.as_str()) {
        return Err(format!("reserved archive member path: {name:?}"));
    }
    Ok(Some(joined))
}

fn write_member(
    dest_root: &Path,
    dest_real: &Path,
    relative: &str,
    data: &[u8],
    index: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    if index.contains_key(relative) {
        return Err(format!("duplicate archive member: {relative}"));
    }
    let target = dest_root.join(relative);
    // Verify no parent component escapes dest_real
    let mut cur = dest_root.to_path_buf();
    let rel_path = Path::new(relative);
    if let Some(parent) = rel_path.parent() {
        for comp in parent.components() {
            match comp {
                Component::Normal(c) => {
                    cur.push(c);
                    if let Ok(meta) = fs::symlink_metadata(&cur)
                        && meta.file_type().is_symlink()
                    {
                        return Err(format!("archive member crosses symlink: {relative}"));
                    }
                }
                _ => return Err(format!("unsafe archive member path: {relative}")),
            }
        }
        fs::create_dir_all(&cur).map_err(|e| format!("mkdir {}: {e}", cur.display()))?;
    }
    let real_parent = fs::canonicalize(target.parent().unwrap_or(dest_root))
        .map_err(|e| format!("canonicalize parent of {relative}: {e}"))?;
    if !real_parent.starts_with(dest_real) {
        return Err(format!("archive member escapes target: {relative}"));
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(format!("refusing to overwrite existing destination path: {relative}"));
    }
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| format!("create {relative}: {e}"))?;
    out.write_all(data)
        .map_err(|e| format!("write {relative}: {e}"))?;
    index.insert(relative.to_string(), sha256_hex(data));
    Ok(())
}

fn unpack_zip(
    archive: &Path,
    dest: &Path,
    dest_real: &Path,
    strip: usize,
) -> Result<BTreeMap<String, String>, String> {
    let file = File::open(archive).map_err(|e| format!("open {}: {e}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("invalid zip: {e}"))?;
    let mut index = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        let name = entry
            .name()
            .map_err(|e| format!("invalid zip entry name at index {i}: {e}"))?
            .into_owned();
        if let Some(mode) = entry.unix_mode() {
            let file_type = mode & 0o170000;
            if file_type == 0o120000 {
                return Err(format!("archive contains a symbolic link: {name}"));
            }
            if file_type != 0 && file_type != 0o100000 && file_type != 0o040000 {
                return Err(format!("archive contains a non-regular file: {name}"));
            }
        }
        if entry.is_dir() {
            continue;
        }
        let Some(relative) = clean_member(&name, strip)? else {
            continue;
        };
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .map_err(|e| format!("read zip entry {name}: {e}"))?;
        write_member(dest, dest_real, &relative, &data, &mut index)?;
    }
    Ok(index)
}

fn unpack_tar_reader<R: Read>(
    reader: R,
    dest: &Path,
    dest_real: &Path,
    strip: usize,
) -> Result<BTreeMap<String, String>, String> {
    let mut tar = tar::Archive::new(reader);
    let mut index = BTreeMap::new();
    let entries = tar
        .entries()
        .map_err(|e| format!("invalid tar archive: {e}"))?;
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("tar entry error: {e}"))?;
        let entry_type = entry.header().entry_type();
        let path_str = entry
            .path()
            .map_err(|e| format!("invalid tar path: {e}"))?
            .to_string_lossy()
            .into_owned();
        if entry_type.is_dir() {
            continue;
        }
        if entry_type.is_pax_global_extensions()
            || entry_type.is_pax_local_extensions()
            || entry_type.is_gnu_longname()
            || entry_type.is_gnu_longlink()
        {
            continue;
        }
        if !entry_type.is_file() {
            return Err(format!("archive contains a non-regular file: {path_str}"));
        }
        let Some(relative) = clean_member(&path_str, strip)? else {
            continue;
        };
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .map_err(|e| format!("read tar entry {path_str}: {e}"))?;
        write_member(dest, dest_real, &relative, &data, &mut index)?;
    }
    Ok(index)
}

pub fn unpack_archive(archive: &Path, dest: &Path, strip_components: usize) -> Result<usize, String> {
    fs::create_dir_all(dest).map_err(|e| format!("mkdir {}: {e}", dest.display()))?;
    let dest_real = fs::canonicalize(dest)
        .map_err(|e| format!("canonicalize {}: {e}", dest.display()))?;

    let mut file = File::open(archive).map_err(|e| format!("open {}: {e}", archive.display()))?;
    let mut magic = [0u8; 4];
    let n = file.read(&mut magic).unwrap_or(0);
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;

    let index = if n >= 4 && &magic[0..2] == b"PK" {
        drop(file);
        unpack_zip(archive, dest, &dest_real, strip_components)?
    } else if n >= 2 && magic[0] == 0x1f && magic[1] == 0x8b {
        unpack_tar_reader(GzDecoder::new(file), dest, &dest_real, strip_components)?
    } else {
        unpack_tar_reader(file, dest, &dest_real, strip_components)?
    };

    if index.is_empty() {
        return Err("archive produced no regular files".to_string());
    }
    let json = serde_json::to_string(&index).map_err(|e| e.to_string())?;
    let index_path = dest.join(".publisher-files.json");
    if fs::symlink_metadata(&index_path).is_ok() {
        return Err("refusing to overwrite existing .publisher-files.json".to_string());
    }
    let mut index_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&index_path)
        .map_err(|e| format!("create .publisher-files.json: {e}"))?;
    index_file
        .write_all(json.as_bytes())
        .map_err(|e| format!("write .publisher-files.json: {e}"))?;
    Ok(index.len())
}

pub fn run_cli(args: &[String]) -> Result<(), String> {
    let mut positional: Vec<String> = Vec::new();
    let mut strip: usize = 0;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage: collections unpack <archive> <destination> [--strip-components N]"
                );
                return Ok(());
            }
            "--strip-components" => {
                i += 1;
                strip = args
                    .get(i)
                    .ok_or("--strip-components needs a value")?
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --strip-components: {e}"))?;
            }
            other if other.starts_with('-') => return Err(format!("unknown argument: {other}")),
            other => positional.push(other.to_string()),
        }
        i += 1;
    }
    if positional.len() != 2 {
        return Err(
            "usage: collections unpack <archive> <destination> [--strip-components N]".to_string(),
        );
    }
    unpack_archive(&PathBuf::from(&positional[0]), &PathBuf::from(&positional[1]), strip)?;
    Ok(())
}
