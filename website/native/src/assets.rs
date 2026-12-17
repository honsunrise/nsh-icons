//! Bundled typography: Inter for editorial UI copy and JetBrains Mono for
//! specimen identifiers, install commands and nshm code snippets.

use nsh_core::prelude::*;

/// Regular interface face.
pub const SANS: FontAsset = asset!("fonts/Inter-Regular.ttf");
/// Semi-bold interface face for mastheads, labels and active navigation.
#[allow(dead_code)]
pub const SANS_SEMIBOLD: FontAsset = asset!("fonts/Inter-SemiBold.ttf");
/// Regular monospace face for icon identifiers and snippets.
pub const MONO: FontAsset = asset!("fonts/JetBrainsMono-Regular.ttf");
/// Bold monospace face for specimen headings and keycaps.
#[allow(dead_code)]
pub const MONO_BOLD: FontAsset = asset!("fonts/JetBrainsMono-Bold.ttf");
/// Brand emblem shown in the gallery navigation header (`@1x`, `@2x`, `@3x`).
pub const BRAND_LOGO: ImageAsset = asset!("brand/logo.png");
