//! Resolves policy license files against the project's `collections/licenses` directory
//! with strict real-path containment verification.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::deterministic_gzip::sha256_hex;

#[derive(Clone, Debug)]
pub struct ResolvedLicenseFile {
    pub bytes: Vec<u8>,
    pub path: PathBuf,
    pub relative: String,
    pub sha256: String,
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn within(base: &Path, candidate: &Path) -> bool {
    candidate == base || candidate.starts_with(base)
}

pub fn resolve_license_file(license_file: &str, roots: &[&Path]) -> Option<ResolvedLicenseFile> {
    if license_file.trim().is_empty() {
        return None;
    }
    let requested = license_file.replace('\\', "/");
    for root in roots {
        if root.as_os_str().is_empty() {
            continue;
        }
        let base = if root.is_absolute() {
            normalize_lexical(root)
        } else {
            let cwd = std::env::current_dir().ok()?;
            normalize_lexical(&cwd.join(root))
        };
        let license_dir = normalize_lexical(&base.join("collections").join("licenses"));
        let candidate = normalize_lexical(&base.join(&requested));
        if !within(&license_dir, &candidate) {
            continue;
        }
        let real_base = fs::canonicalize(&base).ok()?;
        let real_license_dir = fs::canonicalize(&license_dir).ok()?;
        let real_candidate = fs::canonicalize(&candidate).ok()?;
        if real_candidate == real_license_dir
            || !within(&real_license_dir, &real_candidate)
            || !within(&real_base, &real_candidate)
        {
            continue;
        }
        let meta = fs::metadata(&real_candidate).ok()?;
        if !meta.is_file() {
            continue;
        }
        let bytes = fs::read(&real_candidate).ok()?;
        if bytes.is_empty() {
            continue;
        }
        let relative = candidate
            .strip_prefix(&base)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let digest = sha256_hex(&bytes);
        return Some(ResolvedLicenseFile {
            bytes,
            path: real_candidate,
            relative,
            sha256: digest,
        });
    }
    None
}
