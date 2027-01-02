//! Statically rendered SVG documents for the full Kubai icon catalog.
//!
//! Each [`Icon`] carries a compressed, pre-rendered template. Rendering fills
//! that template with exact colours for an [`IconStyle`], so the result needs
//! no stylesheet, script or browser: the same bytes work in an `<img>`, a
//! design tool or a native app.
//!
//! ```
//! # #[cfg(feature = "data")]
//! # {
//! use nsh_icons_kubai::{Icon, IconStyle, Rgb, Variant};
//!
//! let style = IconStyle {
//!     accent: Rgb::new(236, 72, 153),
//!     variant: Variant::Color,
//!     ..IconStyle::default()
//! };
//! let icon = Icon::from_name("folder").expect("catalog contains folder");
//! let svg = icon.svg(style);
//! assert!(svg.starts_with("<svg "));
//! # }
//! ```
//!
//! With the `animation` feature, `Icon::frames` renders a sampled native
//! animation as 61 standalone SVG documents.

#[cfg(feature = "data")]
#[rustfmt::skip]
mod catalog;
mod color;
mod line_style;
mod motion_codec;
mod svg_path;

pub mod duotone;
pub mod line;

#[cfg(all(feature = "nsh", feature = "data"))]
mod nsh;

#[cfg(all(feature = "nsh", feature = "data"))]
pub use nsh::*;

/// Registers the `kubai`, `kubai-duotone`, and `kubai-line` custom SVG and
/// animated resolvers in `nsh-icons-core` for runtime `nsh-icon://` and
/// `nsh-icons-semantic` lookup in standalone Rust apps.
///
/// Calling this multiple times is a no-op; `nshm` TSX apps register automatically
/// via the native module entry point.
#[cfg(all(feature = "nsh", feature = "data"))]
pub fn register() {
    nsh_icons_core::register_custom_resolver("kubai", resolve_layered_svg);
    nsh_icons_core::register_custom_resolver("kubai-duotone", resolve_duotone_svg);
    nsh_icons_core::register_custom_resolver("kubai-line", resolve_line_svg);
    #[cfg(feature = "animation")]
    {
        nsh_icons_core::register_custom_animated_resolver("kubai", resolve_layered_animated);
        nsh_icons_core::register_custom_animated_resolver(
            "kubai-duotone",
            resolve_duotone_animated,
        );
        nsh_icons_core::register_custom_animated_resolver("kubai-line", resolve_line_animated);
    }
}

/// Native module entry point registering `<KubaiIcon />`, `<KubaiDuotoneIcon />`,
/// `<KubaiLineIcon />`, and unified `nsh-icon://kubai*` lookup resolvers for TSX apps
/// when embedded catalog `data` is enabled.
#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-kubai/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    #[cfg(feature = "data")]
    {
        _registry.register::<nsh::KubaiIcon>();
        _registry.register::<nsh::KubaiDuotoneIcon>();
        _registry.register::<nsh::KubaiLineIcon>();
        register();
    }
}

#[cfg(all(feature = "nsh", feature = "data"))]
fn resolve_layered_svg(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    _stroke_width: Option<f32>,
) -> Option<String> {
    let icon = Icon::from_name(name)?;
    let mut style = IconStyle::default();
    if let Some(c) = color {
        let [r, g, b] = c.channels();
        style.accent = Rgb::new(r, g, b);
    }
    Some(icon.svg(style))
}

#[cfg(all(feature = "nsh", feature = "data"))]
fn resolve_duotone_svg(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    _stroke_width: Option<f32>,
) -> Option<String> {
    let icon = duotone::Icon::from_name(name)?;
    let mut style = duotone::IconStyle::default();
    if let Some(c) = color {
        let [r, g, b] = c.channels();
        style.accent = Rgb::new(r, g, b);
    }
    Some(icon.svg(style))
}

#[cfg(all(feature = "nsh", feature = "data"))]
fn resolve_line_svg(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let icon = line::Icon::from_name(name)?;
    let mut style = line::IconStyle::default();
    if let Some(c) = color {
        let [r, g, b] = c.channels();
        style.color = Rgb::new(r, g, b);
    }
    if let Some(w) = stroke_width {
        style.stroke_width = w;
    }
    Some(icon.svg(style))
}

#[cfg(all(feature = "nsh", feature = "data", feature = "animation"))]
fn resolve_layered_animated(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    _stroke_width: Option<f32>,
    size: f32,
    label: Option<nsh_core::prelude::SharedString>,
    playback: nsh_icons_core::PlaybackOptions,
) -> Option<nsh_core::prelude::AnyElement> {
    use nsh_core::prelude::{IntoElement, ParentElement, Styled, px, view};
    let icon = Icon::from_name(name)?;
    let mut style = IconStyle::default();
    if let Some(c) = color {
        let [r, g, b] = c.channels();
        style.accent = Rgb::new(r, g, b);
    }
    let (box_size, offset) = layered_bleed_bounds(size);
    let inner = nsh::hover_icon_with(icon, style, playback)
        .size(px(box_size))
        .absolute()
        .left(px(offset))
        .top(px(offset));
    let elem = view()
        .size(px(size))
        .relative()
        .flex_shrink_0()
        .child(inner);
    Some(nsh_icons_core::apply_view_accessibility(elem, label).into_element())
}

#[cfg(all(feature = "nsh", feature = "data", feature = "animation"))]
fn resolve_duotone_animated(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    _stroke_width: Option<f32>,
    size: f32,
    label: Option<nsh_core::prelude::SharedString>,
    playback: nsh_icons_core::PlaybackOptions,
) -> Option<nsh_core::prelude::AnyElement> {
    use nsh_core::prelude::{IntoElement, Styled, px};
    let icon = duotone::Icon::from_name(name)?;
    let mut style = duotone::IconStyle::default();
    if let Some(c) = color {
        let [r, g, b] = c.channels();
        style.accent = Rgb::new(r, g, b);
    }
    let elem = nsh::duotone_hover_icon_with(icon, style, playback)
        .size(px(size))
        .flex_shrink_0();
    Some(nsh_icons_core::apply_view_accessibility(elem, label).into_element())
}

#[cfg(all(feature = "nsh", feature = "data", feature = "animation"))]
fn resolve_line_animated(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<nsh_core::prelude::SharedString>,
    playback: nsh_icons_core::PlaybackOptions,
) -> Option<nsh_core::prelude::AnyElement> {
    use nsh_core::prelude::{IntoElement, Styled, px};
    let icon = line::Icon::from_name(name)?;
    let mut style = line::IconStyle::default();
    if let Some(c) = color {
        let [r, g, b] = c.channels();
        style.color = Rgb::new(r, g, b);
    }
    if let Some(w) = stroke_width {
        style.stroke_width = w;
    }
    let elem = nsh::line_hover_icon_with(icon, style, playback)
        .size(px(size))
        .flex_shrink_0();
    Some(nsh_icons_core::apply_view_accessibility(elem, label).into_element())
}

#[cfg(feature = "data")]
pub use catalog::{ALL_ICONS, Icon};
pub use color::{BadgeColor, ColorError, IconStyle, Rgb, Variant};

use color::{Palette, parse_token_hex, push_hex};

/// Nominal upstream canvas side in SVG user units (`viewBox="0 -3 31 31"`).
pub const LAYERED_CANVAS: f32 = 31.0;

/// Shadow and hover-motion padding added to every side of standalone Layered SVGs.
pub const LAYERED_PAD: f32 = 2.5;

/// Total padded SVG viewBox side (`31 + 2 * 2.5 = 36`, `viewBox="-2.5 -5.5 36 36"`).
pub const LAYERED_SIDE: f32 = LAYERED_CANVAS + 2.0 * LAYERED_PAD;

/// Returns `(box_size, offset)` for rendering a padded `36×36` Kubai Layered SVG
/// inside a nominal `size × size` layout box at upstream's `31×31` visual scale
/// while letting the `2.5`-unit shadow and hover-motion room bleed outside unclipped.
pub const fn layered_bleed_bounds(size: f32) -> (f32, f32) {
    let unit = size / LAYERED_CANVAS;
    (LAYERED_SIDE * unit, -LAYERED_PAD * unit)
}

/// The opening tag shared by every rendered document.
const SVG_OPEN: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-2.5 -5.5 36 36\" width=\"96\" height=\"96\" fill=\"none\">";

/// The closing tag shared by every rendered document.
const SVG_CLOSE: &str = "</svg>";

/// Everything that stays constant across the frames of one icon.
struct Resolved {
    palette: Palette,
    /// Badge ink override, already reduced to a colour.
    badge: Option<Rgb>,
}

impl Resolved {
    fn from_tone(tone: Option<&str>, style: IconStyle) -> Self {
        let badge = match style.badge {
            BadgeColor::Default => None,
            BadgeColor::Semantic => tone.and_then(|t| Rgb::from_hex(t).ok()),
            BadgeColor::Custom(colour) => Some(colour),
        };
        Self {
            palette: Palette::new(style.accent, style.variant),
            badge,
        }
    }
}

/// Decompresses an embedded zlib template.
///
/// The data is a build artifact; a corrupt blob is a packaging error rather
/// than something a caller can recover from.
fn inflate(data: &[u8]) -> String {
    use std::io::Read as _;

    let mut text = String::new();
    flate2::read::ZlibDecoder::new(data)
        .read_to_string(&mut text)
        .expect("embedded icon data is zlib-compressed UTF-8");
    text
}

/// Wraps a filled template in the shared document shell.
fn render_document(markup: &str, resolved: &Resolved) -> String {
    let mut out = String::with_capacity(SVG_OPEN.len() + markup.len() + SVG_CLOSE.len() + 32);
    out.push_str(SVG_OPEN);
    fill_template(markup, resolved, &mut out);
    out.push_str(SVG_CLOSE);
    out
}

/// Fills every template token in `markup` into `out`.
///
/// The substitution mirrors `fillTemplate` from the upstream template
/// module. Everything is written into one output buffer: resolved colours
/// are formatted directly rather than built as intermediate strings.
fn fill_template(markup: &str, resolved: &Resolved, out: &mut String) {
    let bytes = markup.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index..].iter().position(|&b| b == b'{') {
            Some(rel) => {
                if rel > 0 {
                    out.push_str(&markup[index..index + rel]);
                    index += rel;
                }
                if let Some(length) = emit_token(bytes, index, resolved, out) {
                    index += length;
                } else {
                    out.push('{');
                    index += 1;
                }
            }
            None => {
                out.push_str(&markup[index..]);
                break;
            }
        }
    }
}

/// Resolves one token at `start`, returning its byte length.
///
/// Unknown or malformed tokens return `None`, which leaves them verbatim in
/// the output just like the upstream replace expressions would.
fn emit_token(bytes: &[u8], start: usize, resolved: &Resolved, out: &mut String) -> Option<usize> {
    let rest = &bytes[start..];
    if rest.starts_with(b"{w}") {
        push_hex(out, resolved.palette.white);
        return Some(3);
    }
    if rest.starts_with(b"{s}") {
        out.push_str(&resolved.palette.shadow);
        return Some(3);
    }
    if rest.starts_with(b"{t") {
        if let Some((colour, length)) = resolve_tint(rest, resolved) {
            push_hex(out, colour);
            return Some(length);
        }
    }
    if rest.starts_with(b"{p") {
        if rest.len() >= 10 && rest[9] == b'}' {
            let token = &rest[2..9];
            let base = parse_token_hex(token)?;
            if resolved.palette.deep {
                push_hex(out, resolved.palette.pure(base));
            } else {
                // The flat variant passes the authored hex through unchanged,
                // including its case.
                out.push_str(std::str::from_utf8(token).expect("a parsed hex token is ASCII"));
            }
            return Some(10);
        }
        // A pure gradient's top stop is emitted as `{p{t#RRGGBBc}}`, since the
        // upstream template wraps the already-resolved tint token. The tint
        // inside is resolved first, then lifted by the pure rule.
        if rest.starts_with(b"{p{") {
            let (base, inner) = resolve_tint(&rest[2..], resolved)?;
            if rest.get(2 + inner) == Some(&b'}') {
                push_hex(out, resolved.palette.pure(base));
                return Some(2 + inner + 1);
            }
        }
    }
    None
}

/// Resolves a tint token (`{t#RRGGBBc}`, `{t#RRGGBBe}`, or
/// `{t#RRGGBBb#RRGGBB}`) at the start of `rest`.
fn resolve_tint(rest: &[u8], resolved: &Resolved) -> Option<(Rgb, usize)> {
    if !rest.starts_with(b"{t") || rest.len() < 11 {
        return None;
    }
    let source = parse_token_hex(&rest[2..9])?;
    let (selected, length) = match rest[9] {
        b'e' if rest[10] == b'}' => (resolved.palette.e, 11),
        b'c' if rest[10] == b'}' => (resolved.palette.c, 11),
        b'b' if rest.len() >= 18 && rest[17] == b'}' => {
            let ink = parse_token_hex(&rest[10..17])?;
            (resolved.badge.unwrap_or(ink), 18)
        }
        _ => return None,
    };
    Some((color::tint(source, selected), length))
}

/// Decoded Layered motion frames for a single Kubai icon.
pub struct LayeredMotion {
    /// 61 forward frames (`0` = rest, `60` = settled hover pose).
    pub forward: Vec<String>,
    /// Dedicated return frames (`hover -> rest`) for phase-dependent icons whose
    /// hover-in motion contains a wave/bump/rattle impulse.
    ///
    /// - `None`: linear progress-sampled icon; reverses symmetrically over `forward`.
    /// - `Some(empty)`: self-returning wave icon whose `forward[60]` already equals rest.
    /// - `Some(non_empty)`: plays `forward` time-uniformly on enter, then `reverse` on exit.
    pub reverse: Option<Vec<String>>,
}

/// Renders a Layered rest template (raw UTF-8 SVG markup or zlib-compressed)
/// without requiring embedded catalog data.
pub fn render_layered_template(rest_data: &[u8], style: IconStyle, tone: Option<&str>) -> String {
    let markup = motion_codec::decode_rest_template(rest_data);
    let resolved = Resolved::from_tone(tone, style);
    render_document(&markup, &resolved)
}

/// Renders the forward and optional dedicated return frames from a Layered
/// motion payload (`KM01`, zlib-compressed `KM01`, or legacy zlib JSON).
pub fn render_layered_motion(
    motion_data: &[u8],
    style: IconStyle,
    tone: Option<&str>,
) -> LayeredMotion {
    let payload = motion_codec::decode_motion(motion_data);
    let resolved = Resolved::from_tone(tone, style);
    match payload {
        motion_codec::DecodedMotion::Linear(templates) => LayeredMotion {
            forward: templates
                .iter()
                .map(|template| render_document(template, &resolved))
                .collect(),
            reverse: None,
        },
        motion_codec::DecodedMotion::Phased { f, r } => LayeredMotion {
            forward: f
                .iter()
                .map(|template| render_document(template, &resolved))
                .collect(),
            reverse: Some(
                r.iter()
                    .map(|template| render_document(template, &resolved))
                    .collect(),
            ),
        },
    }
}

/// Renders 61 standalone forward SVG frames from a Layered motion payload.
pub fn render_layered_frames(
    motion_data: &[u8],
    style: IconStyle,
    tone: Option<&str>,
) -> Vec<String> {
    render_layered_motion(motion_data, style, tone).forward
}

/// Inspects a Layered motion payload and returns its playback specification.
pub fn layered_motion_spec(motion_data: &[u8]) -> nsh_icons_core::AnimationSpec {
    use nsh_icons_core::{AnimationSpec, Easing, PlaybackMode};

    match motion_codec::summarize_motion(motion_data) {
        motion_codec::MotionSummary::Linear { frame_count } => AnimationSpec::new(
            PlaybackMode::Reversible {
                forward_ms: 460.0,
                reverse_ms: 520.0,
                forward_easing: Easing::CubicBezier(0.22, 1.0, 0.36, 1.0),
                reverse_easing: Easing::CubicBezier(0.42, 0.0, 0.58, 1.0),
            },
            frame_count,
        ),
        motion_codec::MotionSummary::Phased {
            forward_count,
            reverse_count,
        } => {
            if reverse_count == 0 {
                AnimationSpec::new(
                    PlaybackMode::OneShot {
                        duration_ms: 460.0,
                        reset_on_end: true,
                    },
                    forward_count,
                )
            } else {
                AnimationSpec::new(
                    PlaybackMode::Phased {
                        forward_ms: 460.0,
                        reverse_ms: 460.0,
                        forward_count,
                    },
                    forward_count + reverse_count,
                )
            }
        }
    }
}

#[cfg(feature = "data")]
impl Icon {
    /// Renders this icon as a complete, standalone SVG document.
    ///
    /// The document is 96×96 with a 36×36 view box and has no external
    /// references. Colours are resolved for `style`; the result is
    /// deterministic for the same catalog build.
    pub fn svg(self, style: IconStyle) -> String {
        let rest = self.rest_data();
        render_layered_template(&rest, style, self.tone())
    }

    /// Renders a sampled animation as 61 standalone SVG documents.
    ///
    /// Frame 0 is the rest pose and frame 60 is the end of the motion, both
    /// included. The samples are geometric progress states, not a
    /// browser-timed animation: replaying them in reverse or at another rate
    /// is up to the caller. Every document uses the same resolved palette.
    #[cfg(feature = "animation")]
    pub fn frames(self, style: IconStyle) -> Vec<String> {
        match self.motion_data() {
            Some(motion) => render_layered_frames(&motion, style, self.tone()),
            None => vec![self.svg(style)],
        }
    }
}

/// Encodes an SVG document as a base64 data URI.
///
/// The result starts with `data:image/svg+xml;base64,` and can be used
/// directly as an image source.
///
/// ```
/// # use nsh_icons_kubai::data_uri;
/// assert_eq!(data_uri("hello"), "data:image/svg+xml;base64,aGVsbG8=");
/// ```
pub fn data_uri(svg: &str) -> String {
    use base64::Engine as _;

    const PREFIX: &str = "data:image/svg+xml;base64,";
    let mut out = String::with_capacity(PREFIX.len() + svg.len().div_ceil(3) * 4);
    out.push_str(PREFIX);
    base64::engine::general_purpose::STANDARD.encode_string(svg, &mut out);
    out
}

#[cfg(all(test, feature = "data"))]
mod tests {
    use super::*;

    fn style(accent: Rgb, variant: Variant, badge: BadgeColor) -> IconStyle {
        IconStyle {
            accent,
            variant,
            badge,
        }
    }

    fn filled(markup: &str, style: IconStyle) -> String {
        let resolved = Resolved {
            palette: Palette::new(style.accent, style.variant),
            badge: match style.badge {
                BadgeColor::Default => None,
                BadgeColor::Semantic => None,
                BadgeColor::Custom(colour) => Some(colour),
            },
        };
        let mut out = String::new();
        fill_template(markup, &resolved, &mut out);
        out
    }

    #[test]
    fn fills_fill_and_edge_tokens_from_the_palette() {
        let markup = "{t#5393FFc}|{t#5393FFe}";
        assert_eq!(
            filled(
                markup,
                style(Rgb::new(0, 0, 0), Variant::Color, BadgeColor::Default)
            ),
            "#000000|#000000"
        );
        assert_eq!(
            filled(
                markup,
                style(Rgb::new(255, 255, 255), Variant::Color, BadgeColor::Default)
            ),
            "#FFFFFF|#FFFFFF"
        );
    }

    #[test]
    fn soft_variant_softens_pure_gradients_whites_and_nested_tokens() {
        let accent = Rgb::new(83, 147, 255);
        let markup = "{p#5393FF}|{p{t#5393FFe}}|{w}|{s}";
        let out = filled(markup, style(accent, Variant::Soft, BadgeColor::Default));
        assert!(
            out.starts_with("#CFE1FF|#CBDAF4|#3752A9|<feFlood "),
            "{out}"
        );
        assert!(out.contains("flood-opacity=\"0\""));
        assert!(out.contains("0 0 0 0.21 0"));
        assert!(!out.contains("{s}"));
        assert!(!out.contains("{p{"));

        let plain = filled(markup, style(accent, Variant::Color, BadgeColor::Default));
        assert!(
            plain.starts_with("#5393FF|#5393FF|#FFFFFF|<feFlood "),
            "{plain}"
        );
    }

    #[test]
    fn badge_tokens_use_their_own_ink_unless_overridden() {
        let markup = "{t#5393FFb#D97706}";
        assert_eq!(
            filled(
                markup,
                style(Rgb::new(0, 0, 0), Variant::Color, BadgeColor::Default)
            ),
            "#D97706"
        );
        assert_eq!(
            filled(
                markup,
                style(
                    Rgb::new(0, 0, 0),
                    Variant::Color,
                    BadgeColor::Custom(Rgb::new(0x11, 0x22, 0x33))
                )
            ),
            "#112233"
        );
    }

    #[cfg(all(feature = "nsh", feature = "data"))]
    #[test]
    fn custom_resolvers_render_all_three_kubai_sets() {
        register();

        let accent = Some(nsh_icons_core::Rgb::new(0x25, 0x63, 0xeb));
        let layered = nsh_icons_core::resolve_custom_svg("nsh-icon://kubai/folder", accent, None)
            .expect("layered folder resolves");
        assert!(layered.starts_with("<svg "));

        let duotone =
            nsh_icons_core::resolve_custom_svg("nsh-icon://kubai-duotone/folder", accent, None)
                .expect("duotone folder resolves");
        assert!(duotone.starts_with("<svg "));

        let line_svg =
            nsh_icons_core::resolve_custom_svg("nsh-icon://kubai-line/globe", accent, Some(2.5))
                .expect("line globe resolves");
        assert!(line_svg.starts_with("<svg "));
        assert!(line_svg.contains("#2563EB") || line_svg.contains("#2563eb"));
        assert!(
            nsh_icons_core::resolve_custom_svg("nsh-icon://kubai/does-not-exist", None, None)
                .is_none()
        );
    }
}
