use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use nsh_icons_collections_tool::adapters::{families, gp, hard, qz, struq};
use nsh_icons_collections_tool::generator::static_pose;
use nsh_icons_collections_tool::sources::{PublisherAccess, collect_publisher, matches_glob};

struct MemFiles(HashMap<String, Vec<u8>>);

impl MemFiles {
    fn from_strs(pairs: &[(&str, &str)]) -> Self {
        Self(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
                .collect(),
        )
    }
}

impl PublisherAccess for MemFiles {
    fn list(&self, pattern: &str, _exclude: &[String]) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = self
            .0
            .keys()
            .filter(|k| matches_glob(k, pattern))
            .cloned()
            .collect();
        out.sort();
        Ok(out)
    }
    fn read(&mut self, relative: &str) -> Result<Vec<u8>, String> {
        self.0
            .get(relative)
            .cloned()
            .ok_or_else(|| format!("unrecorded publisher input {relative}"))
    }
}

#[test]
fn struq_neutral_draw_static_pose_and_fail_closed() {
    let wave = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" data-tier="icon" viewBox="0 0 24 24"><g stroke="currentColor" data-part="base"><path d="M2 12c3-8 6 8 9 0s6 8 9 0"/></g><g stroke="currentColor" data-part="accent"><g data-anim="glint"><circle cx="16" cy="8" r="1.8"/><line x1="18" x2="20" y1="10" y2="12"/></g></g></svg>"#;
    let hash = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" data-tier="glyph" viewBox="0 0 24 24"><g stroke="currentColor" data-part="base"><line x1="9" x2="7" y1="3" y2="21"/></g><g stroke="currentColor" data-part="accent"><path d="M5 9h14"/></g></svg>"#;
    let done = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" data-tier="status" viewBox="0 0 24 24"><g stroke="currentColor" data-part="base"><circle cx="12" cy="12" r="9"/><path d="M8 12l3 3 6-7"/></g></svg>"#;

    let catalog = json!({
        "categories": [{ "id": "status", "en": "Status", "nl": "Status" }],
        "icons": [
            { "name": "wave", "tier": "icon", "category": "status" },
            { "name": "hash", "tier": "glyph", "category": "status" },
            { "name": "done", "tier": "status", "category": "status" }
        ]
    })
    .to_string();
    let draw_mod = [
        "var EASE = [0.65, 0, 0.35, 1];",
        "var DURATION = 0.5;",
        "var STAGGER = 0.08;",
        "var CAP_FADE = 0.12;",
        r#"var SHAPES = "path, circle, rect, line, polyline, ellipse";"#,
        r#"var DRAW_ATTRIBUTES = ["pathLength", "stroke-dasharray", "stroke-dashoffset"];"#,
    ]
    .join("\n");

    let entry = json!({ "adapterOptions": { "accentOpacity": 0.5 } });
    let mut mem = MemFiles::from_strs(&[
        ("dist/catalog.json", &catalog),
        ("dist/draw/index.js", &draw_mod),
        ("dist/svg/neutral/wave.svg", wave),
        ("dist/svg/neutral/hash.svg", hash),
        ("dist/svg/neutral/done.svg", done),
    ]);
    let res = struq::collect(&entry, &mut mem).unwrap();
    let mut cats = res.categories["status"].clone();
    cats.sort();
    assert_eq!(cats, vec!["done", "hash", "wave", "wave-draw"]);
    assert_eq!(
        res.icons["wave"].svg,
        wave.replace(
            r#"<g stroke="currentColor" data-part="accent">"#,
            r#"<g opacity="0.5" stroke="currentColor" data-part="accent">"#
        )
    );
    assert_eq!(res.icons["hash"].svg, hash);
    assert_eq!(res.icons["done"].svg, done);

    let draw_svg = &res.icons["wave-draw"].svg;
    assert!(draw_svg.contains("@keyframes struq-draw-fade{from{opacity:0}to{opacity:1}}"));
    assert!(draw_svg.contains("struq-draw-fade 0.12s cubic-bezier(0.65,0,0.35,1) 0s both"));
    assert!(draw_svg.contains("0.08s both,struq-draw-stroke"));

    let posed = static_pose(draw_svg);
    assert!(!posed.contains("@keyframes"));
    assert!(!posed.contains("animation:"));
    assert!(!posed.contains("stroke-dasharray"));
    assert!(posed.contains(r#"opacity="0.5""#));
    assert!(posed.contains(r#"pathLength="1""#));

    // Fail closed on unknown tier
    let bad_cat = json!({
        "categories": [{ "id": "status" }],
        "icons": [{ "name": "wave", "tier": "motion" }]
    })
    .to_string();
    let mut bad_mem = MemFiles::from_strs(&[
        ("dist/catalog.json", &bad_cat),
        ("dist/draw/index.js", &draw_mod),
        ("dist/svg/neutral/wave.svg", wave),
    ]);
    assert!(
        struq::collect(&entry, &mut bad_mem)
            .unwrap_err()
            .contains("unsupported tier")
    );

    // Fail closed on extra uncataloged SVG
    let mut extra_mem = MemFiles::from_strs(&[
        ("dist/catalog.json", &catalog),
        ("dist/draw/index.js", &draw_mod),
        ("dist/svg/neutral/wave.svg", wave),
        ("dist/svg/neutral/hash.svg", hash),
        ("dist/svg/neutral/done.svg", done),
        ("dist/svg/neutral/extra.svg", done),
    ]);
    assert!(
        struq::collect(&entry, &mut extra_mem)
            .unwrap_err()
            .contains("catalog does not name neutral publisher input dist/svg/neutral/extra.svg")
    );
}

#[test]
fn qz_simple_icons_requires_explicit_cc0_default() {
    let meta = json!([
        { "slug": "licensed", "license": { "type": "MIT" } },
        { "slug": "defaulted" },
        { "slug": "custom", "license": { "type": "custom" } }
    ])
    .to_string();
    let files = [
        ("meta.json", meta.as_str()),
        ("icons/licensed.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0"/></svg>"#),
        ("icons/defaulted.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M1 1"/></svg>"#),
        ("icons/custom.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M2 2"/></svg>"#),
    ];
    let ok_entry = json!({ "adapterOptions": { "kind": "simple-icons-json", "metadata": "meta.json", "licenses": ["MIT", "CC0-1.0"] } });
    let mut mem = MemFiles::from_strs(&files);
    let res = qz::collect(&ok_entry, &mut mem).unwrap();
    let keys: Vec<_> = res.icons.keys().cloned().collect();
    assert_eq!(keys, vec!["defaulted", "licensed"]);

    let no_cc0 = json!({ "adapterOptions": { "kind": "simple-icons-json", "metadata": "meta.json", "licenses": ["MIT"] } });
    assert!(
        qz::collect(&no_cc0, &mut mem)
            .unwrap_err()
            .contains("CC0-1.0 is not approved")
    );
}

#[test]
fn hard_svg_font_preserves_distinct_glyphs_sharing_ligature() {
    let font = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><font horiz-adv-x="100">"#,
        r#"<font-face units-per-em="100" ascent="80" descent="-20"/>"#,
        r#"<glyph glyph-name="first" unicode="shape" d="M0 0L80 0L40 80Z"/>"#,
        r#"<glyph glyph-name="second" unicode="shape" d="M10 10H90V90H10Z"/>"#,
        r#"</font></defs></svg>"#,
    );
    let mut mem = MemFiles::from_strs(&[("font.svg", font)]);
    let entry = json!({ "adapterOptions": { "format": "svg-font", "fontFile": "font.svg" } });
    let res = hard::collect(&entry, &mut mem).unwrap();
    assert!(res.icons["shape"].svg.contains("M0 0L80 0L40 80Z"));
    assert!(res.icons["second"].svg.contains("M10 10H90V90H10Z"));
}

#[test]
fn gp_map_font_and_ps_font_css_escapes() {
    let map_font = r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><font horiz-adv-x="100"><font-face units-per-em="100" ascent="80" descent="-20"/><glyph unicode="&#xe800;" d="M0 0L80 0L40 80Z"/></font></defs></svg>"#;
    let mut mem = MemFiles::from_strs(&[
        ("dist/css/map-icons.css", r#".map-icon-bicycling:before { content: "\e800"; }"#),
        ("dist/fonts/map-icons.svg", map_font),
    ]);
    let res = gp::collect(&json!({ "adapterOptions": { "mode": "map-font" } }), &mut mem).unwrap();
    assert!(res.icons["bicycling"].svg.contains("translate(0 80) scale(1 -1)"));
    assert!(res.icons["bicycling"].svg.contains("M0 0L80 0L40 80Z"));

    let ps_font = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><font horiz-adv-x="100">"#,
        r#"<font-face units-per-em="100" ascent="80" descent="-20"/>"#,
        r#"<glyph unicode="&#34;" d="M0 0L80 0L40 80Z"/>"#,
        r#"<glyph unicode="&#92;" d="M10 10H90V90H10Z"/>"#,
        r#"</font></defs></svg>"#,
    );
    let ps_css = ".ps-icon-kik:before { content: \"\\\"\"; }\n.ps-icon-playstation:before { content: \"\\\\\"; }";
    let mut ps_mem = MemFiles::from_strs(&[
        ("ps-icon-pack.css", ps_css),
        ("fonts/prestashop-icon-font.svg", ps_font),
    ]);
    let ps_res =
        gp::collect(&json!({ "adapterOptions": { "mode": "ps-font" } }), &mut ps_mem).unwrap();
    assert!(ps_res.icons["kik"].svg.contains(r#"d="M0 0L80 0L40 80Z""#));
    assert!(ps_res.icons["playstation"].svg.contains(r#"d="M10 10H90V90H10Z""#));
}

#[test]
fn families_font_awesome_4_aliases_and_conflicts() {
    let font = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><font horiz-adv-x="100">"#,
        r#"<font-face units-per-em="100" ascent="80" descent="-20"/>"#,
        r#"<glyph unicode="&#xf00d;" d="M0 0L80 0L40 80Z"/>"#,
        r#"<glyph unicode="&#xf00e;" d="M0 0L90 0L45 90Z"/>"#,
        r#"<glyph unicode="&#xf240;" d="M10 10H90V90H10Z"/>"#,
        r#"</font></defs></svg>"#,
    );
    let yml = [
        "icons:",
        "  - name:       Times",
        "    id:         times",
        "    unicode:    f00d",
        "    aliases:",
        "      - remove",
        "      - close",
        "    categories:",
        "      - Web Application Icons",
        "  - name:       Battery Full",
        "    id:         battery-full",
        "    unicode:    f240",
        "    aliases:",
        "      - battery-4",
        "      - battery # TODO: Deprecated",
        "    categories:",
        "      - Web Application Icons",
    ]
    .join("\n");
    let entry = json!({ "adapterOptions": { "kind": "font-awesome-4" } });
    let mut mem = MemFiles::from_strs(&[
        ("src/icons.yml", &yml),
        ("fonts/fontawesome-webfont.svg", font),
    ]);
    let res = families::collect(&entry, &mut mem).unwrap();
    assert!(res.icons["times"].svg.contains(r#"d="M0 0L80 0L40 80Z""#));
    assert_eq!(res.aliases["remove"], json!({ "parent": "times" }));
    assert_eq!(res.aliases["battery"], json!({ "parent": "battery-full" }));
    assert!(res.categories["Web Application Icons"].contains(&"battery".to_string()));

    let collision = "icons:\n  - name: Times\n    id: times\n    unicode: f00d\n    aliases:\n      - close\n  - name: Close\n    id: close\n    unicode: f00e\n";
    let mut bad = MemFiles::from_strs(&[
        ("src/icons.yml", collision),
        ("fonts/fontawesome-webfont.svg", font),
    ]);
    assert!(
        families::collect(&entry, &mut bad)
            .unwrap_err()
            .contains(r#"alias "close" collides with a publisher icon"#)
    );
}

#[test]
fn qz_vesper_adapter_inputs_checked_without_forcing_unused_reads() {
    let font = r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><font horiz-adv-x="100"><font-face units-per-em="100" ascent="80" descent="-20"/><glyph unicode="&#xe800;" d="M0 0L80 0L40 80Z"/></font></defs></svg>"#;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success());
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    git(&["init", "--object-format=sha1"]);
    git(&["remote", "add", "origin", "https://example.test/publisher"]);
    for (p, c) in [
        ("fonts/font.svg", font),
        ("css/font.css", ".vs-alpha:before { content: \"\\e800\"; }\n"),
        ("src/gfs/icon.gfs", "opaque publisher data\n"),
        ("README.md", "# Fixture\n"),
        ("package.json", "{}\n"),
    ] {
        let full = Path::new(dir).join(p);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, c).unwrap();
    }
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=t@example.test",
        "-c",
        "commit.gpgSign=false",
        "commit",
        "-m",
        "init",
    ]);
    let rev = git(&["rev-parse", "HEAD"]);
    let entry: Value = json!({
        "source": { "type": "git", "repository": "https://example.test/publisher", "revision": rev },
        "assets": [
            { "glob": "fonts/font.svg" },
            { "glob": "css/font.css" },
            { "glob": "src/gfs/icon.gfs" }
        ],
        "licenseFiles": ["README.md", "package.json"],
        "adapter": "qz",
        "adapterOptions": { "kind": "vesper-font", "font": "fonts/font.svg", "css": "css/font.css" },
        "info": { "name": "Fixture" }
    });
    let snap = collect_publisher("fixture", &entry, dir).unwrap();
    assert!(snap["icons"].get("alpha").is_some());
    assert!(snap["inputs"].get("src/gfs/icon.gfs").is_none());
    fs::remove_file(dir.join("src/gfs/icon.gfs")).unwrap();
    assert!(
        collect_publisher("fixture", &entry, dir)
            .unwrap_err()
            .contains("publisher input is missing: src/gfs/icon.gfs")
    );
}

#[test]
fn fluent_mdl2_and_iconoven_support_quoted_static_object_keys_and_js_rounding() {
    let mdl2 = r##"import * as React from 'react';
import createSvgIcon from '../utils/createSvgIcon';
const SampleIcon = createSvgIcon({
  svg: ({ classes }) => React.createElement("svg", { viewBox: "0 0 32 32", className: classes.svg, focusable: "false" },
    React.createElement("defs", null,
      React.createElement("linearGradient", { id: "g" },
        React.createElement("stop", { "stop-color": "#053377" })
      )
    )
  ),
  displayName: 'SampleIcon',
});
export default SampleIcon;
"##;
    let mdl2_entry = json!({ "adapterOptions": { "kind": "fluent-mdl2" } });
    let mut mdl2_mem = MemFiles::from_strs(&[("lib/components/SampleIcon.js", mdl2)]);
    let mdl2_res = families::collect(&mdl2_entry, &mut mdl2_mem).unwrap();
    assert!(mdl2_res.icons["sample"].svg.contains(r##"stop-color="#053377""##));

    let iconoven_js = r#"
var hourglass = { "name": "hourglass-end", "category": "time", "els": [{ "tag": "path", "a": { "d": "M10 21.25c0-2 .75-3.25 2-4 1.25.75 2 2 2 4Z" } }] };
var mail = { "name": "mail-check", "category": "mail", "els": [{ "tag": "rect", "a": { "x": 2.75, "y": 7.25, "width": 14.5, "height": 12, "rx": 2 } }, { "tag": "path", "a": { "d": "M6 10.75l3.65 2.75c.8.6 1.9.6 2.7 0L16 10.75" } }] };
var wave = { "name": "wave", "category": "nature", "els": [{ "tag": "path", "a": { "d": "M2.75 8q2.3125-1.5 4.625 0" } }] };
"#;
    let iconoven_entry = json!({ "adapterOptions": { "format": "iconoven-js" } });
    let mut iconoven_mem = MemFiles::from_strs(&[("dist/chunk-test.js", iconoven_js)]);
    let iconoven_res = hard::collect(&iconoven_entry, &mut iconoven_mem).unwrap();
    // Scaled hypot keeps hourglass-end corner > LIM (2.8) just like upstream JS Math.hypot.
    assert!(
        iconoven_res.icons["hourglass-end-sharp"]
            .svg
            .contains(r#"d="M10 21.25c0-2 .75-3.25 2-4 1.25.75 2 2 2 4Z""#)
    );
    // Exact binary64 toFixed(3) round-half-away-from-zero matches upstream JS without double-rounding.
    assert!(
        iconoven_res.icons["mail-check-sharp"]
            .svg
            .contains("14.512")
    );
    assert!(
        iconoven_res.icons["wave-sharp"]
            .svg
            .contains("5.063")
    );
    // Integer-valued numeric attributes render without `.0` suffix.
    assert!(iconoven_res.icons["mail-check"].svg.contains(r#"rx="2""#));
}
