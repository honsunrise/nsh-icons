//! Regression for clipped/nested highlight filters in the actual NSH SVG renderer.
#![cfg(feature = "data")]
use nsh_icons_kubai::{Icon, IconStyle, Variant};

#[test]
fn nested_highlights_render_at_small_and_retina_sizes() {
    // baby-bottle's clipped milk layer used to panic in resvg's arithmetic
    // composite at 48px. Exercise adjacent icons and both palette treatments.
    for icon in [
        Icon::BabyBottle,
        Icon::BabyBottleClock,
        Icon::Folder,
        Icon::Languages,
    ] {
        for variant in [Variant::Color, Variant::Soft] {
            let svg = icon.svg(IconStyle {
                variant,
                ..Default::default()
            });
            for size in [16, 24, 48, 96, 192] {
                let raster = nsh_core::svg::rasterize(svg.as_bytes(), size)
                    .unwrap_or_else(|error| panic!("{} at {size}px: {error}", icon.name()));
                assert!(
                    raster.pixels.chunks_exact(4).any(|pixel| pixel[3] > 0),
                    "{} at {size}px lost all visible pixels",
                    icon.name()
                );
            }
        }
    }
}

#[cfg(feature = "animation")]
#[test]
fn rotated_and_clipped_animation_poses_render() {
    for icon in [Icon::BabyBottle, Icon::Parking, Icon::Languages] {
        let frames = icon.frames(IconStyle::default());
        for index in [0, 15, 30, 45, 60] {
            let raster = nsh_core::svg::rasterize(frames[index].as_bytes(), 96)
                .unwrap_or_else(|error| panic!("{} pose {index}: {error}", icon.name()));
            // languages narrows both cards to scaleX=.001 at its midpoint:
            // an edge-on turn may legitimately cover no pixel at this size.
            if icon != Icon::Languages || index != 30 {
                assert!(
                    raster.pixels.chunks_exact(4).any(|pixel| pixel[3] > 0),
                    "{} pose {index} lost all visible pixels",
                    icon.name()
                );
            }
        }
    }
}

#[test]
fn all_duotone_and_line_icons_rasterize_natively() {
    use nsh_icons_kubai::{duotone, line};

    let duo_style = duotone::IconStyle::default();
    for &icon in duotone::ALL_ICONS {
        let svg = icon.svg(duo_style);
        let raster = nsh_core::svg::rasterize(svg.as_bytes(), 48)
            .unwrap_or_else(|error| panic!("duotone {}: {error}", icon.name()));
        assert!(
            raster.pixels.chunks_exact(4).any(|pixel| pixel[3] > 0),
            "duotone {} rendered empty",
            icon.name()
        );
    }

    for variant in [
        line::Variant::Outline,
        line::Variant::LineDuo,
        line::Variant::Fill,
        line::Variant::SolidTint,
    ] {
        let style = line::IconStyle {
            variant,
            ..Default::default()
        };
        for &icon in line::ALL_ICONS {
            let svg = icon.svg(style);
            let raster = nsh_core::svg::rasterize(svg.as_bytes(), 48)
                .unwrap_or_else(|error| panic!("line {} ({variant:?}): {error}", icon.name()));
            assert!(
                raster.pixels.chunks_exact(4).any(|pixel| pixel[3] > 0),
                "line {} ({variant:?}) rendered empty",
                icon.name()
            );
        }
    }

    // Also rasterize mid-motion poses for representative Duotone & Line effects.
    for name in ["folder", "alarm-clock", "bell", "mail"] {
        let duo = duotone::Icon::from_name(name).unwrap();
        let mid = duo.svg_at(duo_style, 0.5);
        let raster = nsh_core::svg::rasterize(mid.as_bytes(), 96).unwrap();
        assert!(raster.pixels.chunks_exact(4).any(|pixel| pixel[3] > 0));
    }
    for name in ["folder", "alarm-clock", "globe", "wifi", "door", "check"] {
        let ln = line::Icon::from_name(name).unwrap();
        let style = line::IconStyle::default();
        let mid = ln.svg_at(style, ln.duration_ms(style.variant) * 0.4);
        let raster = nsh_core::svg::rasterize(mid.as_bytes(), 96).unwrap();
        assert!(raster.pixels.chunks_exact(4).any(|pixel| pixel[3] > 0));
    }
}
