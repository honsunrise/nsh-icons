//! Pure-Rust implementation of the Kubai Line Style Engine (`0.2.0`).
//!
//! Supports continuous `0..=100` round-to-sharp interpolation ([`LineShape::from_slider`]),
//! the four named presets ([`LinePreset`]: `Round`, `Neutral`, `Crisp`, `Sharp`), and
//! independent four-axis control over corner radius, corner curve smoothing, inter-part
//! spacing, and round/flat line ends ([`LineShape`]).

pub(crate) mod geom;
pub(crate) mod pipeline;
pub(crate) mod recipe;
pub(crate) mod smooth;
pub(crate) mod tidy;

/// Upstream Kubai Style Engine specification version implemented by this module.
pub const STYLE_ENGINE_VERSION: &str = "0.2.0";

/// How open strokes terminate and how corners join in a [`LineShape`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineCap {
    /// Round stroke caps paired with round line joins.
    #[default]
    Round,
    /// Context-sensitive flat caps (free ends extended square, joined ends flush butt)
    /// paired with mitered line joins (`stroke-miterlimit="2.7"`).
    Flat,
}

impl LineCap {
    /// Parses `"round"` or `"flat"` (case-insensitive).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "round" => Some(Self::Round),
            "flat" => Some(Self::Flat),
            _ => None,
        }
    }

    /// Canonical lowercase identifier (`"round"` or `"flat"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Round => "round",
            Self::Flat => "flat",
        }
    }
}

/// Named points along the `0..=100` round-to-sharp style axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LinePreset {
    /// `0` on the slider: large smoothed corners, generous spacing, round ends.
    #[default]
    Round,
    /// `33` on the slider: moderately tightened corners and smoothing, standard spacing, round ends.
    Neutral,
    /// `67` on the slider: compact circular corners, tighter spacing, round ends.
    Crisp,
    /// `100` on the slider: sharp mitered corners, tight spacing, flat line ends.
    Sharp,
}

impl LinePreset {
    /// All four presets ordered from `Round` (`0`) to `Sharp` (`100`).
    pub const ALL: [Self; 4] = [Self::Round, Self::Neutral, Self::Crisp, Self::Sharp];

    /// Parses `"round"`, `"neutral"`, `"crisp"`, or `"sharp"` (case-insensitive).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "round" => Some(Self::Round),
            "neutral" => Some(Self::Neutral),
            "crisp" => Some(Self::Crisp),
            "sharp" => Some(Self::Sharp),
            _ => None,
        }
    }

    /// Canonical lowercase preset name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Round => "round",
            Self::Neutral => "neutral",
            Self::Crisp => "crisp",
            Self::Sharp => "sharp",
        }
    }

    /// Position of this preset on the `0..=100` style slider (`0`, `33`, `67`, or `100`).
    pub const fn slider_stop(self) -> u8 {
        match self {
            Self::Round => 0,
            Self::Neutral => 33,
            Self::Crisp => 67,
            Self::Sharp => 100,
        }
    }

    /// Exact [`LineShape`] parameters for this preset.
    pub const fn shape(self) -> LineShape {
        match self {
            Self::Round => LineShape::ROUND,
            Self::Neutral => LineShape::NEUTRAL,
            Self::Crisp => LineShape::CRISP,
            Self::Sharp => LineShape::SHARP,
        }
    }
}

/// Four-axis geometric shape parameters for Kubai Line icons.
///
/// Each continuous axis ranges from `1.0` (as originally drawn in `Round`) down to `0.0`:
/// - `corner`: corner roundness (`1.0` = designed radius, `0.0` = sharp point, preserving true form curves).
/// - `smooth`: corner-to-edge curve continuity (`1.0` = continuous 1.8× run, `0.0` = circular arc).
/// - `space`: clear space between adjacent parts (`1.0` = designed gap, `0.0` = tightest spacing).
/// - `cap`: stroke ends and joins ([`LineCap::Round`] or [`LineCap::Flat`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineShape {
    pub corner: f32,
    pub smooth: f32,
    pub space: f32,
    pub cap: LineCap,
}

impl Default for LineShape {
    fn default() -> Self {
        Self::ROUND
    }
}

const SLIDER_STOPS: [(f64, LineShape); 4] = [
    (0.0, LineShape::ROUND),
    (33.0, LineShape::NEUTRAL),
    (67.0, LineShape::CRISP),
    (100.0, LineShape::SHARP),
];

impl LineShape {
    /// Default `Round` preset (`slider = 0`).
    pub const ROUND: Self = Self {
        corner: 1.0,
        smooth: 1.0,
        space: 1.0,
        cap: LineCap::Round,
    };

    /// `Neutral` preset (`slider = 33`).
    pub const NEUTRAL: Self = Self {
        corner: 0.8,
        smooth: 0.5,
        space: 1.0,
        cap: LineCap::Round,
    };

    /// `Crisp` preset (`slider = 67`).
    pub const CRISP: Self = Self {
        corner: 0.6,
        smooth: 0.0,
        space: 0.0,
        cap: LineCap::Round,
    };

    /// `Sharp` preset (`slider = 100`).
    pub const SHARP: Self = Self {
        corner: 0.0,
        smooth: 0.0,
        space: 0.0,
        cap: LineCap::Flat,
    };

    /// Constructs a shape with continuous axes clamped to `[0.0, 1.0]` and rounded to 3 decimals.
    pub fn new(corner: f32, smooth: f32, space: f32, cap: LineCap) -> Self {
        let norm = |v: f32| {
            if !v.is_finite() {
                1.0
            } else {
                (round3(v.clamp(0.0, 1.0) as f64)) as f32
            }
        };
        Self {
            corner: norm(corner),
            smooth: norm(smooth),
            space: norm(space),
            cap,
        }
    }

    /// Evaluates the unified `0.0..=100.0` round-to-sharp slider (`styles.mjs::shapeAt`).
    pub fn from_slider(value: f32) -> Self {
        let x = if value.is_finite() {
            (value as f64).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let mut idx = 1usize;
        for (i, (at, _)) in SLIDER_STOPS.iter().enumerate().skip(1) {
            if x <= *at {
                idx = i;
                break;
            }
            idx = i;
        }
        let (a, sa) = SLIDER_STOPS[idx - 1];
        let (b, sb) = SLIDER_STOPS[idx];
        let k = (x - a) / (b - a);
        let mix = |va: f32, vb: f32| round3(va as f64 + (vb as f64 - va as f64) * k) as f32;
        Self {
            corner: mix(sa.corner, sb.corner),
            smooth: mix(sa.smooth, sb.smooth),
            space: mix(sa.space, sb.space),
            cap: if x >= 84.0 {
                LineCap::Flat
            } else {
                LineCap::Round
            },
        }
    }

    /// Parses a preset name (`"round"`, `"neutral"`, `"crisp"`, `"sharp"`) or a `0..=100` slider number.
    pub fn parse(spec: &str) -> Option<Self> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(preset) = LinePreset::from_name(trimmed) {
            return Some(preset.shape());
        }
        let val = trimmed.parse::<f32>().ok()?;
        if val.is_finite() && (0.0..=100.0).contains(&val) {
            Some(Self::from_slider(val))
        } else {
            None
        }
    }

    /// Returns a canonicalized copy with non-finite axes defaulted to `1.0` and
    /// continuous axes clamped to `[0.0, 1.0]` and rounded to 3 decimal places.
    pub fn normalized(self) -> Self {
        Self::new(self.corner, self.smooth, self.space, self.cap)
    }

    /// Returns `true` when this shape equals [`LineShape::ROUND`] within `1e-4`.
    pub fn is_round(self) -> bool {
        self.approx_eq(Self::ROUND)
    }

    /// Returns the matching [`LinePreset`] when all four axes match one of the named stops.
    pub fn preset(self) -> Option<LinePreset> {
        LinePreset::ALL
            .into_iter()
            .find(|p| self.approx_eq(p.shape()))
    }

    /// Returns the integer `0..=100` slider position if this shape lies on the unified slider axis.
    pub fn slider_point(self) -> Option<u8> {
        (0u8..=100).find(|&v| self.approx_eq(Self::from_slider(v as f32)))
    }

    pub(crate) fn approx_eq(self, other: Self) -> bool {
        let a = self.normalized();
        let b = other.normalized();
        (a.corner - b.corner).abs() < 5e-4
            && (a.smooth - b.smooth).abs() < 5e-4
            && (a.space - b.space).abs() < 5e-4
            && a.cap == b.cap
    }

    pub(crate) fn cache_bits(self) -> u64 {
        let s = self.normalized();
        let c = (s.corner * 1000.0).round() as u64;
        let sm = (s.smooth * 1000.0).round() as u64;
        let sp = (s.space * 1000.0).round() as u64;
        let cap = match s.cap {
            LineCap::Round => 0u64,
            LineCap::Flat => 1u64,
        };
        (c << 24) | (sm << 12) | (sp << 1) | cap
    }
}

#[inline]
pub(crate) fn round3(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}

#[inline]
pub(crate) fn round4(v: f64) -> f64 {
    let r = (v * 10000.0).round() / 10000.0;
    if r == 0.0 { 0.0 } else { r }
}

/// Matches JavaScript `Math.round(x)`, which rounds `-0.5` toward `+Infinity` (`0.0`).
#[inline]
pub(crate) fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CornerCfg {
    pub scale: f64,
    pub max: f64,
    pub min: f64,
    pub shape: f64,
    pub tip: f64,
    pub hold: f64,
    pub point: f64,
    pub all: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SmoothCfg {
    pub axis: f64,
    pub run: f64,
    pub c1: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SpaceCfg {
    pub axis: f64,
    pub gap: [f64; 2],
    pub clear: [f64; 2],
    pub counter: f64,
    pub near: f64,
}

impl Default for SpaceCfg {
    fn default() -> Self {
        Self {
            axis: 1.0,
            gap: [0.5, 0.75],
            clear: [1.5, 1.25],
            counter: 0.5,
            near: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ActiveStyle {
    pub corner: Option<CornerCfg>,
    pub smooth: SmoothCfg,
    pub join_miter: bool,
    pub miter_limit: f64,
    pub cap_flat: bool,
    pub fit: bool,
    pub space: SpaceCfg,
}

fn largest_radius(t: f64) -> f64 {
    if t >= 1.0 {
        f64::INFINITY
    } else if t > 0.8 {
        (2.75 * 0.2) / (1.0 - t)
    } else if t > 0.6 {
        2.0 + (0.75 * (t - 0.6)) / 0.2
    } else {
        (2.0 * t) / 0.6
    }
}

/// Direct port of `styles.mjs::styleAt`. Returns `None` when `shape` is the default `Round` style.
pub(crate) fn style_at(shape: LineShape) -> Option<ActiveStyle> {
    let shape = shape.normalized();
    let c = round3((shape.corner as f64).clamp(0.0, 1.0));
    let sm = round3((shape.smooth as f64).clamp(0.0, 1.0));
    let sp = round3((shape.space as f64).clamp(0.0, 1.0));
    let cap_flat = shape.cap == LineCap::Flat;
    if (c - 1.0).abs() < 1e-9 && (sm - 1.0).abs() < 1e-9 && (sp - 1.0).abs() < 1e-9 && !cap_flat {
        return None;
    }
    let low = (c / 0.6).min(1.0);
    Some(ActiveStyle {
        corner: Some(CornerCfg {
            scale: c,
            max: largest_radius(c),
            min: 0.5 * low,
            shape: 0.4,
            tip: 60.0,
            hold: low,
            point: 44.5,
            all: false,
        }),
        smooth: SmoothCfg {
            axis: sm,
            run: 1.0 + 0.8 * sm,
            c1: smooth::CORNER_C1,
        },
        join_miter: cap_flat,
        miter_limit: if cap_flat { 2.7 } else { 2.0 },
        cap_flat,
        fit: true,
        space: SpaceCfg {
            axis: sp,
            gap: [0.25 + 0.25 * sp, 0.75],
            clear: [1.0 + 0.5 * sp, 1.0 + 0.25 * sp],
            counter: 0.5,
            near: 1.0 - sp,
        },
    })
}

impl ActiveStyle {
    pub fn without_fit(mut self) -> Self {
        self.fit = false;
        self
    }

    /// `SQUARED` in `kit.mjs:1153` (`{ corner: { max: 0, shape: 0.4, tip: 0 }, smooth: { run: 1 } }`).
    pub fn squared_for_centre() -> Self {
        Self {
            corner: Some(CornerCfg {
                scale: 1.0,
                max: 0.0,
                min: 0.0,
                shape: 0.4,
                tip: 0.0,
                hold: 1.0,
                point: 0.0,
                all: false,
            }),
            smooth: SmoothCfg {
                axis: 0.0,
                run: 1.0,
                c1: smooth::CORNER_C1,
            },
            join_miter: false,
            miter_limit: 2.0,
            cap_flat: false,
            fit: false,
            space: SpaceCfg::default(),
        }
    }

    /// `squared` in `kit.mjs:1185` for `refsOf`.
    pub fn squared_for_refs(base: Option<&Self>) -> Self {
        match base {
            None => Self::squared_for_centre(),
            Some(st) => {
                let base_c = st.corner.unwrap_or(CornerCfg {
                    scale: 1.0,
                    max: 0.0,
                    min: 0.0,
                    shape: 0.4,
                    tip: 0.0,
                    hold: 1.0,
                    point: 0.0,
                    all: false,
                });
                Self {
                    corner: Some(CornerCfg {
                        max: 0.0,
                        shape: 0.4,
                        tip: 0.0,
                        ..base_c
                    }),
                    smooth: SmoothCfg {
                        axis: 0.0,
                        run: 1.0,
                        c1: smooth::CORNER_C1,
                    },
                    fit: false,
                    ..*st
                }
            }
        }
    }
}

#[inline]
pub(crate) fn gap_of(s: f64, style: Option<&ActiveStyle>) -> f64 {
    let [k, c] = style.map(|st| st.space.gap).unwrap_or([0.5, 0.75]);
    round3(k * s + c)
}

#[inline]
pub(crate) fn clear_of(s: f64, style: Option<&ActiveStyle>) -> f64 {
    let [thin, bold] = style.map(|st| st.space.clear).unwrap_or([1.5, 1.25]);
    if s <= 2.0 { thin } else { bold }
}

#[inline]
pub(crate) fn counter_of(s: f64, style: Option<&ActiveStyle>) -> f64 {
    let extra = style.map(|st| st.space.counter).unwrap_or(0.5);
    clear_of(s, style) + extra
}

#[inline]
pub(crate) fn band_cap(style: Option<&ActiveStyle>) -> &'static str {
    if style.is_some_and(|st| st.cap_flat) {
        "square"
    } else {
        "round"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_stops_match_upstream_presets_and_cap_threshold() {
        assert_eq!(LineShape::from_slider(0.0), LineShape::ROUND);
        assert_eq!(LineShape::from_slider(33.0), LineShape::NEUTRAL);
        assert_eq!(LineShape::from_slider(67.0), LineShape::CRISP);
        assert_eq!(LineShape::from_slider(100.0), LineShape::SHARP);
        assert_eq!(LineShape::from_slider(83.0).cap, LineCap::Round);
        assert_eq!(LineShape::from_slider(84.0).cap, LineCap::Flat);
        assert_eq!(LineShape::ROUND.slider_point(), Some(0));
        assert_eq!(LineShape::NEUTRAL.slider_point(), Some(33));
        assert_eq!(LineShape::CRISP.slider_point(), Some(67));
        assert_eq!(LineShape::SHARP.slider_point(), Some(100));
        assert_eq!(
            LineShape::new(0.5, 0.9, 0.1, LineCap::Flat).slider_point(),
            None
        );
    }
}
