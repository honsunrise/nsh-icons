//! Standalone NSH 0.11 Rust example consuming `nsh-icons-core`,
//! `nsh-icons-lucide`, `nsh-icons-kubai`, and `nsh-icons-tabler`.

use nsh_core::prelude::*;
use nsh_icons_core::{Glyph, icon, icon_set, icon_with, labeled_icon, svg_icon};
use nsh_icons_kubai as kubai;
use nsh_icons_lucide::COLLECTION as LUCIDE;
use nsh_icons_tabler::{COLLECTION as TABLER, Rgb};

struct CustomGlyphs;

impl CustomGlyphs {
    const FILE: Glyph = Glyph::new(
        "file",
        "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2'%3E%3Cpath d='M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z'/%3E%3Cpath d='M14 2v4a2 2 0 0 0 2 2h4'/%3E%3C/svg%3E",
    );
    const FOLDER: Glyph = Glyph::new(
        "folder",
        "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2'%3E%3Cpath d='M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z'/%3E%3C/svg%3E",
    );
}

icon_set!(pub FileIcons, [CustomGlyphs::FILE, CustomGlyphs::FOLDER]);

#[native_module("rust-example/native")]
fn native(_registry: &mut Registry) {}

fn content() -> AnyElement {
    let dark_mode = signal(false);
    let search = LUCIDE.icon("search").expect("lucide search icon exists");
    let settings = LUCIDE.icon("settings").expect("lucide settings icon exists");
    let sun = LUCIDE.icon("sun").expect("lucide sun icon exists");
    let moon = LUCIDE.icon("moon").expect("lucide moon icon exists");
    let home = TABLER.icon("home").expect("tabler home icon exists");
    let folder_glyph = FileIcons::get("folder").expect("folder is in FileIcons");

    view()
        .size_full()
        .p(px(24.0))
        .gap(px(16.0))
        .bg(move || {
            if dark_mode.get() {
                rgb(0x141210)
            } else {
                rgb(0xf6f4ef)
            }
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(rgb(0xe5e0d6))
                .child(icon(search).size(px(18.0)).text_color(rgb(0x6b655c)))
                .child(
                    text("Standalone Rust nshm example")
                        .text_size(px(14.0))
                        .text_color(move || {
                            if dark_mode.get() {
                                rgb(0xf3efe8)
                            } else {
                                rgb(0x1c1917)
                            }
                        }),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .child(
                    labeled_icon(settings, "Settings")
                        .size(px(22.0))
                        .text_color(rgb(0x1c1917)),
                )
                .child(
                    labeled_icon(folder_glyph, "File set folder")
                        .size(px(22.0))
                        .text_color(rgb(0x1c1917)),
                )
                .child(
                    icon_with(home, Rgb::new(0xb8, 0x4a, 0x27))
                        .size(px(22.0))
                        .accessible(true)
                        .label("Tabler home"),
                )
                .child(
                    kubai::hover_icon(
                        kubai::Icon::Folder,
                        kubai::IconStyle {
                            accent: kubai::Rgb::new(0xb8, 0x4a, 0x27),
                            ..kubai::IconStyle::default()
                        },
                    )
                    .size(px(28.0))
                    .accessible(true)
                    .label("Kubai folder"),
                )
                .child(
                    kubai::duotone::hover_icon(
                        kubai::duotone::Icon::Folder,
                        kubai::duotone::IconStyle {
                            accent: kubai::Rgb::new(0xb8, 0x4a, 0x27),
                            ..kubai::duotone::IconStyle::default()
                        },
                    )
                    .size(px(24.0))
                    .accessible(true)
                    .label("Kubai duotone folder"),
                )
                .child(
                    kubai::line::hover_icon(
                        kubai::line::Icon::Globe,
                        kubai::line::IconStyle {
                            color: kubai::Rgb::new(0xb8, 0x4a, 0x27),
                            variant: kubai::line::Variant::LineDuo,
                            ..kubai::line::IconStyle::default()
                        },
                    )
                    .size(px(24.0))
                    .accessible(true)
                    .label("Kubai line globe"),
                )
                .child(
                    view()
                        .test_id("theme-toggle")
                        .role(AccessibilityRole::Button)
                        .accessible(true)
                        .focusable(true)
                        .label(move || {
                            if dark_mode.get() {
                                "Use light theme"
                            } else {
                                "Use dark theme"
                            }
                        })
                        .p(px(8.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(rgb(0xe5e0d6))
                        .on_press(move |_: &()| dark_mode.set(!dark_mode.get()))
                        .child(dynamic(move || {
                            let glyph = if dark_mode.get() { sun } else { moon };
                            svg_icon(glyph).size(px(18.0)).text_color(rgb(0xb84a27))
                        })),
                ),
        )
        .into_element()
}

/// Root component for the standalone Rust NSH example.
#[component]
pub fn App() -> impl IntoElement {
    if os().is_desktop() && idiom() != nsh_core::platform::Idiom::Terminal {
        nsh_core::element::desktop::window()
            .id("main")
            .title("nsh-icons Rust example")
            .content(content)
            .into_element()
    } else {
        content()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_crates_resolve_independently() {
        assert!(LUCIDE.icon("search").is_some());
        assert_eq!(FileIcons::get("folder"), Some(CustomGlyphs::FOLDER));
        assert_eq!(FileIcons::get("missing"), None);
        assert!(TABLER.icon("home").is_some());
        assert!(kubai::Icon::Folder.svg(Default::default()).contains("<svg"));
        assert!(kubai::duotone::Icon::Folder.svg(Default::default()).contains("<svg"));
        assert!(kubai::line::Icon::Globe.svg(Default::default()).contains("<svg"));
    }
}
