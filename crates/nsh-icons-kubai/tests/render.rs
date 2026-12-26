//! Consumer-facing tests for rendered icon documents.
//!
//! These assert what a caller can observe: valid standalone SVG, exact
//! colours derived from an accent, variant and badge treatment, lookup
//! errors, and the sampled animation endpoints.
#![cfg(feature = "data")]

use base64::Engine as _;
use nsh_icons_kubai::{ALL_ICONS, BadgeColor, Icon, IconStyle, Rgb, Variant, data_uri};

const DATA_URI_PREFIX: &str = "data:image/svg+xml;base64,";

fn style(accent: Rgb, variant: Variant, badge: BadgeColor) -> IconStyle {
    IconStyle {
        accent,
        variant,
        badge,
    }
}

fn plain(accent: Rgb) -> IconStyle {
    style(accent, Variant::Color, BadgeColor::Default)
}

fn icon(name: &str) -> Icon {
    Icon::from_name(name).unwrap_or_else(|| panic!("catalog is missing {name}"))
}

fn parse(svg: &str) -> roxmltree::Document<'_> {
    roxmltree::Document::parse(svg).expect("rendered SVG is well-formed XML")
}

fn has_attribute(svg: &str, name: &str, value: &str) -> bool {
    parse(svg)
        .descendants()
        .any(|node| node.is_element() && node.attribute(name) == Some(value))
}

/// Checks the properties a consumer relies on: a single SVG root in the SVG
/// namespace, the documented canvas, and no template token left behind.
fn assert_well_formed(svg: &str) {
    let document = parse(svg);
    let root = document.root_element();
    assert_eq!(root.tag_name().name(), "svg");
    assert_eq!(
        root.tag_name().namespace(),
        Some("http://www.w3.org/2000/svg")
    );
    assert_eq!(root.attribute("viewBox"), Some("-2.5 -5.5 36 36"));
    for token in ["{t#", "{p#", "{p{", "{w}", "{s}", "__K__"] {
        assert!(!svg.contains(token), "unresolved template token {token}");
    }
}

#[test]
fn black_and_white_accents_produce_their_own_visible_strokes() {
    // `briefcase` has reference-blue outlines, which the tint rule moves to
    // the accent. Masks stay black in every variant, so inspect stroke inks.
    let icon = icon("briefcase");
    let black = icon.svg(plain(Rgb::new(0, 0, 0)));
    let white = icon.svg(plain(Rgb::new(255, 255, 255)));

    assert_well_formed(&black);
    assert_well_formed(&white);
    assert_ne!(black, white);
    assert!(
        has_attribute(&black, "stroke", "#000000"),
        "black accent did not reach the outline ink"
    );
    assert!(
        has_attribute(&white, "stroke", "#FFFFFF"),
        "white accent did not reach the outline ink"
    );
}

#[test]
fn soft_variant_deepens_edges_instead_of_using_the_flat_accent() {
    let accent = Rgb::new(0x14, 0xB8, 0xA6);
    let icon = icon("briefcase");
    let colour = icon.svg(plain(accent));
    let soft = icon.svg(style(accent, Variant::Soft, BadgeColor::Default));

    assert_well_formed(&colour);
    assert_well_formed(&soft);
    assert_ne!(colour, soft);
    assert!(
        colour.contains("#14B8A6"),
        "the flat variant should use the accent as its edge"
    );
    // soften(#14B8A6, 0.1) == #2CBFAF and mute(#14B8A6, 0, 0.16) == #119B8B.
    assert!(
        soft.contains("#119B8B"),
        "the soft variant should deepen the edge"
    );
    // The gradient's #93BBFF stop follows the softened fill, #2CBFAF.
    assert!(
        soft.contains("#7BD7CD"),
        "the soft variant should lift lighter fills"
    );
}

#[test]
fn soft_pure_gradient_uses_the_lifted_stop() {
    // `image` draws its foreground hill with a pure reference-blue gradient,
    // whose template form is the nested `{p{t#5393FFe}}`.
    let svg = icon("image").svg(style(
        Rgb::new(83, 147, 255),
        Variant::Soft,
        BadgeColor::Default,
    ));
    assert_well_formed(&svg);
    assert!(
        svg.contains("#CBDAF4"),
        "the nested pure token should resolve to the softened top stop"
    );
}

#[test]
fn semantic_badge_matches_the_icons_own_tone() {
    let icon = ALL_ICONS
        .iter()
        .copied()
        .find(|icon| icon.tone().is_some())
        .expect("the catalog contains badged icons");
    let tone = Rgb::from_hex(icon.tone().expect("checked above")).expect("tones are hex colours");

    let own = icon.svg(style(
        Rgb::new(83, 147, 255),
        Variant::Color,
        BadgeColor::Default,
    ));
    let semantic = icon.svg(style(
        Rgb::new(83, 147, 255),
        Variant::Color,
        BadgeColor::Semantic,
    ));
    let same_tone = icon.svg(style(
        Rgb::new(83, 147, 255),
        Variant::Color,
        BadgeColor::Custom(tone),
    ));
    let other = icon.svg(style(
        Rgb::new(83, 147, 255),
        Variant::Color,
        BadgeColor::Custom(Rgb::new(0x11, 0x22, 0x33)),
    ));

    assert_well_formed(&own);
    assert_well_formed(&semantic);
    assert_eq!(
        semantic, same_tone,
        "semantic should resolve to the icon's tone"
    );
    assert_ne!(own, semantic, "the semantic badge overrides its ink");
    assert_ne!(semantic, other, "a custom badge changes the badge ink");
}

#[test]
fn unknown_names_are_rejected() {
    assert!(Icon::from_name("definitely-not-a-kubai-icon").is_none());
    assert!(Icon::from_name("").is_none());
    assert!(Icon::from_name("constructor").is_none());
}

#[test]
fn every_catalog_name_looks_up_and_is_unique() {
    let mut names = std::collections::BTreeSet::new();
    for icon in ALL_ICONS {
        let name = icon.name();
        assert!(names.insert(name), "duplicate catalog name {name}");
        assert_eq!(Icon::from_name(name).map(|found| found.name()), Some(name));
    }
}

#[test]
fn data_uri_round_trips_the_whole_document() {
    let svg = icon("briefcase").svg(IconStyle::default());
    // A user-visible non-ASCII label forces the encoder to work on UTF-8
    // bytes rather than characters.
    let svg = svg.replacen("</svg>", "<text>图标 naïve</text></svg>", 1);
    let uri = data_uri(&svg);
    let encoded = uri.strip_prefix(DATA_URI_PREFIX).expect("data URI prefix");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("valid base64 payload");
    assert_eq!(decoded.as_slice(), svg.as_bytes());
}

#[test]
fn malformed_hex_colours_are_errors() {
    for value in ["", "#", "#12345", "#1234567", "#GGGGGG", "#12 456", "red"] {
        assert!(Rgb::from_hex(value).is_err(), "{value} should be rejected");
    }
    assert_eq!(Rgb::from_hex("#5393FF").unwrap(), Rgb::new(83, 147, 255));
    assert_eq!(Rgb::from_hex("5393ff").unwrap(), Rgb::new(83, 147, 255));
}

#[cfg(feature = "animation")]
#[test]
fn frames_span_the_rest_pose_to_the_hover_pose() {
    // Geometry fixtures from the upstream folder icon: its lid rests lower and
    // moves to the open position at the end of the hover.
    const REST_FRONT: &str =
        "M4 7.2Q4 5 6.2 5L24.8 5Q27 5 27 7.2L27 20.8Q27 23 24.8 23L6.2 23Q4 23 4 20.8Z";
    const HOVER_FRONT: &str = "M6.55 14.783Q6.8 13 8.6 13L27.5 13Q29.3 13 28.998 14.775L27.902 21.225Q27.6 23 25.8 23L7.2 23Q5.4 23 5.65 21.217Z";

    let icon = icon("folder");
    let style = IconStyle::default();
    let rest = icon.svg(style);
    assert!(has_attribute(&rest, "d", REST_FRONT));

    let frames = icon.frames(style);
    assert_eq!(frames.len(), 61, "the sampled motion has 61 frames");
    for frame in &frames {
        assert_well_formed(frame);
    }
    assert_eq!(frames[0], rest, "frame 0 is the rest pose");
    assert!(
        has_attribute(&frames[60], "d", HOVER_FRONT),
        "frame 60 is the hover pose"
    );
    assert!(
        !has_attribute(&frames[60], "d", REST_FRONT),
        "frame 60 should not keep the rest geometry"
    );
}

#[cfg(feature = "animation")]
#[test]
fn phased_arrow_right_has_smooth_forward_recoil_and_dedicated_return() {
    let arrow = icon("arrow-right");
    let frames = arrow.frames(IconStyle::default());
    assert_eq!(frames.len(), 61);
    assert_eq!(frames[0], arrow.svg(IconStyle::default()));

    let extract_x = |svg: &str| -> f32 {
        let idx = svg.find("translate(").expect("arrow transform");
        let rest = &svg[idx + "translate(".len()..];
        let num = rest.split([' ', ')']).next().expect("x coord");
        num.parse::<f32>().expect("numeric x")
    };
    let xs: Vec<f32> = frames.iter().map(|s| extract_x(s)).collect();
    // Forward should move smoothly without any >0.3px single-frame cliff.
    for pair in xs.windows(2) {
        let step = (pair[1] - pair[0]).abs();
        assert!(
            step < 0.3,
            "unexpected single-frame jump {step:.3}px in arrow-right forward ({} -> {})",
            pair[0],
            pair[1]
        );
    }
    assert!(
        xs[30] > xs[0] + 2.5,
        "peak dart should occur around midpoint"
    );
    assert!(
        (xs[60] - (xs[0] + 1.0)).abs() < 0.05,
        "hover pose settles +1px out"
    );
}

#[test]
fn duotone_catalog_renders_well_formed_static_and_animated_svgs() {
    use nsh_icons_kubai::duotone;

    assert!(duotone::ALL_ICONS.len() >= 814);
    let mut names = std::collections::BTreeSet::new();
    for &icon in duotone::ALL_ICONS {
        assert!(
            names.insert(icon.name()),
            "duplicate duotone icon {}",
            icon.name()
        );
        assert_eq!(duotone::Icon::from_name(icon.name()), Some(icon));
    }

    let folder = duotone::Icon::from_name("folder").expect("duotone folder");
    let style = duotone::IconStyle {
        accent: Rgb::new(0xB8, 0x4A, 0x27),
        light: None,
        badge: BadgeColor::Semantic,
    };
    let rest = folder.svg(style);
    let doc = parse(&rest);
    assert_eq!(doc.root_element().attribute("viewBox"), Some("0 0 16 16"));
    assert!(rest.contains("#B84A27"));

    let mid = folder.svg_at(style, 0.5);
    let end = folder.svg_at(style, 1.0);
    let _ = parse(&mid);
    let _ = parse(&end);
    assert_ne!(rest, end, "duotone hover pose should move from rest");
}

#[test]
fn line_catalog_renders_all_variants_strokes_and_motion_effects() {
    use nsh_icons_kubai::line;

    assert!(line::ALL_ICONS.len() >= 1450);
    let mut names = std::collections::BTreeSet::new();
    for &icon in line::ALL_ICONS {
        assert!(
            names.insert(icon.name()),
            "duplicate line icon {}",
            icon.name()
        );
        assert_eq!(line::Icon::from_name(icon.name()), Some(icon));
    }

    let folder = line::Icon::from_name("folder").expect("line folder");
    for variant in [
        line::Variant::Outline,
        line::Variant::LineDuo,
        line::Variant::Fill,
        line::Variant::SolidTint,
    ] {
        for stroke_width in [1.5, 2.0, 2.5] {
            let style = line::IconStyle {
                color: Rgb::new(0x1C, 0x19, 0x17),
                background: Rgb::new(0xFF, 0xFF, 0xFF),
                stroke_width,
                variant,
                badge: BadgeColor::Semantic,
                shape: line::LineShape::ROUND,
            };
            let rest = folder.svg(style);
            let doc = parse(&rest);
            assert_eq!(doc.root_element().attribute("viewBox"), Some("0 0 24 24"));
            let mid = folder.svg_at(style, folder.duration_ms(variant) * 0.35);
            let _ = parse(&mid);
            assert_ne!(rest, mid, "line folder should animate in {variant:?}");
        }
    }

    // Exercise looping (`globe`, `wifi`) and special effects (`door` fill override, `qr-code` scan, `alarm-clock` wiggle).
    for name in ["globe", "wifi", "door", "alarm-clock", "alarm-clock-check"] {
        let icon =
            line::Icon::from_name(name).unwrap_or_else(|| panic!("missing line icon {name}"));
        for variant in [line::Variant::Outline, line::Variant::Fill] {
            let style = line::IconStyle {
                variant,
                ..Default::default()
            };
            let mid = icon.svg_at(style, icon.duration_ms(variant) * 0.4);
            let _ = parse(&mid);
        }
    }
    assert!(line::Icon::from_name("globe").unwrap().loops());
    assert!(!folder.loops());
}

#[cfg(feature = "animation")]
#[test]
fn all_layered_icons_decode_from_packed_km01_consistently() {
    use nsh_icons_kubai::{layered_motion_spec, render_layered_motion};

    let style = IconStyle::default();
    let multi_skeleton_samples = [
        "alphabet-blocks",
        "at-sign",
        "basketball",
        "battery-full",
        "beach-umbrella",
        "drawing-tablet",
        "stacking-rings",
        "arrow-right",
        "folder",
    ];
    for name in multi_skeleton_samples {
        let icon = icon(name);
        let rest = icon.svg(style);
        assert_well_formed(&rest);
        let frames = icon.frames(style);
        assert_eq!(frames.len(), 61, "{name} expected 61 forward frames");
        assert_eq!(frames[0], rest, "{name} frame 0 should match rest");
        for frame in &frames {
            assert_well_formed(frame);
        }
    }

    // Sample across every KB01 block (block_size = 32) to verify archive integrity quickly in debug builds.
    assert!(ALL_ICONS.len() >= 3160);
    for idx in (0..ALL_ICONS.len()).step_by(32) {
        let icon = ALL_ICONS[idx];
        let rest = icon.svg(style);
        assert!(rest.starts_with("<svg ") && rest.ends_with("</svg>"));
        let frames = icon.frames(style);
        assert_eq!(frames.len(), 61, "{} frame count", icon.name());
        assert_eq!(frames[0], rest, "{} frame 0 == rest", icon.name());
    }

    // Verify backwards compatibility with legacy zlib JSON payloads as well.
    let legacy_json = r#"["<path d=\"M0 0\"/>","<path d=\"M1 1\"/>"]"#;
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut enc, legacy_json.as_bytes()).unwrap();
    let legacy_zlib = enc.finish().unwrap();
    let spec = layered_motion_spec(&legacy_zlib);
    assert_eq!(spec.frame_count, 2);
    let motion = render_layered_motion(&legacy_zlib, style, None);
    assert_eq!(motion.forward.len(), 2);
    assert!(motion.reverse.is_none());
}

#[test]
fn line_mask_detection_is_variant_exact_and_covers_cut_d() {
    use nsh_icons_kubai::line::{
        Icon as LineIcon, IconStyle as LineStyle, Variant as LineVariant,
        record_uses_mask_for_variant,
    };

    let a11y = LineIcon::from_name("accessibility").expect("accessibility icon");
    assert!(!a11y.uses_mask_for_variant(LineVariant::Outline));
    assert!(!a11y.uses_mask_for_variant(LineVariant::LineDuo));
    assert!(a11y.uses_mask_for_variant(LineVariant::SolidTint));
    assert!(a11y.uses_mask_for_variant(LineVariant::Fill));

    // Verify rendered SVG for Outline contains no <mask> while Fill does.
    let outline_svg = a11y.svg(LineStyle {
        variant: LineVariant::Outline,
        ..LineStyle::default()
    });
    let fill_svg = a11y.svg(LineStyle {
        variant: LineVariant::Fill,
        ..LineStyle::default()
    });
    assert!(!outline_svg.contains("<mask "));
    assert!(fill_svg.contains("<mask "));

    // Verify `cutD` triggers mask detection even when `cut`/`gap`/`occ` are absent.
    let cut_d_json = r##"{"snaps":[{"s":2,"o":[{"d":"M0 0L10 10","k":"line","key":"a","part":"#0"},{"d":"M2 2L8 8","k":"line","key":"b","part":"#1","cutD":"M2 2L8 8"}]}]}"##;
    assert!(record_uses_mask_for_variant(
        cut_d_json,
        LineVariant::Outline
    ));
}
