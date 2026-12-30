//! Native icon workbench for Lucide, Kubai and license-approved publisher sets.
//! All 267 icon sets load on demand from 512 KB static binary packs so the
//! compiled WebAssembly shell stays minimal and initial load is fast.

mod assets;
mod clipboard;
mod i18n;
mod icon_licenses;
mod model;
mod route;
mod search;
mod state;
mod store;
mod theme;
mod ui;

use nsh_core::prelude::*;

/// The site's UI set, fonts, and lazy-loaded icon packs.
#[native_module("site/native")]
fn native(registry: &mut Registry) {
    registry.assets(assets!());
}

/// A searchable catalog with on-demand pack loading, universal native animation,
/// and reproducible TSX / Rust / CLI usage snippets.
#[component]
pub fn App() -> impl IntoElement {
    let content = || {
        let site = state::SiteState::new();
        view()
            .test_id("site-root")
            .size_full()
            .child(ui::workbench(site))
            .into_element()
    };
    if os().is_desktop() && idiom() != nsh_core::platform::Idiom::Terminal {
        nsh_core::element::desktop::window()
            .id("main")
            .title("NSH Icons")
            .content(content)
            .into_element()
    } else {
        content()
    }
}
