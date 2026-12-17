//! Native macOS gallery: static / soft / hover+focus / controlled animation.
//! No fonts or runtime resource registration are needed for this icon-only demo.
#[cfg(target_os = "macos")]
use nsh_core::prelude::*;
#[cfg(target_os = "macos")]
use nsh_icons_kubai::{Icon, IconStyle, Rgb, Variant, animated_icon, hover_icon, icon_with};

#[cfg(target_os = "macos")]
#[component]
fn Gallery() -> impl IntoElement {
    let names = [Icon::Folder, Icon::CalendarCheck, Icon::Heart, Icon::Lock];
    let active = signal(false);
    if std::env::args().any(|arg| arg == "--animate") {
        set_interval(std::time::Duration::from_millis(1100), move || {
            active.update(|value| *value = !*value);
        });
    }
    let colors = [
        Rgb::new(83, 147, 255),
        Rgb::new(34, 197, 94),
        Rgb::new(244, 63, 94),
        Rgb::new(168, 85, 247),
    ];
    let row = || {
        view()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(24.0))
    };
    let mut static_row = row();
    let mut soft_row = row();
    let mut hover_row = row();
    let mut controlled_row = row();
    for (name, accent) in names.into_iter().zip(colors) {
        let style = IconStyle {
            accent,
            ..Default::default()
        };
        static_row = static_row.child(icon_with(name, style).size(px(72.0)));
        soft_row = soft_row.child(
            icon_with(
                name,
                IconStyle {
                    variant: Variant::Soft,
                    ..style
                },
            )
            .size(px(72.0)),
        );
        hover_row = hover_row.child(
            hover_icon(name, style)
                .size(px(72.0))
                .focusable(true)
                .accessible(true)
                .label(format!("{} — hover or focus", name.name()))
                .test_id(&format!("hover-{}", name.name())),
        );
        controlled_row = controlled_row.child(
            animated_icon(name, style, active)
                .size(px(72.0))
                .test_id(&format!("controlled-{}", name.name())),
        );
    }
    // Click anywhere on the bottom row to toggle all four controlled icons.
    controlled_row = controlled_row
        .on_press(move || active.update(|v| *v = !*v))
        .focusable(true)
        .accessible(true)
        .label("Toggle controlled animations")
        .role(AccessibilityRole::Button)
        .test_id("toggle");
    view()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(16.0))
        .p(px(24.0))
        .bg(if dark() { rgb(0x18181b) } else { rgb(0xfafafa) })
        .child(static_row)
        .child(soft_row)
        .child(hover_row)
        .child(controlled_row)
}

#[cfg(target_os = "macos")]
fn main() -> impl std::process::Termination {
    use nsh_platform_macos as platform;
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<Gallery>()),
        platform::AppOptions {
            title: "nsh-icons-kubai · Static / Soft / Hover / Click".into(),
            app_id: "dev.nsh.icons.kubai.gallery".into(),
            size: (460, 440),
            appearance: if std::env::args().any(|arg| arg == "--light") {
                platform::Appearance::Light
            } else {
                platform::Appearance::System
            },
            ..Default::default()
        },
    )
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("This gallery launcher is macOS-only; the library uses portable NSH Image APIs.");
    std::process::exit(1);
}
