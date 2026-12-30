# nsh-icons-semantic

Zero-asset semantic icon intersection across:

- **Static UI sets**: **22 curated full-coverage sets** × **243 canonical icons** (**5,346 CI-verified mappings**, including 10 multicolor/two-tone styles).
- **Animated UI sets**: **5 curated animated sets** × **147 canonical animated icons** (**735 CI-verified animated mappings**, 1-to-1 subset of `SemanticIcon`).

Reference canonical semantic icons once (`SemanticIcon::Search` / `AnimatedSemanticIcon::Search`, `"search"`, `"home"`, `"trash"`, `"sparkles"`, ...) and switch between any supported icon set at startup, at runtime, or purely by swapping dependencies — without changing application call sites.

This crate embeds **zero icon artwork**. Your application only bundles the concrete `nsh-icons-*` crate(s) you install.

## Curated Static Icon Sets (243 icons)

Every `SemanticIcon` is guaranteed to exist in every set below (100% total intersection, verified against the real collection binaries in CI):

| `IconSet` | Prefix | Crate |
| --- | --- | --- |
| `Kubai` | `kubai` | `nsh-icons-kubai` |
| `KubaiDuotone` | `kubai-duotone` | `nsh-icons-kubai` |
| `KubaiLine` | `kubai-line` | `nsh-icons-kubai` |
| `Lucide` | `lucide` | `nsh-icons-lucide` |
| `Tabler` | `tabler` | `nsh-icons-tabler` |
| `Phosphor` | `ph` | `nsh-icons-ph` |
| `Remix` | `ri` | `nsh-icons-ri` |
| `MingCute` | `mingcute` | `nsh-icons-mingcute` |
| `MaterialSymbols` | `material-symbols` | `nsh-icons-material-symbols` |
| `Fluent` | `fluent` | `nsh-icons-fluent` |
| `Hugeicons` | `hugeicons` | `nsh-icons-hugeicons` |
| `Mdi` | `mdi` | `nsh-icons-mdi` |
| `EnergyIcons` | `energy-icons` | `nsh-icons-energy-icons` |
| `Boxicons` | `boxicons` | `nsh-icons-boxicons` |
| `WithiconsClay` | `withicons-clay` | `nsh-icons-withicons-clay` |
| `WithiconsGlass` | `withicons-glass` | `nsh-icons-withicons-glass` |
| `WithiconsSoft3d` | `withicons-soft3d` | `nsh-icons-withicons-soft3d` |
| `WithiconsBento` | `withicons-bento` | `nsh-icons-withicons-bento` |
| `WithiconsPastel` | `withicons-pastel` | `nsh-icons-withicons-pastel` |
| `WithiconsLiquid` | `withicons-liquid` | `nsh-icons-withicons-liquid` |
| `WithiconsSticker` | `withicons-sticker` | `nsh-icons-withicons-sticker` |
| `WithiconsRetro` | `withicons-retro` | `nsh-icons-withicons-retro` |

## Curated Animated Icon Sets (147 icons)

Every `AnimatedSemanticIcon` is guaranteed to exist and carry native vector animation in every set below (and converts 1-to-1 into `SemanticIcon` via `.as_semantic()`):

| `AnimatedIconSet` | Prefix | Crate |
| --- | --- | --- |
| `Kubai` | `kubai` | `nsh-icons-kubai` |
| `KubaiDuotone` | `kubai-duotone` | `nsh-icons-kubai` |
| `KubaiLine` | `kubai-line` | `nsh-icons-kubai` |
| `AnimateIcons` | `animateicons` | `nsh-icons-animateicons` |
| `HeroiconsAnimated` | `heroicons-animated` | `nsh-icons-heroicons-animated` |

## Usage

### TSX (`nshm`)

```sh
nsh add nsh-icons-core
nsh add nsh-icons-semantic
nsh add nsh-icons-lucide           # or nsh-icons-tabler, nsh-icons-ph, nsh-icons-kubai, ...
nsh add nsh-icons-animateicons     # or nsh-icons-heroicons-animated, nsh-icons-kubai
```

```tsx
import { Icon } from "nsh-icons-core";
import {
  SemanticIcon,
  AnimatedSemanticIcon,
  icon,
  setIconSet,
  setAnimatedIconSet,
} from "nsh-icons-semantic";

// Static semantic icons — auto-detects or switches across 22 curated sets
setIconSet("lucide");
// Animated semantic icons — native hover motion enabled by default across 5 animated sets
setAnimatedIconSet("animateicons");

export function Toolbar() {
  return (
    <>
      <SemanticIcon name="search" size={20} />
      <Icon icon={icon("settings")} size={20} label="Settings" />
      <AnimatedSemanticIcon name="bell" size={20} />
      <AnimatedSemanticIcon name="search" size={20} repeat="loop" />
    </>
  );
}
```

### Rust

```rust
use nsh_core::prelude::*;
use nsh_icons_semantic::{
    AnimatedIconSet, AnimatedSemanticIcon, IconSet, SemanticIcon, animated_semantic_icon,
    provide_animated_icon_set, provide_icon_set, semantic_icon,
};

#[component]
fn App() -> impl IntoElement {
    // Register once at startup in standalone Rust apps (auto-registered in nshm TSX apps)
    nsh_icons_core::register_collection(&nsh_icons_lucide::COLLECTION);
    nsh_icons_core::register_collection(&nsh_icons_tabler::COLLECTION);
    nsh_icons_core::register_collection(&nsh_icons_animateicons::COLLECTION);
    nsh_icons_core::register_collection(&nsh_icons_heroicons_animated::COLLECTION);

    let active_static = provide_icon_set(IconSet::Lucide);
    let active_anim = provide_animated_icon_set(AnimatedIconSet::AnimateIcons);

    view().flex_row().gap(px(12.0))
        .child(semantic_icon(SemanticIcon::Search))
        .child(animated_semantic_icon(AnimatedSemanticIcon::Bell))
        .child(
            view().on_press(move |_| {
                active_static.set(IconSet::Tabler);
                active_anim.set(AnimatedIconSet::HeroiconsAnimated);
            })
            .child(text("Switch icon packs")),
        )
}
```

Disable default features (`default-features = false`) to use `IconSet`, `SemanticIcon`, `AnimatedIconSet`, `AnimatedSemanticIcon`, `name_in`, `uri_in`, and runtime SVG resolution without depending on `nsh-core`.
