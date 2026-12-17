//! Extract the glyphs used by Kubai SVG text as portable vector paths using `ttf-parser`.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};
use ttf_parser::{Face, OutlineBuilder};

use crate::util::{repo_root, sha256_hex};

const SOURCES: &[(&str, &str)] = &[
    (
        "0123456789?APabc",
        "d22c4f3821d725eb01210d278d95dfcfcaadc34699a06658d47c8a5cc5830ada",
    ),
    (
        "文字",
        "b5f0d1a190a7f9b43c310a8850630af12553df32c4c050543f9059732d9b4c0a",
    ),
];

struct SvgPathBuilder {
    commands: String,
    start: Option<(f32, f32)>,
    cur: Option<(f32, f32)>,
    pending_line: Option<(f32, f32)>,
}

fn fmt_coord(v: f32) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v}")
    }
}

fn same_point(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
}

impl SvgPathBuilder {
    fn new() -> Self {
        Self {
            commands: String::new(),
            start: None,
            cur: None,
            pending_line: None,
        }
    }

    fn flush_line(&mut self) {
        let Some((x, y)) = self.pending_line.take() else {
            return;
        };
        if let Some((cx, cy)) = self.cur {
            if (y - cy).abs() < 1e-5 {
                let _ = write!(self.commands, "H{}", fmt_coord(x));
            } else if (x - cx).abs() < 1e-5 {
                let _ = write!(self.commands, "V{}", fmt_coord(y));
            } else {
                let _ = write!(self.commands, "L{} {}", fmt_coord(x), fmt_coord(y));
            }
        } else {
            let _ = write!(self.commands, "L{} {}", fmt_coord(x), fmt_coord(y));
        }
        self.cur = Some((x, y));
    }
}

impl OutlineBuilder for SvgPathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush_line();
        let _ = write!(self.commands, "M{} {}", fmt_coord(x), fmt_coord(y));
        self.start = Some((x, y));
        self.cur = Some((x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.flush_line();
        self.pending_line = Some((x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.flush_line();
        let _ = write!(
            self.commands,
            "Q{} {} {} {}",
            fmt_coord(x1),
            fmt_coord(y1),
            fmt_coord(x),
            fmt_coord(y)
        );
        self.cur = Some((x, y));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.flush_line();
        let _ = write!(
            self.commands,
            "C{} {} {} {} {} {}",
            fmt_coord(x1),
            fmt_coord(y1),
            fmt_coord(x2),
            fmt_coord(y2),
            fmt_coord(x),
            fmt_coord(y)
        );
        self.cur = Some((x, y));
    }

    fn close(&mut self) {
        if let (Some(pending), Some(start)) = (self.pending_line, self.start)
            && same_point(pending, start)
        {
            self.pending_line = None;
        } else {
            self.flush_line();
        }
        self.commands.push('Z');
        self.cur = self.start;
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err(
            "usage: cargo xtask kubai extract-glyphs JetBrainsMono-Bold.ttf NotoSansCJKsc-Bold.otf"
                .to_string(),
        );
    }
    let mut glyphs = Map::new();
    for (filename, (characters, expected_digest)) in args.iter().zip(SOURCES.iter()) {
        let bytes = fs::read(filename).map_err(|e| format!("read {filename}: {e}"))?;
        if sha256_hex(&bytes) != *expected_digest {
            return Err(format!("font bytes differ from pinned source: {filename}"));
        }
        let face =
            Face::parse(&bytes, 0).map_err(|e| format!("parse font {filename}: {e}"))?;
        let units_per_em = face.units_per_em();
        for ch in characters.chars() {
            let gid = face
                .glyph_index(ch)
                .ok_or_else(|| format!("missing glyph for {ch:?} in {filename}"))?;
            let advance = face.glyph_hor_advance(gid).unwrap_or(0);
            let mut builder = SvgPathBuilder::new();
            face.outline_glyph(gid, &mut builder);
            builder.flush_line();
            glyphs.insert(
                ch.to_string(),
                json!({
                    "path": builder.commands,
                    "advance": advance,
                    "unitsPerEm": units_per_em,
                }),
            );
        }
    }
    let out = repo_root().join("crates/nsh-icons-kubai/data/glyphs.json");
    let mut json_str = serde_json::to_string_pretty(&Value::Object(glyphs))
        .map_err(|e| e.to_string())?;
    json_str.push('\n');
    if let Some(parent) = Path::new(&out).parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&out, json_str).map_err(|e| format!("write {}: {e}", out.display()))?;
    println!("Extracted {} glyph outlines into {}", SOURCES.iter().map(|(c, _)| c.chars().count()).sum::<usize>(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_emits_hv_and_omits_redundant_closing_line() {
        let mut b = SvgPathBuilder::new();
        b.move_to(84.0, 0.0);
        b.line_to(552.0, 0.0);
        b.line_to(552.0, 113.0);
        b.line_to(84.0, 113.0);
        b.line_to(84.0, 0.0);
        b.close();
        assert_eq!(b.commands, "M84 0H552V113H84Z");
    }
}
