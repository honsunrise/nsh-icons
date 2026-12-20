//! Stage 2 direct `vecanim` scanline rasterizer and zero-parse canonical SVG emitter for `VA01`.

use vecanim_ir::{CompiledAsset, IrPayload};

pub use vecanim::{RenderOptions, replace_current_color_fast};

/// Evaluates `icon` and rasterizes it directly into a straight (non-premultiplied) RGBA8 buffer
/// of `px_size × px_size` pixels using `vecanim`'s pure-Rust `#![no_std]` scanline engine
/// without XML/SVG parsing or `tiny-skia`.
///
/// Returns `None` when `icon.payload` is [`IrPayload::BakedFrames`] or `px_size == 0`.
pub fn rasterize_compiled_rgba(
    icon: &CompiledAsset,
    px_size: u32,
    opts: RenderOptions,
) -> Option<Vec<u8>> {
    vecanim::rasterize_rgba(icon, px_size, px_size, opts)
}

/// Emits a clean, standalone canonical SVG document from `icon` without parsing XML.
pub fn emit_compiled_svg(icon: &CompiledAsset, opts: RenderOptions) -> String {
    let mut out = vecanim::emit_svg(icon, opts);
    if matches!(icon.payload, IrPayload::BakedFrames { .. }) && !icon.is_no_derivatives() {
        if let Some(sw) = opts.stroke_width.filter(|w| w.is_finite() && *w > 0.0) {
            if let Some(updated) = crate::glyph::with_stroke_width(&out, sw) {
                out = updated;
            }
        }
    }
    out
}
