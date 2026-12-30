//! Generates the `nsh-icons-kubai` catalog (Layered, Duotone, and Line styles)
//! from a Kubai Icons upstream checkout using `rquickjs` (QuickJS-NG) for upstream ESM modules.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread;

use regex::Regex;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{CatchResultExt, Context, Ctx, Module, Runtime};
use serde_json::{Map, Value, json};

use crate::kubai::generate_nshm;
use crate::kubai::line_recipe::extract_line_recipes;
use crate::kubai::motion_codec::{
    DEFAULT_BLOCK_SIZE, MotionPayload, decode_motion_payload, encode_motion_payload,
    merge_additive_motion_records, pack_block_archive, parse_motion_names, unpack_block_archive,
};
use crate::kubai::normalize_filters::normalize_filters;
use crate::kubai::outline_text::{GlyphOutline, load_glyphs, outline_text};
use crate::util::{
    repo_root, run_cmd_capture, rust_string_literal, write_file_creating_parents, zlib_deflate_best,
};

const FRAME_COUNT: usize = 61;
const RETURN_FRAME_COUNT: usize = 31;
const LOOP_LINE_EFFECTS: &[&str] = &["variable", "turn"];

struct LayeredMeta {
    name: String,
    variant: String,
    label: String,
    category: String,
    tags: Vec<String>,
    tone: Option<String>,
    is_composite: bool,
    rest: String,
    frames: Vec<String>,
    return_frames: Option<Vec<String>>,
}

struct SimpleCatalogEntry {
    name: String,
    variant: String,
    label: String,
    category: String,
    tags: Vec<String>,
    tone: Option<String>,
    loops: bool,
    record: Value,
}

fn pascal(name: &str) -> String {
    name.split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect()
}

fn rust_tags(tags: &[String]) -> String {
    let items: Vec<String> = tags.iter().map(|t| rust_string_literal(t)).collect();
    format!("&[{}]", items.join(", "))
}

fn sorted_files_with_ext(dir: &Path, ext: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(ext) && !name.starts_with('_'))
        .collect();
    out.sort();
    Ok(out)
}

fn unique_tags(tags: &[String], where_ctx: &str, allow_empty: bool) -> Result<Vec<String>, String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tag in tags {
        if tag.trim().is_empty() {
            return Err(format!("{where_ctx}: tags must be non-empty strings"));
        }
        if seen.insert(tag.clone()) {
            out.push(tag.clone());
        }
    }
    if out.is_empty() && !allow_empty {
        return Err(format!("{where_ctx}: tags must not be empty"));
    }
    Ok(out)
}

fn assert_markup(markup: &str, where_ctx: &str) -> Result<(), String> {
    static UNSAFE_RE: OnceLock<Regex> = OnceLock::new();
    let unsafe_re =
        UNSAFE_RE.get_or_init(|| Regex::new(r"NaN|undefined|Infinity|\[object|__K__").unwrap());
    if unsafe_re.is_match(markup) {
        return Err(format!(
            "{where_ctx}: rendered markup contains NaN, undefined, Infinity or a leftover placeholder"
        ));
    }
    Ok(())
}

fn outline_and_normalize(
    markup: &str,
    glyphs: &HashMap<char, GlyphOutline>,
    where_ctx: &str,
) -> Result<String, String> {
    let outlined = outline_text(markup, glyphs).map_err(|e| format!("{where_ctx}: {e}"))?;
    normalize_filters(&outlined).map_err(|e| format!("{where_ctx}: {e}"))
}

fn source_commit(upstream: &Path) -> Result<String, String> {
    if let Ok(env_commit) = std::env::var("KUBAI_SOURCE_COMMIT")
        && !env_commit.trim().is_empty()
    {
        return Ok(env_commit.trim().to_string());
    }
    let up_s = upstream.to_string_lossy().into_owned();
    run_cmd_capture("git", &["-C", &up_s, "rev-parse", "HEAD"], upstream)
        .map(|s| s.trim().to_string())
        .map_err(|_| "cannot determine the upstream commit; set KUBAI_SOURCE_COMMIT".to_string())
}

fn resolve_license_file(upstream: &Path) -> Result<PathBuf, String> {
    for candidate in ["licenses/LICENSE-ICONS", "LICENSE-ICONS"] {
        let p = upstream.join(candidate);
        if p.exists() {
            return Ok(p);
        }
    }
    Err(format!(
        "{}: not found",
        upstream.join("licenses/LICENSE-ICONS").display()
    ))
}

fn to_json_number(val: &Value) -> Option<Value> {
    match val {
        Value::Number(n) => Some(Value::Number(n.clone())),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Ok(i) = trimmed.parse::<i64>() {
                return Some(Value::Number(i.into()));
            }
            let f: f64 = trimmed.parse().ok()?;
            if f.is_finite() {
                serde_json::Number::from_f64(f).map(Value::Number)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn to_num_vec(val: &Value) -> Option<Value> {
    if val.is_null() {
        return None;
    }
    match val {
        Value::Array(arr) => {
            let nums: Vec<Value> = arr.iter().filter_map(to_json_number).collect();
            if nums.is_empty() {
                None
            } else {
                Some(Value::Array(nums))
            }
        }
        other => to_json_number(other).map(|n| Value::Array(vec![n])),
    }
}

fn normalize_duo_move(mv: &Value) -> Value {
    let mut out = Map::new();
    if let Some(o) = mv.get("o").and_then(Value::as_array)
        && o.len() >= 2
        && let (Some(x), Some(y)) = (to_json_number(&o[0]), to_json_number(&o[1]))
    {
        out.insert("o".to_string(), Value::Array(vec![x, y]));
    }
    if let Some(rest_obj) = mv.get("rest").and_then(Value::as_object) {
        let mut rest = Map::new();
        for key in ["x", "y", "r", "s", "sx", "sy", "a", "w"] {
            if let Some(v) = rest_obj.get(key).and_then(to_json_number) {
                rest.insert(key.to_string(), v);
            }
        }
        out.insert("rest".to_string(), Value::Object(rest));
    }
    for key in ["x", "y", "r", "s", "sx", "sy", "a", "w"] {
        if let Some(v) = mv.get(key)
            && let Some(nv) = to_num_vec(v)
        {
            out.insert(key.to_string(), nv);
        }
    }
    Value::Object(out)
}

fn normalize_duo_record(raw: &Value) -> Value {
    let mut layers = Vec::new();
    if let Some(arr) = raw.get("layers").and_then(Value::as_array) {
        for (index, l) in arr.iter().enumerate() {
            let mut out = Map::new();
            let n = l
                .get("n")
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_else(|| index.to_string());
            out.insert("n".to_string(), Value::String(n));
            if let Some(d) = l.get("d") {
                out.insert("d".to_string(), d.clone());
            }
            if let Some(tone) = l.get("tone").and_then(Value::as_str)
                && !tone.is_empty()
            {
                out.insert("tone".to_string(), Value::String(tone.to_string()));
            }
            if let Some(part) = l.get("part").and_then(Value::as_str)
                && !part.is_empty()
            {
                out.insert("part".to_string(), Value::String(part.to_string()));
            }
            if let Some(sw) = l.get("sw").filter(|v| !v.is_null()) {
                out.insert("sw".to_string(), sw.clone());
            }
            if let Some(gap) = l.get("gap").filter(|v| !v.is_null()) {
                out.insert("gap".to_string(), gap.clone());
            }
            if let Some(clip) = l
                .get("clip")
                .filter(|v| !v.is_null() && v.as_bool() != Some(false))
            {
                out.insert("clip".to_string(), clip.clone());
            }
            if let Some(cut_arr) = l.get("cut").and_then(Value::as_array)
                && !cut_arr.is_empty()
            {
                let cuts: Vec<Value> = cut_arr
                    .iter()
                    .map(|c| {
                        let mut cm = Map::new();
                        if let Some(d) = c.get("d") {
                            cm.insert("d".to_string(), d.clone());
                        }
                        if let Some(sw) = c.get("sw").filter(|v| !v.is_null()) {
                            cm.insert("sw".to_string(), sw.clone());
                        }
                        Value::Object(cm)
                    })
                    .collect();
                out.insert("cut".to_string(), Value::Array(cuts));
            }
            layers.push(Value::Object(out));
        }
    }

    let mut moves = Map::new();
    if let Some(mv_obj) = raw.get("moves").and_then(Value::as_object) {
        for (key, mv) in mv_obj {
            moves.insert(key.clone(), normalize_duo_move(mv));
        }
    }

    let mut out = Map::new();
    out.insert(
        "square".to_string(),
        Value::Bool(raw.get("key").and_then(Value::as_str) == Some("square")),
    );
    out.insert("layers".to_string(), Value::Array(layers));
    out.insert("moves".to_string(), Value::Object(moves));
    if let Some(ms) = raw.get("ms").and_then(to_json_number) {
        out.insert("ms".to_string(), ms);
    }
    Value::Object(out)
}

fn normalize_line_on(on: Option<&Value>) -> Option<Value> {
    let val = on?;
    if val.is_null() || val.as_str() == Some("all") {
        return None;
    }
    let arr = val.as_array()?;
    let mapped: Vec<Value> = arr
        .iter()
        .map(|group| match group {
            Value::Array(inner) => Value::Array(
                inner
                    .iter()
                    .map(|x| match x {
                        Value::String(s) => Value::String(s.clone()),
                        other => Value::String(other.to_string()),
                    })
                    .collect(),
            ),
            Value::String(s) => Value::Array(vec![Value::String(s.clone())]),
            other => Value::Array(vec![Value::String(other.to_string())]),
        })
        .collect();
    Some(Value::Array(mapped))
}

fn normalize_line_fx_spec(spec: &Value) -> Value {
    let mut out = Map::new();
    if let Some(t) = spec.get("t") {
        out.insert("t".to_string(), t.clone());
    }
    if let Some(on) = normalize_line_on(spec.get("on")) {
        out.insert("on".to_string(), on);
    }
    if let Some(o) = spec.get("o").and_then(Value::as_array)
        && o.len() >= 2
    {
        out.insert(
            "o".to_string(),
            Value::Array(vec![o[0].clone(), o[1].clone()]),
        );
    }
    for flag in ["oBadge", "by", "ghost"] {
        if spec.get(flag).and_then(Value::as_bool) == Some(true) {
            out.insert(flag.to_string(), Value::Bool(true));
        }
    }
    for sfield in ["dir", "mode", "axis"] {
        if let Some(v) = spec.get(sfield).filter(|v| !v.is_null()) {
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            out.insert(sfield.to_string(), Value::String(s));
        }
    }
    for nfield in [
        "amp", "stagger", "ms", "deg", "hz", "z", "step", "delay", "R", "dip", "turns", "x0", "x1",
        "y0", "y1", "hold",
    ] {
        if let Some(v) = spec.get(nfield).and_then(to_json_number) {
            out.insert(nfield.to_string(), v);
        }
    }
    if let Some(at) = spec.get("at").and_then(Value::as_array) {
        let nums: Vec<Value> = at.iter().filter_map(to_json_number).collect();
        if !nums.is_empty() {
            out.insert("at".to_string(), Value::Array(nums));
        }
    }
    if let Some(edge) = spec.get("edge").and_then(Value::as_array)
        && edge.len() >= 2
        && let (Some(e0), Some(e1)) = (to_json_number(&edge[0]), to_json_number(&edge[1]))
    {
        out.insert("edge".to_string(), Value::Array(vec![e0, e1]));
    }
    for vfield in ["x", "y", "r", "s", "sx", "sy", "gx", "gy", "a"] {
        if let Some(v) = spec.get(vfield)
            && let Some(nv) = to_num_vec(v)
        {
            out.insert(vfield.to_string(), nv);
        }
    }
    Value::Object(out)
}

fn normalize_line_layer(l: &Value) -> Value {
    let mut out = Map::new();
    if let Some(d) = l.get("d") {
        out.insert("d".to_string(), d.clone());
    }
    let k = l
        .get("k")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("line");
    out.insert("k".to_string(), Value::String(k.to_string()));
    let key = match l.get("key") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    out.insert("key".to_string(), Value::String(key));
    if let Some(part) = l.get("part").filter(|v| !v.is_null()) {
        let s = match part {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        out.insert("part".to_string(), Value::String(s));
    }
    for flag in ["lit", "tint", "ghost", "gap", "occ"] {
        if l.get(flag).and_then(Value::as_bool) == Some(true) {
            out.insert(flag.to_string(), Value::Bool(true));
        }
    }
    for sfield in ["on", "tf"] {
        if let Some(v) = l.get(sfield).filter(|v| !v.is_null()) {
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            out.insert(sfield.to_string(), Value::String(s));
        }
    }
    if let Some(sc) = l.get("sc").and_then(to_json_number) {
        out.insert("sc".to_string(), sc);
    }
    if l.get("cap").and_then(Value::as_str) == Some("butt") {
        out.insert("butt".to_string(), Value::Bool(true));
    }
    if let Some(cut_d) = l.get("cutD").filter(|v| !v.is_null()) {
        let s = match cut_d {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        out.insert("cutD".to_string(), Value::String(s));
    }
    if let Some(cut) = l.get("cut").and_then(Value::as_object) {
        let mut cm = Map::new();
        if let Some(d) = cut.get("d") {
            cm.insert("d".to_string(), d.clone());
        }
        if let Some(w) = cut.get("w").and_then(to_json_number) {
            cm.insert("w".to_string(), w);
        }
        out.insert("cut".to_string(), Value::Object(cm));
    }
    if let Some(clip) = l.get("clip").and_then(Value::as_array)
        && !clip.is_empty()
    {
        let mapped: Vec<Value> = clip
            .iter()
            .filter_map(Value::as_array)
            .map(|triple| {
                let s = |idx: usize| -> String {
                    match triple.get(idx) {
                        Some(Value::String(s)) => s.clone(),
                        Some(v) if !v.is_null() => v.to_string(),
                        _ => String::new(),
                    }
                };
                Value::Array(vec![
                    Value::String(s(0)),
                    Value::String(s(1)),
                    Value::String(s(2)),
                ])
            })
            .collect();
        out.insert("clip".to_string(), Value::Array(mapped));
    }
    Value::Object(out)
}

fn normalize_line_area(a: &Value) -> Value {
    let mut out = Map::new();
    let key = match a.get("key") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    out.insert("key".to_string(), Value::String(key));
    if let Some(d) = a.get("d") {
        out.insert("d".to_string(), d.clone());
    }
    if let Some(tf) = a.get("tf").filter(|v| !v.is_null()) {
        let s = match tf {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        out.insert("tf".to_string(), Value::String(s));
    }
    Value::Object(out)
}

fn normalize_line_record(raw: &Value, recipe: Option<Value>) -> Value {
    let fxs: Vec<&Value> = match raw.get("fx") {
        Some(Value::Array(arr)) => arr.iter().collect(),
        Some(v) if !v.is_null() => vec![v],
        _ => Vec::new(),
    };
    let fx: Vec<Value> = fxs.iter().map(|s| normalize_line_fx_spec(s)).collect();
    let has_fill_override = fxs.iter().any(|s| {
        s.get("fill")
            .is_some_and(|v| !v.is_null() && v.as_bool() != Some(false))
    });
    let fx_fill = if has_fill_override {
        Some(
            fxs.iter()
                .map(|spec| {
                    if let (Some(base_obj), Some(fill_obj)) = (
                        spec.as_object(),
                        spec.get("fill").and_then(Value::as_object),
                    ) {
                        let mut merged = base_obj.clone();
                        for (k, v) in fill_obj {
                            merged.insert(k.clone(), v.clone());
                        }
                        normalize_line_fx_spec(&Value::Object(merged))
                    } else {
                        normalize_line_fx_spec(spec)
                    }
                })
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };

    let mut out = Map::new();
    out.insert("fx".to_string(), Value::Array(fx));
    if let Some(ff) = fx_fill {
        out.insert("fxFill".to_string(), Value::Array(ff));
    }
    if let Some(rec) = recipe {
        out.insert("recipe".to_string(), rec);
        return Value::Object(out);
    }

    let mut ordered_keys: Vec<String> = raw
        .get("w")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    ordered_keys.sort_by(|a, b| {
        let na: f64 = a.parse().unwrap_or(0.0);
        let nb: f64 = b.parse().unwrap_or(0.0);
        let ai = na.fract() == 0.0;
        let bi = nb.fract() == 0.0;
        match (ai, bi) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal),
        }
    });

    let mut snaps = Vec::new();
    for wk in ordered_keys {
        let s = &raw["w"][&wk];
        let mut snap = Map::new();
        let num_val: Value = serde_json::from_str(&wk).unwrap_or(json!(0));
        snap.insert("s".to_string(), num_val);
        let o: Vec<Value> = s
            .get("o")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(normalize_line_layer).collect())
            .unwrap_or_default();
        let f: Vec<Value> = s
            .get("f")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(normalize_line_layer).collect())
            .unwrap_or_default();
        snap.insert("o".to_string(), Value::Array(o));
        snap.insert("f".to_string(), Value::Array(f));

        let mut areas = Vec::new();
        if let Some(x) = s.get("x").and_then(Value::as_array) {
            areas.extend(x.iter().map(normalize_line_area));
        }
        if let Some(a) = s.get("a").and_then(Value::as_array) {
            areas.extend(a.iter().map(normalize_line_area));
        }
        if !areas.is_empty() {
            snap.insert("areas".to_string(), Value::Array(areas));
        }
        snaps.push(Value::Object(snap));
    }

    out.insert("snaps".to_string(), Value::Array(snaps));
    Value::Object(out)
}

fn generate_simple_catalog_rust(
    style_title: &str,
    style_slug: &str,
    commit: &str,
    version: &str,
    entries: &[SimpleCatalogEntry],
    include_loops: bool,
) -> String {
    let mut lines = vec![
        format!("//! {style_title} icon catalog generated from Kubai Icons."),
        "//!".to_string(),
        format!("//! Source: https://github.com/kubai087/kubai-icons at {commit} (version {version})."),
        "//! Only icons/, badges/, icons-duotone/, icons-line/ and packages/ are MIT licensed; see LICENSE-ICONS.".to_string(),
        "//! Regenerate from the repository root with `cargo xtask kubai generate <upstream checkout>`; do not edit by hand.".to_string(),
        String::new(),
        format!("/// One icon in the bundled Kubai {style_slug} catalog."),
        "///".to_string(),
        "/// Variants are ordered by [`Icon::name`]. The enum is fieldless and its discriminants".to_string(),
        "/// index the generated metadata and compressed data tables.".to_string(),
        "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]".to_string(),
        "pub enum Icon {".to_string(),
    ];
    for entry in entries {
        lines.push(format!("    {},", entry.variant));
    }
    lines.push("}".to_string());
    lines.push(String::new());
    lines.push(format!(
        "/// Every icon in the {style_slug} catalog, ordered by [`Icon::name`]."
    ));
    lines.push("pub static ALL_ICONS: &[Icon] = &[".to_string());
    for entry in entries {
        lines.push(format!("    Icon::{},", entry.variant));
    }
    lines.push("];".to_string());
    lines.push(String::new());
    lines.push("struct IconMeta {".to_string());
    lines.push("    name: &'static str,".to_string());
    lines.push("    label: &'static str,".to_string());
    lines.push("    category: &'static str,".to_string());
    lines.push("    tags: &'static [&'static str],".to_string());
    lines.push("    tone: Option<&'static str>,".to_string());
    if include_loops {
        lines.push("    loops: bool,".to_string());
    }
    lines.push("}".to_string());
    lines.push(String::new());
    lines.push("const META: &[IconMeta] = &[".to_string());
    for entry in entries {
        lines.push("    IconMeta {".to_string());
        lines.push(format!(
            "        name: {},",
            rust_string_literal(&entry.name)
        ));
        lines.push(format!(
            "        label: {},",
            rust_string_literal(&entry.label)
        ));
        lines.push(format!(
            "        category: {},",
            rust_string_literal(&entry.category)
        ));
        lines.push(format!("        tags: {},", rust_tags(&entry.tags)));
        let tone_s = match &entry.tone {
            Some(t) => format!("Some({})", rust_string_literal(t)),
            None => "None".to_string(),
        };
        lines.push(format!("        tone: {tone_s},"));
        if include_loops {
            lines.push(format!("        loops: {},", entry.loops));
        }
        lines.push("    },".to_string());
    }
    lines.push("];".to_string());
    lines.push(String::new());
    lines.push(format!(
        "pub(crate) const DATA: &[u8] = include_bytes!(\"../data/{style_slug}.zlib\");"
    ));
    lines.push(String::new());
    lines.extend(
        [
            "impl Icon {",
            "    /// The stable kebab-case id, matching the upstream module name.",
            "    pub fn name(self) -> &'static str {",
            "        self.meta().name",
            "    }",
            "",
            "    /// The upstream display label.",
            "    pub fn label(self) -> &'static str {",
            "        self.meta().label",
            "    }",
            "",
            "    /// The upstream category id, such as `files` or `devices`.",
            "    pub fn category(self) -> &'static str {",
            "        self.meta().category",
            "    }",
            "",
            "    /// Search tags from the upstream icon metadata.",
            "    pub fn tags(self) -> &'static [&'static str] {",
            "        self.meta().tags",
            "    }",
            "",
            "    /// The badge semantic colour, present only on badged icons.",
            "    pub fn tone(self) -> Option<&'static str> {",
            "        self.meta().tone",
            "    }",
            "",
        ]
        .into_iter()
        .map(String::from),
    );
    if include_loops {
        lines.extend(
            [
                "    /// Whether this icon uses a looping hover motion (for example `wifi` or `globe`).",
                "    pub fn loops(self) -> bool {",
                "        self.meta().loops",
                "    }",
                "",
            ]
            .into_iter()
            .map(String::from),
        );
    }
    lines.extend(
        [
            "    /// Looks up an icon by its kebab-case id.",
            "    pub fn from_name(name: &str) -> Option<Self> {",
            "        META.binary_search_by(|meta| meta.name.cmp(name)).ok().map(|index| ALL_ICONS[index])",
            "    }",
            "",
            "    pub(crate) fn index(self) -> usize {",
            "        self as usize",
            "    }",
            "",
            "    fn meta(self) -> &'static IconMeta {",
            "        &META[self as usize]",
            "    }",
            "}",
            "",
        ]
        .into_iter()
        .map(String::from),
    );
    lines.join("\n")
}

struct KubaiModuleResolver {
    root: PathBuf,
}

impl Resolver for KubaiModuleResolver {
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

struct KubaiModuleLoader;

impl Loader for KubaiModuleLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let source = fs::read(name).map_err(|_| rquickjs::Error::new_loading(name))?;
        Module::declare(ctx.clone(), name, source)
    }
}

fn eval_kubai_chunk_with_quickjs(
    upstream: &Path,
    badge_files_json: &str,
    base_files: &[String],
    worker_id: usize,
) -> Result<Value, String> {
    let rt = Runtime::new().map_err(|e| format!("quickjs Runtime init failed: {e}"))?;
    rt.set_loader(
        KubaiModuleResolver {
            root: upstream.to_path_buf(),
        },
        KubaiModuleLoader,
    );
    let ctx = Context::full(&rt).map_err(|e| format!("quickjs Context init failed: {e}"))?;

    let base_files_json = serde_json::to_string(base_files).unwrap();
    let include_badges = if worker_id == 0 { "true" } else { "false" };

    let harness = format!(
        r#"
import {{ withBadge, withSlash }} from "./packages/core/src/compose.js";
import {{ renderInner }} from "./packages/core/src/render.js";
import {{ EASE, PHASE, bezier }} from "./packages/core/src/motion.js";
import slash from "./badges/_slash.js";

const RETURN_EASE = bezier(0.42, 0.0, 0.58, 1.0);
const FRAME_COUNT = {FRAME_COUNT};
const RETURN_FRAME_COUNT = {RETURN_FRAME_COUNT};
const badgeFiles = {badge_files_json};
const baseFiles = {base_files_json};

function isPhaseDependent(def) {{
  for (const probe of [0.5, 0.85]) {{
    globalThis[PHASE] = {{ out: false, e: probe }};
    const fwd = renderInner(def, {{ k: 'k', paint: 'template', names: false, progress: probe }});
    globalThis[PHASE] = {{ out: true, e: probe }};
    const rev = renderInner(def, {{ k: 'k', paint: 'template', names: false, progress: probe }});
    delete globalThis[PHASE];
    if (fwd !== rev) return true;
  }}
  return false;
}}

const badges = new Map();
const badgeInfo = {{}};
for (const file of badgeFiles) {{
  const name = file.slice(0, -3);
  const mod = await import(`./badges/${{file}}`);
  const def = mod.default;
  if (!def || def.name !== name) throw new Error(`badges/${{file}}: invalid default export`);
  badges.set(name, {{ ...def, file: `badges/${{file}}` }});
  if ({include_badges}) {{
    badgeInfo[name] = {{ tone: typeof def.tone === 'string' ? def.tone : null, tags: def.tags || [] }};
  }}
}}

const entries = [];
const renderOptions = {{ k: 'k', paint: 'template', names: false }};

function renderEntry(def, isComposite) {{
  const rest = renderInner(def, renderOptions);
  const phased = isPhaseDependent(def);
  const frames = [];
  for (let i = 0; i < FRAME_COUNT; i += 1) {{
    const t = i / (FRAME_COUNT - 1);
    const progress = phased ? EASE(t) : t;
    if (phased) globalThis[PHASE] = {{ out: false, e: progress }};
    const rawFrame = renderInner(def, {{ ...renderOptions, progress }});
    delete globalThis[PHASE];
    frames.push(rawFrame);
  }}
  let returnFrames = null;
  if (phased) {{
    returnFrames = [];
    if (frames[frames.length - 1] !== rest) {{
      for (let i = 0; i < RETURN_FRAME_COUNT; i += 1) {{
        if (i === 0) {{ returnFrames.push(frames[frames.length - 1]); continue; }}
        if (i === RETURN_FRAME_COUNT - 1) {{ returnFrames.push(rest); continue; }}
        const t = i / (RETURN_FRAME_COUNT - 1);
        const e = RETURN_EASE(t);
        globalThis[PHASE] = {{ out: true, e }};
        const rawFrame = renderInner(def, {{ ...renderOptions, progress: 1 - e }});
        delete globalThis[PHASE];
        returnFrames.push(rawFrame);
      }}
    }}
  }}
  entries.push({{
    name: def.name,
    label: def.label ?? def.zh ?? '',
    category: def.category ?? '',
    tags: def.tags || [],
    tone: typeof def.tone === 'string' ? def.tone : null,
    isComposite,
    rest,
    frames,
    returnFrames,
  }});
}}

for (const file of baseFiles) {{
  const name = file.slice(0, -3);
  const mod = await import(`./icons/${{file}}`);
  const def = mod.default;
  if (!def || def.name !== name) throw new Error(`icons/${{file}}: invalid default export`);
  const base = {{ ...def, file: `icons/${{file}}` }};
  renderEntry(base, false);
  const baseLabel = base.label ?? base.zh ?? '';
  for (const variant of base.variants || []) {{
    const badge = badges.get(variant);
    if (!badge) throw new Error(`${{base.file}}: unknown badge ${{variant}}`);
    const composed = withBadge(base, badge, {{
      label: `${{baseLabel}}·${{badge.zh}}`,
      category: base.category,
      tags: [...(base.tags || []), ...(badge.tags || [])],
    }});
    renderEntry(composed, true);
  }}
  if (base.off) {{
    const composed = withSlash(base, slash, {{
      label: `${{baseLabel}}·${{slash.zh}}`,
      category: base.category,
      tags: [...(base.tags || []), ...(slash.tags || [])],
    }});
    renderEntry(composed, true);
  }}
}}

globalThis.__kubaiResult = JSON.stringify({{ entries, badgeInfo }});
"#
    );

    let harness_path = upstream
        .join(format!("__nsh_xtask_kubai_harness_{worker_id}.mjs"))
        .to_string_lossy()
        .into_owned();

    let json_str: String = ctx.with(|ctx| -> Result<String, String> {
        let promise = Module::evaluate(ctx.clone(), harness_path, harness)
            .catch(&ctx)
            .map_err(|e| format!("quickjs evaluate harness failed: {e}"))?;
        promise
            .finish::<()>()
            .catch(&ctx)
            .map_err(|e| format!("kubai upstream JS evaluation failed: {e}"))?;
        ctx.globals()
            .get::<_, String>("__kubaiResult")
            .catch(&ctx)
            .map_err(|e| format!("quickjs harness did not populate __kubaiResult string: {e}"))
    })?;

    serde_json::from_str(&json_str).map_err(|e| e.to_string())
}

/// Evaluates upstream Kubai ESM modules in-process using parallel `rquickjs` workers and
/// returns rendered SVG strings and metadata for every Layered icon + badge metadata.
fn eval_kubai_layered_with_quickjs(
    upstream: &Path,
    category_ids: &HashSet<String>,
) -> Result<
    (
        Vec<LayeredMeta>,
        HashMap<String, (Option<String>, Vec<String>)>,
    ),
    String,
> {
    let badge_files = sorted_files_with_ext(&upstream.join("badges"), ".js")?;
    let base_files = sorted_files_with_ext(&upstream.join("icons"), ".js")?;
    let badge_files_json = serde_json::to_string(&badge_files).unwrap();

    let workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8)
        .min(base_files.len().max(1));
    let chunk_size = base_files.len().div_ceil(workers).max(1);
    let chunks: Vec<&[String]> = base_files.chunks(chunk_size).collect();

    let chunk_results: Vec<Result<Value, String>> = thread::scope(|s| {
        let handles: Vec<_> = chunks
            .into_iter()
            .enumerate()
            .map(|(w, chunk)| {
                let badge_ref = badge_files_json.as_str();
                s.spawn(move || eval_kubai_chunk_with_quickjs(upstream, badge_ref, chunk, w))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .map_err(|_| "quickjs worker thread panicked".to_string())?
            })
            .collect()
    });

    let mut badge_info: HashMap<String, (Option<String>, Vec<String>)> = HashMap::new();
    let mut raw_entries: Vec<Value> = Vec::new();
    for res in chunk_results {
        let parsed = res?;
        if badge_info.is_empty()
            && let Some(obj) = parsed["badgeInfo"].as_object()
        {
            for (k, v) in obj {
                let tone = v.get("tone").and_then(Value::as_str).map(String::from);
                let tags = v
                    .get("tags")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                badge_info.insert(k.clone(), (tone, tags));
            }
        }
        let arr = parsed["entries"]
            .as_array()
            .ok_or("quickjs harness missing entries array")?;
        raw_entries.extend(arr.iter().cloned());
    }

    let icon_name_re = Regex::new(r"^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$").unwrap();
    let mut seen = HashSet::new();
    let mut entries = Vec::with_capacity(raw_entries.len());
    for item in &raw_entries {
        let name = item["name"].as_str().unwrap_or("").to_string();
        if !icon_name_re.is_match(&name) {
            return Err(format!("invalid icon name {name:?}"));
        }
        if !seen.insert(name.clone()) {
            return Err(format!("name collision: {name}"));
        }
        let category = item["category"].as_str().unwrap_or("").to_string();
        if !category_ids.contains(&category) {
            return Err(format!("{name}: unknown category {category:?}"));
        }
        let label = item["label"].as_str().unwrap_or("").to_string();
        if label.trim().is_empty() {
            return Err(format!("{name}: label/zh must be a non-empty string"));
        }
        let raw_tags: Vec<String> = item["tags"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let tags = unique_tags(&raw_tags, &name, false)?;
        let tone = item["tone"].as_str().map(String::from);
        let is_composite = item["isComposite"].as_bool().unwrap_or(false);
        let rest = item["rest"].as_str().unwrap_or("").to_string();
        let frames: Vec<String> = item["frames"]
            .as_array()
            .ok_or("missing frames")?
            .iter()
            .map(|v| v.as_str().unwrap_or("").to_string())
            .collect();
        let return_frames = item.get("returnFrames").and_then(Value::as_array).map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("").to_string())
                .collect()
        });
        entries.push(LayeredMeta {
            name,
            variant: String::new(),
            label,
            category,
            tags,
            tone,
            is_composite,
            rest,
            frames,
            return_frames,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let mut variants: HashMap<String, String> = HashMap::new();
    for entry in &mut entries {
        let v = pascal(&entry.name);
        if let Some(prev) = variants.insert(v.clone(), entry.name.clone()) {
            return Err(format!(
                "Rust variant collision: {} and {prev} both become Icon::{v}",
                entry.name
            ));
        }
        entry.variant = v;
    }

    Ok((entries, badge_info))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut prune_motion = false;
    let mut positional: Option<String> = None;
    for arg in args {
        match arg.as_str() {
            "--prune-motion" => prune_motion = true,
            other if other.starts_with('-') => {
                return Err(format!(
                    "unknown flag {other:?}; usage: cargo xtask kubai generate [--prune-motion] <path-to-kubai-icons>"
                ));
            }
            other => {
                if positional.is_some() {
                    return Err(
                        "usage: cargo xtask kubai generate [--prune-motion] <path-to-kubai-icons>"
                            .to_string(),
                    );
                }
                positional = Some(other.to_string());
            }
        }
    }
    let upstream_arg = positional
        .or_else(|| std::env::var("KUBAI_UPSTREAM").ok())
        .filter(|s| !s.is_empty())
        .ok_or("usage: cargo xtask kubai generate [--prune-motion] <path-to-kubai-icons>")?;
    let upstream = PathBuf::from(upstream_arg)
        .canonicalize()
        .map_err(|e| format!("cannot resolve upstream path: {e}"))?;

    for req in [
        "icons",
        "badges",
        "icons-duotone",
        "icons-line",
        "packages/core/src",
        "packages/core/src/compose.js",
        "packages/core/src/render.js",
        "packages/core/package.json",
    ] {
        if !upstream.join(req).exists() {
            return Err(format!("{}: not found", upstream.join(req).display()));
        }
    }

    let license_file = resolve_license_file(&upstream)?;
    let categories_val: Value = serde_json::from_str(
        &fs::read_to_string(upstream.join("icons/categories.json"))
            .map_err(|e| format!("read categories.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    let category_ids: HashSet<String> = categories_val
        .as_array()
        .ok_or("categories.json must be array")?
        .iter()
        .filter_map(|c| c.get("id").and_then(Value::as_str).map(String::from))
        .collect();

    let pkg_val: Value = serde_json::from_str(
        &fs::read_to_string(upstream.join("packages/core/package.json"))
            .map_err(|e| format!("read packages/core/package.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    let version = pkg_val
        .get("version")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("packages/core/package.json: missing version")?
        .to_string();
    let commit = source_commit(&upstream)?;

    let root = repo_root();
    let crate_root = root.join("crates/nsh-icons-kubai");
    let motion_crate_root = root.join("crates/nsh-icons-kubai-motion");
    let glyphs_path = if crate_root.join("data/glyphs.json").exists() {
        crate_root.join("data/glyphs.json")
    } else {
        crate_root.join("scripts/glyphs.json")
    };
    let glyphs = load_glyphs(&glyphs_path)?;

    let (entries, badge_info) = eval_kubai_layered_with_quickjs(&upstream, &category_ids)?;

    let mut layered_by_name: HashMap<String, (String, Vec<String>, Option<String>)> =
        HashMap::new();
    for entry in &entries {
        layered_by_name.insert(
            entry.name.clone(),
            (
                entry.category.clone(),
                entry.tags.clone(),
                entry.tone.clone(),
            ),
        );
    }

    let enc_workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8)
        .min(entries.len().max(1));
    let enc_chunk_size = entries.len().div_ceil(enc_workers).max(1);
    let encoded_chunks: Vec<Result<Vec<(Vec<u8>, Vec<u8>)>, String>> = thread::scope(|s| {
        let handles: Vec<_> = entries
            .chunks(enc_chunk_size)
            .map(|chunk| {
                let glyphs_ref = &glyphs;
                s.spawn(move || {
                    let mut out = Vec::with_capacity(chunk.len());
                    for entry in chunk {
                        assert_markup(&entry.rest, &format!("{} rest", entry.name))?;
                        let rest = outline_and_normalize(
                            &entry.rest,
                            glyphs_ref,
                            &format!("{} rest", entry.name),
                        )?;
                        assert_markup(&rest, &format!("{} rest", entry.name))?;

                        let mut frames = Vec::with_capacity(entry.frames.len());
                        for (i, raw_frame) in entry.frames.iter().enumerate() {
                            let ctx = format!("{} frame {i}", entry.name);
                            assert_markup(raw_frame, &ctx)?;
                            let f = outline_and_normalize(raw_frame, glyphs_ref, &ctx)?;
                            assert_markup(&f, &ctx)?;
                            frames.push(f);
                        }

                        let payload = match &entry.return_frames {
                            Some(ret_raw) => {
                                let mut ret = Vec::with_capacity(ret_raw.len());
                                for (i, raw_frame) in ret_raw.iter().enumerate() {
                                    let ctx = format!("{} return {i}", entry.name);
                                    assert_markup(raw_frame, &ctx)?;
                                    let f = outline_and_normalize(raw_frame, glyphs_ref, &ctx)?;
                                    assert_markup(&f, &ctx)?;
                                    ret.push(f);
                                }
                                MotionPayload::Phased { f: frames, r: ret }
                            }
                            None => MotionPayload::Linear(frames),
                        };

                        let encoded = encode_motion_payload(&payload)?;
                        let decoded = decode_motion_payload(&encoded)?;
                        if decoded != payload {
                            return Err(format!(
                                "{}: KM01 lossless round-trip mismatch",
                                entry.name
                            ));
                        }
                        out.push((rest.into_bytes(), encoded));
                    }
                    Ok(out)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .map_err(|_| "encode worker thread panicked".to_string())?
            })
            .collect()
    });
    let mut rest_records: Vec<Vec<u8>> = Vec::with_capacity(entries.len());
    let mut motion_records: Vec<Vec<u8>> = Vec::with_capacity(entries.len());
    for chunk_res in encoded_chunks {
        for (rest_bytes, motion_bytes) in chunk_res? {
            rest_records.push(rest_bytes);
            motion_records.push(motion_bytes);
        }
    }

    let rest_pack = pack_block_archive(&rest_records, DEFAULT_BLOCK_SIZE)?;
    let motion_bin_path = motion_crate_root.join("data/motion.bin");
    let motion_names_path = motion_crate_root.join("src/names.rs");
    let existing_motion = if !prune_motion && motion_bin_path.exists() && motion_names_path.exists()
    {
        let old_names = parse_motion_names(
            &fs::read_to_string(&motion_names_path)
                .map_err(|e| format!("read {}: {e}", motion_names_path.display()))?,
        )?;
        let old_records = unpack_block_archive(
            &fs::read(&motion_bin_path)
                .map_err(|e| format!("read {}: {e}", motion_bin_path.display()))?,
        )?;
        Some((old_names, old_records))
    } else {
        None
    };
    let fresh_motion = entries
        .iter()
        .map(|entry| entry.name.clone())
        .zip(motion_records);
    let (merged_motion_names, merged_motion_records, preserved_count) =
        merge_additive_motion_records(fresh_motion, existing_motion, prune_motion)?;
    if preserved_count > 0 {
        println!(
            "nsh-icons-kubai-motion: preserved {preserved_count} retired icon motion record(s) for SemVer backward compatibility (pass --prune-motion on breaking bumps)"
        );
    }

    let motion_pack = pack_block_archive(&merged_motion_records, DEFAULT_BLOCK_SIZE)?;
    write_file_creating_parents(&crate_root.join("data/rest.bin"), &rest_pack)?;
    write_file_creating_parents(&motion_bin_path, &motion_pack)?;

    let mut motion_names = vec![
        "// Generated by `cargo xtask kubai generate`. Do not edit by hand.".to_string(),
        String::new(),
        "/// Sorted kebab-case icon names corresponding 1-to-1 with records in [`crate::MOTION_PACK`]."
            .to_string(),
        "pub const MOTION_NAMES: &[&str] = &[".to_string(),
    ];
    for name in &merged_motion_names {
        motion_names.push(format!("    {name:?},"));
    }
    motion_names.push("];".to_string());
    motion_names.push(String::new());
    write_file_creating_parents(&motion_names_path, motion_names.join("\n").as_bytes())?;

    let icon_name_re = Regex::new(r"^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$").unwrap();

    // Duotone style
    let mut duo_entries: Vec<SimpleCatalogEntry> = Vec::new();
    let mut duo_variants: HashMap<String, String> = HashMap::new();
    for file in sorted_files_with_ext(&upstream.join("icons-duotone"), ".json")? {
        let name = file.strip_suffix(".json").unwrap().to_string();
        let raw: Value = serde_json::from_str(
            &fs::read_to_string(upstream.join("icons-duotone").join(&file))
                .map_err(|e| format!("read icons-duotone/{file}: {e}"))?,
        )
        .map_err(|e| e.to_string())?;
        if !icon_name_re.is_match(&name) || raw.get("name").and_then(Value::as_str) != Some(&name) {
            return Err(format!("icons-duotone/{file}: invalid icon name"));
        }
        let variant = pascal(&name);
        if let Some(prev) = duo_variants.insert(variant.clone(), name.clone()) {
            return Err(format!(
                "duotone Rust variant collision: {name} and {prev} both become duotone::Icon::{variant}"
            ));
        }
        let layered = layered_by_name.get(&name);
        let category = raw
            .get("category")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| layered.map(|(c, _, _)| c.clone()))
            .filter(|c| category_ids.contains(c))
            .ok_or_else(|| format!("icons-duotone/{file}: unknown or missing category"))?;
        let raw_tags: Vec<String> = raw
            .get("tags")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .or_else(|| layered.map(|(_, t, _)| t.clone()))
            .unwrap_or_default();
        let tags = unique_tags(&raw_tags, &format!("icons-duotone/{file}"), false)?;
        let mut tone = raw
            .get("tone")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| layered.and_then(|(_, _, t)| t.clone()));
        if tone.is_none()
            && raw
                .get("layers")
                .and_then(Value::as_array)
                .is_some_and(|ls| {
                    ls.iter()
                        .any(|l| l.get("part").and_then(Value::as_str) == Some("badge"))
                })
            && let Some(suffix) = name.rsplit('-').next()
        {
            tone = badge_info.get(suffix).and_then(|(t, _)| t.clone());
        }
        let label = raw
            .get("label")
            .or_else(|| raw.get("zh"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("icons-duotone/{file}: label/zh must be a non-empty string"))?
            .to_string();
        duo_entries.push(SimpleCatalogEntry {
            name,
            variant,
            label,
            category,
            tags,
            tone,
            loops: false,
            record: normalize_duo_record(&raw),
        });
    }
    duo_entries.sort_by(|a, b| a.name.cmp(&b.name));
    let mut duo_ndjson = String::new();
    for entry in &duo_entries {
        duo_ndjson.push_str(&serde_json::to_string(&entry.record).unwrap());
        duo_ndjson.push('\n');
    }
    let duo_zlib = zlib_deflate_best(duo_ndjson.as_bytes())?;
    write_file_creating_parents(&crate_root.join("data/duotone.zlib"), &duo_zlib)?;

    // Line style
    let mut raw_line_map: HashMap<String, Value> = HashMap::new();
    let mut line_names: Vec<String> = Vec::new();
    for file in sorted_files_with_ext(&upstream.join("icons-line"), ".json")? {
        let name = file.strip_suffix(".json").unwrap().to_string();
        let raw: Value = serde_json::from_str(
            &fs::read_to_string(upstream.join("icons-line").join(&file))
                .map_err(|e| format!("read icons-line/{file}: {e}"))?,
        )
        .map_err(|e| e.to_string())?;
        if !icon_name_re.is_match(&name) || raw.get("name").and_then(Value::as_str) != Some(&name) {
            return Err(format!("icons-line/{file}: invalid icon name"));
        }
        line_names.push(name.clone());
        raw_line_map.insert(name, raw);
    }
    line_names.sort();

    let mut line_recipes = if upstream.join("styles/line/icons.mjs").exists() {
        extract_line_recipes(&upstream, &line_names)?
    } else {
        HashMap::new()
    };

    let mut line_entries: Vec<SimpleCatalogEntry> = Vec::new();
    let mut line_variants: HashMap<String, String> = HashMap::new();
    for name in &line_names {
        let raw = &raw_line_map[name];
        let variant = pascal(name);
        if let Some(prev) = line_variants.insert(variant.clone(), name.clone()) {
            return Err(format!(
                "line Rust variant collision: {name} and {prev} both become line::Icon::{variant}"
            ));
        }
        let layered = layered_by_name.get(name);
        let base_line = raw
            .get("base")
            .and_then(Value::as_str)
            .and_then(|b| raw_line_map.get(b));
        let badge_def = raw
            .get("badge")
            .and_then(Value::as_str)
            .and_then(|b| badge_info.get(b));
        let category = raw
            .get("category")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| layered.map(|(c, _, _)| c.clone()))
            .or_else(|| {
                base_line
                    .and_then(|bl| bl.get("category"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .filter(|c| category_ids.contains(c))
            .ok_or_else(|| format!("icons-line/{name}.json: unknown or missing category"))?;
        let merged_tags: Vec<String> = if let Some(arr) = raw
            .get("tags")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        } else {
            let mut m = Vec::new();
            if let Some(bl) = base_line
                && let Some(arr) = bl.get("tags").and_then(Value::as_array)
            {
                m.extend(arr.iter().filter_map(Value::as_str).map(String::from));
            }
            if let Some((_, bt)) = badge_def {
                m.extend(bt.iter().cloned());
            }
            if let Some((_, lt, _)) = layered {
                m.extend(lt.iter().cloned());
            }
            m
        };
        let tags = unique_tags(&merged_tags, &format!("icons-line/{name}.json"), true)?;
        let record = normalize_line_record(raw, line_recipes.remove(name));
        let loops = record["fx"].as_array().is_some_and(|arr| {
            arr.iter().any(|spec| {
                spec.get("t")
                    .and_then(Value::as_str)
                    .is_some_and(|t| LOOP_LINE_EFFECTS.contains(&t))
            })
        });
        let label = raw
            .get("label")
            .or_else(|| raw.get("zh"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("icons-line/{name}.json: label/zh must be a non-empty string"))?
            .to_string();
        let tone = raw.get("tone").and_then(Value::as_str).map(String::from);
        line_entries.push(SimpleCatalogEntry {
            name: name.clone(),
            variant,
            label,
            category,
            tags,
            tone,
            loops,
            record,
        });
    }
    let mut line_ndjson = String::new();
    for entry in &line_entries {
        line_ndjson.push_str(&serde_json::to_string(&entry.record).unwrap());
        line_ndjson.push('\n');
    }
    let line_zlib = zlib_deflate_best(line_ndjson.as_bytes())?;
    write_file_creating_parents(&crate_root.join("data/line.zlib"), &line_zlib)?;

    // Layered src/catalog.rs
    let mut catalog = vec![
        "//! Icon catalog generated from Kubai Icons.".to_string(),
        "//!".to_string(),
        format!("//! Source: https://github.com/kubai087/kubai-icons at {commit} (version {version})."),
        "//! Only icons/, badges/, icons-duotone/, icons-line/ and packages/ are MIT licensed; see LICENSE-ICONS.".to_string(),
        "//! Regenerate from the repository root with `cargo xtask kubai generate <upstream checkout>`; do not edit by hand.".to_string(),
        String::new(),
        "/// One icon in the bundled Kubai layered catalog.".to_string(),
        "///".to_string(),
        "/// Variants are ordered by [`Icon::name`]. The enum is fieldless and its discriminants".to_string(),
        "/// index the generated metadata tables.".to_string(),
        "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]".to_string(),
        "pub enum Icon {".to_string(),
    ];
    for entry in &entries {
        catalog.push(format!("    {},", entry.variant));
    }
    catalog.push("}".to_string());
    catalog.push(String::new());
    catalog.push("/// Every icon in the catalog, ordered by [`Icon::name`].".to_string());
    catalog.push("pub static ALL_ICONS: &[Icon] = &[".to_string());
    for entry in &entries {
        catalog.push(format!("    Icon::{},", entry.variant));
    }
    catalog.push("];".to_string());
    catalog.push(String::new());
    catalog.extend(
        [
            "struct IconMeta {",
            "    name: &'static str,",
            "    label: &'static str,",
            "    category: &'static str,",
            "    tags: &'static [&'static str],",
            "    tone: Option<&'static str>,",
            "}",
            "",
            "const META: &[IconMeta] = &[",
        ]
        .into_iter()
        .map(String::from),
    );
    for entry in &entries {
        catalog.push("    IconMeta {".to_string());
        catalog.push(format!(
            "        name: {},",
            rust_string_literal(&entry.name)
        ));
        catalog.push(format!(
            "        label: {},",
            rust_string_literal(&entry.label)
        ));
        catalog.push(format!(
            "        category: {},",
            rust_string_literal(&entry.category)
        ));
        catalog.push(format!("        tags: {},", rust_tags(&entry.tags)));
        let tone_s = match &entry.tone {
            Some(t) => format!("Some({})", rust_string_literal(t)),
            None => "None".to_string(),
        };
        catalog.push(format!("        tone: {tone_s},"));
        catalog.push("    },".to_string());
    }
    catalog.extend(
        [
            "];",
            "",
            "const REST_PACK: &[u8] = include_bytes!(\"../data/rest.bin\");",
            "",
            "impl Icon {",
            "    /// The stable kebab-case id, matching the upstream module name.",
            "    pub fn name(self) -> &'static str {",
            "        self.meta().name",
            "    }",
            "",
            "    /// The upstream display label. Composed icons join the base and badge labels with `·`.",
            "    pub fn label(self) -> &'static str {",
            "        self.meta().label",
            "    }",
            "",
            "    /// The upstream category id, such as `files` or `devices`.",
            "    pub fn category(self) -> &'static str {",
            "        self.meta().category",
            "    }",
            "",
            "    /// Search tags, base tags first and composed icon tags deduplicated.",
            "    pub fn tags(self) -> &'static [&'static str] {",
            "        self.meta().tags",
            "    }",
            "",
            "    /// The badge semantic colour, present only on badged icons.",
            "    pub fn tone(self) -> Option<&'static str> {",
            "        self.meta().tone",
            "    }",
            "",
            "    /// Looks up an icon by its kebab-case id.",
            "    pub fn from_name(name: &str) -> Option<Self> {",
            "        META.binary_search_by(|meta| meta.name.cmp(name)).ok().map(|index| ALL_ICONS[index])",
            "    }",
            "",
            "    /// Extracts the UTF-8 `renderInner` template at rest from `REST_PACK`.",
            "    pub(crate) fn rest_data(self) -> Vec<u8> {",
            "        crate::motion_codec::extract_block_record(REST_PACK, self as usize)",
            "    }",
            "",
            "    /// Extracts the `KM01` delta-encoded motion payload from `nsh_icons_kubai_motion::MOTION_PACK`",
            "    /// by stable kebab-case icon name.",
            "    #[cfg(feature = \"animation\")]",
            "    pub(crate) fn motion_data(self) -> Option<Vec<u8>> {",
            "        let index = nsh_icons_kubai_motion::index_of(self.name())?;",
            "        Some(crate::motion_codec::extract_block_record(",
            "            nsh_icons_kubai_motion::MOTION_PACK,",
            "            index,",
            "        ))",
            "    }",
            "",
            "    fn meta(self) -> &'static IconMeta {",
            "        &META[self as usize]",
            "    }",
            "}",
            "",
        ]
        .into_iter()
        .map(String::from),
    );

    let bases = entries.iter().filter(|e| !e.is_composite).count();
    let composites = entries.len() - bases;
    let provenance = json!({
        "source": "https://github.com/kubai087/kubai-icons",
        "commit": commit,
        "version": version,
        "count": entries.len(),
        "duotoneCount": duo_entries.len(),
        "lineCount": line_entries.len(),
        "totalCount": entries.len() + duo_entries.len() + line_entries.len(),
        "frameCount": FRAME_COUNT,
        "filterNormalization": "SourceAlpha padded to the filter region by transparent compositing (resvg 0.46)",
        "bases": bases,
        "composites": composites,
        "textNormalization": {
            "output": "svg-path",
            "glyphs": "data/glyphs.json",
            "sourceMetadata": "cargo xtask kubai extract-glyphs",
            "fonts": [
                {
                    "coverage": "latin",
                    "family": "JetBrains Mono",
                    "weight": "Bold",
                    "license": "OFL-1.1",
                    "licensePath": "LICENSE-JETBRAINS-MONO",
                    "sha256": "d22c4f3821d725eb01210d278d95dfcfcaadc34699a06658d47c8a5cc5830ada",
                },
                {
                    "coverage": "cjk",
                    "family": "Noto Sans CJK SC",
                    "weight": "Bold",
                    "license": "OFL-1.1",
                    "licensePath": "LICENSE-NOTO",
                    "sha256": "b5f0d1a190a7f9b43c310a8850630af12553df32c4c050543f9059732d9b4c0a",
                },
            ],
        },
    });

    write_file_creating_parents(
        &crate_root.join("src/catalog.rs"),
        catalog.join("\n").as_bytes(),
    )?;
    write_file_creating_parents(
        &crate_root.join("src/duotone_catalog.rs"),
        generate_simple_catalog_rust(
            "Two-tone solid (Duotone)",
            "duotone",
            &commit,
            &version,
            &duo_entries,
            false,
        )
        .as_bytes(),
    )?;
    write_file_creating_parents(
        &crate_root.join("src/line_catalog.rs"),
        generate_simple_catalog_rust("Line", "line", &commit, &version, &line_entries, true)
            .as_bytes(),
    )?;
    let mut prov_str = serde_json::to_string_pretty(&provenance).unwrap();
    prov_str.push('\n');
    write_file_creating_parents(
        &crate_root.join("data/provenance.json"),
        prov_str.as_bytes(),
    )?;
    fs::copy(&license_file, crate_root.join("LICENSE-ICONS"))
        .map_err(|e| format!("copy LICENSE-ICONS: {e}"))?;
    fs::copy(&license_file, motion_crate_root.join("LICENSE-ICONS"))
        .map_err(|e| format!("copy motion LICENSE-ICONS: {e}"))?;
    let engine_license = upstream.join("licenses/LICENSE-ENGINE");
    if engine_license.exists() {
        fs::copy(&engine_license, crate_root.join("LICENSE-ENGINE"))
            .map_err(|e| format!("copy LICENSE-ENGINE: {e}"))?;
    }

    generate_nshm::generate_for_crate(&crate_root)?;

    println!(
        "nsh-icons-kubai: {} total icons (layered={} [{bases} bases + {composites} composed], duotone={}, line={})",
        entries.len() + duo_entries.len() + line_entries.len(),
        entries.len(),
        duo_entries.len(),
        line_entries.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_normalization_converts_numeric_strings_and_drops_invalid_values() {
        let raw = json!({
            "key": "square",
            "ms": "460",
            "layers": [],
            "moves": {
                "a": { "o": ["12", "12.5"], "x": ["0", "2.5"], "rest": { "r": "15" } }
            }
        });
        let norm = normalize_duo_record(&raw);
        assert_eq!(norm["ms"], json!(460));
        assert_eq!(norm["moves"]["a"]["o"], json!([12, 12.5]));
        assert_eq!(norm["moves"]["a"]["x"], json!([0, 2.5]));
        assert_eq!(norm["moves"]["a"]["rest"]["r"], json!(15));

        let bad = json!({ "ms": "not-a-number", "layers": [], "moves": {} });
        let norm_bad = normalize_duo_record(&bad);
        assert!(norm_bad.get("ms").is_none());
    }
}
