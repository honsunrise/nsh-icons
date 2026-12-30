//! Integration tests for the `nsh-icons-semantic` curated intersection.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use nsh_icons_core::{
    Collection, CollectionMeta, Rgb, register_collection, register_custom_resolver,
};
use nsh_icons_semantic::{
    AnimatedIconSet, AnimatedSemanticIcon, IconSet, SemanticCategory, SemanticIcon,
    active_animated_icon_set, active_icon_set, animated_uri, animated_uri_in,
    available_animated_icon_sets, available_icon_sets, clear_active_animated_icon_set,
    clear_active_icon_set, configured_animated_icon_set, configured_icon_set, resolve,
    resolve_animated, resolve_animated_in, resolve_animated_svg, resolve_animated_svg_in,
    resolve_in, resolve_svg, resolve_svg_in, set_active_animated_icon_set, set_active_icon_set,
    uri, uri_in,
};

static RUNTIME_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn sets_and_icons_roundtrip_without_duplicates_or_collisions() {
    assert_eq!(IconSet::ALL.len(), IconSet::COUNT);
    assert_eq!(SemanticIcon::ALL.len(), SemanticIcon::COUNT);
    assert!(!SemanticCategory::ALL.is_empty());

    let mut prefixes = HashSet::new();
    for (idx, &set) in IconSet::ALL.iter().enumerate() {
        assert_eq!(set as usize, idx);
        assert!(
            prefixes.insert(set.prefix()),
            "duplicate prefix {}",
            set.prefix()
        );
        assert_eq!(IconSet::from_prefix(set.prefix()), Some(set));
        assert_eq!(set.to_string().parse::<IconSet>(), Ok(set));
        assert!(!set.name().is_empty());
        assert!(set.crate_name().starts_with("nsh-icons-"));
    }
    assert_eq!(IconSet::from_prefix("unknown-set"), None);

    let mut keys = HashSet::new();
    for (idx, &icon) in SemanticIcon::ALL.iter().enumerate() {
        assert_eq!(icon as usize, idx);
        assert!(keys.insert(icon.key()), "duplicate key {}", icon.key());
        assert_eq!(SemanticIcon::from_key(icon.key()), Some(icon));
        assert_eq!(icon.to_string().parse::<SemanticIcon>(), Ok(icon));
        assert!(!icon.category().key().is_empty());
    }
    assert_eq!(SemanticIcon::from_key("does-not-exist"), None);

    for &set in IconSet::ALL {
        let mut upstream = HashSet::new();
        for &icon in SemanticIcon::ALL {
            let name = icon.name_in(set);
            assert!(!name.is_empty(), "empty name for {icon} in {set}");
            assert_eq!(set.icon_name(icon), name);
            assert_eq!(
                icon.uri_in(set),
                format!("nsh-icon://{}/{}", set.prefix(), name)
            );
            assert!(
                upstream.insert(name),
                "collision in {}: multiple semantic icons map to '{}'",
                set.prefix(),
                name
            );
        }
    }
}

fn load_real_collection(crates_dir: &Path, prefix: &'static str) -> Option<&'static Collection> {
    let dir = crates_dir.join(format!("nsh-icons-{prefix}"));
    let idx = fs::read(dir.join("data/index.bin")).ok()?;
    let names = fs::read(dir.join("data/names.bin")).ok()?;
    let payload = fs::read(dir.join("data/payload.bin")).ok()?;
    let idx: &'static [u8] = Box::leak(idx.into_boxed_slice());
    let names: &'static [u8] = Box::leak(names.into_boxed_slice());
    let payload: &'static [u8] = Box::leak(payload.into_boxed_slice());
    static EMPTY_CATS: &[&[&str]] = &[&[]];
    let meta = CollectionMeta {
        prefix,
        name: prefix,
        author: "upstream",
        license: "MIT",
        license_url: "",
        source: "",
        license_file: "",
        palette: false,
        category: "ui",
        tags: &[],
        version: "0.0.0",
    };
    Some(Box::leak(Box::new(Collection::new(
        meta, EMPTY_CATS, idx, names, payload,
    ))))
}

#[test]
fn runtime_active_set_switches_and_auto_detects_real_collections() {
    let _guard = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_active_icon_set();

    let crates_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    let (Some(lucide), Some(tabler)) = (
        load_real_collection(crates_dir, "lucide"),
        load_real_collection(crates_dir, "tabler"),
    ) else {
        // Standalone package verification outside the monorepo has no sibling data crates.
        set_active_icon_set(IconSet::Lucide);
        assert_eq!(configured_icon_set(), Some(IconSet::Lucide));
        assert_eq!(
            uri(SemanticIcon::Home).as_deref(),
            Some("nsh-icon://lucide/house")
        );
        set_active_icon_set(IconSet::Tabler);
        assert_eq!(
            uri(SemanticIcon::Home).as_deref(),
            Some("nsh-icon://tabler/home")
        );
        clear_active_icon_set();
        return;
    };

    register_collection(lucide);
    register_collection(tabler);

    let available = available_icon_sets();
    assert!(available.contains(&IconSet::Lucide));
    assert!(available.contains(&IconSet::Tabler));

    // Auto-detection picks Lucide first (before Tabler in IconSet::ALL priority order).
    assert_eq!(configured_icon_set(), None);
    assert_eq!(active_icon_set(), Some(IconSet::Lucide));
    assert_eq!(
        uri(SemanticIcon::Home).as_deref(),
        Some("nsh-icon://lucide/house")
    );
    let lucide_home = resolve(SemanticIcon::Home).expect("resolve Home in Lucide");
    assert_eq!(lucide_home.name(), "house");
    let lucide_svg = resolve_svg(SemanticIcon::Search, Some(Rgb::new(0x25, 0x63, 0xeb)), None)
        .expect("render Search SVG in Lucide");
    assert!(lucide_svg.starts_with("<svg "));
    assert!(lucide_svg.contains("#2563eb"));

    // Switching the active set updates semantic resolution to Tabler without changing call sites.
    set_active_icon_set(IconSet::Tabler);
    assert_eq!(configured_icon_set(), Some(IconSet::Tabler));
    assert_eq!(active_icon_set(), Some(IconSet::Tabler));
    assert_eq!(
        uri(SemanticIcon::Home).as_deref(),
        Some("nsh-icon://tabler/home")
    );
    let tabler_home = resolve(SemanticIcon::Home).expect("resolve Home in Tabler");
    assert_eq!(tabler_home.name(), "home");
    let tabler_svg = resolve_svg(SemanticIcon::Search, Some(Rgb::new(0x25, 0x63, 0xeb)), None)
        .expect("render Search SVG in Tabler");
    assert!(tabler_svg.starts_with("<svg "));
    assert!(tabler_svg.contains("#2563eb"));
    assert_ne!(lucide_svg, tabler_svg);

    // Explicit resolve_in / resolve_svg_in work independently of the active set.
    let explicit_lucide = resolve_in(IconSet::Lucide, SemanticIcon::Folder).expect("Lucide folder");
    assert_eq!(explicit_lucide.name(), "folder");
    let explicit_svg = resolve_svg_in(IconSet::Lucide, SemanticIcon::Folder, None, None)
        .expect("explicit Lucide folder SVG");
    assert!(explicit_svg.starts_with("<svg "));
    assert_eq!(
        uri_in(IconSet::Phosphor, SemanticIcon::Search),
        "nsh-icon://ph/magnifying-glass"
    );

    // Custom resolver (such as kubai-line) is also detected and resolved via resolve_svg_in.
    fn custom_kubai_line_probe(
        name: &str,
        _color: Option<Rgb>,
        _stroke: Option<f32>,
    ) -> Option<String> {
        Some(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" id=\"{name}\"/>"
        ))
    }
    register_custom_resolver("kubai-line", custom_kubai_line_probe);
    assert!(available_icon_sets().contains(&IconSet::KubaiLine));
    let custom_svg = resolve_svg_in(IconSet::KubaiLine, SemanticIcon::Home, None, None)
        .expect("custom resolver SVG");
    assert!(custom_svg.contains("id=\"home\""));

    clear_active_icon_set();
    assert_eq!(configured_icon_set(), None);
}

#[test]
fn tsx_mapping_table_matches_rust_catalog_exactly() {
    let ts_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tsx/index.ts");
    let ts = fs::read_to_string(&ts_path).expect("read tsx/index.ts");

    let map_start = ts
        .find("export const ICON_MAP")
        .expect("ICON_MAP declaration in tsx/index.ts");
    let map_body = &ts[map_start..];
    let map_end = map_body.find("\n};").expect("closing brace of ICON_MAP");
    let section = &map_body[..map_end];

    let mut parsed: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current_set: Option<String> = None;
    for raw_line in section.lines() {
        let line = raw_line.trim();
        if line.ends_with(": {") && line.starts_with('"') {
            let prefix = line
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix("\": {"))
                .expect("set header");
            current_set = Some(prefix.to_owned());
            parsed.entry(prefix.to_owned()).or_default();
        } else if line == "}," {
            current_set = None;
        } else if let Some(ref set_prefix) = current_set
            && let Some((k_part, v_part)) = line.split_once("\": \"")
        {
            let key = k_part.trim_start_matches('"');
            let val = v_part.trim_end_matches("\",");
            parsed
                .get_mut(set_prefix)
                .unwrap()
                .insert(key.to_owned(), val.to_owned());
        }
    }

    assert_eq!(
        parsed.len(),
        IconSet::COUNT,
        "TSX ICON_MAP set count mismatch"
    );
    for &set in IconSet::ALL {
        let entries = parsed
            .get(set.prefix())
            .unwrap_or_else(|| panic!("missing set '{}' in tsx/index.ts", set.prefix()));
        assert_eq!(
            entries.len(),
            SemanticIcon::COUNT,
            "TSX ICON_MAP icon count mismatch for {}",
            set.prefix()
        );
        for &icon in SemanticIcon::ALL {
            let ts_val = entries.get(icon.key()).unwrap_or_else(|| {
                panic!("missing '{}' in TSX set '{}'", icon.key(), set.prefix())
            });
            assert_eq!(
                ts_val.as_str(),
                icon.name_in(set),
                "Rust/TSX mismatch for ({}, {})",
                set.prefix(),
                icon.key()
            );
        }
    }
}

fn read_binary_collection_names(crates_dir: &Path, prefix: &str) -> HashSet<String> {
    let mut dirs: Vec<PathBuf> = vec![crates_dir.join(format!("nsh-icons-{prefix}"))];
    if let Ok(entries) = fs::read_dir(crates_dir) {
        let shard_prefix = format!("nsh-icons-{prefix}-part");
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && name.starts_with(&shard_prefix)
            {
                dirs.push(entry.path());
            }
        }
    }
    let mut out = HashSet::new();
    for dir in dirs {
        let idx_path = dir.join("data/index.bin");
        let names_path = dir.join("data/names.bin");
        if !idx_path.exists() || !names_path.exists() {
            continue;
        }
        let idx = fs::read(&idx_path).expect("read index.bin");
        let names = fs::read(&names_path).expect("read names.bin");
        assert_eq!(idx.len() % 24, 0, "corrupt index.bin in {}", dir.display());
        for rec in idx.as_chunks::<24>().0 {
            let n_off = u32::from_le_bytes(rec[0..4].try_into().unwrap()) as usize;
            let n_len = u16::from_le_bytes(rec[4..6].try_into().unwrap()) as usize;
            let name = std::str::from_utf8(&names[n_off..n_off + n_len]).expect("valid utf-8 name");
            out.insert(name.to_owned());
        }
    }
    out
}

fn read_kubai_catalog_names(crates_dir: &Path, rel: &str) -> HashSet<String> {
    let path = crates_dir.join(rel);
    let text = fs::read_to_string(&path).expect("read kubai catalog");
    let mut out = HashSet::new();
    for line in text.lines() {
        if let Some(rest) = line.split("name: \"").nth(1)
            && let Some(name) = rest.split('"').next()
        {
            out.insert(name.to_owned());
        }
    }
    out
}

fn read_kubai_line_names(crates_dir: &Path) -> HashSet<String> {
    let path = crates_dir.join("nsh-icons-kubai/tsx/line.ts");
    let text = fs::read_to_string(&path).expect("read kubai line.ts");
    let mut out = HashSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("export const ")
            && let Some((_, rhs)) = rest.split_once(" = \"")
            && let Some(name) = rhs.strip_suffix("\" as const;")
        {
            out.insert(name.to_owned());
        }
    }
    out
}

#[test]
fn every_semantic_mapping_exists_in_real_workspace_icon_sets() {
    let crates_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    // Skip only when packaged standalone outside the monorepo (e.g. `cargo package --verify`).
    if !crates_dir.join("nsh-icons-lucide/data/index.bin").exists() {
        return;
    }

    for &set in IconSet::ALL {
        let catalog = match set {
            IconSet::Kubai => {
                read_kubai_catalog_names(crates_dir, "nsh-icons-kubai/src/catalog.rs")
            }
            IconSet::KubaiDuotone => {
                read_kubai_catalog_names(crates_dir, "nsh-icons-kubai/src/duotone_catalog.rs")
            }
            IconSet::KubaiLine => read_kubai_line_names(crates_dir),
            _ => read_binary_collection_names(crates_dir, set.prefix()),
        };
        assert!(
            !catalog.is_empty(),
            "failed to load catalog for curated set '{}' ({})",
            set.prefix(),
            set.crate_name()
        );
        for &icon in SemanticIcon::ALL {
            let mapped = icon.name_in(set);
            assert!(
                catalog.contains(mapped),
                "broken semantic mapping: ({}, {}) -> '{}' does not exist in {}",
                set.prefix(),
                icon.key(),
                mapped,
                set.crate_name()
            );
        }
    }
}

fn read_binary_animated_names(crates_dir: &Path, prefix: &str) -> HashSet<String> {
    let mut dirs: Vec<PathBuf> = vec![crates_dir.join(format!("nsh-icons-{prefix}"))];
    if let Ok(entries) = fs::read_dir(crates_dir) {
        let shard_prefix = format!("nsh-icons-{prefix}-part");
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && name.starts_with(&shard_prefix)
            {
                dirs.push(entry.path());
            }
        }
    }
    let mut out = HashSet::new();
    for dir in dirs {
        let idx_path = dir.join("data/index.bin");
        let names_path = dir.join("data/names.bin");
        if !idx_path.exists() || !names_path.exists() {
            continue;
        }
        let idx = fs::read(&idx_path).expect("read index.bin");
        let names = fs::read(&names_path).expect("read names.bin");
        assert_eq!(idx.len() % 24, 0, "corrupt index.bin in {}", dir.display());
        for rec in idx.as_chunks::<24>().0 {
            let n_off = u32::from_le_bytes(rec[0..4].try_into().unwrap()) as usize;
            let n_len = u16::from_le_bytes(rec[4..6].try_into().unwrap()) as usize;
            let static_len = u32::from_le_bytes(rec[20..24].try_into().unwrap());
            if static_len != 0 {
                let name =
                    std::str::from_utf8(&names[n_off..n_off + n_len]).expect("valid utf-8 name");
                out.insert(name.to_owned());
            }
        }
    }
    out
}

#[test]
fn animated_sets_and_icons_roundtrip_without_collisions_and_match_tsx() {
    assert_eq!(AnimatedIconSet::ALL.len(), AnimatedIconSet::COUNT);
    assert_eq!(AnimatedSemanticIcon::ALL.len(), AnimatedSemanticIcon::COUNT);

    let mut prefixes = HashSet::new();
    for (idx, &set) in AnimatedIconSet::ALL.iter().enumerate() {
        assert_eq!(set as usize, idx);
        assert!(prefixes.insert(set.prefix()));
        assert_eq!(AnimatedIconSet::from_prefix(set.prefix()), Some(set));
        assert_eq!(set.to_string().parse::<AnimatedIconSet>(), Ok(set));
        assert!(!set.name().is_empty());
        assert!(set.crate_name().starts_with("nsh-icons-"));
    }

    let mut keys = HashSet::new();
    for (idx, &icon) in AnimatedSemanticIcon::ALL.iter().enumerate() {
        assert_eq!(icon as usize, idx);
        assert!(keys.insert(icon.key()));
        assert_eq!(AnimatedSemanticIcon::from_key(icon.key()), Some(icon));
        assert_eq!(icon.to_string().parse::<AnimatedSemanticIcon>(), Ok(icon));
        let sem = icon.as_semantic();
        assert_eq!(sem.key(), icon.key());
        assert_eq!(sem.to_animated(), Some(icon));
        assert_eq!(AnimatedSemanticIcon::from_semantic(sem), Some(icon));
    }

    for &set in AnimatedIconSet::ALL {
        let mut upstream = HashSet::new();
        for &icon in AnimatedSemanticIcon::ALL {
            let name = icon.name_in(set);
            assert!(!name.is_empty());
            assert_eq!(set.icon_name(icon), name);
            assert_eq!(
                icon.uri_in(set),
                format!("nsh-icon://{}/{}", set.prefix(), name)
            );
            assert!(
                upstream.insert(name),
                "collision in animated set {}: multiple icons map to '{}'",
                set.prefix(),
                name
            );
        }
    }

    // Verify TSX ANIMATED_ICON_MAP exact parity
    let ts_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tsx/index.ts");
    let ts = fs::read_to_string(&ts_path).expect("read tsx/index.ts");
    let map_start = ts
        .find("export const ANIMATED_ICON_MAP")
        .expect("ANIMATED_ICON_MAP declaration in tsx/index.ts");
    let map_body = &ts[map_start..];
    let map_end = map_body
        .find("\n};")
        .expect("closing brace of ANIMATED_ICON_MAP");
    let section = &map_body[..map_end];

    let mut parsed: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current_set: Option<String> = None;
    for raw_line in section.lines() {
        let line = raw_line.trim();
        if line.ends_with(": {") && line.starts_with('"') {
            let prefix = line
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix("\": {"))
                .expect("set header");
            current_set = Some(prefix.to_owned());
            parsed.entry(prefix.to_owned()).or_default();
        } else if line == "}," {
            current_set = None;
        } else if let Some(ref set_prefix) = current_set
            && let Some((k_part, v_part)) = line.split_once("\": \"")
        {
            let key = k_part.trim_start_matches('"');
            let val = v_part.trim_end_matches("\",");
            parsed
                .get_mut(set_prefix)
                .unwrap()
                .insert(key.to_owned(), val.to_owned());
        }
    }

    assert_eq!(parsed.len(), AnimatedIconSet::COUNT);
    for &set in AnimatedIconSet::ALL {
        let entries = parsed
            .get(set.prefix())
            .unwrap_or_else(|| panic!("missing animated set '{}' in tsx/index.ts", set.prefix()));
        assert_eq!(entries.len(), AnimatedSemanticIcon::COUNT);
        for &icon in AnimatedSemanticIcon::ALL {
            assert_eq!(
                entries.get(icon.key()).map(String::as_str),
                Some(icon.name_in(set)),
                "Rust/TSX animated mismatch for ({}, {})",
                set.prefix(),
                icon.key()
            );
        }
    }
}

#[test]
fn every_animated_semantic_mapping_exists_and_is_animated_in_real_workspace() {
    let crates_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    if !crates_dir
        .join("nsh-icons-heroicons-animated/data/index.bin")
        .exists()
    {
        return;
    }

    for &set in AnimatedIconSet::ALL {
        let catalog = match set {
            AnimatedIconSet::Kubai => {
                read_kubai_catalog_names(crates_dir, "nsh-icons-kubai/src/catalog.rs")
            }
            AnimatedIconSet::KubaiDuotone => {
                read_kubai_catalog_names(crates_dir, "nsh-icons-kubai/src/duotone_catalog.rs")
            }
            AnimatedIconSet::KubaiLine => read_kubai_line_names(crates_dir),
            _ => read_binary_animated_names(crates_dir, set.prefix()),
        };
        assert!(!catalog.is_empty());
        for &icon in AnimatedSemanticIcon::ALL {
            let mapped = icon.name_in(set);
            assert!(
                catalog.contains(mapped),
                "broken or static-only animated mapping: ({}, {}) -> '{}' in {}",
                set.prefix(),
                icon.key(),
                mapped,
                set.crate_name()
            );
        }
    }
}

#[test]
fn runtime_animated_set_switches_real_animated_collections() {
    let _guard = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_active_animated_icon_set();

    let crates_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    let Some(heroicons) = load_real_collection(crates_dir, "heroicons-animated") else {
        set_active_animated_icon_set(AnimatedIconSet::HeroiconsAnimated);
        assert_eq!(
            configured_animated_icon_set(),
            Some(AnimatedIconSet::HeroiconsAnimated)
        );
        assert_eq!(
            animated_uri(AnimatedSemanticIcon::Search).as_deref(),
            Some("nsh-icon://heroicons-animated/magnifying-glass")
        );
        clear_active_animated_icon_set();
        return;
    };

    register_collection(heroicons);
    assert!(available_animated_icon_sets().contains(&AnimatedIconSet::HeroiconsAnimated));

    set_active_animated_icon_set(AnimatedIconSet::HeroiconsAnimated);
    assert_eq!(
        active_animated_icon_set(),
        Some(AnimatedIconSet::HeroiconsAnimated)
    );
    let resolved = resolve_animated(AnimatedSemanticIcon::Search).expect("resolve animated Search");
    assert_eq!(resolved.name(), "magnifying-glass");
    assert!(resolved.compiled().is_animated());
    assert_eq!(
        resolve_animated_in(
            AnimatedIconSet::HeroiconsAnimated,
            AnimatedSemanticIcon::Bell
        )
        .expect("resolve Bell")
        .name(),
        "bell"
    );
    let svg = resolve_animated_svg(
        AnimatedSemanticIcon::Search,
        Some(Rgb::new(0x11, 0x11, 0x11)),
        None,
    )
    .expect("animated resting SVG");
    assert!(svg.starts_with("<svg"));
    let explicit = resolve_animated_svg_in(
        AnimatedIconSet::HeroiconsAnimated,
        AnimatedSemanticIcon::Home,
        None,
        None,
    )
    .expect("explicit Home SVG");
    assert!(explicit.starts_with("<svg"));
    assert_eq!(
        animated_uri_in(AnimatedIconSet::AnimateIcons, AnimatedSemanticIcon::Home),
        "nsh-icon://animateicons/house"
    );

    clear_active_animated_icon_set();
    assert_eq!(configured_animated_icon_set(), None);
}
