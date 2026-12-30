<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/hero-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/hero-light.svg" />
    <img alt="nsh-icons — 267 open icon sets and 475,609 SVGs (11,108 animated) for Native Shell Rust and TSX apps" src="docs/hero-light.svg" width="100%" />
  </picture>
</p>

<p align="center">
  <a href="https://honsunrise.github.io/nsh-icons/">Icon Browser</a> ·
  <a href="examples/tsx-app/App.tsx">TSX Example</a> ·
  <a href="examples/rust-app/native/src/lib.rs">Rust Example</a> ·
  <a href="collections/README.md">Licensing Policy</a>
</p>

---

**nsh-icons** is an offline, native icon library ecosystem for [Native Shell (NSH)](https://nsh.dev/) (`>=0.11`), shipping **267 audited open icon sets** (**475,609 icons**, including **11,108 animated icons across 13 sets**) as standalone Rust crates and `nshm` modules, paired with a lazy-loaded NSH WebAssembly catalog.

- **Zero runtime dependencies** — Original upstream SVGs are embedded at compile time; no network fetches, asset registration, or JS icon bundles.
- **Unified API across all 267 sets** — Every icon set supports the same `nsh-icons-core` `<Icon icon={icon("...")} />` interface in TSX and `COLLECTION.icon("...")` lookup across all 264 standard SVG collections.
- **Core native animation** — `nsh-icons-core` ships a shared double-buffered animation runtime and SVG SMIL / CSS `@keyframes` frame sampler (`hover_icon`, `animated_icon`, `<Icon animated />`) used across Kubai, Line MD, Lucide Animated, Heroicons Animated, AnimateIcons, Meteocons, SVG Spinners, and SVG Loaders.
- **On-demand decoding & web chunking** — Collections decompress only the icons you render; the web browser loads a minimal `nsh.wasm` shell with 512 KB viewport binary packs.
- **Audited provenance** — Every collection retains its verbatim upstream license text, attribution, and (for copyleft sets) reproducible corresponding source.

## Packages

Install only the icon set crates your application needs.

| Package | Icons | API & Capabilities |
| --- | ---: | --- |
| `nsh-icons-<prefix>` (264 sets, including `nsh-icons-lucide`, `nsh-icons-tabler`, `nsh-icons-line-md`, `nsh-icons-lucide-animated`, ...) | 470,179 | **Unified SVG collections** — on-demand zlib catalog (`COLLECTION.icon("name")` in Rust, `icon("name")` + `<Icon />` in TSX), including animated sets (`line-md`, `lucide-animated`, `heroicons-animated`, `animateicons`, `meteocons`, `svg-spinners`, `svg-loaders`, `struq`, `eos-icons`) |
| [`nsh-icons-kubai`](crates/nsh-icons-kubai/README.md) | 5,430 | **Multi-style animated library (`0.28.2`)** — supports both unified `icon("name")` + `<Icon />` and dedicated multi-variant components across three styles: **Layered** (3,166, `Color`/`Soft`), **Duotone** (814), and **Line** (1,450, optical strokes & 4 variants) |
| [`nsh-icons-semantic`](crates/nsh-icons-semantic/README.md) | 243 (×22 static) · 147 (×5 animated) | **Zero-asset semantic intersection** — canonical UI icons (`SemanticIcon` & `AnimatedSemanticIcon` in Rust, `<SemanticIcon />` / `<AnimatedSemanticIcon />` in TSX) mapped across 22 curated static sets and 5 animated sets so apps can switch icon sets without changing call sites |
| `nsh-icons-core` | — | Shared SVG decoding, `Glyph`, `icon_set!`, SMIL/CSS animation sampler, double-buffered playback (`hover_icon`, `animated_icon`), and TSX `<Icon animated />` runtime |

## Quick Start

### TSX (`nshm`)

```sh
nsh add nsh-icons-core
nsh add nsh-icons-lucide
nsh add nsh-icons-kubai
nsh add nsh-icons-tabler
```

```tsx
import { Icon } from "nsh-icons-core";
import { icon as lucide } from "nsh-icons-lucide";
import { icon as tabler } from "nsh-icons-tabler";
import { Folder, KubaiIcon, icon as kubai } from "nsh-icons-kubai";
import { Folder as DuotoneFolder, KubaiDuotoneIcon } from "nsh-icons-kubai/duotone";
import { Globe as LineGlobe, KubaiLineIcon } from "nsh-icons-kubai/line";

// Unified <Icon /> API works across every set (static poses for Kubai; `animated` for SMIL/CSS sets)
<Icon icon={lucide("search")} class="text-muted-foreground" />
<Icon icon={lucide("settings")} size={20} strokeWidth={1.5} label="Settings" />
<Icon icon={tabler("home")} size={20} color="#b84a27" />
<Icon icon={kubai("folder")} size={24} />

// Kubai-specific multi-variant & sampled animation components (`animated`)
<KubaiIcon icon={Folder} size={28} variant="color" accent="#b84a27" animated />
<KubaiDuotoneIcon icon={DuotoneFolder} size={24} accent="#b84a27" animated />
<KubaiLineIcon icon={LineGlobe} size={24} variant="line-duo" strokeWidth={1.75} color="#b84a27" animated />
```

Runnable standalone project: [`examples/tsx-app`](examples/tsx-app/README.md).

### Rust

```toml
[dependencies]
nsh-core = "0.11.0"
nsh-icons-core = "0.2.1"
nsh-icons-lucide = "0.2.0"
nsh-icons-kubai = "0.2.0"
nsh-icons-tabler = "0.2.0"
```

```rust
use nsh_core::prelude::*;
use nsh_icons_core::{Rgb, icon, icon_with, labeled_icon};
use nsh_icons_kubai as kubai;
use nsh_icons_lucide::COLLECTION as LUCIDE;
use nsh_icons_tabler::COLLECTION as TABLER;

#[component]
fn Toolbar() -> impl IntoElement {
    let search = LUCIDE.icon("search").unwrap();
    let settings = LUCIDE.icon("settings").unwrap();
    let home = TABLER.icon("home").unwrap();

    view().flex_row().items_center().gap(px(12.0))
        .child(icon(search).size(px(20.0)).text_color(rgb(0xb84a27)))
        .child(labeled_icon(settings, "Settings").size(px(20.0)))
        .child(icon_with(home, Rgb::new(0xb8, 0x4a, 0x27)).size(px(20.0)))
        .child(kubai::hover_icon(kubai::Icon::Folder, Default::default()).size(px(28.0)))
        .child(kubai::duotone::hover_icon(kubai::duotone::Icon::Folder, Default::default()).size(px(24.0)))
        .child(kubai::line::hover_icon(kubai::line::Icon::Globe, Default::default()).size(px(24.0)))
}
```

Runnable standalone project: [`examples/rust-app`](examples/rust-app/README.md).

### Raw SVG without NSH

Disable default features to use any crate purely as an embedded SVG catalog without depending on `nsh-core`:

```toml
[dependencies]
nsh-icons-lucide = { version = "0.1.0", default-features = false }
nsh-icons-tabler = { version = "0.1.0", default-features = false }
```

```rust
let search = nsh_icons_lucide::COLLECTION.icon("search").unwrap().svg();
let home = nsh_icons_tabler::COLLECTION.icon("home").unwrap().svg();
```

## Icon Browser Site

The [`website/`](website/) app is an NSH Rust/WebAssembly catalog showcasing all 267 sets with:

- **12-language UI & offline search** (Chinese Simplified/Traditional, English, Japanese, Korean, French, German, Spanish, Portuguese, Russian, Arabic with RTL layout, Hindi)
- **License tier filtering** (`Permissive`, `Attribution`, `Copyleft`, `Mixed / NC / ND`) and an **in-app License & Attribution Reader**
- **Specimen Inspector** with optical zoom preview (up to `2.5×`, capped at `128px`), stepless decimal size & stroke-width controls, ink customization, timeline scrubbing and animation playback, and copy-ready TSX, Rust, and CLI install snippets
- **Light & Dark Studio** themes

### Run locally

Requires NSH `0.11.0`, `wasm32-unknown-unknown`, and LLVM `clang` / `llvm-ar`:

```sh
NSH_VERSION=v0.11.0 curl -fsSL https://nsh.dev/install.sh | sh
rustup target add wasm32-unknown-unknown

export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
nsh run website --target web --port 4180
```

## Repository Layout

```text
crates/
  nsh-icons-core/     Shared decoding, Glyph constants, icon_set!, SMIL/CSS animation, TSX <Icon />
  nsh-icons-semantic/ Zero-asset semantic icon intersection across 22 static & 5 animated UI icon sets
  nsh-icons-kubai/    Multi-style Kubai library & sampled native animation
  nsh-icons-*/        264 unified collection crates (including nsh-icons-lucide, plus internal data shards)
  nsh-icons-catalog/  Internal umbrella registry
collections/          Audited policy, flat license texts (<prefix>.txt), and source locks
examples/             Standalone runnable TSX and Rust NSH example apps
tools/collections/    Rust publisher acquisition, adapters, and reproducible packaging
tools/xtask/          Rust workspace CLI (website packs, release, icon generators)
website/              NSH WebAssembly icon browser site
```

## Development

```sh
cargo test -p nsh-icons-core -p nsh-icons-lucide -p nsh-icons-kubai
cargo test --manifest-path tools/collections/Cargo.toml --locked
cargo test --manifest-path tools/xtask/Cargo.toml --locked
cargo xtask website sync-icon-licenses --check
cargo xtask website build-packs
cargo test --manifest-path website/native/Cargo.toml --lib
nsh test website/keyboard.test.tsx
```

## Licensing

- **Wrapper code, tooling, and site source**: [MIT License](LICENSE).
- **Icon artwork**: Each collection retains its original upstream publisher license verbatim. Trademark rights for brand logos remain with their respective owners.
- Full policy, tier definitions, and verbatim grants live in [`collections/README.md`](collections/README.md), [`collections/policy.json`](collections/policy.json), and [`collections/licenses/`](collections/licenses/).
