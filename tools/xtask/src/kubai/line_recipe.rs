//! Extracts compact AOT `IconRecipe` records from upstream `styles/line/icons.mjs`
//! using parallel `rquickjs` workers with in-memory geometry tracing.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{CatchResultExt, Context, Ctx, Module, Runtime};
use serde_json::Value;

struct LineModuleResolver {
    root: PathBuf,
}

impl Resolver for LineModuleResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        let base_dir = Path::new(base)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(&self.root);
        let candidate = if name.starts_with('.') {
            base_dir.join(name)
        } else {
            self.root.join(name)
        };
        let canonical = candidate
            .canonicalize()
            .map_err(|_| rquickjs::Error::new_resolving(base, name))?;
        if !canonical.starts_with(&self.root) {
            return Err(rquickjs::Error::new_resolving(base, name));
        }
        canonical
            .to_str()
            .map(String::from)
            .ok_or_else(|| rquickjs::Error::new_resolving(base, name))
    }
}

struct InstrumentedLineLoader;

fn replace_once(
    src: &str,
    file_label: &str,
    target: &str,
    replacement: &str,
) -> Result<String, String> {
    if !src.contains(target) {
        return Err(format!(
            "line_recipe instrumentation failed: target {target:?} not found in {file_label}"
        ));
    }
    Ok(src.replacen(target, replacement, 1))
}

fn instrument_line_module(path: &str, raw: &str) -> Result<String, String> {
    let norm = path.replace('\\', "/");
    if norm.ends_with("/styles/line/smooth.mjs") {
        let s = replace_once(
            raw,
            "styles/line/smooth.mjs (withStyle)",
            "export function withStyle(style, fn) {\n  const before = active;\n  active = style ?? null;\n  try { return fn(); } finally { active = before; }\n}",
            "export function withStyle(style, fn) {\n  const before = active;\n  const nestedNull = globalThis.__POLY_TRACE && before !== null && (style ?? null) === null;\n  if (nestedNull) globalThis.__IN_REF = (globalThis.__IN_REF || 0) + 1;\n  active = style ?? null;\n  try { return fn(); } finally {\n    active = before;\n    if (nestedNull) globalThis.__IN_REF -= 1;\n  }\n}",
        )?;
        replace_once(
            &s,
            "styles/line/smooth.mjs (poly)",
            "export function poly(pts, { open = false } = {}) {",
            r#"export function poly(pts, opts = {}) {
  const __trace = globalThis.__POLY_TRACE && !globalThis.__IN_REF;
  const __rawPts = __trace ? pts.map((P) => {
    const q = P.c && typeof P.c === 'object' ? { ...P, ...P.c } : P;
    return {
      x: +q.x,
      y: +q.y,
      c: +(q.c ?? 0),
      m: q.as === 'corner' ? 1 : q.as === 'form' ? 2 : 0,
      fw: q.follow !== undefined && q.follow !== null ? +q.follow : null,
      arc: !!q.arc,
      bl: !!q.blunt,
    };
  }) : null;
  const __h0 = half0;
  const __res = __orig_poly(pts, opts);
  if (__trace && __res) {
    globalThis.__POLY_TRACE.set(__res, {
      pts: __rawPts,
      open: !!opts.open,
      h: __h0,
      ob: null,
      bt: false,
      te: false,
      sc: null,
    });
  }
  return __res;
}
function __orig_poly(pts, { open = false } = {}) {"#,
        )
    } else if norm.ends_with("/styles/line/set/devices.mjs") {
        replace_once(
            raw,
            "styles/line/set/devices.mjs (openBox)",
            "export function openBox(d, side) {",
            r#"const __OB_IDX = { top: 0, right: 1, bottom: 2, left: 3 };
export function openBox(d, side) {
  const __res = __orig_openBox(d, side);
  if (globalThis.__POLY_TRACE && !globalThis.__IN_REF && globalThis.__POLY_TRACE.has(d)) {
    const prev = globalThis.__POLY_TRACE.get(d);
    if (prev.ob === null && !prev.bt && !prev.sc) {
      globalThis.__POLY_TRACE.set(__res, { ...prev, ob: __OB_IDX[side] });
    }
  }
  return __res;
}
function __orig_openBox(d, side) {"#,
        )
    } else if norm.ends_with("/styles/line/set/media.mjs") {
        replace_once(
            raw,
            "styles/line/set/media.mjs (backTri)",
            "const backTri = (d) => { const q = d.split(/(?=[LCZ])/); return `M${q[6].slice(1)}${q[7]}${q[8]}L${q[0].slice(1)}${q[1]}${q[2]}`; };",
            r#"const __orig_backTri = (d) => { const q = d.split(/(?=[LCZ])/); return `M${q[6].slice(1)}${q[7]}${q[8]}L${q[0].slice(1)}${q[1]}${q[2]}`; };
const backTri = (d) => {
  const __res = __orig_backTri(d);
  if (globalThis.__POLY_TRACE && !globalThis.__IN_REF && globalThis.__POLY_TRACE.has(d)) {
    const prev = globalThis.__POLY_TRACE.get(d);
    if (prev.ob === null && !prev.bt && !prev.sc) {
      globalThis.__POLY_TRACE.set(__res, { ...prev, bt: true });
    }
  }
  return __res;
};"#,
        )
    } else if norm.ends_with("/styles/line/parts.mjs") {
        replace_once(
            raw,
            "styles/line/parts.mjs (toEnds)",
            "export function toEnds(d, ref) {",
            r#"export function toEnds(d, ref) {
  const __res = __orig_toEnds(d, ref);
  if (globalThis.__POLY_TRACE && !globalThis.__IN_REF && globalThis.__POLY_TRACE.has(d)) {
    const prev = globalThis.__POLY_TRACE.get(d);
    if ((prev.ob !== null || prev.bt) && !prev.sc) {
      globalThis.__POLY_TRACE.set(__res, { ...prev, te: true });
    }
  }
  return __res;
}
function __orig_toEnds(d, ref) {"#,
        )
    } else if norm.ends_with("/styles/line/kit.mjs") {
        replace_once(
            raw,
            "styles/line/kit.mjs (scalePath)",
            "export function scalePath(d, k, dx = 0, dy = 0) {",
            r#"export function scalePath(d, k, dx = 0, dy = 0) {
  const __res = __orig_scalePath(d, k, dx, dy);
  if (globalThis.__POLY_TRACE && !globalThis.__IN_REF) {
    const __applySc = (prev) => {
      if (!prev.sc) return { ...prev, sc: [+k, +dx, +dy] };
      const [pk, pdx, pdy] = prev.sc;
      return { ...prev, sc: [pk * k, pdx * k + dx, pdy * k + dy] };
    };
    if (globalThis.__POLY_TRACE.has(d)) {
      globalThis.__POLY_TRACE.set(__res, __applySc(globalThis.__POLY_TRACE.get(d)));
    } else if (d && d.indexOf('M', 1) > 0) {
      for (const sub of d.split(/(?=M)/)) {
        if (globalThis.__POLY_TRACE.has(sub)) {
          const subRes = __orig_scalePath(sub, k, dx, dy);
          globalThis.__POLY_TRACE.set(subRes, __applySc(globalThis.__POLY_TRACE.get(sub)));
        }
      }
    }
  }
  return __res;
}
function __orig_scalePath(d, k, dx = 0, dy = 0) {"#,
        )
    } else if norm.ends_with("/styles/line/tidy.mjs") {
        replace_once(
            raw,
            "styles/line/tidy.mjs (tidy)",
            "export function tidy(v, opts = {}) {\n  // an icon may set its own limits (tidy: { hook, scrap })\n  // (styled: the tidying a style adds to every icon (kit.mjs layersRaw), not one the icon asks for)\n  const { hook = HOOK, scrap = SCRAP, styled = false } = { ...opts, ...v.tidy };\n  return {\n    ...v,\n    draw(g, ctx) {",
            r#"export function tidy(v, opts = {}) {
  const { hook = HOOK, scrap = SCRAP, styled = false } = { ...opts, ...v.tidy };
  return {
    ...v,
    ...(styled ? {} : { __ownTidy: { hook, scrap } }),
    draw(g, ctx) {
      if (!styled && globalThis.__SKIP_OWN_TIDY) return v.draw(g, ctx);"#,
        )
    } else if norm.ends_with("/styles/line/variants.mjs") {
        replace_once(
            raw,
            "styles/line/variants.mjs (notched)",
            "export function notched(v, fit = (L) => L) {\n  return {\n    ...v,\n    draw(g, ctx) {",
            r#"export function notched(v, fit = (L) => L) {
  const __isId = fit.toString().replace(/\s+/g, '') === '(L)=>L';
  return {
    ...v,
    __notched: true,
    draw(g, ctx) {
      if (ctx?.variant === 'fill' && globalThis.__SKIP_NOTCHED) {
        const rawL = v.draw(g, ctx);
        if (__isId) return rawL;
        const opened = openNotch(rawL, g.s), b = opened.find((l) => l.n === 'badge');
        const [x, y] = b.at, R = +b.cutD.match(/A([\d.]+)/)[1];
        return fit(rawL, g, { x, y, R });
      }"#,
        )
    } else if norm.ends_with("/styles/line/ai.mjs") {
        let s = replace_once(
            raw,
            "styles/line/ai.mjs (__aiFill)",
            "    fx: [...motion, { t: 'keys', on: ['badge'], o: [x, y], ...TWINKLE }],",
            r#"    __aiFill: { runAll: run === true, run: Array.isArray(run) ? run.map(String) : [], iconEnds: icon.ends ?? null },
    fx: [...motion, { t: 'keys', on: ['badge'], o: [x, y], ...TWINKLE }],"#,
        )?;
        replace_once(
            &s,
            "styles/line/ai.mjs (__SKIP_AI_FILL)",
            "      const L = [...base(g, ctx), spark];\n      if (ctx?.variant !== 'fill') return L;",
            "      const L = [...base(g, ctx), spark];\n      if (ctx?.variant !== 'fill' || globalThis.__SKIP_AI_FILL) return L;",
        )
    } else if norm.ends_with("/styles/line/spacing.mjs") {
        replace_once(
            raw,
            "styles/line/spacing.mjs (movesOf)",
            "function movesOf(icon) {",
            "export function movesOf(icon) {",
        )
    } else {
        Ok(raw.to_string())
    }
}

impl Loader for InstrumentedLineLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let raw = fs::read_to_string(name).map_err(|_| rquickjs::Error::new_loading(name))?;
        let instrumented =
            instrument_line_module(name, &raw).map_err(|_| rquickjs::Error::new_loading(name))?;
        Module::declare(ctx.clone(), name, instrumented.into_bytes())
    }
}

fn verify_instrumentation_preconditions(upstream: &Path) -> Result<(), String> {
    for rel in [
        "styles/line/smooth.mjs",
        "styles/line/set/devices.mjs",
        "styles/line/set/media.mjs",
        "styles/line/parts.mjs",
        "styles/line/kit.mjs",
        "styles/line/tidy.mjs",
        "styles/line/variants.mjs",
        "styles/line/ai.mjs",
        "styles/line/spacing.mjs",
    ] {
        let p = upstream.join(rel);
        let raw = fs::read_to_string(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
        instrument_line_module(&p.to_string_lossy(), &raw)?;
    }
    Ok(())
}

fn build_recipe_harness(names: &[String], footer: &str) -> String {
    let names_json = serde_json::to_string(names).unwrap();

    format!(
        r#"
import {{ ALL, geo }} from "./styles/line/icons.mjs";
import {{ fitsOf, openNotch }} from "./styles/line/kit.mjs";
import {{ styleAt }} from "./styles/line/styles.mjs";
import {{ withStyle }} from "./styles/line/smooth.mjs";
import {{ tidy }} from "./styles/line/tidy.mjs";
import {{ lessDisc }} from "./styles/line/variants.mjs";
import {{ movesOf }} from "./styles/line/spacing.mjs";

const targetNames = {names_json};
const CORNER_KNOTS = [0, 0.125, 0.25, 0.375, 0.5, 0.6, 0.8, 1];
const N_CK = CORNER_KNOTS.length;
const GRID_CK = [0, 0.15, 0.35, 0.6, 0.8, 1];
const GRID_SMK = [0, 0.5, 1];
const GRID_SPK = [0, 0.25, 0.5, 0.75, 1];
const NUM_RE = /-?\d*\.?\d+(?:e[+-]?\d+)?/gi;

const STYLE_CACHE = new Map();
function getStyle(corner, smooth, space, cap) {{
  if (corner === 1 && smooth === 1 && space === 1 && cap === 'round') return null;
  const key = `${{corner}},${{smooth}},${{space}},${{cap}}`;
  if (!STYLE_CACHE.has(key)) {{
    STYLE_CACHE.set(key, styleAt({{ corner, smooth, space, cap }}));
  }}
  return STYLE_CACHE.get(key);
}}

function r4(v) {{
  return Math.round(v * 10000) / 10000;
}}

function r6(v) {{
  return Math.round(v * 1000000) / 1000000;
}}

function normFree(free) {{
  if (free === true) return [true, true];
  if (Array.isArray(free)) return [!!free[0], !!free[1]];
  return null;
}}

function parseTemplate(str) {{
  if (!str) return {{ skel: '', nums: [] }};
  const nums = [];
  const skel = str.replace(NUM_RE, (m) => {{
    nums.push(+m);
    return '$';
  }});
  return {{ skel, nums }};
}}

function stripHeadM(d) {{
  const m = d.match(/^M\s*-?\d*\.?\d+(?:e[+-]?\d+)?[\s,]+-?\d*\.?\d+(?:e[+-]?\d+)?/i);
  return m ? d.slice(m[0].length) : d;
}}

function applyDeferredTidy(layers, s, ownTidy) {{
  if (!ownTidy) return layers;
  const wrapped = tidy({{ draw: () => layers, tidy: ownTidy }});
  return wrapped.draw(geo(s), {{ variant: 'outline' }});
}}

function applyDeferredNotched(layers, s) {{
  let L = openNotch(layers, s);
  const b = L.find((l) => l.n === 'badge');
  if (b && b.at && b.cutD) {{
    const [x, y] = b.at;
    const m = b.cutD.match(/A([\d.]+)/);
    if (m) {{
      const R = +m[1];
      L = L.map((l) => (l.k === 'shell' && !l.on && l !== b ? {{ ...l, d: lessDisc(l.d, x, y, R + s / 2) }} : l));
    }}
  }}
  return L;
}}

const DEFER_PROBES = [
  [1.5, null],
  [2.0, null],
  [2.5, null],
  [1.5, getStyle(0, 0, 0, 'flat')],
  [2.0, getStyle(0, 0, 0, 'flat')],
  [2.5, getStyle(0, 0, 0, 'flat')],
  [2.0, getStyle(0.6, 0, 0, 'round')],
];

function canDeferTidy(icon) {{
  if (!icon.__ownTidy) return false;
  for (const [s, st] of DEFER_PROBES) {{
    const expected = withStyle(st, () => icon.draw(geo(s), {{ variant: 'outline' }}));
    const deferred = withStyle(st, () => {{
      globalThis.__SKIP_OWN_TIDY = true;
      let raw;
      try {{
        raw = icon.draw(geo(s), {{ variant: 'outline' }});
      }} finally {{
        globalThis.__SKIP_OWN_TIDY = false;
      }}
      return applyDeferredTidy(raw, s, icon.__ownTidy);
    }});
    if (JSON.stringify(expected) !== JSON.stringify(deferred)) return false;
  }}
  return true;
}}

function canDeferNotched(icon) {{
  if (!icon.__notched) return false;
  for (const [s, st] of DEFER_PROBES) {{
    const expected = withStyle(st, () => icon.draw(geo(s), {{ variant: 'fill' }}));
    const deferred = withStyle(st, () => {{
      globalThis.__SKIP_NOTCHED = true;
      let raw;
      try {{
        raw = icon.draw(geo(s), {{ variant: 'fill' }});
      }} finally {{
        globalThis.__SKIP_NOTCHED = false;
      }}
      return applyDeferredNotched(raw, s);
    }});
    if (JSON.stringify(expected) !== JSON.stringify(deferred)) return false;
  }}
  return true;
}}

function drawRawWithTrace(icon, deferVariantOp, s, variant, st, withTrace) {{
  return withStyle(st, () => {{
    if (deferVariantOp) {{
      if (variant === 'fill') {{
        globalThis.__SKIP_NOTCHED = true;
        globalThis.__SKIP_AI_FILL = true;
      }} else {{
        globalThis.__SKIP_OWN_TIDY = true;
      }}
    }}
    if (withTrace) globalThis.__POLY_TRACE = new Map();
    try {{
      const layers = icon.draw(geo(s), {{ variant }});
      const areas = variant === 'outline' && icon.area ? icon.area(geo(s)) : [];
      const trace = withTrace ? globalThis.__POLY_TRACE : null;
      return {{ layers, areas, trace }};
    }} finally {{
      globalThis.__POLY_TRACE = null;
      globalThis.__SKIP_OWN_TIDY = false;
      globalThis.__SKIP_NOTCHED = false;
      globalThis.__SKIP_AI_FILL = false;
    }}
  }});
}}

function layerMetaSig(l) {{
  return JSON.stringify([
    l.k ?? 'line',
    l.n ?? null,
    l.role ?? null,
    l.part ?? null,
    l.only ?? null,
    l.on ?? null,
    l.tf != null,
    l.sc != null,
    l.cap === 'butt',
    !!l.gap,
    !!l.occ,
    !!l.ghost,
    l.ends ?? null,
    normFree(l.free),
    l.edge != null,
    l.whole != null,
    l.cutD != null,
    l.cut != null,
    l.at != null,
    parseTemplate(l.d ?? '').skel,
  ]);
}}

function drawSigAt(getDraw, s) {{
  const {{ layers }} = getDraw(s, 1, 1, 1, false);
  return JSON.stringify(layers.map(layerMetaSig));
}}

function detectStrokeRegimes(getDraw, baseSk) {{
  const sMin = baseSk[0], sMax = baseSk[baseSk.length - 1];
  if (baseSk.length === 3 && sMin === 1.5 && baseSk[1] === 2.0 && sMax === 2.5) {{
    // Non-fit_w icons are ONLY ever evaluated at s in {{1.5, 2.0, 2.5}}!
    const sig0 = drawSigAt(getDraw, 1.5);
    const sig1 = drawSigAt(getDraw, 2.0);
    const sig2 = drawSigAt(getDraw, 2.5);
    if (sig0 === sig1 && sig1 === sig2) {{
      return [{{ sr: null, sk: null, knots: baseSk }}];
    }}
    if (sig0 === sig1) {{
      return [
        {{ sr: [0, 2.0], sk: [1.5, 2.0], knots: [1.5, 2.0] }},
        {{ sr: [2.0, 99], sk: [2.5], knots: [2.5] }},
      ];
    }}
    if (sig1 === sig2) {{
      return [
        {{ sr: [0, 1.5], sk: [1.5], knots: [1.5] }},
        {{ sr: [1.5, 99], sk: [2.0, 2.5], knots: [2.0, 2.5] }},
      ];
    }}
    return [
      {{ sr: [0, 1.5], sk: [1.5], knots: [1.5] }},
      {{ sr: [1.5, 2.0], sk: [2.0], knots: [2.0] }},
      {{ sr: [2.0, 99], sk: [2.5], knots: [2.5] }},
    ];
  }}

  // Continuous stroke range [1.5, sMax] for fit_w icons: scan step 0.05 and binary search transitions.
  const step = 0.05;
  const samples = [];
  for (let s = sMin; s < sMax - 1e-6; s = +(s + step).toFixed(4)) samples.push(s);
  samples.push(sMax);

  const splits = [];
  let prevS = samples[0], prevSig = drawSigAt(getDraw, samples[0]);
  for (let i = 1; i < samples.length; i++) {{
    const curS = samples[i], curSig = drawSigAt(getDraw, curS);
    if (curSig !== prevSig) {{
      let lo = prevS, hi = curS;
      for (let it = 0; it < 16; it++) {{
        const mid = (lo + hi) / 2;
        let midSig;
        try {{
          midSig = drawSigAt(getDraw, mid);
        }} catch {{
          midSig = curSig;
        }}
        if (midSig === prevSig) lo = mid;
        else hi = mid;
      }}
      splits.push(+lo.toFixed(4));
      prevSig = curSig;
    }}
    prevS = curS;
  }}

  if (!splits.length) return [{{ sr: null, sk: null, knots: baseSk }}];

  const bounds = [0, ...splits, 99];
  const regimes = [];
  for (let i = 0; i < bounds.length - 1; i++) {{
    const lo = bounds[i], hi = bounds[i + 1];
    const rLo = i === 0 ? sMin : +(lo + 0.0002).toFixed(4);
    const rHi = i === bounds.length - 2 ? sMax : lo < hi ? +(hi - 0.0001).toFixed(4) : rLo;
    const inner = baseSk.filter((k) => k > rLo + 0.0005 && k < rHi - 0.0005);
    const knots = rHi > rLo + 1e-4 ? [rLo, ...inner, rHi] : [rLo];
    regimes.push({{ sr: [lo, hi], sk: knots, knots }});
  }}
  return regimes;
}}

// Compress 3D grid values[N_CK corner][2 space (1, 0)][N s] into ScalarExpr.
function compressScalar(grid, nS) {{
  // grid is flat array of length 2 * N_CK * nS: ci in 0..N_CK, pi in 0..2 (0 -> space=1, 1 -> space=0), si in 0..nS
  const v0 = grid[0];
  let maxConstDiff = 0;
  for (let i = 1; i < grid.length; i++) maxConstDiff = Math.max(maxConstDiff, Math.abs(grid[i] - v0));
  if (maxConstDiff <= 1e-6) return r6(v0);

  // Check if independent of corner and space (1D in s)
  let max1DDiff = 0;
  for (let ci = 0; ci < N_CK; ci++) {{
    for (let pi = 0; pi < 2; pi++) {{
      const base = (ci * 2 + pi) * nS;
      for (let si = 0; si < nS; si++) {{
        max1DDiff = Math.max(max1DDiff, Math.abs(grid[base + si] - grid[si]));
      }}
    }}
  }}
  if (max1DDiff <= 1e-5) {{
    return Array.from({{ length: nS }}, (_, si) => r6(grid[si]));
  }}

  // Check if independent of corner (2D in s and space: [at_space_1[0..nS], delta_at_space_0[0..nS]])
  let max2DDiff = 0;
  for (let ci = 1; ci < N_CK; ci++) {{
    for (let pi = 0; pi < 2; pi++) {{
      const base = (ci * 2 + pi) * nS;
      const refBase = pi * nS;
      for (let si = 0; si < nS; si++) {{
        max2DDiff = Math.max(max2DDiff, Math.abs(grid[base + si] - grid[refBase + si]));
      }}
    }}
  }}
  if (max2DDiff <= 1e-5) {{
    const out = [];
    for (let si = 0; si < nS; si++) out.push(r6(grid[si]));
    for (let si = 0; si < nS; si++) out.push(r6(grid[nS + si] - grid[si]));
    return out;
  }}

  return Array.from(grid, r6);
}}

function decomposeStringWithTrace(str, trace) {{
  if (!str || !trace || !trace.size) {{
    const {{ skel, nums }} = parseTemplate(str ?? '');
    return [{{ k: 's', skel, nums }}];
  }}
  // Candidate matches from trace: exact, tz (without trailing Z), tm (without leading M x y), or both
  const cands = [];
  for (const [tracedStr, info] of trace.entries()) {{
    if (tracedStr.length < 4) continue;
    const variants = [
      [tracedStr, false, false],
    ];
    if (tracedStr.endsWith('Z')) {{
      variants.push([tracedStr.slice(0, -1), true, false]);
    }}
    const noM = stripHeadM(tracedStr);
    if (noM.length >= 4 && noM.length < tracedStr.length) {{
      variants.push([noM, false, true]);
      if (noM.endsWith('Z')) {{
        variants.push([noM.slice(0, -1), true, true]);
      }}
    }}
    for (const [sub, tz, tm] of variants) {{
      let pos = 0;
      while (pos <= str.length - sub.length) {{
        const idx = str.indexOf(sub, pos);
        if (idx < 0) break;
        cands.push({{ start: idx, end: idx + sub.length, info, tz, tm }});
        pos = idx + sub.length;
      }}
    }}
  }}
  if (!cands.length) {{
    const {{ skel, nums }} = parseTemplate(str);
    return [{{ k: 's', skel, nums }}];
  }}
  cands.sort((a, b) => (b.end - b.start) - (a.end - a.start) || a.start - b.start);
  const chosen = [];
  for (const c of cands) {{
    if (chosen.every((o) => c.end <= o.start || c.start >= o.end)) {{
      chosen.push(c);
    }}
  }}
  chosen.sort((a, b) => a.start - b.start);

  const pieces = [];
  let cur = 0;
  for (const c of chosen) {{
    if (c.start > cur) {{
      const gap = str.slice(cur, c.start);
      const {{ skel, nums }} = parseTemplate(gap);
      pieces.push({{ k: 's', skel, nums }});
    }}
    pieces.push({{ k: 'p', info: c.info, tz: c.tz, tm: c.tm }});
    cur = c.end;
  }}
  if (cur < str.length) {{
    const tail = str.slice(cur);
    const {{ skel, nums }} = parseTemplate(tail);
    pieces.push({{ k: 's', skel, nums }});
  }}
  return pieces;
}}

function pieceLayoutSig(pieces) {{
  return JSON.stringify(pieces.map((p) => p.k === 's'
    ? ['s', p.skel, p.nums.length]
    : ['p', p.info.pts.length, p.info.open, p.info.ob, p.info.bt, p.info.te, p.info.sc != null, p.tz, p.tm,
       p.info.pts.map((v) => [v.m, v.fw != null, v.arc, v.bl])]));
}}

function buildFallbackGrid(evalFn, knots) {{
  let variesSm = false, variesSp = false, variesC = false;
  for (const sP of knots) {{
    if (!variesSm && (
      evalFn(sP, 0.8, 0, 1) !== evalFn(sP, 0.8, 1, 1) ||
      evalFn(sP, 0.35, 0, 0) !== evalFn(sP, 0.35, 1, 0)
    )) variesSm = true;
    if (!variesSp && (
      evalFn(sP, 0.8, 0.5, 1) !== evalFn(sP, 0.8, 0.5, 0) ||
      evalFn(sP, 0.8, 0.5, 1) !== evalFn(sP, 0.8, 0.5, 0.5) ||
      evalFn(sP, 0, 0.5, 1) !== evalFn(sP, 0, 0.5, 0)
    )) variesSp = true;
    if (!variesC && (
      evalFn(sP, 1, 0.5, 1) !== evalFn(sP, 0, 0.5, 1) ||
      evalFn(sP, 1, 0.5, 0) !== evalFn(sP, 0, 0.5, 0) ||
      evalFn(sP, 0.6, 0.5, 0.5) !== evalFn(sP, 0.15, 0.5, 0.5)
    )) variesC = true;
    if (variesSm && variesSp && variesC) break;
  }}

  const ck = variesC ? GRID_CK : [0.8];
  const smk = variesSm ? GRID_SMK : [0.5];
  const spk = variesSp ? GRID_SPK : [1];

  const skels = [];
  const skelMap = new Map();
  const cells = [];
  for (const s of knots) {{
    for (const c of ck) {{
      for (const sm of smk) {{
        for (const sp of spk) {{
          const str = evalFn(s, c, sm, sp) ?? '';
          const {{ skel, nums }} = parseTemplate(str);
          if (!skelMap.has(skel)) {{
            skelMap.set(skel, skels.length);
            skels.push(skel);
          }}
          cells.push({{ k: skelMap.get(skel), v: nums.map(r6) }});
        }}
      }}
    }}
  }}
  if (skels.length === 1 && cells.every((c) => c.v.every((v, i) => Math.abs(v - cells[0].v[i]) <= 1e-6))) {{
    return evalFn(knots[0], 1, 1, 1) ?? '';
  }}
  return [{{ k: 'g', ck, smk, spk, skels, cells }}];
}}

function encodePathExpr(evalWithTraceFn, knots, cap) {{
  const nS = knots.length;
  const sMid = knots[Math.floor(nS / 2)];
  const refRun = evalWithTraceFn(sMid, 0.8, 0.5, 1, true);
  const refStr = refRun.str ?? '';
  const refDecomp = decomposeStringWithTrace(refStr, refRun.trace);
  const refSig = pieceLayoutSig(refDecomp);

  // Quick check across independent smooth probe (0.2 vs 0.9) to catch non-poly smooth variation (e.g. foldLine).
  const smA = evalWithTraceFn(sMid, 0.8, 0.2, 1, true);
  const smB = evalWithTraceFn(sMid, 0.8, 0.9, 1, true);
  const decA = decomposeStringWithTrace(smA.str ?? '', smA.trace);
  const decB = decomposeStringWithTrace(smB.str ?? '', smB.trace);
  if (pieceLayoutSig(decA) !== refSig || pieceLayoutSig(decB) !== refSig) {{
    return buildFallbackGrid((s, c, sm, sp) => evalWithTraceFn(s, c, sm, sp, false).str, knots);
  }}
  for (let pi = 0; pi < refDecomp.length; pi++) {{
    if (refDecomp[pi].k === 's') {{
      const na = decA[pi].nums, nb = decB[pi].nums;
      if (na.some((v, j) => Math.abs(v - nb[j]) > 1e-4)) {{
        return buildFallbackGrid((s, c, sm, sp) => evalWithTraceFn(s, c, sm, sp, false).str, knots);
      }}
    }} else {{
      const pa = decA[pi].info.pts, pb = decB[pi].info.pts;
      if (pa.some((pt, j) =>
        Math.abs(pt.x - pb[j].x) > 1e-4 ||
        Math.abs(pt.y - pb[j].y) > 1e-4 ||
        Math.abs(pt.c - pb[j].c) > 1e-4
      )) {{
        return buildFallbackGrid((s, c, sm, sp) => evalWithTraceFn(s, c, sm, sp, false).str, knots);
      }}
    }}
  }}

  // Collect across 6 CORNER_KNOTS x 2 space (1, 0) x nS strokes (at smooth = 0.5 so traced poly strings don't collapse)
  const samples = [];
  let allConstStr = null;
  let isConstStr = true;
  let dependsOnSpace = false;
  const sMidIdx = Math.floor(nS / 2);
  for (let ci = 0; ci < CORNER_KNOTS.length; ci++) {{
    const c = CORNER_KNOTS[ci];
    let strSp1AtMid = null;
    for (let spi = 0; spi < 2; spi++) {{
      const sp = spi === 0 ? 1 : 0;
      for (let si = 0; si < nS; si++) {{
        const s = knots[si];
        const run = evalWithTraceFn(s, c, 0.5, sp, true);
        const str = run.str ?? '';
        if (si === sMidIdx) {{
          if (spi === 0) strSp1AtMid = str;
          else if (str !== strSp1AtMid) dependsOnSpace = true;
        }}
        if (allConstStr === null) allConstStr = str;
        else if (str !== allConstStr) isConstStr = false;
        const dec = decomposeStringWithTrace(str, run.trace);
        if (pieceLayoutSig(dec) !== refSig) {{
          return buildFallbackGrid((s2, c2, sm2, sp2) => evalWithTraceFn(s2, c2, sm2, sp2, false).str, knots);
        }}
        samples.push(dec);
      }}
    }}
  }}

  // Only when the layer actually varies with `space` (~3% of layers), check linearity & skeleton at space = 0.5.
  if (dependsOnSpace) {{
    const ci08 = CORNER_KNOTS.indexOf(0.8);
    for (const [ciProbe, cProbe] of [[ci08, 0.8], [0, 0]]) {{
      const d1 = samples[(ciProbe * 2 + 0) * nS + sMidIdx];
      const d0 = samples[(ciProbe * 2 + 1) * nS + sMidIdx];
      const rH = evalWithTraceFn(sMid, cProbe, 0.5, 0.5, true);
      const dH = decomposeStringWithTrace(rH.str ?? '', rH.trace);
      if (pieceLayoutSig(dH) !== refSig) {{
        return buildFallbackGrid((s, c, sm, sp) => evalWithTraceFn(s, c, sm, sp, false).str, knots);
      }}
      for (let pi = 0; pi < refDecomp.length; pi++) {{
        if (refDecomp[pi].k === 's') {{
          const n1 = d1[pi].nums, n0 = d0[pi].nums, nH = dH[pi].nums;
          if (nH.some((v, j) => Math.abs(v - 0.5 * (n1[j] + n0[j])) > 1.5e-3)) {{
            return buildFallbackGrid((s, c, sm, sp) => evalWithTraceFn(s, c, sm, sp, false).str, knots);
          }}
        }} else {{
          const p1 = d1[pi].info.pts, p0 = d0[pi].info.pts, pH = dH[pi].info.pts;
          if (pH.some((pt, j) =>
            Math.abs(pt.x - 0.5 * (p1[j].x + p0[j].x)) > 1.5e-3 ||
            Math.abs(pt.y - 0.5 * (p1[j].y + p0[j].y)) > 1.5e-3 ||
            Math.abs(pt.c - 0.5 * (p1[j].c + p0[j].c)) > 1.5e-3
          )) {{
            return buildFallbackGrid((s, c, sm, sp) => evalWithTraceFn(s, c, sm, sp, false).str, knots);
          }}
        }}
      }}
    }}
  }}

  // If the entire path contains no Poly pieces and is completely constant across all probes, emit literal string!
  if (isConstStr && refDecomp.every((p) => p.k === 's')) {{
    return allConstStr ?? '';
  }}

  // Assemble compressed PathPiece list
  const totalGrid = 2 * N_CK * nS;
  const outPieces = [];
  for (let pi = 0; pi < refDecomp.length; pi++) {{
    const proto = refDecomp[pi];
    if (proto.k === 's') {{
      const m = proto.nums.length;
      const vExprs = [];
      for (let ni = 0; ni < m; ni++) {{
        const arr = new Float64Array(totalGrid);
        for (let gi = 0; gi < totalGrid; gi++) arr[gi] = samples[gi][pi].nums[ni];
        vExprs.push(compressScalar(arr, nS));
      }}
      outPieces.push({{ k: 's', t: proto.skel, v: vExprs }});
    }} else {{
      const nPts = proto.info.pts.length;
      const ptsOut = [];
      for (let vi = 0; vi < nPts; vi++) {{
        const gx = new Float64Array(totalGrid);
        const gy = new Float64Array(totalGrid);
        const gc = new Float64Array(totalGrid);
        const hasFw = proto.info.pts[vi].fw != null;
        const gfw = hasFw ? new Float64Array(totalGrid) : null;
        for (let gi = 0; gi < totalGrid; gi++) {{
          const pt = samples[gi][pi].info.pts[vi];
          gx[gi] = pt.x;
          gy[gi] = pt.y;
          gc[gi] = pt.c;
          if (hasFw) gfw[gi] = pt.fw;
        }}
        const vObj = {{
          x: compressScalar(gx, nS),
          y: compressScalar(gy, nS),
        }};
        const cComp = compressScalar(gc, nS);
        if (typeof cComp !== 'number' || Math.abs(cComp) > 1e-9) vObj.c = cComp;
        if (proto.info.pts[vi].m) vObj.m = proto.info.pts[vi].m;
        if (hasFw) vObj.fw = compressScalar(gfw, nS);
        if (proto.info.pts[vi].arc) vObj.arc = true;
        if (proto.info.pts[vi].bl) vObj.bl = true;
        ptsOut.push(vObj);
      }}
      const gh = new Float64Array(totalGrid);
      for (let gi = 0; gi < totalGrid; gi++) gh[gi] = samples[gi][pi].info.h;
      const pObj = {{
        k: 'p',
        pts: ptsOut,
        h: compressScalar(gh, nS),
      }};
      if (proto.info.open) pObj.open = true;
      if (proto.tm) pObj.tm = true;
      if (proto.tz) pObj.tz = true;
      if (proto.info.ob !== null) pObj.ob = proto.info.ob;
      if (proto.info.bt) pObj.bt = true;
      if (proto.info.te) pObj.te = true;
      if (proto.info.sc !== null) {{
        const gsk = new Float64Array(totalGrid);
        const gdx = new Float64Array(totalGrid);
        const gdy = new Float64Array(totalGrid);
        for (let gi = 0; gi < totalGrid; gi++) {{
          gsk[gi] = samples[gi][pi].info.sc[0];
          gdx[gi] = samples[gi][pi].info.sc[1];
          gdy[gi] = samples[gi][pi].info.sc[2];
        }}
        pObj.sc = [compressScalar(gsk, nS), compressScalar(gdx, nS), compressScalar(gdy, nS)];
      }}
      outPieces.push(pObj);
    }}
  }}
  return outPieces;
}}

function encodeDrawRecipe(icon, defer, baseSk, variant, cap, initialRawMemo = null) {{
  const rawMemo = initialRawMemo ?? new Map();
  const traceMemo = new Map();
  const getDraw = (s, c, sm, sp, needTrace = false) => {{
    const k = `${{s}},${{c}},${{sm}},${{sp}}`;
    const hitT = traceMemo.get(k);
    if (hitT) return hitT;
    if (!needTrace) {{
      let hitR = rawMemo.get(k);
      if (!hitR) {{
        hitR = drawRawWithTrace(icon, defer, s, variant, getStyle(c, sm, sp, cap), false);
        rawMemo.set(k, hitR);
      }}
      return hitR;
    }}
    const res = drawRawWithTrace(icon, defer, s, variant, getStyle(c, sm, sp, cap), true);
    traceMemo.set(k, res);
    rawMemo.set(k, res);
    return res;
  }};

  const regimes = detectStrokeRegimes(getDraw, baseSk);
  const allLayerRecipes = [];

  for (const reg of regimes) {{
    const knots = reg.knots;
    const nS = knots.length;

    const baseLayers = getDraw(knots[0], 1, 1, 1).layers;
    // Check if layer count & non-path metadata stay constant across CORNER_KNOTS x space [1, 0] x knots
    const structSig = (Ls) => JSON.stringify(Ls.map((l) => [
      l.k ?? 'line', l.n ?? null, l.role ?? null, l.part ?? null, l.only ?? null, l.on ?? null,
      l.tf != null, l.sc != null, l.cap === 'butt', !!l.gap, !!l.occ, !!l.ghost, l.ends ?? null, normFree(l.free),
      l.edge != null, l.whole != null, l.cutD != null, l.cut != null, l.at != null
    ]));
    const refStruct = structSig(baseLayers);
    let fixedStruct = true;
    for (const c of [1, 0.6, 0]) {{
      for (const sp of [1, 0.5, 0]) {{
        for (const s of knots) {{
          if (structSig(getDraw(s, c, 0.5, sp, false).layers) !== refStruct) {{
            fixedStruct = false;
            break;
          }}
        }}
        if (!fixedStruct) break;
      }}
      if (!fixedStruct) break;
    }}

    if (fixedStruct) {{
      for (let li = 0; li < baseLayers.length; li++) {{
        const proto = baseLayers[li];
        const lr = {{
          d: encodePathExpr((s, c, sm, sp, wt) => {{
            const res = getDraw(s, c, sm, sp, wt);
            return {{ str: res.layers[li]?.d ?? '', trace: res.trace }};
          }}, knots, cap),
          k: proto.k ?? 'line',
        }};
        if (proto.n != null) lr.n = String(proto.n);
        if (proto.role != null) lr.role = String(proto.role);
        if (proto.part != null) lr.part = String(proto.part);
        if (proto.only != null) lr.only = String(proto.only);
        if (proto.on != null) lr.on = String(proto.on);
        if (proto.tf != null) {{
          lr.tf = encodePathExpr((s, c, sm, sp) => {{
            const res = getDraw(s, c, sm, sp);
            return {{ str: res.layers[li]?.tf ?? '', trace: null }};
          }}, knots, cap);
        }}
        if (proto.sc != null) {{
          const gsc = new Float64Array(2 * N_CK * nS);
          let gi = 0;
          for (const c of CORNER_KNOTS) {{
            for (const sp of [1, 0]) {{
              for (const s of knots) {{
                gsc[gi++] = +(getDraw(s, c, 0.5, sp).layers[li]?.sc ?? 1);
              }}
            }}
          }}
          lr.sc = compressScalar(gsc, nS);
        }}
        if (proto.cap === 'butt') lr.butt = true;
        if (proto.gap) lr.gap = true;
        if (proto.occ) lr.occ = true;
        if (proto.ghost) lr.ghost = true;
        if (proto.ends != null) lr.ends = String(proto.ends);
        const nf = normFree(proto.free);
        if (nf) lr.free = nf;
        if (proto.edge != null) {{
          lr.edge = encodePathExpr((s, c, sm, sp, wt) => {{
            const res = getDraw(s, c, sm, sp, wt);
            return {{ str: res.layers[li]?.edge ?? '', trace: res.trace }};
          }}, knots, cap);
        }}
        if (proto.whole != null) {{
          lr.whole = encodePathExpr((s, c, sm, sp, wt) => {{
            const res = getDraw(s, c, sm, sp, wt);
            return {{ str: res.layers[li]?.whole ?? '', trace: res.trace }};
          }}, knots, cap);
        }}
        if (proto.cutD != null) {{
          lr.cutD = encodePathExpr((s, c, sm, sp, wt) => {{
            const res = getDraw(s, c, sm, sp, wt);
            return {{ str: res.layers[li]?.cutD ?? '', trace: res.trace }};
          }}, knots, cap);
        }}
        if (proto.cut != null) {{
          const gcw = new Float64Array(2 * N_CK * nS);
          let gi = 0;
          for (const c of CORNER_KNOTS) {{
            for (const sp of [1, 0]) {{
              for (const s of knots) {{
                gcw[gi++] = +(getDraw(s, c, 0.5, sp, false).layers[li]?.cut?.w ?? 0);
              }}
            }}
          }}
          lr.cut = {{
            d: encodePathExpr((s, c, sm, sp, wt) => {{
              const res = getDraw(s, c, sm, sp, wt);
              return {{ str: res.layers[li]?.cut?.d ?? '', trace: res.trace }};
            }}, knots, cap),
            w: compressScalar(gcw, nS),
          }};
        }}
        if (Array.isArray(proto.at)) {{
          const gax = new Float64Array(2 * N_CK * nS);
          const gay = new Float64Array(2 * N_CK * nS);
          let gi = 0;
          for (const c of CORNER_KNOTS) {{
            for (const sp of [1, 0]) {{
              for (const s of knots) {{
                const at = getDraw(s, c, 0.5, sp).layers[li]?.at ?? [0, 0];
                gax[gi] = +at[0];
                gay[gi] = +at[1];
                gi++;
              }}
            }}
          }}
          lr.at = [compressScalar(gax, nS), compressScalar(gay, nS)];
        }}
        if (reg.sr) lr.sr = reg.sr;
        if (reg.sk) lr.sk = reg.sk;
        allLayerRecipes.push(lr);
      }}
    }} else {{
      // Dynamic layer set across style axes (e.g. contact-book:fill notch, battery-charging:fill fillets, or non-deferred tidy)
      const slotOrder = [];
      const slotProto = new Map();
      const layerSlotKey = (l, idx, seenCounts) => {{
        const base = `${{l.n ?? '#anon'}}|${{l.k ?? 'line'}}|${{l.only ?? ''}}|${{l.part ?? ''}}`;
        const occ = (seenCounts.get(base) || 0) + 1;
        seenCounts.set(base, occ);
        return `${{base}}#${{occ}}`;
      }};
      for (const s of knots) {{
        for (const c of [0, 0.25, 0.6, 1]) {{
          for (const sm of [0, 0.5, 1]) {{
            for (const sp of [0, 0.5, 1]) {{
              const Ls = getDraw(s, c, sm, sp).layers;
              const seen = new Map();
              const keys = Ls.map((l, idx) => layerSlotKey(l, idx, seen));
              for (let idx = 0; idx < Ls.length; idx++) {{
                const skey = keys[idx];
                if (!slotProto.has(skey)) {{
                  slotProto.set(skey, Ls[idx]);
                  let insertAt = slotOrder.length;
                  for (let next = idx + 1; next < keys.length; next++) {{
                    const pos = slotOrder.indexOf(keys[next]);
                    if (pos >= 0) {{
                      insertAt = pos;
                      break;
                    }}
                  }}
                  slotOrder.splice(insertAt, 0, skey);
                }}
              }}
            }}
          }}
        }}
      }}
      const lookupSlot = (s, c, sm, sp, targetKey) => {{
        const Ls = getDraw(s, c, sm, sp).layers;
        const seen = new Map();
        for (let idx = 0; idx < Ls.length; idx++) {{
          if (layerSlotKey(Ls[idx], idx, seen) === targetKey) return Ls[idx];
        }}
        return null;
      }};
      for (const skey of slotOrder) {{
        const proto = slotProto.get(skey);
        const lr = {{
          d: buildFallbackGrid((s, c, sm, sp) => lookupSlot(s, c, sm, sp, skey)?.d ?? '', knots),
          k: proto.k ?? 'line',
        }};
        if (proto.n != null) lr.n = String(proto.n);
        if (proto.role != null) lr.role = String(proto.role);
        if (proto.part != null) lr.part = String(proto.part);
        if (proto.only != null) lr.only = String(proto.only);
        if (proto.on != null) lr.on = String(proto.on);
        if (proto.tf != null) {{
          lr.tf = buildFallbackGrid((s, c, sm, sp) => lookupSlot(s, c, sm, sp, skey)?.tf ?? '', knots);
        }}
        if (proto.sc != null) lr.sc = +proto.sc;
        if (proto.cap === 'butt') lr.butt = true;
        if (proto.gap) lr.gap = true;
        if (proto.occ) lr.occ = true;
        if (proto.ghost) lr.ghost = true;
        if (proto.ends != null) lr.ends = String(proto.ends);
        const nf = normFree(proto.free);
        if (nf) lr.free = nf;
        if (proto.edge != null) {{
          lr.edge = buildFallbackGrid((s, c, sm, sp) => lookupSlot(s, c, sm, sp, skey)?.edge ?? '', knots);
        }}
        if (proto.whole != null) {{
          lr.whole = buildFallbackGrid((s, c, sm, sp) => lookupSlot(s, c, sm, sp, skey)?.whole ?? '', knots);
        }}
        if (proto.cutD != null) {{
          lr.cutD = buildFallbackGrid((s, c, sm, sp) => lookupSlot(s, c, sm, sp, skey)?.cutD ?? '', knots);
        }}
        if (proto.cut != null) {{
          const gcw = new Float64Array(2 * N_CK * nS);
          let gi = 0;
          for (const c of CORNER_KNOTS) {{
            for (const sp of [1, 0]) {{
              for (const s of knots) {{
                gcw[gi++] = +(lookupSlot(s, c, 0.5, sp, skey)?.cut?.w ?? proto.cut.w);
              }}
            }}
          }}
          lr.cut = {{
            d: buildFallbackGrid((s, c, sm, sp) => lookupSlot(s, c, sm, sp, skey)?.cut?.d ?? '', knots),
            w: compressScalar(gcw, nS),
          }};
        }}
        if (Array.isArray(proto.at)) lr.at = [+proto.at[0], +proto.at[1]];
        if (reg.sr) lr.sr = reg.sr;
        if (reg.sk) lr.sk = reg.sk;
        allLayerRecipes.push(lr);
      }}
    }}
  }}

  const out = {{ layers: allLayerRecipes }};
  if (variant === 'outline' && icon.area) {{
    const baseAreas = getDraw(baseSk[0], 1, 1, 1).areas;
    if (baseAreas.length) {{
      out.areas = baseAreas.map((proto, ai) => ({{
        n: String(proto.n),
        d: encodePathExpr((s, c, sm, sp, wt) => {{
          const res = getDraw(s, c, sm, sp, wt);
          return {{ str: res.areas[ai]?.d ?? '', trace: res.trace }};
        }}, baseSk, cap),
      }}));
    }}
  }}
  return out;
}}

function drawDependsOnCap(icon, defer, variant) {{
  const probes = [
    [1.5, 0, 0, 0],
    [2.0, 0, 0, 0],
    [2.5, 0, 0, 0],
    [2.0, 0.5, 0.5, 0.5],
    [2.0, 0.15, 0.85, 0.25],
    [1.5, 0, 0, 1],
    [2.5, 0.25, 0, 0],
  ];
  for (const [s, c, sm, sp] of probes) {{
    const a = drawRawWithTrace(icon, defer, s, variant, getStyle(c, sm, sp, 'round'), false);
    const b = drawRawWithTrace(icon, defer, s, variant, getStyle(c, sm, sp, 'flat'), false);
    if (JSON.stringify(a.layers) !== JSON.stringify(b.layers) || JSON.stringify(a.areas) !== JSON.stringify(b.areas)) {{
      return true;
    }}
  }}
  return false;
}}

const recipes = {{}};
const fitProbeStyles = [
  getStyle(0, 0, 0, 'flat'),
  getStyle(0, 0, 1, 'flat'),
  getStyle(0, 1, 0, 'round'),
  getStyle(0.25, 0, 0, 'flat'),
  getStyle(0.35, 0.75, 0.25, 'flat'),
  getStyle(0.6, 0, 0, 'round'),
  getStyle(0.8, 0.5, 1, 'round'),
];

for (const name of targetNames) {{
 try {{
  const icon = ALL[name];
  if (!icon) throw new Error(`styles/line/icons.mjs missing icon: ${{name}}`);

  let fitW = false, fitP = false;
  for (const st of fitProbeStyles) {{
    for (const s of [1.5, 2.0, 2.5]) {{
      const f = withStyle(st, () => fitsOf(icon, s));
      if (f.whole) fitW = true;
      if (f.parts) fitP = true;
    }}
  }}

  const mv = movesOf(icon);
  const moves = mv ? {{
    roots: mv.names,
    tops: mv.tops.map((g) => {{
      const v = mv.at.get(g) ?? [0, 0];
      return [r4(v[0]), r4(v[1])];
    }}),
  }} : null;

  const deferTidy = canDeferTidy(icon);
  const deferNotched = canDeferNotched(icon);
  const deferAiFill = !!icon.__aiFill;
  const deferFill = deferNotched || deferAiFill;
  // Every knot s has exact-thousandth half-stroke h = s / 2 (avoiding .0005 rounding ties in JS `n()`),
  // while bracketing clearOf(s)'s step at s = 2.0 and tags' fill kink at s = 3.25 / 1.5 = 2.1667.
  // Icons with an internal scale (e.g. `ai()` with `place < 1`) divide `s / place.k`, which can
  // collapse geometry to NaN above 2.5 at knots or intermediate 0.05 scan samples. Validate every
  // 0.05 sample up to each extended knot > 2.5 (reusing results in `oRoundMemo`/`fRoundMemo`) and
  // the knot itself across probe styles, stopping before the first unsafe knot.
  const rawSk = fitW ? [1.5, 2.0, 2.002, 2.06, 2.166, 2.168, 2.5, 2.55, 3.0, 3.25, 4.5] : [1.5, 2.0, 2.5];
  const knotCheckStyles = [...fitProbeStyles, getStyle(1, 1, 0, 'round')];
  const oRoundMemo = new Map();
  const fRoundMemo = new Map();
  const baseSk = [];
  let checkedUpTo = 2.5;
  const isResClean = (res) => !JSON.stringify(res.layers).includes('NaN') && !JSON.stringify(res.areas).includes('NaN');
  for (const s of rawSk) {{
    if (s <= 2.5) {{
      baseSk.push(s);
      continue;
    }}
    let ok = true;
    // Validate every 0.05 regime-scan sample in (checkedUpTo, s] under default style (1,1,1,round)
    const stepSamples = [];
    for (let t = +(checkedUpTo + 0.05).toFixed(4); t < s - 1e-6; t = +(t + 0.05).toFixed(4)) {{
      stepSamples.push(t);
    }}
    stepSamples.push(s);
    for (const t of stepSamples) {{
      if (!ok) break;
      for (const [variant, deferOp, memo] of [['outline', deferTidy, oRoundMemo], ['fill', deferFill, fRoundMemo]]) {{
        try {{
          const res = drawRawWithTrace(icon, deferOp, t, variant, null, false);
          if (!isResClean(res)) {{
            ok = false;
            break;
          }}
          memo.set(`${{t}},1,1,1`, res);
        }} catch {{
          ok = false;
          break;
        }}
      }}
    }}
    if (ok) {{
      for (const st of knotCheckStyles) {{
        if (!ok) break;
        for (const variant of ['outline', 'fill']) {{
          try {{
            const res = drawRawWithTrace(icon, variant === 'fill' ? deferFill : deferTidy, s, variant, st, false);
            if (!isResClean(res)) {{
              ok = false;
              break;
            }}
          }} catch {{
            ok = false;
            break;
          }}
        }}
      }}
    }}
    if (!ok) break;
    checkedUpTo = s;
    baseSk.push(s);
  }}

  const oRound = encodeDrawRecipe(icon, deferTidy, baseSk, 'outline', 'round', oRoundMemo);
  const oFlatCand = drawDependsOnCap(icon, deferTidy, 'outline')
    ? encodeDrawRecipe(icon, deferTidy, baseSk, 'outline', 'flat')
    : null;
  const oFlat = oFlatCand && JSON.stringify(oFlatCand) !== JSON.stringify(oRound) ? oFlatCand : null;

  const fRound = encodeDrawRecipe(icon, deferFill, baseSk, 'fill', 'round', fRoundMemo);
  const fFlatCand = drawDependsOnCap(icon, deferFill, 'fill')
    ? encodeDrawRecipe(icon, deferFill, baseSk, 'fill', 'flat')
    : null;
  const fFlat = fFlatCand && JSON.stringify(fFlatCand) !== JSON.stringify(fRound) ? fFlatCand : null;

  const rec = {{
    sk: baseSk,
    o_round: oRound,
    f_round: fRound,
  }};
  if (oFlat) rec.o_flat = oFlat;
  if (fFlat) rec.f_flat = fFlat;
  if (Array.isArray(icon.light)) rec.light = icon.light.map(String);
  if (Array.isArray(icon.tint)) rec.tint = icon.tint.map(String);
  if (Array.isArray(icon.level) && icon.level.length) rec.level = icon.level.map(String);
  if (Array.isArray(icon.trim) && icon.trim.length) rec.trim = icon.trim.map(String);
  if (typeof icon.ends === 'string') rec.ends = icon.ends;
  if (Array.isArray(icon.parts) && icon.parts.length) {{
    rec.parts = icon.parts.map((grp) => grp.map(String));
  }}
  if (deferTidy && icon.__ownTidy) {{
    rec.own_tidy = {{ hook: icon.__ownTidy.hook, scrap: icon.__ownTidy.scrap }};
  }}
  if (icon.tidy) {{
    rec.icon_tidy = {{ hook: icon.tidy.hook ?? 2, scrap: icon.tidy.scrap ?? 3 }};
  }}
  if (deferNotched && icon.__notched) rec.notched = true;
  if (deferAiFill && icon.__aiFill) {{
    const af = {{}};
    if (icon.__aiFill.runAll) af.run_all = true;
    if (icon.__aiFill.run.length) af.run = icon.__aiFill.run;
    if (icon.__aiFill.iconEnds != null) af.icon_ends = String(icon.__aiFill.iconEnds);
    rec.ai_fill = af;
  }}
  if (moves) rec.moves = moves;
  if (fitW) rec.fit_w = true;
  if (fitP) rec.fit_p = true;

  recipes[name] = rec;
 }} catch (err) {{
  err.message = `[${{name}}] ${{err.message}}`;
  throw err;
 }}
}}

{footer}
"#
    )
}

fn eval_recipe_chunk_with_quickjs(
    upstream: &Path,
    names: &[String],
    worker_id: usize,
) -> Result<Value, String> {
    let rt = Runtime::new().map_err(|e| format!("quickjs Runtime init failed: {e}"))?;
    rt.set_max_stack_size(8 * 1024 * 1024);
    rt.set_loader(
        LineModuleResolver {
            root: upstream.to_path_buf(),
        },
        InstrumentedLineLoader,
    );
    let ctx = Context::full(&rt).map_err(|e| format!("quickjs Context init failed: {e}"))?;
    let harness = build_recipe_harness(
        names,
        "globalThis.__lineRecipesResult = JSON.stringify(recipes);",
    );

    let harness_path = upstream
        .join(format!("__nsh_xtask_line_recipe_{worker_id}.mjs"))
        .to_string_lossy()
        .into_owned();

    let json_str: String = ctx.with(|ctx| -> Result<String, String> {
        let promise = Module::evaluate(ctx.clone(), harness_path, harness)
            .catch(&ctx)
            .map_err(|e| format!("quickjs evaluate line_recipe harness failed: {e}"))?;
        promise
            .finish::<()>()
            .catch(&ctx)
            .map_err(|e| format!("kubai line_recipe JS evaluation failed: {e}"))?;
        ctx.globals()
            .get::<_, String>("__lineRecipesResult")
            .catch(&ctx)
            .map_err(|e| format!("line_recipe harness missing __lineRecipesResult: {e}"))
    })?;

    serde_json::from_str(&json_str).map_err(|e| e.to_string())
}

fn has_node() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn copy_and_instrument_mjs_tree(src_dir: &Path, dst_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dst_dir).map_err(|e| format!("mkdir {}: {e}", dst_dir.display()))?;
    for entry in
        fs::read_dir(src_dir).map_err(|e| format!("read_dir {}: {e}", src_dir.display()))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let src = entry.path();
        let dst = dst_dir.join(entry.file_name());
        if src.is_dir() {
            copy_and_instrument_mjs_tree(&src, &dst)?;
        } else if src.extension().and_then(|s| s.to_str()) == Some("mjs") {
            let raw =
                fs::read_to_string(&src).map_err(|e| format!("read {}: {e}", src.display()))?;
            let instrumented = instrument_line_module(&src.to_string_lossy(), &raw)?;
            fs::write(&dst, instrumented).map_err(|e| format!("write {}: {e}", dst.display()))?;
        }
    }
    Ok(())
}

fn eval_recipe_chunk_with_node(
    stage_root: &Path,
    names: &[String],
    worker_id: usize,
) -> Result<Value, String> {
    let harness = build_recipe_harness(names, "process.stdout.write(JSON.stringify(recipes));");
    let script_path = stage_root.join(format!("__nsh_xtask_line_recipe_{worker_id}.mjs"));
    fs::write(&script_path, harness)
        .map_err(|e| format!("write {}: {e}", script_path.display()))?;
    let output = Command::new("node")
        .arg(&script_path)
        .current_dir(stage_root)
        .output()
        .map_err(|e| format!("spawn node for line_recipe failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "node line_recipe worker {worker_id} failed ({}): {}",
            output.status,
            stderr.trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("parse node line_recipe worker {worker_id} JSON output: {e}"))
}

pub fn extract_line_recipes(
    upstream: &Path,
    line_names: &[String],
) -> Result<HashMap<String, Value>, String> {
    if line_names.is_empty() {
        return Ok(HashMap::new());
    }
    verify_instrumentation_preconditions(upstream)?;

    let workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8)
        .min(line_names.len());
    // Round-robin distribution balances heavy icons (e.g. `*-ai` notched sets) evenly across workers.
    let mut chunks: Vec<Vec<String>> = vec![Vec::new(); workers];
    for (idx, name) in line_names.iter().enumerate() {
        chunks[idx % workers].push(name.clone());
    }

    let results: Vec<Result<Value, String>> = if has_node() {
        static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);
        let stage_id = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let stage_root = std::env::temp_dir().join(format!(
            "nsh-xtask-line-recipe-{}-{stage_id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&stage_root);
        copy_and_instrument_mjs_tree(
            &upstream.join("styles/line"),
            &stage_root.join("styles/line"),
        )?;
        let res = thread::scope(|s| {
            let stage_ref = stage_root.as_path();
            let handles: Vec<_> = chunks
                .iter()
                .enumerate()
                .map(|(w, chunk)| s.spawn(move || eval_recipe_chunk_with_node(stage_ref, chunk, w)))
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .map_err(|_| "line_recipe node worker thread panicked".to_string())?
                })
                .collect()
        });
        let _ = fs::remove_dir_all(&stage_root);
        res
    } else {
        thread::scope(|s| {
            let handles: Vec<_> = chunks
                .iter()
                .enumerate()
                .map(|(w, chunk)| {
                    s.spawn(move || eval_recipe_chunk_with_quickjs(upstream, chunk, w))
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .map_err(|_| "line_recipe worker thread panicked".to_string())?
                })
                .collect()
        })
    };

    let mut out = HashMap::with_capacity(line_names.len());
    for res in results {
        let val = res?;
        let obj = val
            .as_object()
            .ok_or("line_recipe worker result must be a JSON object")?;
        for (k, v) in obj {
            out.insert(k.clone(), v.clone());
        }
    }
    Ok(out)
}

/// Fast refresh of `crates/nsh-icons-kubai/data/line.zlib` recipes in-place from an upstream checkout
/// without re-rendering the 3,168 Layered 61-frame QuickJS motion archive.
pub fn run_refresh(args: &[String]) -> Result<(), String> {
    let Some(upstream_arg) = args.first() else {
        return Err("usage: cargo xtask kubai refresh-line <upstream-dir>".to_string());
    };
    let upstream = Path::new(upstream_arg)
        .canonicalize()
        .map_err(|e| format!("canonicalize {upstream_arg}: {e}"))?;
    let crate_root = crate::util::repo_root().join("crates/nsh-icons-kubai");
    let catalog_src = fs::read_to_string(crate_root.join("src/line_catalog.rs"))
        .map_err(|e| format!("read src/line_catalog.rs: {e}"))?;
    let name_re = regex::Regex::new(r#"name:\s*"([a-z0-9-]+)""#).unwrap();
    let names: Vec<String> = name_re
        .captures_iter(&catalog_src)
        .map(|c| c[1].to_string())
        .collect();
    if names.is_empty() {
        return Err("no icon names found in src/line_catalog.rs".to_string());
    }

    let compressed = fs::read(crate_root.join("data/line.zlib"))
        .map_err(|e| format!("read data/line.zlib: {e}"))?;
    let decompressed = crate::util::zlib_inflate(&compressed)?;
    let ndjson_str = String::from_utf8(decompressed).map_err(|e| format!("line.zlib utf8: {e}"))?;
    let lines: Vec<&str> = ndjson_str.lines().collect();
    if lines.len() != names.len() {
        return Err(format!(
            "line.zlib record count ({}) != line_catalog.rs count ({})",
            lines.len(),
            names.len()
        ));
    }

    let mut recipes = extract_line_recipes(&upstream, &names)?;
    let mut out_ndjson = String::with_capacity(ndjson_str.len());
    for (name, raw_line) in names.iter().zip(lines.iter()) {
        let mut rec: Value =
            serde_json::from_str(raw_line).map_err(|e| format!("parse {name}: {e}"))?;
        let recipe = recipes
            .remove(name)
            .ok_or_else(|| format!("missing extracted recipe for {name}"))?;
        rec.as_object_mut()
            .ok_or("line record must be object")?
            .insert("recipe".to_string(), recipe);
        out_ndjson.push_str(&serde_json::to_string(&rec).unwrap());
        out_ndjson.push('\n');
    }

    let deflated = crate::util::zlib_deflate_best(out_ndjson.as_bytes())?;
    crate::util::write_file_creating_parents(&crate_root.join("data/line.zlib"), &deflated)?;
    crate::kubai::generate_nshm::generate_for_crate(&crate_root)?;
    println!(
        "refreshed Kubai line.zlib ({} icons, {} bytes)",
        names.len(),
        deflated.len()
    );
    Ok(())
}
