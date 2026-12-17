use std::collections::HashMap;

use regex::Regex;
use serde_json::json;

use nsh_icons_collections_tool::adapters::motion_tsx;
use nsh_icons_collections_tool::generator::static_pose;
use nsh_icons_collections_tool::sources::PublisherAccess;

struct SingleFile(String);

impl PublisherAccess for SingleFile {
    fn list(&self, _pattern: &str, _exclude: &[String]) -> Result<Vec<String>, String> {
        Ok(vec!["demo.tsx".to_string()])
    }
    fn read(&mut self, _relative: &str) -> Result<Vec<u8>, String> {
        Ok(self.0.as_bytes().to_vec())
    }
}

fn convert_single(tsx: &str) -> String {
    let mut acc = SingleFile(tsx.to_string());
    let entry = json!({ "assets": [{ "glob": "demo.tsx" }] });
    let res = motion_tsx::collect(&entry, &mut acc).unwrap();
    res.icons["demo"].svg.clone()
}

fn assert_re(haystack: &str, pattern: &str) {
    let re = Regex::new(pattern).unwrap();
    assert!(
        re.is_match(haystack),
        "expected pattern `{pattern}` to match:\n{haystack}"
    );
}

fn assert_not_re(haystack: &str, pattern: &str) {
    let re = Regex::new(pattern).unwrap();
    assert!(
        !re.is_match(haystack),
        "expected pattern `{pattern}` NOT to match:\n{haystack}"
    );
}

#[test]
fn preserves_positive_infinity_and_static_stroke_dasharray() {
    let svg = convert_single(
        r#"
        import { motion } from "motion/react";
        export function Demo() {
          return (
            <svg viewBox="0 0 24 24">
              <defs>
                <pattern id="p" width="6" height="6" patternUnits="userSpaceOnUse">
                  <motion.g
                    variants={{
                      normal: { x: 0 },
                      animate: { x: [0, 6], transition: { duration: 1, repeat: Number.POSITIVE_INFINITY } },
                    }}
                  />
                </pattern>
              </defs>
            </svg>
          );
        }
        "#,
    );
    assert_re(&svg, r#"repeatCount="indefinite""#);

    let dash = convert_single(
        r#"
        import { m } from "motion/react";
        export function Demo() {
          const variants = {
            normal: { strokeDasharray: "none", strokeDashoffset: 0 },
            animate: {
              strokeDasharray: "60 120",
              strokeDashoffset: [0, -180],
              transition: { duration: 1.4, repeat: Infinity },
            },
          };
          return (
            <svg viewBox="0 0 24 24">
              <m.path d="M2 12H22" variants={variants} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&dash, r#"attributeName="stroke-dasharray"[^>]*values="60 120;none""#);
    let still = static_pose(&dash);
    assert_re(&still, r#"stroke-dasharray="none""#);
    assert_not_re(&still, r#"stroke-dasharray="60 120""#);
}

#[test]
fn multi_step_key_times_constant_keyframes_and_unknown_comparisons() {
    let svg = convert_single(
        r#"
        import { motion } from "motion/react";
        const VARIANTS = {
          initial: { opacity: 1 },
          fadeOut: { opacity: 0, transition: { duration: 0.4 } },
          fadeIn: (i) => ({ opacity: 1, transition: { duration: 0.6, delay: i * 0.4 } }),
        };
        export function Demo() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.line x1="6" y1="10" x2="6" y2="14" variants={VARIANTS} custom={0} />
              <motion.line x1="10" y1="10" x2="10" y2="14" variants={VARIANTS} custom={1} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&svg, r#"values="1;0;1"[^>]*keyTimes="0;0\.4;1""#);
    assert_re(&svg, r#"values="1;0;0;1"[^>]*dur="1\.4s"[^>]*keyTimes="0;0\.286;0\.571;1""#);
    assert_not_re(&svg, r#"begin="0\.4s""#);

    let hidden = convert_single(
        r#"
        import { motion } from "motion/react";
        export function Demo() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.circle cx={12} cy={12} r={4} animate={{ opacity: [0, 0], x: [0, 3] }} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&hidden, r#"attributeName="opacity" values="0;0""#);

    let def = convert_single(
        r#"
        import { motion } from "motion/react";
        export function Demo() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.circle cx={12} cy={12} r={4} animate={{ opacity: [1, 1], x: [0, 3] }} />
            </svg>
          );
        }
        "#,
    );
    assert_not_re(&def, r#"attributeName="opacity""#);

    let unknown_cmp = convert_single(
        r#"
        import { motion } from "motion/react";
        export function Demo({ a, b }) {
          return (
            <svg viewBox="0 0 24 24">
              <motion.circle cx={12} cy={12} r={4} animate={{ x: a === b ? [0, 5] : [0, 0] }} />
            </svg>
          );
        }
        "#,
    );
    assert_not_re(&unknown_cmp, r#"values="0 0;5 0""#);
}

#[test]
fn resolves_svg_child_origins_malformed_paths_and_multi_stage_origins() {
    let svg = convert_single(
        r#"
        import { motion } from "motion/react";
        const WHEEL = { initial: { rotate: 0 }, animate: { rotate: -360 } };
        const ARM = {
          initial: { rotate: 0 },
          animate: { rotate: [0, -60, 0], transformOrigin: "top right" },
        };
        const HAND = {
          normal: { rotate: 0, originX: "0%", originY: "100%" },
          animate: { rotate: 90, originX: "0%", originY: "100%" },
        };
        export function Demo() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.path d="M8 5 L5 8" variants={ARM} />
              <motion.g variants={WHEEL}>
                <path d="M4.2,14.5c-.8,2.6.7,5.4,3.3,6.2,1.2.4,2.4.3,3.6-.2" />
                <path d="M13.8,17.5c.8-2.6-.7-5.4-3.3-6.2-1.2-.4-2.4-.3-3.6.2" />
              </motion.g>
              <motion.line x1="12" y1="12" x2="16" y2="12" variants={HAND} />
              <motion.rect x="3" y="3" width="7" height="9" style={{ transformBox: "fill-box", originX: "50%", originY: "50%" }} animate={{ scale: [1, 1.1, 1] }} />
              <motion.g style={{ transformBox: "view-box", originX: "12px", originY: "18px" }} animate={{ rotate: [0, 45, 0] }}>
                <circle cx="4" cy="4" r="1" />
              </motion.g>
            </svg>
          );
        }
        "#,
    );
    assert_re(&svg, r#"values="0 8 5;-60 8 5;0 8 5""#);
    assert_re(&svg, r#"values="0 9 16;-360 9 16""#);
    assert_re(&svg, r#"values="0 12 12;90 12 12""#);
    assert_re(&svg, r#"translate\(6\.5 7\.5\)"#);
    assert_re(&svg, r#"values="0 12 18;45 12 18;0 12 18""#);

    let malformed = convert_single(
        r#"
        import { motion } from "motion/react";
        export function BadPath() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.path d="M0 0 L?" animate={{ rotate: [0, 90] }} />
              <motion.path d="M0 0 ." animate={{ rotate: [0, 45] }} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&malformed, r#"animateTransform"#);

    let multi_m = convert_single(
        r#"
        import { motion } from "motion/react";
        export function MultiM() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.path d="M 1 1 M 10 10 Z l 2 0" animate={{ rotate: [0, 90] }} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&multi_m, r#"values="0 6\.5 5\.5;90 6\.5 5\.5""#);

    let multi_stage = convert_single(
        r#"
        import { motion } from "motion/react";
        const STAGES = {
          initial: { rotate: 0, transformOrigin: "left" },
          first: { rotate: 45, transformOrigin: "left", transition: { duration: 0.3 } },
          second: { rotate: 90, transformOrigin: "right", transition: { duration: 0.3 } },
        };
        export function MultiStage() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.path d="M 4 12 L 12 12" variants={STAGES} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&multi_stage, r#"values="0 4 12;45 4 12;90 12 12""#);
}

#[test]
fn splines_path_offset_translate_outside_scale_and_return_choreography() {
    let eased = convert_single(
        r#"
        import { motion } from "motion/react";
        const V = {
          normal: { x: 0, y: 0, rotate: 0, opacity: 1 },
          animate: {
            x: [0, -6, 6, 0],
            y: [0, -6, 6, 0],
            rotate: [0, -16, 16, 0],
            opacity: [1, 0, 1, 1],
            transition: { duration: 1.4, times: [0, 0.3, 0.7, 1], ease: "easeInOut" },
          },
        };
        export function Bishop() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.g style={{ transformBox: "view-box", transformOrigin: "12px 12px" }} variants={V}>
                <path d="M5 20h14" />
              </motion.g>
            </svg>
          );
        }
        "#,
    );
    assert_re(
        &eased,
        r#"calcMode="spline" keySplines="0\.42 0 0\.58 1;0\.42 0 0\.58 1;0\.42 0 0\.58 1""#,
    );

    let draw_rev = convert_single(
        r#"
        import { motion } from "motion/react";
        const V = {
          normal: { pathLength: 1, pathOffset: 0, opacity: 1 },
          animate: { pathLength: [0, 1], pathOffset: [1, 0], opacity: [0, 1], transition: { duration: 0.5, delay: 0.2, ease: "easeInOut" } },
        };
        export function Wind() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.path d="M2 12H22" variants={V} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&draw_rev, r#"stroke-dasharray="0 1" stroke-dashoffset="-1" opacity="0""#);
    assert_re(&draw_rev, r#"attributeName="stroke-dasharray" values="0 1;1 1""#);
    assert_re(&draw_rev, r#"attributeName="stroke-dashoffset" values="-1;0""#);

    let airplane = convert_single(
        r#"
        import { motion } from "motion/react";
        export function Airplane() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.path
                d="M4 12L20 4L12 20Z"
                transition={{ duration: 0.5 }}
                variants={{ normal: { x: 0, y: 0, scale: 1 }, animate: { x: 3, y: -3, scale: 0.8 } }}
              />
              <motion.line
                initial={{ opacity: 0, pathLength: 1, pathSpacing: 1 }}
                transition={{ duration: 0.15, delay: 0.1 }}
                variants={{
                  normal: { pathOffset: [0, 1], translateX: -3, translateY: 3, opacity: 0, transition: { duration: 0.3, times: [0, 0.6, 1] } },
                  animate: { pathOffset: [1, 2], translateX: [0, 0], translateY: [0, 0], opacity: 1 },
                }}
                x1={5} x2={1} y1={15} y2={19}
              />
            </svg>
          );
        }
        "#,
    );
    let tx_pos = airplane.find(r#"type="translate""#).unwrap();
    let sc_pos = airplane.find(r#"type="scale""#).unwrap();
    assert!(tx_pos < sc_pos);
    assert_re(&airplane, r#"stroke-dasharray="1 1" stroke-dashoffset="-1" opacity="0""#);
    assert_re(&airplane, r#"attributeName="stroke-dashoffset" values="-1;-2;-2;-3""#);
    assert_re(&airplane, r#"attributeName="opacity" values="0;1;1;1;0""#);
    let still = static_pose(&airplane);
    assert_re(&still, r#"<line[^>]*opacity="0""#);
    assert_not_re(&still, r#"<line[^>]*opacity="1""#);
}

#[test]
fn controller_choreography_stagger_reverse_rotate3d_presence_and_regressions() {
    let chart = convert_single(
        r#"
        import { motion, useAnimation } from "motion/react";
        export function Chart({ ref }) {
          const controls = useAnimation();
          useImperativeHandle(ref, () => ({
            startAnimation: async () => {
              await controls.start((i) => ({ pathLength: 0, opacity: 0, transition: { delay: i * 0.1, duration: 0.3 } }));
              await controls.start((i) => ({ pathLength: 1, opacity: 1, transition: { delay: i * 0.1, duration: 0.3 } }));
            },
            stopAnimation: () => controls.start("visible"),
          }));
          return (
            <svg viewBox="0 0 24 24">
              <motion.path animate={controls} custom={0} d="M7 6h3" variants={{ visible: { pathLength: 1, opacity: 1 } }} />
              <motion.path animate={controls} custom={1} d="M7 11h8" variants={{ visible: { pathLength: 1, opacity: 1 } }} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&chart, r#"d="M7 6h3"[^>]*><animate attributeName="stroke-dashoffset" values="0;1;1;0""#);
    assert_re(&chart, r#"d="M7 11h8"[^>]*><animate attributeName="stroke-dashoffset" values="0;0;1;1;0""#);

    let ban = convert_single(
        r#"
        import { motion, useAnimation } from "motion/react";
        const CIRCLE = { normal: { pathLength: 1, opacity: 1 }, animate: { pathLength: [0, 1], opacity: [0, 1], transition: { duration: 0.4 } } };
        const SLASH = { normal: { pathLength: 1, opacity: 1 }, slash: { pathLength: [0, 1], opacity: [0, 1], transition: { duration: 0.4 } } };
        export function Ban({ ref }) {
          const circleControls = useAnimation();
          const slashControls = useAnimation();
          useImperativeHandle(ref, () => ({
            startAnimation: () => {
              circleControls.start("animate");
              slashControls.start("slash", { delay: 0.5 });
            },
            stopAnimation: () => {
              circleControls.start("normal");
              slashControls.start("normal");
            },
          }));
          return (
            <svg viewBox="0 0 24 24">
              <motion.circle animate={circleControls} cx="12" cy="12" r="10" variants={CIRCLE} />
              <motion.path animate={slashControls} d="m4.9 4.9 14.2 14.2" variants={SLASH} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&ban, r#"<circle[^>]*><animate attributeName="stroke-dashoffset" values="1;0" dur="0\.4s" fill="freeze"/>"#);
    assert_re(&ban, r#"d="m4\.9 4\.9 14\.2 14\.2"[^>]*opacity="0"><animate attributeName="stroke-dashoffset" values="1;0" dur="0\.4s" begin="0\.5s" fill="freeze"/>"#);

    let gh = convert_single(
        r#"
        import { motion, useAnimation } from "motion/react";
        const TAIL = {
          normal: { pathLength: 1, rotate: 0 },
          draw: { pathLength: [0, 1], rotate: 0, transition: { duration: 0.5 } },
          wag: { pathLength: 1, rotate: [0, -15, 15], transition: { duration: 2.5, repeat: Number.POSITIVE_INFINITY } },
        };
        export function Gh({ ref }) {
          const tailControls = useAnimation();
          useImperativeHandle(ref, () => ({
            startAnimation: async () => {
              await tailControls.start("draw");
              tailControls.start("wag");
            },
            stopAnimation: () => tailControls.start("normal"),
          }));
          return <svg viewBox="0 0 24 24"><motion.path animate={tailControls} d="M9 18c-4 2-5-2-7-2" variants={TAIL} /></svg>;
        }
        "#,
    );
    assert_re(&gh, r#"attributeName="stroke-dashoffset" values="1;0" dur="0\.5s" fill="freeze""#);
    assert_re(&gh, r#"type="rotate"[^>]*dur="2\.5s" begin="0\.5s" repeatCount="indefinite""#);

    let receipt = convert_single(
        r#"
        import { motion, useAnimation } from "motion/react";
        const G = {
          visible: { transition: { staggerChildren: 0.1, delayChildren: 0 } },
          hidden: { transition: { staggerChildren: 0.06, staggerDirection: -1 } },
        };
        const L = {
          visible: { pathLength: 1, transition: { duration: 0.35 } },
          hidden: { pathLength: 0, transition: { duration: 0.2 } },
        };
        export function Receipt({ ref }) {
          const controls = useAnimation();
          useImperativeHandle(ref, () => ({
            startAnimation: async () => { await controls.start("hidden"); await controls.start("visible"); },
            stopAnimation: () => controls.start("visible"),
          }));
          return (
            <svg viewBox="0 0 24 24">
              <motion.g animate={controls} initial="visible" variants={G}>
                <motion.path d="M8 8H14" variants={L} />
                <motion.path d="M8 16H13" variants={L} />
              </motion.g>
            </svg>
          );
        }
        "#,
    );
    assert_re(&receipt, r#"d="M8 8H14"[^>]*><animate attributeName="stroke-dashoffset" values="0;0;1;0""#);
    assert_re(&receipt, r#"d="M8 16H13"[^>]*><animate attributeName="stroke-dashoffset" values="0;1;1;0""#);

    let drum = convert_single(
        r#"
        import { cubicBezier, easeInOut, motion } from "motion/react";
        const EASE = cubicBezier(0.25, 0.1, 0.25, 1);
        const V = {
          normal: { rotate: 0 },
          animate: (i) => ({
            rotate: [-10, 10, 0],
            transition: { delay: Math.floor(i / 2) * 0.2, duration: 0.5, repeat: Infinity, repeatType: "reverse", ease: EASE },
          }),
        };
        export function Drum() {
          return <svg viewBox="0 0 24 24"><motion.path custom={2} d="m2 2 8 8" variants={V} /></svg>;
        }
        "#,
    );
    assert_re(&drum, r#"values="-10 6 6;10 6 6;0 6 6;10 6 6;-10 6 6" dur="1s" begin="0\.2s""#);
    assert_re(&drum, r#"keySplines="0\.25 0\.1 0\.25 1"#);

    let barrier = convert_single(
        r#"
        import { motion, useAnimation } from "motion/react";
        const VA = { normal: { opacity: 0 }, show: { opacity: 1, transition: { delay: 0.5, opacity: { duration: 1 } } } };
        const VB = { normal: { x: 0 }, move: { x: 4, transition: { duration: 0.2 } } };
        export function Barrier({ ref }) {
          const a = useAnimation();
          const b = useAnimation();
          useImperativeHandle(ref, () => ({
            startAnimation: async () => {
              await a.start("show", { delay: 0.1 });
              b.start("move");
            },
            stopAnimation: () => { a.start("normal"); b.start("normal"); },
          }));
          return (
            <svg viewBox="0 0 24 24">
              <motion.path animate={a} d="M2 2h4" variants={VA} />
              <motion.path animate={b} d="M8 2h4" variants={VB} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&barrier, r#"d="M8 2h4"><animateTransform[^>]*type="translate"[^>]*begin="1\.1s""#);

    let rev = convert_single(
        r#"
        import { motion } from "motion/react";
        export function Rev() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.g variants={{ normal: { x: 0 }, animate: { x: [0, 3, -2, 0], transition: { duration: 6, repeat: Infinity, repeatType: "reverse" } } }}><path d="M2 2h4" /></motion.g>
              <motion.path d="M2 12h4" variants={{ normal: { opacity: 0 }, animate: { opacity: [0, 1], transition: { duration: 1, repeat: 2, repeatType: "reverse", ease: "easeIn" } } }} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&rev, r#"values="0 0;3 0;-2 0;0 0;-2 0;3 0;0 0" dur="12s"[^>]*repeatCount="indefinite""#);
    assert_re(&rev, r#"values="0;1;0;1" dur="3s" keyTimes="0;0\.333;0\.667;1" calcMode="spline" keySplines="0\.42 0 1 1;0 0 0\.58 1;0\.42 0 1 1" fill="freeze""#);

    let rot_y = convert_single(
        r#"
        import { motion } from "motion/react";
        export function RotY() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.path d="M4 4h8v8z" variants={{ normal: { rotateY: 0 }, animate: { rotateY: 180, transition: { duration: 0.6 } } }} />
              <motion.path d="M14 4h6v6z" variants={{ normal: { rotateY: 0 }, animate: { rotateY: 360, transition: { duration: 0.8 } } }} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&rot_y, r#"type="scale" values="1 1;0 1;-1 1" dur="0\.6s" keyTimes="0;0\.5;1""#);
    assert_re(&rot_y, r#"type="scale" values="1 1;0 1;-1 1;0 1;1 1" dur="0\.8s" keyTimes="0;0\.25;0\.5;0\.75;1""#);

    let pres = convert_single(
        r#"
        import { AnimatePresence, motion } from "motion/react";
        import { useState } from "react";
        export function Pres({ ref }) {
          const [isHovered, setIsHovered] = useState(false);
          useImperativeHandle(ref, () => ({ startAnimation: () => setIsHovered(true), stopAnimation: () => setIsHovered(false) }));
          return (
            <svg viewBox="0 0 24 24">
              {isHovered ? <path d="M1 1h2" /> : <path d="M2 2h2" />}
              <AnimatePresence>
                {isHovered ? (
                  <motion.g animate={{ opacity: 1 }}><path d="M10 10h4" /></motion.g>
                ) : (
                  <motion.line animate={{ pathLength: [0, 1], opacity: [0, 1] }} exit={{ pathLength: 1, opacity: 1 }} x1="4" x2="8" y1="4" y2="8" />
                )}
              </AnimatePresence>
            </svg>
          );
        }
        "#,
    );
    assert_re(&pres, r#"<path d="M2 2h2"/>"#);
    assert_not_re(&pres, r#"d="M1 1h2""#);
    assert_re(&pres, r#"<g opacity="0"><animate attributeName="opacity"[^>]*\/><path d="M10 10h4"/></g>"#);
    assert_re(&pres, r#"<line x1="4" x2="8" y1="4" y2="8"[^>]*><animate attributeName="opacity" values="1;1;0;0;1""#);

    let rep_scale = convert_single(
        r#"
        import { motion } from "motion/react";
        export function RepScale() {
          return (
            <svg viewBox="0 0 24 24">
              <motion.circle cx="12" cy="12" r="3" initial={{ scale: 0 }} animate={{ scale: [0, 1], transition: { delay: 0.5, duration: 0.6, repeat: Infinity } }} />
            </svg>
          );
        }
        "#,
    );
    assert_re(&rep_scale, r#"<g transform="scale\(0 0\)"><animateTransform attributeName="transform" type="scale" values="0 0;1 1" dur="0\.6s" begin="0\.5s" repeatCount="indefinite"/>"#);

    let txt = convert_single(
        r#"
        import { motion } from "motion/react";
        export function Txt() {
          return <svg viewBox="0 0 24 24"><text x="2" y="12">Hello <tspan>world</tspan></text></svg>;
        }
        "#,
    );
    assert_re(&txt, r#"<text x="2" y="12">Hello <tspan>world</tspan></text>"#);

    let sp = convert_single(
        r#"
        import { motion, useAnimation } from "motion/react";
        const V = { initial: { y: 0, fill: "none" }, hover: { y: [0, -1, 0, 0], fill: "currentColor", transition: { duration: 1 } } };
        export function Sp({ ref }) {
          const c = useAnimation();
          useImperativeHandle(ref, () => ({ startAnimation: () => c.start("hover"), stopAnimation: () => c.start("initial") }));
          return <svg fill="none" stroke="currentColor" viewBox="0 0 24 24"><motion.path animate={c} d="M12 2l2 8 8 2-8 2-2 8-2-8-8-2 8-2z" variants={V} /></svg>;
        }
        "#,
    );
    assert_re(&sp, r#"<animate attributeName="fill" calcMode="discrete" values="none;currentColor;currentColor" dur="1s" keyTimes="0;0\.15;1" fill="freeze"/>"#);
    assert_re(&static_pose(&sp), r#"<path d="M12 2l2 8 8 2-8 2-2 8-2-8-8-2 8-2z" fill="none""#);
}

#[test]
fn parity_against_cached_lucide_animated_and_animateicons_snapshots() {
    use base64::Engine;
    use nsh_icons_collections_tool::deterministic_gzip::gunzip;
    use std::fs;

    let root = nsh_icons_collections_tool::default_repo_root();
    let snap_dir = root.join("tools/collections/.cache/snapshots");
    for prefix in ["lucide-animated", "animateicons"] {
        let gz_path = snap_dir.join(format!("{prefix}.json.gz"));
        if !gz_path.exists() {
            continue;
        }
        let raw = gunzip(&fs::read(&gz_path).unwrap()).unwrap();
        let snap: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        if snap["recipe"].get("adapter").and_then(|v| v.as_str()) != Some("motion-tsx") {
            continue;
        }
        let inputs = snap["inputs"].as_object().unwrap();
        let expected_icons = snap["icons"].as_object().unwrap();

        struct SnapAccess {
            files: HashMap<String, Vec<u8>>,
        }
        impl PublisherAccess for SnapAccess {
            fn list(&self, pattern: &str, exclude: &[String]) -> Result<Vec<String>, String> {
                let mut out: Vec<String> = self
                    .files
                    .keys()
                    .filter(|f| {
                        nsh_icons_collections_tool::sources::matches_glob_with_excludes(
                            f, pattern, exclude,
                        )
                    })
                    .cloned()
                    .collect();
                out.sort();
                Ok(out)
            }
            fn read(&mut self, relative: &str) -> Result<Vec<u8>, String> {
                self.files
                    .get(relative)
                    .cloned()
                    .ok_or_else(|| format!("missing {relative}"))
            }
        }

        let mut files = HashMap::new();
        for (k, v) in inputs {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(v.as_str().unwrap())
                .unwrap();
            files.insert(k.clone(), bytes);
        }
        let mut acc = SnapAccess { files };
        let extracted = motion_tsx::collect(&snap["recipe"], &mut acc).unwrap();

        let mut diffs = Vec::new();
        for (name, exp_val) in expected_icons {
            let exp_svg = exp_val["svg"].as_str().unwrap();
            match extracted.icons.get(name) {
                None => diffs.push(format!("{prefix}/{name}: MISSING in Rust output")),
                Some(got) if got.svg != exp_svg => {
                    let pos = exp_svg
                        .bytes()
                        .zip(got.svg.bytes())
                        .position(|(a, b)| a != b)
                        .unwrap_or(exp_svg.len().min(got.svg.len()));
                    let lo = pos.saturating_sub(40);
                    diffs.push(format!(
                        "{prefix}/{name} @{pos}:\n  EXP: {}\n  GOT: {}",
                        &exp_svg[lo..exp_svg.len().min(pos + 140)],
                        &got.svg[lo..got.svg.len().min(pos + 140)]
                    ));
                }
                _ => {}
            }
        }
        for name in extracted.icons.keys() {
            if !expected_icons.contains_key(name) {
                diffs.push(format!("{prefix}/{name}: EXTRA in Rust output"));
            }
        }
        assert!(
            diffs.is_empty(),
            "{prefix}: {} diffs out of {} icons (showing first 10):\n{}",
            diffs.len(),
            expected_icons.len(),
            diffs.iter().take(10).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}
