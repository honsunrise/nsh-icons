//! End-to-end pixel-fidelity integration tests comparing Stage 2 `tiny-skia` `VA01`
//! rasterization directly against `resvg` reference renders across static shapes,
//! gradients, clip paths, luminance/alpha masks, paint order, and animated mid-frames.

use nsh_icons_core::{CompiledIcon, IrPayload, RenderOptions, Rgb, rasterize_compiled_rgba};
use vecanim_compiler::{CompileOptions, compile_svg, svg_anim};

fn rasterize_resvg_straight_rgba(svg: &str, size: u32) -> Vec<u8> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opt, &resvg::usvg::Resolvers::default())
        .unwrap_or_else(|e| panic!("resvg parse failed: {e}\n{svg}"));
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let ts_size = tree.size();
    let scale = (size as f32 / ts_size.width()).min(size as f32 / ts_size.height());
    let tx = (size as f32 - ts_size.width() * scale) * 0.5;
    let ty = (size as f32 - ts_size.height() * scale) * 0.5;
    let ts = resvg::tiny_skia::Transform::from_translate(tx, ty).pre_scale(scale, scale);
    resvg::render(&tree, ts, &mut pixmap.as_mut());
    let mut pixels = pixmap.take();
    // Unpremultiply to straight RGBA8 for exact channel comparison against Stage 2 output.
    for px in pixels.chunks_exact_mut(4) {
        let a = px[3];
        if a > 0 && a < 255 {
            let a32 = u32::from(a);
            px[0] = ((u32::from(px[0]) * 255 + (a32 >> 1)) / a32).min(255) as u8;
            px[1] = ((u32::from(px[1]) * 255 + (a32 >> 1)) / a32).min(255) as u8;
            px[2] = ((u32::from(px[2]) * 255 + (a32 >> 1)) / a32).min(255) as u8;
        }
    }
    pixels
}

/// Computes mean absolute premultiplied channel error (0..255) and fraction of pixels differing by > 36
/// (`vecanim` computes exact 256-level analytical coverage, whereas `resvg`/`tiny-skia` quantizes
/// vertical coverage to 4x supersampling steps of 64/255, up to ±32/255 on horizontal subpixel edges).
fn compare_rgba(actual_straight: &[u8], expected_straight: &[u8]) -> (f64, f64) {
    assert_eq!(actual_straight.len(), expected_straight.len());
    let n_px = actual_straight.len() / 4;
    let mut sum_err = 0.0_f64;
    let mut mismatched_px = 0usize;
    for i in 0..n_px {
        let o = i * 4;
        let a1 = f64::from(actual_straight[o + 3]) / 255.0;
        let a2 = f64::from(expected_straight[o + 3]) / 255.0;
        let mut px_max =
            (f64::from(actual_straight[o + 3]) - f64::from(expected_straight[o + 3])).abs();
        sum_err += px_max;
        for c in 0..3 {
            let p1 = f64::from(actual_straight[o + c]) * a1;
            let p2 = f64::from(expected_straight[o + c]) * a2;
            let d = (p1 - p2).abs();
            sum_err += d;
            px_max = px_max.max(d);
        }
        if px_max > 36.0 {
            mismatched_px += 1;
        }
    }
    let mae = sum_err / (n_px as f64 * 4.0);
    let mismatch_ratio = mismatched_px as f64 / n_px as f64;
    (mae, mismatch_ratio)
}

fn assert_stage2_matches_resvg(
    label: &str,
    raw_svg: &str,
    color: Option<Rgb>,
    time_secs: Option<f32>,
) {
    let compiled = compile_svg(raw_svg, CompileOptions::default())
        .unwrap_or_else(|e| panic!("{label}: compile failed: {e}"));
    assert!(
        matches!(compiled.payload, IrPayload::Vector(_)),
        "{label}: expected IrPayload::Vector, got BakedFrames"
    );

    // Round-trip through deterministic VA01 binary format first!
    let encoded = compiled.encode();
    let decoded = CompiledIcon::decode(&encoded).expect("VA01 roundtrip decode");
    assert_eq!(
        compiled, decoded,
        "{label}: VA01 binary round-trip mismatch"
    );

    let actual = rasterize_compiled_rgba(
        &decoded,
        64,
        RenderOptions {
            time_ms: None,
            time_secs,
            color,
            stroke_width: None,
            apply_bleed: false,
            white_tint_mask: false,
        },
    )
    .expect("Stage 2 rasterization returned None");

    let ref_svg = match time_secs {
        Some(t) => svg_anim::sample_svg_at(raw_svg, t, color),
        None => match color {
            Some(rgb) => vecanim_compiler::svg::recolor_adaptive(raw_svg, rgb),
            None => raw_svg.to_owned(),
        },
    };
    let expected = rasterize_resvg_straight_rgba(&ref_svg, 64);

    let (mae, mismatch_ratio) = compare_rgba(&actual, &expected);
    assert!(
        mae < 1.5 && mismatch_ratio < 0.02,
        "{label}: Stage 2 vs resvg pixel divergence too high (MAE={mae:.3}, mismatch={:.2}%)",
        mismatch_ratio * 100.0
    );
}

#[test]
fn stage2_static_vector_shapes_gradients_clips_and_masks_match_resvg() {
    let tint = Some(Rgb::new(0x25, 0x63, 0xeb));

    // 1. Stroked Lucide-style paths, circles, rounded rects, lines, arcs.
    assert_stage2_matches_resvg(
        "lucide_clock_and_rect",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2" width="20" height="20" rx="5" ry="5"/><circle cx="12" cy="12" r="6"/><path d="M12 8v4l3 2"/><path d="M4 20a4 4 0 0 1 4-4"/></svg>"##,
        tint,
        None,
    );

    // 2. Linear & radial gradients (objectBoundingBox + userSpaceOnUse).
    assert_stage2_matches_resvg(
        "gradients_obb_and_user",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><linearGradient id="lg" x1="0%" y1="0%" x2="100%" y2="100%"><stop offset="0%" stop-color="#ff5500"/><stop offset="100%" stop-color="#0066ff"/></linearGradient><radialGradient id="rg" gradientUnits="userSpaceOnUse" cx="16" cy="16" r="6"><stop offset="0%" stop-color="#ffffff"/><stop offset="100%" stop-color="#11aa44" stop-opacity="0.5"/></radialGradient></defs><rect x="2" y="2" width="14" height="14" rx="3" fill="url(#lg)"/><circle cx="16" cy="16" r="6" fill="url(#rg)"/></svg>"##,
        None,
        None,
    );

    // 3. ClipPath union + group opacity + paint-order stroke-first.
    assert_stage2_matches_resvg(
        "clip_opacity_paint_order",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><clipPath id="cp"><circle cx="10" cy="12" r="7"/><circle cx="15" cy="12" r="6"/></clipPath></defs><g clip-path="url(#cp)" opacity="0.75"><rect x="2" y="2" width="20" height="20" fill="#2563eb" stroke="#ef4444" stroke-width="3" paint-order="stroke fill"/></g></svg>"##,
        None,
        None,
    );

    // 4. Luminance mask (Line MD style cutout) + alpha mask.
    assert_stage2_matches_resvg(
        "luminance_mask_cutout",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><mask id="m"><rect x="0" y="0" width="24" height="24" fill="#ffffff"/><path d="M4 4l16 16" stroke="#000000" stroke-width="4" stroke-linecap="round"/></mask></defs><circle cx="12" cy="12" r="9" fill="currentColor" mask="url(#m)"/></svg>"##,
        tint,
        None,
    );

    assert_stage2_matches_resvg(
        "alpha_mask",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><mask id="am" mask-type="alpha"><circle cx="12" cy="12" r="8" fill="#000000" fill-opacity="0.6"/></mask></defs><rect x="2" y="2" width="20" height="20" fill="#10b981" mask="url(#am)"/></svg>"##,
        None,
        None,
    );
}

#[test]
fn stage2_animated_smil_and_css_midframes_match_resvg() {
    let tint = Some(Rgb::new(0x11, 0x18, 0x27));

    // 1. SMIL stroke-dashoffset draw-in + opacity.
    let smil_draw = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 12h16" stroke-dasharray="16" stroke-dashoffset="16"><animate attributeName="stroke-dashoffset" values="16;0" dur="0.8s" fill="freeze"/></path><circle cx="12" cy="12" r="6" opacity="0"><animate attributeName="opacity" values="0;1" dur="0.8s" fill="freeze"/></circle></svg>"##;
    for t in [0.0, 0.25, 0.5, 0.8] {
        assert_stage2_matches_resvg(&format!("smil_draw_t{t}"), smil_draw, tint, Some(t));
    }

    // 2. SMIL animateTransform rotate + translate + scale.
    let smil_tf = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g><animateTransform attributeName="transform" type="rotate" values="0 12 12;180 12 12" dur="1s" fill="freeze"/><rect x="8" y="4" width="8" height="16" rx="2" fill="currentColor"/></g></svg>"##;
    for t in [0.0, 0.3, 0.7, 1.0] {
        assert_stage2_matches_resvg(&format!("smil_tf_t{t}"), smil_tf, tint, Some(t));
    }

    // 3. CSS @keyframes transform + transform-origin + opacity.
    let css_spin = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>@keyframes spin{0%{transform:rotate(0deg);opacity:.3}50%{transform:rotate(180deg);opacity:1}100%{transform:rotate(360deg);opacity:.3}}.arm{transform-origin:12px 12px;animation:spin 1s linear infinite}</style><rect class="arm" x="10" y="3" width="4" height="10" rx="2" fill="currentColor"/></svg>"##;
    for t in [0.0, 0.2, 0.5, 0.75] {
        assert_stage2_matches_resvg(&format!("css_spin_t{t}"), css_spin, tint, Some(t));
    }
}

#[test]
fn stage2_white_tint_mask_produces_exact_alpha_for_live_theme_tinting() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="8"/></svg>"##;
    let compiled = compile_svg(svg, CompileOptions::default()).expect("compile");
    assert!(compiled.is_pure_current_color());
    let mask_rgba = rasterize_compiled_rgba(
        &compiled,
        48,
        RenderOptions {
            white_tint_mask: true,
            ..RenderOptions::default()
        },
    )
    .expect("rasterize");
    let mut opaque_count = 0usize;
    for px in mask_rgba.chunks_exact(4) {
        if px[3] > 0 {
            assert_eq!(px[0], 255);
            assert_eq!(px[1], 255);
            assert_eq!(px[2], 255);
            opaque_count += 1;
        }
    }
    assert!(
        opaque_count > 100,
        "expected visible circle pixels, got {opaque_count}"
    );
}

#[test]
fn stage2_tight_quadratic_curve_obb_gradient_and_deep_nesting_match_resvg() {
    let tint = Some(Rgb::new(0x1f, 0x29, 0x37));

    // Quadratic Bézier where control-point hull height (100) is 2x tight curve height (50).
    let quad_grad = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><linearGradient id="qg" x1="0%" y1="0%" x2="0%" y2="100%"><stop offset="0%" stop-color="#ef4444"/><stop offset="100%" stop-color="#3b82f6"/></linearGradient></defs><path d="M0 0 Q50 100 100 0 Z" fill="url(#qg)"/></svg>"##;
    assert_stage2_matches_resvg("quad_tight_obb_grad", quad_grad, tint, None);

    // 26 nested `<g>` elements (> old depth-24 cap) must render identically to resvg.
    let mut deep =
        String::from(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"##);
    for _ in 0..26 {
        deep.push_str("<g>");
    }
    deep.push_str(r##"<circle cx="12" cy="12" r="8" fill="#10b981"/>"##);
    for _ in 0..26 {
        deep.push_str("</g>");
    }
    deep.push_str("</svg>");
    assert_stage2_matches_resvg("depth_26_nested_groups", &deep, tint, None);
    let deep_compiled = compile_svg(&deep, CompileOptions::default()).expect("deep compile");
    let deep_emitted = nsh_icons_core::emit_compiled_svg(&deep_compiled, RenderOptions::default());
    assert!(
        deep_emitted.contains("<circle"),
        "canonical SVG emitter must preserve depth-26 circle: {deep_emitted}"
    );

    // `<clipPath clip-rule="evenodd">` must punch the inner hole identically to resvg.
    let clip_eo = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><clipPath id="ce" clip-rule="evenodd"><path d="M2 2h20v20H2zM7 7h10v10H7z"/></clipPath></defs><rect x="2" y="2" width="20" height="20" fill="#6366f1" clip-path="url(#ce)"/></svg>"##;
    assert_stage2_matches_resvg("clip_path_evenodd", clip_eo, tint, None);

    // Single-axis rounded rect (`rx="5" ry="0"`) must stay sharp in both rasterizer and SVG emitter.
    let single_axis = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20" rx="5" ry="0" fill="#0ea5e9"/></svg>"##;
    assert_stage2_matches_resvg("rect_rx5_ry0", single_axis, tint, None);
    let sa_compiled = compile_svg(single_axis, CompileOptions::default()).expect("sa");
    let sa_svg = nsh_icons_core::emit_compiled_svg(&sa_compiled, RenderOptions::default());
    assert!(
        !sa_svg.contains("rx="),
        "ry=0 sharp rect must not emit bare rx=: {sa_svg}"
    );

    // Very small positive viewBox dimensions (including < 1e-12) must not round down to zero.
    for dim in ["0.00001", "1e-13"] {
        let tiny_vb = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {dim} {dim}"><rect width="{dim}" height="{dim}" fill="#000"/></svg>"##
        );
        let tiny_compiled = compile_svg(&tiny_vb, CompileOptions::default()).expect("tiny");
        let tiny_svg = nsh_icons_core::emit_compiled_svg(&tiny_compiled, RenderOptions::default());
        assert!(
            !tiny_svg.contains(r#"viewBox="0 0 0 0""#),
            "tiny positive viewBox ({dim}) must not round to zero: {tiny_svg}"
        );
    }
}
