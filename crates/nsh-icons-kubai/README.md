# nsh-icons-kubai

Wraps [Kubai Icons](https://github.com/kubai087/kubai-icons) (`0.33.0`) as a Rust & TSX (`nshm`) icon library for [Native Shell (nsh.dev)](https://nsh.dev/). Contains **5,453 icons** across all three animated upstream styles:

- **Layered** (`nsh_icons_kubai::*`, `nsh-icons-kubai`): **3,168 icons** (1,002 base icons plus 2,166 badge / off variants) with `Color` / `Soft` palettes and 61-pose sampled vector animation.
- **Two-tone solid (Duotone)** (`nsh_icons_kubai::duotone`, `nsh-icons-kubai/duotone`): **822 icons** on a 16×16 grid rendered natively in Rust with overshoot hover animations.
- **Line** (`nsh_icons_kubai::line`, `nsh-icons-kubai/line`): **1,463 icons** on a 24×24 grid with the pure-Rust **Kubai Style Engine (`0.2.0`)** (continuous `0..=100` Round-to-Sharp slider, `Round` / `Neutral` / `Crisp` / `Sharp` presets, and independent `Corners` / `Curves` / `Spacing` / `Line ends` axes), continuous optical stroke weights, 4 variants (`Outline`, `LineDuo`, `Fill`, `SolidTint`), and native spring, keyframe, scan, and looping animations.

This crate belongs to the [nsh-icons](https://github.com/honsunrise/nsh-icons) repository; `nsh-icons-lucide` in the same repository provides Lucide icons. No React, WebView, runtime JavaScript, network downloads, or manual asset registration are required.

## Integration

Install as an NSH module (`nshm`) or add the Rust crate directly in `Cargo.toml`:

```sh
nsh add nsh-icons-kubai
```

In TSX apps, every Kubai style works with both the unified `nsh-icons-core` `<Icon icon={icon("folder")} />` API (`nsh-icons-kubai`, `nsh-icons-kubai/duotone`, `nsh-icons-kubai/line`) and the Kubai-specific multi-variant animated components (`<KubaiIcon />`, `<KubaiDuotoneIcon />`, `<KubaiLineIcon />`).

```toml
[dependencies]
nsh-icons-kubai = "0.2.1"
nsh-core = "0.11.0"
```

The adapter uses the crates.io release of `nsh-core`. Use the same Cargo source and compatible version in the consumer so both crates share the NSH element types. To target an incompatible NSH version, disable the `nsh` feature and pass `data_uri(&Icon::Folder.svg(style))` to that version's `image()` instead.

### Static and hover icons

```rust
use nsh_core::prelude::*;
use nsh_icons_kubai::{Icon, IconStyle, Rgb, Variant, icon, hover_icon};

#[component]
fn Icons() -> impl IntoElement {
    let style = IconStyle {
        accent: Rgb::new(34, 197, 94),
        variant: Variant::Soft,
        ..Default::default()
    };

    view().flex_row().gap(px(12.0))
        .child(icon(Icon::Folder).size(px(24.0)))
        .child(hover_icon(Icon::CalendarCheck, style).size(px(32.0)))
}
```

- `icon(Icon)` → NSH `Image`, 24pt by default, upstream blue.
- `icon_with(Icon, IconStyle)` → `Image` with the specified palette.
- `hover_icon(Icon, IconStyle)` → double-buffered `View` that plays on hover, focus, or press and plays in reverse after leaving.
- `animated_icon(Icon, IconStyle, active)` → double-buffered `View` that accepts a `bool`, an NSH signal, or a closure returning `bool`.

These elements support NSH style methods such as `.size(px(..))`. Icons are decorative by default (`accessible(false)`); for a standalone semantic icon, add `.accessible(true).label("meaning")`. Add `.focusable(true)` only when the icon needs independent keyboard focus. An icon inside a button should let the button own the name, keyboard handling, and focus, and use `animated_icon` to receive the button's state; do not create nested focus targets.

### State-driven

Create it inside the component's reactive owner:

```rust
use nsh_core::prelude::*;
use nsh_icons_kubai::{animated_icon, Icon, IconStyle};

#[component]
fn ControlledIcon() -> impl IntoElement {
    let active = signal(false);
    // A business event calls active.set(true) to play to the expanded state; set(false) returns from the current position.
    // You can also pass move || hovered.get() || focused.get().
    animated_icon(Icon::Folder, IconStyle::default(), active)
}
```

The animation task follows the NSH owner's lifetime; a state change cancels the old task, and after an endpoint is reached no further display frames are requested. It respects the system `reduce_motion()`: the target pose is shown directly.

### Colors and lookup

```rust
use nsh_icons_kubai::{ALL_ICONS, BadgeColor, Icon, IconStyle, Rgb, Variant};

let style = IconStyle {
    accent: Rgb::from_hex("#14B8A6").expect("valid RGB"),
    variant: Variant::Soft,
    badge: BadgeColor::Semantic,
};
let icon = Icon::from_name("calendar-check").expect("known icon");
let svg = icon.svg(style);

for icon in ALL_ICONS.iter().filter(|icon| icon.category() == "files") {
    println!("{} — {}", icon.name(), icon.label());
}
```

`Icon` is a type-safe enum, for example `Folder`, `CalendarCheck`, `WifiOff`. `from_name` takes the exact upstream kebab-case name and returns `None` for unknown names; `label()`, `category()`, `tags()`, and `tone()` expose upstream metadata. The upstream `label()` and `tags()` metadata may remain in its original language; that metadata is not English UI copy, and an application that needs English copy should provide its own.

`Rgb::from_hex` accepts six-digit RGB (optionally with a leading `#`) and rejects CSS variables, `currentColor`, alpha, and color names. `Variant::Color` keeps the colored hierarchy, while `Soft` brightens fills and darkens outlines. Badges keep the upstream neutral ink by default; `Semantic` uses the badge's semantic color and `Custom(Rgb)` specifies a color.

Colors are resolved when the SVG is generated and are **not inherited from the theme through `.text_color()`**. An animation instance's icon and palette are fixed; rebuild the instance in a reactive region of the application when the theme changes. The monochrome `Image::tint_color()` overrides the original multi-layer palette and is not equivalent to adjusting the accent.

### Line Style Engine (0..=100 continuous & 4-axis fine-tuning)

`nsh_icons_kubai::line` includes a 100% pure-Rust implementation of the Kubai Style Engine (`0.2.0`) requiring zero JavaScript runtime:

```rust
use nsh_core::prelude::*;
use nsh_icons_kubai::line::{self, Icon, IconStyle, LineCap, LineShape, Variant};

// Named preset (`ROUND`, `NEUTRAL`, `CRISP`, `SHARP`) or continuous 0..=100 slider:
let crisp = IconStyle {
    variant: Variant::LineDuo,
    shape: LineShape::CRISP, // or `LineShape::from_slider(50.0)`
    ..IconStyle::default()
};
let el = line::hover_icon(Icon::Folder, crisp).size(px(28.0));

// Or independent 4-axis fine-tuning (`corner`, `smooth`, `space` in 0.0..=1.0, plus `LineCap`):
let custom = IconStyle {
    shape: LineShape::new(0.4, 0.5, 0.2, LineCap::Flat),
    ..IconStyle::default()
};
let svg = Icon::Folder.svg(custom);
```

In TSX (`nsh-icons-kubai/line`), pass `shape="crisp"` (or any `"0"`..`"100"` slider point) or fine-tune individual axes with `corners`, `curves`, `spacing`, and `lineEnds="flat"`.

## Animation implementation and boundaries

The upstream renderer exports **61 geometric progress poses** per icon at generation time. Rust decompresses them and applies the palette, and NSH alternates between two native `Image` layers; the visible layer switches only after the next frame decodes successfully, so slow devices can skip intermediate poses, and the frame currently displayed is never actively cleared.

- 460ms per pass by default, using the upstream `cubic-bezier(.22, 1, .36, 1)`.
- This is a **sampled vector-frame animation**, not continuous path interpolation, and it does not rely on SVG/CSS animation that native platforms do not support.
- Returning traverses the sampled poses in reverse; it is not exactly the same as the upstream browser's phase-aware wave fallback.
- Sampling uses the upstream default tap state; the browser version's per-icon click-toggle state semantics are not provided. The application's `active` controls the rest / hover animation.
- `Icon::frames(style)` provides every SVG frame with progress `i / 60`, **not a sequence that has already been eased over time**.
- Static and animated SVGs preserve gradients, masks, and shadows. The 21 icons that contain text already convert glyphs to paths; Latin glyphs use JetBrains Mono Bold and the CJK glyph U+6587 uses Noto Sans CJK SC Bold, so they do not depend on device fonts and may differ from the upstream system-font glyphs.
- For the resvg 0.46 input-size issue with nested filters, the `SourceAlpha` area is filled with transparent compositing so the original highlight math is preserved instead of dropping the filter.

The entire enabled catalog is embedded at compile time, with no promise of trimming the binary to the enums actually used. Static assets are about 2.7 MiB, and animated assets add about 13.4 MiB (both are compressed assets, not final binary sizes). At runtime only the icons used are expanded; each animation instance retains its frame URIs from first activation, and the platform caches the decoded results separately. For large lists, prefer static icons and enable animation only for the item currently being interacted with.

## Features

| Usage | Dependency configuration |
| --- | --- |
| Static + animation + NSH (default) | `nsh-icons-kubai = "0.1.2"` |
| NSH static icons only (embedded catalog, no motion frames) | `default-features = false, features = ["data", "nsh"]` |
| Static SVG export only, no NSH dependency | `default-features = false, features = ["data"]` |
| Consume the animation frames yourself, no NSH dependency | `default-features = false, features = ["data", "animation"]` |
| Renderer helpers only, no embedded data (for external packs, e.g. catalog website) | `default-features = false, features = ["nsh"]` |

`example-macos` is for the native example only and additionally enables the macOS host; normal applications should not enable it.

## Running the examples

Run the following commands from the nsh-icons repository root:

```sh
# macOS: top to bottom, static, Soft, hover/focus, and click-toggle states.
cargo run -p nsh-icons-kubai --features example-macos --example gallery

# Auto-play the fourth row; add --light to force the light theme.
cargo run -p nsh-icons-kubai --features example-macos --example gallery -- --animate --light

# No NSH host: export static SVGs + 61 poses.
cargo run -p nsh-icons-kubai --no-default-features --features data,animation --example export -- folder target/export
```

Icon SVGs carry their own `viewBox` and an intrinsic size of 96×96; the display size is determined by the NSH element style. The library's adapter uses cross-platform NSH APIs; the window launcher this crate provides supports macOS only, and other platforms must use the application's own NSH host. A TUI is not suitable for displaying these vector icons.

## Updating upstream assets

Consuming this crate requires only Rust; the generated assets and catalog are committed. Run the following commands from the nsh-icons repository root:

```sh
git clone https://github.com/kubai087/kubai-icons.git /tmp/kubai-icons
git -C /tmp/kubai-icons checkout 06b39f26dc9a4586226909950d6a061dfbb87bf5
cargo xtask kubai generate /tmp/kubai-icons
cargo test -p nsh-icons-kubai --all-features
```

The generator consumes only the upstream MIT-licensed `icons/`, `badges/`, `icons-duotone/`, `icons-line/`, and `packages/`, and does not copy its website, drawing skill, or build tools under other licenses. It regenerates `data/rest.bin`, `nsh-icons-kubai-motion/data/motion.bin`, `data/duotone.zlib`, `data/line.zlib`, `src/catalog.rs`, `src/duotone_catalog.rs`, and `src/line_catalog.rs`, then generates `tsx/index.ts`, `tsx/duotone.ts`, and `tsx/line.ts` from those catalogs. It rejects name collisions, unknown glyphs, and unsupported SVG constructs. After an upgrade you must repeat native rendering acceptance; successful generation alone is not enough.

Glyph paths are already stored in `crates/nsh-icons-kubai/data/glyphs.json`. To re-extract them, download `JetBrainsMono-Bold.ttf` from [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono/tree/master/fonts/ttf) and `NotoSansCJKsc-Bold.otf` from [Noto CJK](https://github.com/notofonts/noto-cjk/tree/main/Sans/OTF/SimplifiedChinese), then run from the repository root:

```sh
cargo xtask kubai extract-glyphs /path/JetBrainsMono-Bold.ttf /path/NotoSansCJKsc-Bold.otf
```

The script verifies fixed SHA-256 hashes; sources, versions, and font fingerprints are recorded in [`data/provenance.json`](data/provenance.json). If a font version changes, review the glyph output and licensing first, then update the fingerprints.

## Licensing

- Wrapper code: [MIT](LICENSE).
- Kubai icons and the derived palette algorithm: [upstream MIT](LICENSE-ICONS), source version `0.33.0` / commit `06b39f26dc9a4586226909950d6a061dfbb87bf5`.
- Kubai Style Engine (`0.2.0`) pure-Rust adaptation & geometric recipes: [Kubai Style Engine License](LICENSE-ENGINE), integrated in `nsh-icons` / `nsh-icons-kubai` with explicit permission from Kubai087 (see [NOTICE](NOTICE)).
- Glyph paths: [JetBrains Mono OFL-1.1](LICENSE-JETBRAINS-MONO), [Noto OFL-1.1](LICENSE-NOTO).

Keep the copyright and license files above. This project is not an official Kubai or Native Shell distribution and does not include a license for their websites or brand marks.

## Verification in this round

- `cargo test -p nsh-icons-kubai --all-features`: 18 passed; `cargo test -p nsh-icons-kubai --no-default-features`: 16 passed.
- `cargo check -p nsh-icons-kubai --no-default-features --features nsh --lib` and `--features animation --lib` both pass.
- A separate full smoke run: 5,742 native NSH raster renders passed across both palettes for all 2,871 icons; all 175,131 animated SVGs parse, and every first frame is identical to the static pose.
- The folder's 61 frames, exported from the actual Rust code, are byte-identical to the output of the upstream renderer after the native compatibility conversion.
- The macOS window verified icon display on light and dark backgrounds plus the automatically state-driven expand/return animation; 7 distinct poses were observed across 12 consecutive screenshots, and all four animated icons remained visible.
- The desktop was locked, so real mouse hover, keyboard focus, and click did not receive on-device acceptance; reduced motion and other platforms also did not receive on-device acceptance, and auto-play is not treated as verification of those paths.
