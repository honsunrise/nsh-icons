use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::Compression;
use quick_xml::Reader;
use quick_xml::events::Event;
use serde_json::{Value, json};

use nsh_icons_collections_tool::css_pose::css_pose_for;
use nsh_icons_collections_tool::deterministic_gzip::{
    GZIP_OS_UNKNOWN, gunzip, gzip_deterministic, sha256_hex, zlib_deflate, zlib_inflate,
};
use nsh_icons_collections_tool::generator::{
    CollectionRecord, build_collection_data, categories_by_icon, icon_names, license_expression,
    pack_shard, parse_attributes, partition_records, render_icon, static_pose, validate_policy,
};
use nsh_icons_collections_tool::license_file::resolve_license_file;
use nsh_icons_collections_tool::reproduce;
use nsh_icons_collections_tool::shard_verify::{gzip_matches_content, shard_matches_records};
use nsh_icons_collections_tool::sources::{
    self, PublisherAccess, acquire_publisher, collect_publisher, extract_publisher, read_snapshot,
    validate_source, write_snapshot,
};
use nsh_icons_collections_tool::unpack;

fn repo_root() -> PathBuf {
    nsh_icons_collections_tool::default_repo_root()
}

fn doc(body: &str, width: u32, height: u32) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>"#
    )
}

fn assert_xml(markup: &str) {
    let mut reader = Reader::from_str(markup);
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => panic!("invalid XML ({err}): {markup}"),
        }
    }
}

fn fixture() -> Value {
    json!({
        "prefix": "demo",
        "info": { "name": "Demo Icons", "palette": false, "category": "General", "tags": ["demo"], "version": "1.0.0" },
        "icons": {
            "base": { "svg": doc(r#"<path fill="currentColor" d="M0 0h24v24H0z"/>"#, 24, 24) },
            "wide": { "svg": doc(r##"<path fill="#ff0000" d="M0 0h32v16H0z"/>"##, 32, 16) },
            "animated": {
                "svg": doc(r#"<path stroke="currentColor" stroke-dashoffset="20" d="M2 2h20"><animate fill="freeze" attributeName="stroke-dashoffset" values="20;0"/></path>"#, 24, 24)
            },
            "faded": {
                "svg": doc(r#"<path opacity="0" d="M0 0h24v24H0z"><animate fill="freeze" attributeName="opacity" values="0;1;0"/></path>"#, 24, 24)
            },
            "drawn": {
                "svg": doc(r#"<path stroke="currentColor" stroke-dashoffset="40" d="M2 2h20"><animate fill="freeze" attributeName="stroke-dashoffset" values="40;0"/></path>"#, 24, 24)
            },
            "shrunk": {
                "svg": doc(r#"<g transform="scale(0)"><circle fill="currentColor" cx="12" cy="12" r="4"><animateTransform attributeName="transform" type="scale" values="0;1;0"/></circle></g>"#, 24, 24)
            },
            "css": {
                "svg": doc(r#"<style>@keyframes pulse{0%,to{transform:scale(1);opacity:.8}50%{transform:scale(1.1);opacity:1}}.dot{animation:pulse 2s infinite}</style><circle class="dot" fill="currentColor" cx="12" cy="12" r="4"/>"#, 24, 24)
            },
            "turned": {
                "svg": doc(r#"<g transform="rotate(90 12 12) scale(-1 1)"><path fill="currentColor" d="M0 0h24v24H0z"/></g>"#, 24, 24)
            }
        },
        "aliases": {
            "alias": { "parent": "wide" },
            "chain": { "parent": "alias" }
        },
        "categories": {
            "Tools": ["base", "animated", "alias"],
            "Shapes": ["base", "wide"],
            "Unknown": ["not-an-icon"]
        }
    })
}

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn create_git_repo(dir: &Path, files: &[(&str, &str)]) -> String {
    git_in(dir, &["init", "--object-format=sha1"]);
    git_in(dir, &["remote", "add", "origin", "https://example.test/publisher"]);
    for (file, content) in files {
        let full = dir.join(file);
        if let Some(p) = full.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(&full, content).unwrap();
    }
    git_in(dir, &["add", "."]);
    git_in(
        dir,
        &[
            "-c",
            "user.name=Source Test",
            "-c",
            "user.email=source@example.test",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "-m",
            "publisher inputs",
        ],
    );
    git_in(dir, &["rev-parse", "HEAD"])
}

#[test]
fn recipe_sha256_matches_every_entry_in_sources_lock() {
    let root = repo_root();
    let sources: Value =
        serde_json::from_str(&fs::read_to_string(root.join("collections/sources.json")).unwrap())
            .unwrap();
    let lock: Value = serde_json::from_str(
        &fs::read_to_string(root.join("collections/sources.lock.json")).unwrap(),
    )
    .unwrap();
    let cols = sources["collections"].as_object().unwrap();
    let lock_cols = lock["collections"].as_object().unwrap();
    assert!(!cols.is_empty());

    let mut checked = 0usize;
    let mut mismatches = Vec::new();
    for (prefix, entry) in cols {
        let Some(lock_entry) = lock_cols.get(prefix) else {
            continue;
        };
        let expected = lock_entry["recipeSha256"].as_str().unwrap();
        let actual = sha256_hex(serde_json::to_string(entry).unwrap().as_bytes());
        if actual != expected {
            mismatches.push(format!("{prefix}: actual={actual} expected={expected}"));
        }
        checked += 1;
    }
    assert!(
        mismatches.is_empty(),
        "recipeSha256 mismatch in {} of {checked} entries:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
    assert!(checked >= 260, "expected >= 260 locked entries, got {checked}");
}

#[test]
fn read_snapshot_validates_all_cached_snapshots() {
    let root = repo_root();
    let snap_dir = root.join("tools/collections/.cache/snapshots");
    if !snap_dir.exists() {
        return;
    }
    let sources: Value =
        serde_json::from_str(&fs::read_to_string(root.join("collections/sources.json")).unwrap())
            .unwrap();
    let lock: Value = serde_json::from_str(
        &fs::read_to_string(root.join("collections/sources.lock.json")).unwrap(),
    )
    .unwrap();
    let mut count = 0usize;
    for entry in fs::read_dir(&snap_dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let Some(prefix) = name.strip_suffix(".json.gz") else {
            continue;
        };
        let Some(src_entry) = sources["collections"].get(prefix) else {
            continue;
        };
        let Some(lock_entry) = lock["collections"].get(prefix) else {
            continue;
        };
        let (snap, raw) = read_snapshot(&snap_dir, prefix, src_entry, Some(lock_entry))
            .unwrap_or_else(|e| panic!("read_snapshot failed for {prefix}: {e}"));
        assert!(!raw.is_empty());
        assert_eq!(snap["prefix"].as_str(), Some(prefix));
        count += 1;
    }
    assert!(count > 0, "expected cached snapshots to be validated");
}

#[test]
fn deterministic_gzip_clears_mtime_sets_os_ff_and_round_trips() {
    let payload = b"deterministic gzip payload\n".repeat(128);
    let gz = gzip_deterministic(&payload, Compression::best()).unwrap();
    assert_eq!(gz[0], 0x1f);
    assert_eq!(gz[1], 0x8b);
    assert_eq!(gz[2], 8);
    assert_eq!(&gz[4..8], &[0, 0, 0, 0]);
    assert_eq!(gz[9], GZIP_OS_UNKNOWN);
    assert_eq!(gunzip(&gz).unwrap(), payload);
    assert_eq!(
        gzip_deterministic(&payload, Compression::best()).unwrap(),
        gz
    );
}

#[test]
fn css_pose_resolves_hidden_element_and_midpoints() {
    let svg = concat!(
        r#"<svg viewBox="0 0 24 24"><style>"#,
        r#"@keyframes fade{0%{opacity:0}100%{opacity:1}}"#,
        r#".b{animation:fade 0.5s forwards}"#,
        r#"</style><path class="b" opacity="0" d="M0 0h24"/></svg>"#,
    );
    let resolver = css_pose_for(svg).expect("should parse CSS animations");
    let attrs = parse_attributes(r#"class="b" opacity="0" d="M0 0h24""#);
    let resolved = resolver.resolve(&attrs);
    assert!(resolved.iter().any(|(k, v)| k == "opacity" && v == "1"));
}

#[test]
fn shard_verify_accepts_recompressed_identical_content_and_rejects_tampering() {
    let json = fixture();
    let empty_ex = BTreeMap::new();
    let data = build_collection_data(&json, &empty_ex).unwrap();
    let packed = pack_shard(&data.records, &data.category_sets).unwrap();
    assert!(shard_matches_records(
        &packed.index,
        &packed.names,
        &packed.payload,
        &data.records
    ));

    let mut alt_index = Vec::new();
    let mut alt_names = Vec::new();
    let mut alt_payload = Vec::new();
    for rec in &data.records {
        let name_off = alt_names.len() as u32;
        alt_names.extend_from_slice(rec.name.as_bytes());
        let raw_defl =
            zlib_deflate(&zlib_inflate(&rec.raw).unwrap(), Compression::fast()).unwrap();
        let raw_off = alt_payload.len() as u32;
        alt_payload.extend_from_slice(&raw_defl);
        let (st_off, st_len) = match &rec.static_pose {
            Some(st) => {
                let st_defl =
                    zlib_deflate(&zlib_inflate(st).unwrap(), Compression::fast()).unwrap();
                let off = alt_payload.len() as u32;
                alt_payload.extend_from_slice(&st_defl);
                (off, st_defl.len() as u32)
            }
            None if rec.is_animated => (raw_off, raw_defl.len() as u32),
            None => (0u32, 0u32),
        };
        alt_index.extend_from_slice(&name_off.to_le_bytes());
        alt_index.extend_from_slice(&(rec.name.len() as u16).to_le_bytes());
        alt_index.extend_from_slice(&(rec.category_set as u16).to_le_bytes());
        alt_index.extend_from_slice(&raw_off.to_le_bytes());
        alt_index.extend_from_slice(&(raw_defl.len() as u32).to_le_bytes());
        alt_index.extend_from_slice(&st_off.to_le_bytes());
        alt_index.extend_from_slice(&st_len.to_le_bytes());
    }
    assert!(shard_matches_records(
        &alt_index,
        &alt_names,
        &alt_payload,
        &data.records
    ));

    let mut bad_names = alt_names.clone();
    bad_names[0] ^= 0xff;
    assert!(!shard_matches_records(
        &alt_index,
        &bad_names,
        &alt_payload,
        &data.records
    ));

    let raw = b"hello world";
    let canonical = gzip_deterministic(raw, Compression::best()).unwrap();
    assert!(gzip_matches_content(&canonical, raw));
    let mut non_canonical = canonical.clone();
    non_canonical[4] = 1;
    assert!(!gzip_matches_content(&non_canonical, raw));
}

#[test]
fn generator_coordinates_aliases_and_errors() {
    let mut json = fixture();
    let wide = render_icon(&json, "wide").unwrap();
    assert!(wide.raw.contains(r#"width="32" height="16""#));
    assert!(wide.raw.contains(r#"viewBox="0 0 32 16""#));
    assert!(wide.raw.contains(r##"fill="#ff0000""##));

    let alias = render_icon(&json, "alias").unwrap();
    assert_eq!(alias.raw, wide.raw);

    let turned = render_icon(&json, "turned").unwrap();
    assert!(turned.raw.contains("rotate(90 12 12)"));
    assert!(turned.raw.contains("scale(-1 1)"));

    let chain = render_icon(&json, "chain").unwrap();
    assert!(chain.raw.contains(r#"viewBox="0 0 32 16""#));
    assert!(!chain.raw.contains("<animate"));

    let empty = BTreeMap::new();
    assert_eq!(
        icon_names(&json, &empty).unwrap(),
        vec![
            "alias", "animated", "base", "chain", "css", "drawn", "faded", "shrunk", "turned",
            "wide"
        ]
    );

    json["aliases"]["loop"] = json!({ "parent": "loop" });
    json["aliases"]["missing"] = json!({ "parent": "absent" });
    assert!(render_icon(&json, "loop").unwrap_err().contains("cyclic alias"));
    assert!(
        render_icon(&json, "missing")
            .unwrap_err()
            .contains("complete publisher SVG")
    );
    let legacy = json!({ "prefix": "demo", "icons": { "old": { "body": "<path/>" } } });
    assert!(
        render_icon(&legacy, "old")
            .unwrap_err()
            .contains("complete publisher SVG")
    );
}

#[test]
fn generator_static_pose_cases() {
    let json = fixture();

    let animated = render_icon(&json, "animated").unwrap();
    assert!(animated.raw.contains("<animate"));
    let st = animated.static_svg.as_deref().unwrap();
    assert!(!st.contains("<animate"));
    assert!(st.contains(r#"stroke-dashoffset="0""#));

    let faded = render_icon(&json, "faded").unwrap();
    let fst = faded.static_svg.as_deref().unwrap();
    assert!(fst.contains(r#"opacity="1""#));
    assert!(!fst.contains(r#"opacity="0""#));

    let shrunk = render_icon(&json, "shrunk").unwrap();
    let sst = shrunk.static_svg.as_deref().unwrap();
    assert!(!sst.contains("scale(0)"));
    assert!(sst.contains(r#"transform="scale(1)""#));

    assert!(
        static_pose(r#"<path opacity="0" d="M0 0"><animate attributeName="opacity" from="1" to="0"/></path>"#)
            .contains(r#"opacity="1""#)
    );

    let css = render_icon(&json, "css").unwrap();
    let cst = css.static_svg.as_deref().unwrap();
    assert!(!cst.contains("@keyframes"));
    assert!(!cst.contains("animation:"));
    assert!(cst.contains("<circle"));

    assert!(render_icon(&json, "base").unwrap().static_svg.is_none());

    let sum_pose = static_pose(
        r#"<g transform="translate(64 78)"><path d="M0 0"/><animateTransform type="scale" values="1 1;1 1.08;1 1" additive="sum"/><animateTransform type="translate" to="4 5" additive="sum"/></g>"#,
    );
    assert!(sum_pose.contains(r#"transform="translate(64 78) scale(1 1) translate(4 5)""#));
    for mode in ["", r#"additive="replace""#] {
        let p = static_pose(&format!(
            r#"<g transform="translate(64 78)"><path d="M0 0"/><animateTransform type="scale" values="1 1;1 1.08;1 1" {mode}/><animateTransform type="translate" to="4 5" additive="sum"/></g>"#
        ));
        assert!(p.contains(r#"transform="scale(1 1) translate(4 5)""#));
    }

    let angry = static_pose(
        r#"<svg viewBox="0 0 24 24"><g transform="translate(12 12)"><g><animateTransform attributeName="transform" type="scale" values="1 1;1.2 1.2;1.2 1.2;1.2 1.2;1 1" dur="0.6s" fill="freeze"/><g transform="translate(-12 -12)"><circle cx="12" cy="12" r="10"/></g></g></g></svg>"#,
    );
    assert!(angry.contains(r#"transform="scale(1 1)""#));
    assert!(!angry.contains("1.2"));

    let pop_in = static_pose(
        r#"<svg viewBox="0 0 24 24"><g><animateTransform attributeName="transform" type="scale" values="0;1.15;1" dur="0.4s" fill="freeze"/><circle cx="12" cy="12" r="10"/></g></svg>"#,
    );
    assert!(pop_in.contains(r#"transform="scale(1)""#));

    let shake = static_pose(
        r#"<svg viewBox="0 0 24 24"><path d="M12 4v16"><animateTransform attributeName="transform" type="translate" additive="sum" values="-1 0;1 -1.5;-1 -1.5" dur="0.3s" repeatCount="indefinite"/></path></svg>"#,
    );
    assert!(!shake.contains("translate("));

    let spin = static_pose(
        r#"<svg viewBox="0 0 24 24"><g><animateTransform attributeName="transform" type="rotate" additive="sum" values="0 9 16;180 9 16" dur="0.75s" fill="freeze"/><path d="M4 14h8"/></g></svg>"#,
    );
    assert!(spin.contains(r#"transform="rotate(0 9 16)""#));

    let fade_stroke = static_pose(
        r#"<svg viewBox="0 0 45 45"><circle cx="22" cy="22" r="6"><animate attributeName="stroke-width" values="2;0" dur="3s" repeatCount="indefinite"/></circle></svg>"#,
    );
    assert!(fade_stroke.contains(r#"stroke-width="2""#));

    let css_origin = static_pose(
        r#"<svg viewBox="0 0 24 24"><style>.a{transform-box:fill-box;transform-origin:center}.a:hover{animation:spin 0.6s}@keyframes spin{to{transform:rotate(360deg)}}</style><path class="a" d="M2 2h20"/></svg>"#,
    );
    assert!(!css_origin.contains("transform-origin"));
    assert!(!css_origin.contains("<style"));

    let cdata_anim = static_pose(
        r#"<svg viewBox="0 0 24 24"><style><![CDATA[.a{animation:q 1s}@keyframes q{to{opacity:1}}]]></style><path class="a" d="M0 0"/></svg>"#,
    );
    assert!(!cdata_anim.contains("<style"));
    assert!(!cdata_anim.contains("]]>"));
    assert_xml(&cdata_anim);

    let offscreen = static_pose(
        r#"<svg viewBox="0 0 24 24"><circle cy="10" r="1"><animateTransform attributeName="transform" type="translate" values="100 0;8 0"/></circle></svg>"#,
    );
    assert!(offscreen.contains(r#"transform="translate(8 0)""#));

    let split_rules = static_pose(
        r#"<svg viewBox="0 0 24 24"><style>.a{transform-origin:12px 12px}.b{transform:rotate(180deg)}.c{animation:f 1s}@keyframes f{to{opacity:1}}</style><circle class="a b c" cx="20" cy="12" r="2"/></svg>"#,
    );
    assert!(split_rules.contains("transform-origin:12px 12px"));
    assert_xml(&split_rules);

    let inline = doc(
        r##"<style>@keyframes pulse{to{opacity:1}}</style><path class="pulse" style='animation:pulse 1s;fill:url("#paint")' d="M0 0h24v24H0z"/>"##,
        24,
        24,
    );
    let still_inline = static_pose(&inline);
    assert!(still_inline.contains(r##"style='fill:url("#paint")'"##));
    assert!(!still_inline.contains("animation:"));
    assert_xml(&still_inline);

    // Indefinite 0..0 speed lines stay hidden at rest when the icon has visible body shapes.
    let ambulance = static_pose(
        r#"<svg viewBox="0 0 24 24"><line x1="0" x2="5" y1="8" y2="8" opacity="0"><animate attributeName="opacity" values="0;0.7;0.5;0" dur="0.5s" repeatCount="indefinite"/></line><path d="M14 18V6H4v12"/></svg>"#,
    );
    assert!(
        ambulance.contains(r#"opacity="0""#),
        "resting-hidden speed lines should stay hidden in static_pose: {ambulance}"
    );
    assert!(!ambulance.contains(r#"opacity="0.7""#));

    // Counterpart: when every shape sits inside a rest-hidden group, reveal it so the icon is never blank.
    let all_hidden_group = static_pose(
        r#"<svg viewBox="0 0 24 24"><g opacity="0"><animate attributeName="opacity" values="0;1;0" dur="1s" repeatCount="indefinite"/><circle cx="12" cy="12" r="6"/></g></svg>"#,
    );
    assert!(
        all_hidden_group.contains(r#"opacity="1""#),
        "all-hidden group must be revealed when no other visible shapes exist: {all_hidden_group}"
    );

    // Counterpart: an expanding structural path-morph layer (line-md hazard-lights-loop) stays visible.
    let hazard = static_pose(
        r#"<svg viewBox="0 0 24 24"><path d="M12 10l4 7h-8Z"/><path d="M12 10l4 7h-8Z" opacity="0"><animate attributeName="d" begin="0.4s" dur="0.8s" repeatCount="indefinite" values="M12 10l4 7h-8Z;M12 4l9.25 16h-18.5Z;M12 4l9.25 16h-18.5Z"/><animate attributeName="opacity" begin="0.4s" dur="0.8s" repeatCount="indefinite" values="0;1;1;0"/></path></svg>"#,
    );
    assert!(
        hazard.contains(r#"opacity="1""#),
        "expanding d-morphed hazard frame must remain visible in static_pose: {hazard}"
    );

    assert!(
        static_pose(r#"<circle r="0"><animate attributeName="r" by="10"/></circle>"#)
            .contains(r#"r="10""#)
    );
    assert!(
        static_pose(r#"<path opacity="0" d="M0 0"><animate attributeName="opacity" by="1"/></path>"#)
            .contains(r#"opacity="1""#)
    );
    assert!(
        static_pose(r#"<circle r="0"><animate attributeName="r" from="2" by="3"/></circle>"#)
            .contains(r#"r="5""#)
    );
    assert!(
        static_pose(r#"<g transform="scale(0)"><animateTransform type="scale" by="1"/><path d="M0 0"/></g>"#)
            .contains(r#"transform="scale(1)""#)
    );

    let commented = doc(
        r#"<!-- <animate attributeName="fill" to="red"/> --><path fill="currentColor" d="M0 0h24v24H0z"/>"#,
        24,
        24,
    );
    assert_eq!(static_pose(&commented), commented);
    let cdata = doc(
        r#"<![CDATA[<animate attributeName="fill" to="red"/>]]><path fill="currentColor" d="M0 0h24v24H0z"/>"#,
        24,
        24,
    );
    assert_eq!(static_pose(&cdata), cdata);

    let mask_reveal = r#"<svg viewBox="0 0 24 24"><defs><mask id="m"><path d="M2 2L22 22" stroke-dasharray="36"><animate attributeName="stroke-dashoffset" dur="0.6s" fill="freeze" values="72;36"/></path><path d="M18 2v8" stroke-dasharray="10" stroke-dashoffset="20"><animate attributeName="stroke-dashoffset" begin="0.5s" dur="0.1s" fill="freeze" to="10"/></path></mask></defs><rect width="24" height="24" mask="url(#m)"/></svg>"#;
    let still_mask = static_pose(mask_reveal);
    assert!(still_mask.contains(r#"stroke-dashoffset="36""#));
    assert!(still_mask.contains(r#"stroke-dashoffset="10""#));

    let eye_off = r#"<svg viewBox="0 0 24 24"><path d="m2 2 20 20" pathLength="1" stroke-dasharray="1"><animate attributeName="stroke-dashoffset" values="1;2" dur="0.6s" fill="freeze"/></path><path d="M2 12h10" stroke-dasharray="10"><animate attributeName="stroke-dashoffset" values="10;20" dur="1s" fill="freeze"/></path></svg>"#;
    let still_eye = static_pose(eye_off);
    assert!(still_eye.contains(r#"stroke-dashoffset="2""#));
    assert!(still_eye.contains(r#"stroke-dashoffset="20""#));

    let dim_pulse = r#"<svg viewBox="0 0 24 24"><path d="M4 12h16"><animate attributeName="opacity" dur="2s" repeatCount="indefinite" values="0.25;1;1;0.25"/></path></svg>"#;
    assert!(static_pose(dim_pulse).contains(r#"opacity="1""#));

    let arrow_circle = r#"<svg viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="2"><path d="M21 12c0 4.97 -4.03 9 -9 9c-4.97 0 -9 -4.03 -9 -9c0 -4.97 4.03 -9 9 -9c4.97 0 9 4.03 9 9Z" stroke-dasharray="60"><animate attributeName="stroke-dashoffset" dur="0.6s" fill="freeze" values="60;0"/></path></g></svg>"#;
    let sc = static_pose(arrow_circle);
    assert_xml(&sc);
    assert!(sc.contains(r#"<circle "#));
    assert!(sc.contains(r#"cx="12""#));
    assert!(sc.contains(r#"cy="12""#));
    assert!(sc.contains(r#"r="9""#));
    assert!(!sc.contains("stroke-dasharray"));
    assert!(!sc.contains("stroke-dashoffset"));

    let rotated_circle = r#"<svg viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-dasharray="60"><path d="M5.64 5.64c3.51 -3.51 9.21 -3.51 12.73 0c3.51 3.51 3.51 9.21 0 12.73c-3.51 3.51 -9.21 3.51 -12.73 0c-3.51 -3.51 -3.51 -9.21 -0 -12.73Z"><animate attributeName="stroke-dashoffset" dur="0.6s" fill="freeze" values="60;0"/></path></g></svg>"#;
    let sr = static_pose(rotated_circle);
    assert_xml(&sr);
    assert!(sr.contains(r#"stroke-dasharray="none""#));
    assert!(sr.contains(r#"cx="12""#));
    assert!(!sr.contains("stroke-dashoffset"));

    let flame = r#"<svg viewBox="0 0 24 24"><path d="M14 4c0 1.1 -0.9 2 -2 2c-1.1 0 -2 -0.9 -2 -2c0 -1.1 2 -4 2 -4c0 0 2 2.9 2 4Z" stroke-dasharray="4 4"><animate attributeName="stroke-dashoffset" dur="0.6s" fill="freeze" values="8;0"/></path></svg>"#;
    let sf = static_pose(flame);
    assert_xml(&sf);
    assert!(sf.contains("<path "));
    assert!(!sf.contains("<circle"));
    assert!(sf.contains(r#"stroke-dasharray="4 4""#));

    let dual_draw = r#"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="4" pathLength="1" stroke-dasharray="0 1"><animate attributeName="stroke-dasharray" values="0 1;1 1" dur="0.3s" fill="freeze"/></circle><path d="m2 2 20 20" stroke-dasharray="30 200"><animate attributeName="stroke-dashoffset" values="31;0" dur="0.45s" fill="freeze"/></path></svg>"#;
    let sd = static_pose(dual_draw);
    assert_xml(&sd);
    assert!(!sd.contains("stroke-dasharray"));
    assert!(!sd.contains("stroke-dashoffset"));
    assert!(!sd.contains("pathLength"));

    let two_arcs = r#"<svg viewBox="0 0 24 24"><path d="M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z"/><path d="M12 2A10 10 0 1 0 12 22A10 10 0 1 0 12 2Z"/><path d="M21 12a9 6 0 1 1-18 0 9 6 0 0 1 18 0Z"/></svg>"#;
    let st2 = static_pose(two_arcs);
    assert_xml(&st2);
    assert!(st2.contains(r#"<circle cx="12" cy="12" r="9"/>"#));
    assert!(st2.contains(r#"<circle cx="12" cy="12" r="10"/>"#));
    assert!(st2.contains(r#"<path d="M21 12a9 6 0 1 1-18 0 9 6 0 0 1 18 0Z"/>"#));
}

#[test]
fn generator_categories_sharding_exclusions_policy_and_licenses() {
    let json = fixture();
    let (mapping, warnings) = categories_by_icon(&json, None);
    assert_eq!(mapping["base"], vec!["Shapes", "Tools"]);
    assert_eq!(mapping["animated"], vec!["Tools"]);
    assert_eq!(mapping["wide"], vec!["Shapes"]);
    assert!(warnings.iter().any(|w| w.contains("not-an-icon")));

    let empty_ex = BTreeMap::new();
    let data = build_collection_data(&json, &empty_ex).unwrap();
    assert!(data.category_sets[0].is_empty());
    assert!(data.category_sets.iter().any(|s| s.len() == 2));
    assert_eq!(data.stats.icons, 10);
    assert!(data.stats.animated >= 5);

    let mut bad = fixture();
    bad["aliases"]["base"] = json!({ "parent": "wide" });
    assert!(
        build_collection_data(&bad, &empty_ex)
            .unwrap_err()
            .contains(r#"alias "base" collides"#)
    );

    let shards = partition_records(&data.records, 500).unwrap();
    assert!(shards.len() > 1);
    assert_eq!(
        shards.iter().map(|s| s.len()).sum::<usize>(),
        data.records.len()
    );
    for shard in &shards {
        let packed = pack_shard(shard, &data.category_sets).unwrap();
        assert_eq!(packed.index.len(), shard.len() * 24);
        assert!(shard_matches_records(
            &packed.index,
            &packed.names,
            &packed.payload,
            shard
        ));
    }

    let huge = vec![CollectionRecord {
        name: "huge".to_string(),
        raw: vec![0; 32],
        static_pose: None,
        is_animated: false,
        category_set: 0,
        raw_bytes: 32,
        static_bytes: 0,
    }];
    assert!(
        partition_records(&huge, 1)
            .unwrap_err()
            .contains("exceeds the 1-byte data budget")
    );

    let empty_shards = partition_records(&[], 1024).unwrap();
    assert_eq!(empty_shards.len(), 1);
    assert!(empty_shards[0].is_empty());
    let empty_packed = pack_shard(&empty_shards[0], &[vec![]]).unwrap();
    assert!(empty_packed.index.is_empty());

    let ex_json = json!({
        "prefix": "demo",
        "icons": {
            "base": { "svg": doc(r#"<path fill="currentColor" d="M0 0h8v8H0z"/>"#, 24, 24) },
            "keep": { "svg": doc(r#"<path fill="currentColor" d="M8 8h8v8H8z"/>"#, 24, 24) }
        },
        "aliases": {
            "baseAlias": { "parent": "base" },
            "chain": { "parent": "baseAlias" },
            "keepAlias": { "parent": "keep" }
        },
        "categories": { "Tools": ["base", "keep"] }
    });
    let mut ex_map = BTreeMap::new();
    ex_map.insert("base".to_string(), json!("restricted logo"));
    let ex_data = build_collection_data(&ex_json, &ex_map).unwrap();
    assert_eq!(ex_data.names, vec!["keep", "keepAlias"]);
    assert_eq!(ex_data.inventory.included, 2);
    assert_eq!(ex_data.inventory.excluded, 3);

    assert_eq!(license_expression("MIT"), "MIT");
    assert_eq!(license_expression("Apache-2.0"), "MIT AND Apache-2.0");
    assert_eq!(license_expression("CC-BY-4.0"), "MIT AND CC-BY-4.0");
    assert_eq!(
        license_expression("OFL-1.1 AND CC-BY-3.0"),
        "MIT AND (OFL-1.1 AND CC-BY-3.0)"
    );

    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("project");
    let licenses = project.join("collections/licenses");
    fs::create_dir_all(&licenses).unwrap();
    let approved = licenses.join("demo.txt");
    fs::write(&approved, "MIT license text\n").unwrap();
    let outside = tmp.path().join("outside.txt");
    fs::write(&outside, "outside\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, licenses.join("escape.txt")).unwrap();

    let resolved = resolve_license_file("collections/licenses/demo.txt", &[&project]).unwrap();
    assert_eq!(resolved.sha256.len(), 64);
    assert!(resolve_license_file("collections/licenses/escape.txt", &[&project]).is_none());
    assert!(resolve_license_file("outside.txt", &[&project]).is_none());
    assert!(resolve_license_file("collections/licenses/../outside.txt", &[&project]).is_none());

    let entry = json!({
        "status": "include",
        "license": "MIT",
        "license_file": "collections/licenses/demo.txt",
        "author": "Example",
        "source": "https://example.com/demo",
        "license_url": "https://example.com/demo/LICENSE",
        "reason": "approved",
        "obligations": ["keep copyright notice"]
    });
    let valid = validate_policy(
        &json!({ "schema": 1, "collections": { "demo": entry } }),
        &["demo".to_string()],
        &project,
    )
    .unwrap();
    assert!(valid.errors.is_empty(), "{:?}", valid.errors);
    assert_eq!(valid.included["demo"].license_sha256.len(), 64);

    let traversal = validate_policy(
        &json!({ "schema": 1, "collections": { "demo": {
            "status": "include", "license": "MIT", "license_file": "../../../etc/passwd",
            "author": "Example", "source": "https://example.com/demo",
            "license_url": "https://example.com/demo/LICENSE", "reason": "approved",
            "obligations": ["keep"]
        } } }),
        &["demo".to_string()],
        &project,
    )
    .unwrap();
    assert!(!traversal.errors.is_empty());
}

#[test]
fn sources_git_integrity_symlinks_and_evidence() {
    let icon = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#f00" d="M0 0L24 0L12 24Z"/></svg>"##;
    let circle = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle fill="#00f" cx="12" cy="12" r="10"/></svg>"##;

    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("icons")).unwrap();
    fs::write(repo.join("icons/triangle.svg"), icon).unwrap();
    fs::write(repo.join("icons/circle.svg"), circle).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("circle.svg", repo.join("icons/alias.svg")).unwrap();
    fs::write(repo.join("LICENSE"), "Publisher fixture grant\n").unwrap();
    let rev = create_git_repo(&repo, &[]);

    let entry = json!({
        "source": { "type": "git", "repository": "https://example.test/publisher", "revision": rev },
        "assets": [{ "glob": "icons/*.svg", "basename": true }],
        "licenseFiles": ["LICENSE"]
    });
    let snap = collect_publisher("demo", &entry, &repo).unwrap();
    let mut keys: Vec<_> = snap["icons"].as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, vec!["alias", "circle", "triangle"]);
    assert!(snap["icons"]["alias"]["svg"].as_str().unwrap().contains("<circle"));
    assert_eq!(
        snap["source"]["links"]["icons/alias.svg"].as_str(),
        Some("icons/circle.svg")
    );

    fs::write(
        repo.join("icons/circle.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0"/></svg>"#,
    )
    .unwrap();
    assert!(
        collect_publisher("demo", &entry, &repo)
            .unwrap_err()
            .contains("modified publisher input")
    );
    fs::remove_file(repo.join("icons/circle.svg")).unwrap();
    assert!(
        collect_publisher("demo", &entry, &repo)
            .unwrap_err()
            .contains("publisher input is missing: icons/circle.svg")
    );
    fs::write(repo.join("icons/circle.svg"), circle).unwrap();

    fs::write(repo.join("icons/extra.svg"), circle).unwrap();
    assert!(
        collect_publisher("demo", &entry, &repo)
            .unwrap_err()
            .contains("untracked publisher input")
    );
    fs::remove_file(repo.join("icons/extra.svg")).unwrap();

    let grant = b"Publisher fixture grant\n";
    fs::write(repo.join("GRANT.txt"), grant).unwrap();
    let ev_entry = json!({
        "source": {
            "type": "git",
            "repository": "https://example.test/publisher",
            "revision": rev,
            "evidence": [{ "url": "https://example.test/grant.txt", "sha256": sha256_hex(grant), "path": "GRANT.txt" }]
        },
        "assets": [{ "glob": "icons/*.svg", "basename": true }],
        "licenseFiles": ["LICENSE"]
    });
    let ev_snap = collect_publisher("demo", &ev_entry, &repo).unwrap();
    let snap_dir = tmp.path().join("snaps");
    let written = write_snapshot(&snap_dir, &ev_snap).unwrap();
    let lock = json!({
        "recipeSha256": sha256_hex(serde_json::to_string(&ev_entry).unwrap().as_bytes()),
        "snapshotSha256": written.sha256
    });
    let (re_snap, _) = read_snapshot(&snap_dir, "demo", &ev_entry, Some(&lock)).unwrap();
    assert_eq!(
        re_snap["source"]["files"].as_array().unwrap().len(),
        ev_snap["source"]["files"].as_array().unwrap().len()
    );

    let cache = tmp.path().join("cache");
    let file_src = json!({
        "type": "files",
        "repository": "https://example.test/files",
        "revision": "fixture-1",
        "files": [
            { "url": "https://example.test/icons/one.svg", "path": "icons/one.svg", "sha256": sha256_hex(icon.as_bytes()) },
            { "url": "https://example.test/readme", "path": "README.md", "sha256": sha256_hex(b"Publisher grant\n") }
        ],
        "evidence": [{ "url": "https://example.test/grant.txt", "path": "GRANT.txt", "sha256": sha256_hex(grant) }]
    });
    let f_entry = json!({
        "source": file_src,
        "assets": [{ "glob": "icons/*.svg", "basename": true }],
        "licenseFiles": ["README.md"]
    });
    let dl_root = cache.join("downloads").join(sha256_hex(
        serde_json::to_string(&f_entry["source"]).unwrap().as_bytes(),
    ));
    fs::create_dir_all(dl_root.join("icons")).unwrap();
    fs::write(dl_root.join("icons/one.svg"), icon).unwrap();
    fs::write(dl_root.join("GRANT.txt"), grant).unwrap();
    fs::write(dl_root.join("README.md"), b"Publisher grant\n").unwrap();
    let got_root = acquire_publisher(&f_entry, &cache).unwrap();
    assert_eq!(got_root, dl_root);
    let f_snap = collect_publisher("demo-files", &f_entry, &got_root).unwrap();
    assert!(f_snap["icons"].get("one").is_some());

    let bad_ev = json!({
        "source": {
            "type": "git",
            "repository": "https://example.test/publisher",
            "revision": "a".repeat(40),
            "evidence": [{ "url": "https://example.test/a", "sha256": "a".repeat(64), "path": "icons/grant.svg" }]
        },
        "assets": [{ "glob": "icons/*.svg" }],
        "licenseFiles": ["LICENSE"]
    });
    assert!(
        validate_source("demo", &bad_ev)
            .unwrap_err()
            .contains("publisher evidence collides with an asset rule")
    );
}

struct MemAccess(HashMap<String, Vec<u8>>);
impl PublisherAccess for MemAccess {
    fn list(&self, _pattern: &str, _exclude: &[String]) -> Result<Vec<String>, String> {
        let mut keys: Vec<_> = self.0.keys().cloned().collect();
        keys.sort();
        Ok(keys)
    }
    fn read(&mut self, relative: &str) -> Result<Vec<u8>, String> {
        self.0
            .get(relative)
            .cloned()
            .ok_or_else(|| format!("missing {relative}"))
    }
}

#[test]
fn default_extractor_requires_complete_svg() {
    let entry = json!({ "assets": [{ "glob": "*.svg", "basename": true }] });
    let mut bad1 = MemAccess(HashMap::from([(
        "icon.svg".into(),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0\"/>".to_vec(),
    )]));
    assert!(
        extract_publisher("demo", &entry, &mut bad1)
            .unwrap_err()
            .contains("invalid SVG document")
    );
    let mut ok = MemAccess(HashMap::from([(
        "icon.svg".into(),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0\"/></svg>".to_vec(),
    )]));
    let res = extract_publisher("demo", &entry, &mut ok).unwrap();
    assert!(res.icons.contains_key("icon"));
}

#[test]
fn reproduce_rejects_tampered_crate_copy() {
    let root = repo_root();
    let src_crate = root.join("crates/nsh-icons-et");
    let tmp = tempfile::tempdir().unwrap();
    let dst_crate = tmp.path().join("nsh-icons-et");
    copy_dir_all(&src_crate, &dst_crate);

    reproduce::run_cli(&[dst_crate.to_string_lossy().to_string()]).unwrap();

    let names = dst_crate.join("data/names.bin");
    let mut bytes = fs::read(&names).unwrap();
    bytes[0] ^= 0xff;
    fs::write(&names, &bytes).unwrap();
    assert!(reproduce::run_cli(&[dst_crate.to_string_lossy().to_string()]).is_err());
}

#[test]
fn validate_policy_rejects_non_object_excluded_icons() {
    let root = repo_root();
    let policy_raw = fs::read_to_string(root.join("collections/policy.json")).unwrap();
    let full_policy: Value = serde_json::from_str(&policy_raw).unwrap();
    let lucide_entry = full_policy["collections"]["lucide"].clone();
    let mut policy = json!({
        "schema": 1,
        "collections": {
            "lucide": lucide_entry,
        }
    });
    let prefixes = vec!["lucide".to_string()];
    policy["collections"]["lucide"]["excluded_icons"] = json!(["folder"]);
    let res = validate_policy(&policy, &prefixes, &root).unwrap();
    assert!(
        res.errors
            .iter()
            .any(|e| e.starts_with("lucide:") && e.contains("excluded_icons must be a JSON object")),
        "expected malformed excluded_icons error, got: {:?}",
        res.errors
    );
    assert!(!res.included.contains_key("lucide"));

    policy["collections"]["lucide"]["excluded_icons"] = json!({ "folder": "test exclusion" });
    let ok_res = validate_policy(&policy, &prefixes, &root).unwrap();
    assert!(
        ok_res.errors.is_empty(),
        "valid excluded_icons object should pass: {:?}",
        ok_res.errors
    );
    assert!(ok_res.included["lucide"].excluded_icons.contains_key("folder"));
}

#[test]
fn gpl_crate_ships_complete_generator_archive() {
    let root = repo_root();
    let archive_path = root.join("crates/nsh-icons-et/source/tools-collections.tar.gz");
    let raw = fs::read(&archive_path).expect("tools-collections.tar.gz must exist in GPL crate");
    let gz = flate2::read::GzDecoder::new(&raw[..]);
    let mut tar = tar::Archive::new(gz);
    let mut paths = Vec::new();
    for entry in tar.entries().unwrap() {
        let entry = entry.unwrap();
        paths.push(entry.path().unwrap().to_string_lossy().to_string());
    }
    for required in [
        "tools/collections/Cargo.toml",
        "tools/collections/Cargo.lock",
        "tools/collections/src/generate.rs",
        "tools/collections/src/sync_nshm.rs",
        "tools/collections/src/reproduce.rs",
    ] {
        assert!(
            paths.iter().any(|p| p == required),
            "missing {required} in tools-collections.tar.gz"
        );
    }
}

#[test]
fn unpack_archive_refuses_to_overwrite_existing_files() {
    let tmp = tempfile::tempdir().unwrap();
    let tar_path = tmp.path().join("sample.tar");
    {
        let f = fs::File::create(&tar_path).unwrap();
        let mut builder = tar::Builder::new(f);
        let data = b"new license";
        let mut header = tar::Header::new_ustar();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, "LICENSE", &data[..]).unwrap();
        builder.finish().unwrap();
    }

    let dest = tmp.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("LICENSE"), b"original content").unwrap();
    let err = unpack::unpack_archive(&tar_path, &dest, 0).unwrap_err();
    assert!(err.contains("refusing to overwrite"), "unexpected error: {err}");
    assert_eq!(fs::read(dest.join("LICENSE")).unwrap(), b"original content");

    let clean = tmp.path().join("clean");
    assert_eq!(unpack::unpack_archive(&tar_path, &clean, 0).unwrap(), 1);
    assert_eq!(fs::read(clean.join("LICENSE")).unwrap(), b"new license");
}

#[test]
fn sparse_checkout_preserves_exclusion_order_after_inclusions() {
    let root = repo_root();
    let sources: Value =
        serde_json::from_str(&fs::read_to_string(root.join("collections/sources.json")).unwrap())
            .unwrap();
    let ms = &sources["collections"]["material-symbols"];
    let patterns = sources::sparse_checkout_patterns(ms);
    let first_include = patterns
        .iter()
        .position(|p| !p.starts_with('!'))
        .expect("include pattern");
    let first_exclude = patterns
        .iter()
        .position(|p| p.starts_with('!'))
        .expect("exclude pattern");
    assert!(
        first_include < first_exclude,
        "exclusions must stay after inclusions for Git non-cone sparse-checkout: first_include={first_include}, first_exclude={first_exclude}"
    );
}

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let ty = entry.file_type().unwrap();
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}
