//! End-to-end integration tests for the pure-Rust Kubai Style Engine (`0.2.0`),
//! including full-catalog native rasterization across continuous shapes and
//! pixel-by-pixel fidelity verification against upstream `packages/style/src/engine.js`
//! when `KUBAI_UPSTREAM` is set.
#![cfg(feature = "data")]

use std::path::Path;
use std::process::Command;

use nsh_icons_kubai::line::{self, Icon, IconStyle, LineCap, LinePreset, LineShape, Variant};

fn assert_valid_svg(svg: &str, ctx: &str) {
    let doc = roxmltree::Document::parse(svg)
        .unwrap_or_else(|e| panic!("{ctx}: invalid SVG XML: {e}\n{svg}"));
    assert_eq!(doc.root_element().attribute("viewBox"), Some("0 0 24 24"));
    assert!(
        !svg.contains("NaN") && !svg.contains("Infinity") && !svg.contains("undefined"),
        "{ctx}: numeric poison in SVG:\n{svg}"
    );
}

#[test]
fn all_1463_line_icons_render_and_rasterize_across_continuous_style_engine_shapes() {
    assert!(line::ALL_ICONS.len() >= 1463);

    let shapes = [
        ("round", LineShape::ROUND),
        ("neutral", LineShape::NEUTRAL),
        ("slider-50", LineShape::from_slider(50.0)),
        ("crisp", LineShape::CRISP),
        ("sharp", LineShape::SHARP),
        (
            "custom-4axis",
            LineShape::new(0.35, 0.75, 0.25, LineCap::Flat),
        ),
    ];

    for (label, shape) in shapes {
        let style = IconStyle {
            shape,
            variant: Variant::Outline,
            stroke_width: 2.0,
            ..IconStyle::default()
        };
        for &icon in line::ALL_ICONS {
            let svg = icon.svg(style);
            assert_valid_svg(&svg, &format!("{} ({label})", icon.name()));
            let raster = nsh_core::svg::rasterize(svg.as_bytes(), 32)
                .unwrap_or_else(|e| panic!("{} ({label}) failed rasterize: {e}", icon.name()));
            assert!(
                raster.pixels.chunks_exact(4).any(|px| px[3] > 0),
                "{} ({label}) rendered completely transparent",
                icon.name()
            );
        }
    }
}

#[test]
fn representative_complex_icons_morph_smoothly_and_animate_in_all_variants() {
    let complex_names = [
        "folder",
        "folder-plus",
        "users",
        "bell",
        "bell-off",
        "bell-circle",
        "printer",
        "credit-card-plus",
        "sticky-note",
        "speaker",
        "mail",
        "mail-question-mark",
        "heart-circle",
        "file-search",
        "file-down",
        "contact-book",
        "battery-charging",
        "basketball",
        "pointer",
        "donut",
        "ladybug",
        "plug-zap",
        "brick-wall-fire",
        "database-check",
        "globe-code",
        "eye-off",
    ];

    for name in complex_names {
        let icon = Icon::from_name(name).unwrap_or_else(|| panic!("missing icon {name}"));
        for variant in [
            Variant::Outline,
            Variant::LineDuo,
            Variant::Fill,
            Variant::SolidTint,
        ] {
            for (stroke_width, shape) in [
                (1.5, LineShape::ROUND),
                (1.75, LineShape::from_slider(42.0)),
                (2.0, LineShape::CRISP),
                (2.0, LineShape::SHARP),
                (2.5, LineShape::new(0.25, 0.6, 0.15, LineCap::Flat)),
            ] {
                let style = IconStyle {
                    variant,
                    stroke_width,
                    shape,
                    ..IconStyle::default()
                };
                let rest = icon.svg(style);
                assert_valid_svg(&rest, &format!("{name} {variant:?} sw={stroke_width}"));
                #[cfg(feature = "animation")]
                {
                    let frames = icon.frames(style);
                    assert_eq!(frames.len(), 61, "{name} frame count");
                    assert_eq!(frames[0], rest, "{name} {variant:?} frame 0 != rest");
                    for &idx in &[15usize, 30, 45, 60] {
                        assert_valid_svg(&frames[idx], &format!("{name} {variant:?} frame {idx}"));
                        let _ = nsh_core::svg::rasterize(frames[idx].as_bytes(), 48)
                            .unwrap_or_else(|e| panic!("{name} frame {idx} rasterize: {e}"));
                    }
                }
            }
        }
    }

    // Verify continuous slider produces distinct intermediate geometry across 0 -> 20 -> 50 -> 67 -> 100.
    let folder = Icon::from_name("folder").unwrap();
    let svgs: Vec<String> = [0.0, 20.0, 50.0, 67.0, 100.0]
        .into_iter()
        .map(|x| {
            folder.svg(IconStyle {
                shape: LineShape::from_slider(x),
                ..IconStyle::default()
            })
        })
        .collect();
    for pair in svgs.windows(2) {
        assert_ne!(
            pair[0], pair[1],
            "continuous slider steps should morph geometry"
        );
    }

    assert_eq!(LineShape::parse("round"), Some(LineShape::ROUND));
    assert_eq!(LineShape::parse("neutral"), Some(LineShape::NEUTRAL));
    assert_eq!(LineShape::parse("crisp"), Some(LineShape::CRISP));
    assert_eq!(LineShape::parse("sharp"), Some(LineShape::SHARP));
    assert_eq!(LineShape::parse("50"), Some(LineShape::from_slider(50.0)));
    assert_eq!(LinePreset::Crisp.shape(), LineShape::CRISP);
}

fn pixel_rmse_and_max_diff(a: &[u8], b: &[u8]) -> (f64, u8) {
    assert_eq!(a.len(), b.len());
    let mut sq_sum = 0.0_f64;
    let mut max_diff = 0u8;
    for (&pa, &pb) in a.iter().zip(b.iter()) {
        let diff = pa.abs_diff(pb);
        if diff > max_diff {
            max_diff = diff;
        }
        let df = diff as f64;
        sq_sum += df * df;
    }
    let rmse = (sq_sum / a.len() as f64).sqrt();
    (rmse, max_diff)
}

#[test]
fn upstream_js_pixel_fidelity_across_all_1463_icons_when_kubai_upstream_is_present() {
    let Ok(upstream) = std::env::var("KUBAI_UPSTREAM") else {
        return;
    };
    let upstream_path = Path::new(&upstream);
    if !upstream_path.join("packages/style/src/engine.js").exists() {
        panic!(
            "KUBAI_UPSTREAM={} missing packages/style/src/engine.js",
            upstream_path.display()
        );
    }

    #[derive(Clone, Copy)]
    struct ProbeCase {
        label: &'static str,
        js_shape: &'static str,
        rust_shape: LineShape,
        variant: Variant,
        stroke_width: f32,
    }

    let cases = [
        ProbeCase {
            label: "round-outline-2.0",
            js_shape: "{ corner: 1, smooth: 1, space: 1, cap: 'round' }",
            rust_shape: LineShape::ROUND,
            variant: Variant::Outline,
            stroke_width: 2.0,
        },
        ProbeCase {
            label: "neutral-duo-2.0",
            js_shape: "{ corner: 0.8, smooth: 0.5, space: 1, cap: 'round' }",
            rust_shape: LineShape::NEUTRAL,
            variant: Variant::LineDuo,
            stroke_width: 2.0,
        },
        ProbeCase {
            label: "slider50-outline-1.75",
            js_shape: "shapeAt(50)",
            rust_shape: LineShape::from_slider(50.0),
            variant: Variant::Outline,
            stroke_width: 1.75,
        },
        ProbeCase {
            label: "crisp-tint-2.0",
            js_shape: "{ corner: 0.6, smooth: 0, space: 0, cap: 'round' }",
            rust_shape: LineShape::CRISP,
            variant: Variant::SolidTint,
            stroke_width: 2.0,
        },
        ProbeCase {
            label: "sharp-outline-2.0",
            js_shape: "{ corner: 0, smooth: 0, space: 0, cap: 'flat' }",
            rust_shape: LineShape::SHARP,
            variant: Variant::Outline,
            stroke_width: 2.0,
        },
        ProbeCase {
            label: "sharp-fill-2.0",
            js_shape: "{ corner: 0, smooth: 0, space: 0, cap: 'flat' }",
            rust_shape: LineShape::SHARP,
            variant: Variant::Fill,
            stroke_width: 2.0,
        },
        ProbeCase {
            label: "sharp-outline-2.5",
            js_shape: "{ corner: 0, smooth: 0, space: 0, cap: 'flat' }",
            rust_shape: LineShape::SHARP,
            variant: Variant::Outline,
            stroke_width: 2.5,
        },
        ProbeCase {
            label: "sharp-fill-1.5",
            js_shape: "{ corner: 0, smooth: 0, space: 0, cap: 'flat' }",
            rust_shape: LineShape::SHARP,
            variant: Variant::Fill,
            stroke_width: 1.5,
        },
        ProbeCase {
            label: "custom4axis-outline-2.0",
            js_shape: "{ corner: 0.35, smooth: 0.75, space: 0.25, cap: 'flat' }",
            rust_shape: LineShape::new(0.35, 0.75, 0.25, LineCap::Flat),
            variant: Variant::Outline,
            stroke_width: 2.0,
        },
    ];

    let engine_url = format!(
        "file://{}",
        upstream_path
            .join("packages/style/src/engine.js")
            .canonicalize()
            .unwrap()
            .display()
    );
    let shape_url = format!(
        "file://{}",
        upstream_path
            .join("styles/line/styles.mjs")
            .canonicalize()
            .unwrap()
            .display()
    );

    let filter_set: Option<std::collections::HashSet<String>> = std::env::var("KUBAI_FILTER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let target_icons: Vec<line::Icon> = line::ALL_ICONS
        .iter()
        .copied()
        .filter(|i| filter_set.as_ref().is_none_or(|set| set.contains(i.name())))
        .collect();
    let all_names: Vec<&str> = target_icons.iter().map(|i| i.name()).collect();
    let names_json = serde_json::to_string(&all_names).unwrap();

    let mut total_checks = 0usize;
    let mut exact_pixel_matches = 0usize;
    let mut failures = Vec::<String>::new();

    for case in cases {
        let variant_str = case.variant.as_str();
        let sw = case.stroke_width;
        let js_script = format!(
            r##"
import {{ drawShaped }} from {engine_url:?};
import {{ shapeAt }} from {shape_url:?};
const names = {names_json};
const shape = {js_shape};
const resolveColors = (inner) => inner
  .replaceAll("__K__", "k")
  .replaceAll("var(--kl-light, color-mix(in srgb, currentColor 42%, var(--kl-bg, #FFFFFF)))", "#A09E9E")
  .replaceAll("var(--kl-fill, color-mix(in srgb, currentColor 20%, var(--kl-bg, #FFFFFF)))", "#D2D1D1")
  .replace(/var\(--ki-b,\s*([^)]+)\)/g, "$1")
  .replaceAll("currentColor", "#1C1917");
const out = names.map((name) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="96" height="96" fill="none">${{resolveColors(drawShaped({{
  name,
  variant: {variant_str:?},
  s: {sw},
  shape,
}}))}}</svg>`);
process.stdout.write(JSON.stringify(out));
"##,
            js_shape = case.js_shape
        );

        let output = Command::new("node")
            .arg("--input-type=module")
            .arg("-e")
            .arg(&js_script)
            .output()
            .expect("failed to spawn node for upstream JS comparison");
        if !output.status.success() {
            panic!(
                "upstream node drawShaped failed for {}: {}",
                case.label,
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let js_svgs: Vec<String> =
            serde_json::from_slice(&output.stdout).expect("parse upstream JS SVG array");
        assert_eq!(js_svgs.len(), target_icons.len());

        let rust_style = IconStyle {
            stroke_width: case.stroke_width,
            variant: case.variant,
            shape: case.rust_shape,
            ..IconStyle::default()
        };

        let mut case_worst_rmse = 0.0_f64;
        let mut case_worst_name = "";

        for (&icon, js_svg) in target_icons.iter().zip(js_svgs.iter()) {
            let rust_svg = icon.svg(rust_style);
            let js_ras = nsh_core::svg::rasterize(js_svg.as_bytes(), 48).unwrap_or_else(|e| {
                panic!("JS SVG rasterize {} ({}): {e}", icon.name(), case.label)
            });
            let rust_ras = nsh_core::svg::rasterize(rust_svg.as_bytes(), 48).unwrap_or_else(|e| {
                panic!(
                    "Rust SVG rasterize {} ({}): {e}\n{rust_svg}",
                    icon.name(),
                    case.label
                )
            });

            total_checks += 1;
            let (rmse, max_diff) = pixel_rmse_and_max_diff(&js_ras.pixels, &rust_ras.pixels);
            if max_diff == 0 {
                exact_pixel_matches += 1;
            }
            if rmse > case_worst_rmse {
                case_worst_rmse = rmse;
                case_worst_name = icon.name();
            }
            // Sub-pixel rounding (e.g. 0.001 SVG coordinate difference) produces RMSE < 1.5 out of 255.
            // Flag anything above RMSE 3.5 as a real geometric discrepancy!
            if rmse > 3.5 {
                failures.push(format!(
                    "{} [{}]: RMSE={rmse:.2} max_diff={max_diff}\n  JS:   {js_svg}\n  Rust: {rust_svg}",
                    icon.name(),
                    case.label
                ));
            }
        }
        eprintln!(
            "[fidelity] {:<24} checked {} icons — worst RMSE = {:.3} ({})",
            case.label,
            target_icons.len(),
            case_worst_rmse,
            case_worst_name
        );
    }

    eprintln!(
        "[fidelity] total checks = {total_checks}, bit-identical 48x48 rasters = {exact_pixel_matches} ({:.1}%), failures = {}",
        (exact_pixel_matches as f64 * 100.0) / total_checks as f64,
        failures.len()
    );

    if !failures.is_empty() {
        let preview = failures
            .iter()
            .take(30)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n");
        panic!(
            "{} / {total_checks} icon-shape checks exceeded RMSE 3.5:\n\n{preview}",
            failures.len()
        );
    }
}
