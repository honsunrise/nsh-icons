//! Runtime regression tests for indexed storage, aliases, colour substitution
//! and static animation poses.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
};

use nsh_icons_core::{Collection, CollectionMeta, Rgb};

const RAW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="currentColor" d="M0 0h24v24H0z"/></svg>"#;
const INTRINSIC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16" viewBox="0 0 32 16"><path fill="#ff0000" d="M0 0h32v16H0z"/><circle fill="currentColor" cx="8" cy="8" r="4"/></svg>"##;
const ANIMATED: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path stroke="currentColor" d="M2 2h20"><animate fill="freeze" attributeName="stroke-dashoffset" values="20;0"/></path></svg>"#;
const STATIC: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path stroke="currentColor" stroke-dashoffset="0" d="M2 2h20"></path></svg>"#;

const fn demo_meta(prefix: &'static str, category: &'static str) -> CollectionMeta {
    CollectionMeta {
        prefix,
        name: "Demo",
        author: "Example",
        license: "MIT",
        license_url: "https://example.com/license",
        source: "https://example.com",
        license_file: "licenses/demo.txt",
        palette: false,
        category,
        tags: &["demo"],
        version: "1.0.0",
    }
}

/// Category set 0 is empty; set 1 is `["Tools"]`.
const CATEGORY_SETS: &[&[&str]] = &[&[], &["Tools"]];

// Fixtures are the exact little-endian records and zlib streams the generator
// emits for the SVG constants above: zlib level 9, sorted names, 24-byte
// records.
const A_NAMES: &[u8] = &[97, 108, 112, 104, 97, 103, 97, 109, 109, 97];
const A_INDEX: &[u8] = &[
    0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 124, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 5, 0, 0,
    0, 124, 0, 0, 0, 167, 0, 0, 0, 35, 1, 0, 0, 134, 0, 0, 0,
];
const A_PAYLOAD: &[u8] = &[
    120, 218, 37, 140, 65, 14, 194, 32, 16, 0, 191, 178, 217, 7, 148, 13, 114, 50, 192, 65, 47, 94,
    124, 132, 177, 8, 36, 88, 26, 186, 101, 27, 95, 47, 198, 100, 14, 115, 152, 140, 221, 122, 132,
    227, 93, 150, 205, 97, 98, 94, 207, 74, 137, 200, 36, 167, 169, 182, 168, 52, 17, 169, 81, 32,
    72, 158, 57, 57, 212, 6, 33, 133, 28, 19, 255, 189, 231, 32, 151, 122, 56, 36, 32, 208, 102,
    128, 222, 174, 15, 78, 240, 202, 165, 56, 124, 238, 173, 133, 133, 175, 181, 212, 134, 48, 59,
    188, 143, 48, 105, 211, 181, 185, 209, 7, 149, 183, 191, 189, 255, 2, 21, 251, 40, 216, 120,
    218, 37, 78, 203, 14, 194, 32, 16, 252, 149, 205, 222, 45, 4, 123, 210, 210, 131, 158, 245, 31,
    208, 46, 133, 72, 75, 3, 219, 210, 248, 245, 98, 154, 76, 50, 115, 152, 87, 151, 183, 17, 246,
    41, 204, 89, 163, 99, 94, 46, 66, 148, 82, 154, 114, 110, 98, 26, 133, 146, 82, 138, 234, 64,
    40, 126, 96, 167, 81, 181, 8, 142, 252, 232, 248, 208, 155, 167, 114, 139, 187, 70, 9, 18, 84,
    91, 129, 125, 183, 24, 118, 144, 57, 197, 15, 105, 124, 175, 41, 209, 204, 247, 24, 98, 66, 24,
    52, 62, 20, 40, 167, 100, 245, 153, 217, 79, 134, 9, 172, 15, 65, 163, 77, 68, 95, 66, 48, 204,
    201, 191, 86, 166, 167, 153, 106, 254, 232, 57, 13, 38, 187, 104, 109, 38, 174, 163, 38, 172,
    84, 255, 42, 121, 149, 40, 250, 78, 252, 7, 43, 213, 163, 253, 15, 37, 152, 67, 83, 120, 218,
    45, 77, 203, 10, 194, 48, 16, 252, 149, 101, 239, 54, 75, 236, 73, 154, 30, 244, 236, 71, 20,
    147, 102, 131, 181, 41, 201, 218, 237, 231, 27, 81, 24, 152, 97, 152, 199, 80, 247, 8, 199,
    107, 89, 171, 67, 22, 217, 46, 198, 168, 106, 167, 231, 46, 151, 104, 44, 17, 153, 150, 64,
    208, 228, 133, 29, 218, 30, 129, 67, 138, 44, 63, 189, 167, 160, 215, 124, 56, 36, 32, 176,
    125, 3, 142, 195, 54, 9, 67, 149, 146, 159, 193, 225, 227, 93, 74, 88, 229, 150, 151, 92, 240,
    239, 158, 252, 84, 57, 207, 115, 13, 109, 134, 16, 188, 195, 187, 5, 203, 150, 90, 219, 124,
    235, 141, 218, 237, 248, 1, 161, 252, 49, 223,
];
const B_NAMES: &[u8] = &[98, 101, 116, 97];
const B_INDEX: &[u8] = &[
    0, 0, 0, 0, 4, 0, 1, 0, 0, 0, 0, 0, 152, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const B_PAYLOAD: &[u8] = &[
    120, 218, 45, 142, 193, 10, 194, 48, 16, 68, 127, 101, 89, 239, 205, 54, 145, 34, 210, 237, 65,
    47, 94, 252, 8, 73, 211, 38, 16, 155, 146, 198, 166, 250, 245, 166, 226, 105, 96, 120, 243,
    152, 118, 89, 71, 216, 158, 126, 90, 24, 109, 74, 243, 89, 136, 156, 115, 149, 85, 21, 226, 40,
    36, 17, 137, 66, 32, 100, 215, 39, 203, 168, 36, 130, 53, 110, 180, 137, 177, 110, 16, 86, 103,
    242, 37, 108, 140, 4, 4, 74, 66, 233, 186, 118, 126, 36, 11, 131, 243, 158, 241, 48, 12, 69,
    65, 8, 61, 227, 189, 48, 86, 201, 181, 110, 110, 244, 65, 209, 181, 218, 69, 237, 205, 159,
    212, 175, 24, 205, 148, 174, 193, 135, 136, 160, 139, 242, 84, 226, 253, 139, 200, 120, 220, 7,
    251, 149, 238, 11, 222, 235, 52, 154,
];

static A: Collection = Collection::new(
    demo_meta("demo", "General"),
    CATEGORY_SETS,
    A_INDEX,
    A_NAMES,
    A_PAYLOAD,
);
static B: Collection = Collection::new(
    demo_meta("demo", "General"),
    CATEGORY_SETS,
    B_INDEX,
    B_NAMES,
    B_PAYLOAD,
);
const PARTS: &[&Collection] = &[&A, &B];
static MERGED: Collection = Collection::merged(demo_meta("demo", "General"), PARTS);

#[test]
fn indexes_are_sorted_searchable_and_keep_aliases() {
    assert_eq!(A.len(), 2);
    assert_eq!(
        A.icons().map(|icon| icon.name()).collect::<Vec<_>>(),
        ["alpha", "gamma"]
    );
    assert_eq!(A.icon("gamma").unwrap().name(), "gamma");
    assert!(A.icon("missing").is_none());
    assert!(A.icon("beta").is_none());

    let looked_up = A.icon("gamma").unwrap();
    let iterated = A.icons().nth(1).unwrap();
    assert_eq!(looked_up, iterated);
    assert_eq!(hash(looked_up), hash(iterated));
    assert_ne!(A.icon("alpha").unwrap(), looked_up);
}

#[test]
fn svg_is_exact_and_static_pose_is_separate() {
    assert_eq!(A.icon("alpha").unwrap().svg(), RAW);
    assert_eq!(A.icon("alpha").unwrap().static_svg(), RAW);

    let animated = A.icon("gamma").unwrap();
    assert_eq!(animated.svg(), ANIMATED);
    assert_eq!(animated.static_svg(), STATIC);
    assert!(animated.svg().contains("<animate"));
    assert!(!animated.static_svg().contains("<animate"));
}

#[test]
fn colours_replace_current_color_only() {
    let icon = B.icon("beta").unwrap();

    let styled = icon.svg_with(Rgb::new(0x25, 0x63, 0xeb));
    assert!(styled.contains("fill=\"#ff0000\""));
    assert!(styled.contains("fill=\"#2563eb\""));
    assert_eq!(styled.matches("#2563eb").count(), 1);
    assert!(styled.contains("width=\"32\" height=\"16\" viewBox=\"0 0 32 16\""));
    assert_eq!(icon.svg(), INTRINSIC);

    let upper = icon.svg_with(Rgb::new(0, 0, 0));
    assert!(upper.contains("fill=\"#000000\""));
    assert!(icon.svg_with(Rgb::new(1, 2, 3)).starts_with("<svg xmlns="));
}

#[test]
fn categories_fall_back_to_the_collection_category() {
    assert_eq!(A.icon("alpha").unwrap().categories(), &[] as &[&str]);
    assert_eq!(A.icon("alpha").unwrap().category(), "General");
    assert_eq!(B.icon("beta").unwrap().categories(), &["Tools"] as &[&str]);
    assert_eq!(B.icon("beta").unwrap().category(), "Tools");
}

#[test]
fn merged_collections_keep_icon_identity_stable() {
    assert_eq!(MERGED.len(), 3);
    assert_eq!(MERGED.icon("beta").unwrap().name(), "beta");
    assert_eq!(MERGED.icon("gamma").unwrap(), A.icon("gamma").unwrap());
    assert_eq!(MERGED.icon("gamma").unwrap().collection().prefix, "demo");
    assert_eq!(
        MERGED.icons().map(|icon| icon.name()).collect::<Vec<_>>(),
        ["alpha", "gamma", "beta"]
    );
}

fn hash(icon: nsh_icons_core::Icon) -> u64 {
    let mut hasher = DefaultHasher::new();
    icon.hash(&mut hasher);
    hasher.finish()
}
