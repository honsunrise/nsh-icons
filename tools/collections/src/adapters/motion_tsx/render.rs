use std::collections::HashMap;

use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement,
    JSXElementName, LogicalOperator,
};

use crate::adapters::common::escape_xml_attr;
use crate::adapters::motion_tsx::choreography::{
    Choreography, ExpandedNode, ReturnPlan, ResolvedStep, StaggerConfig, StepKind,
    expand_jsx_children, get_ctrl_binding_name, get_stage_stagger_config, inherits_parent_stagger,
    is_svg_tag, merge_timed_steps, merge_transition_override,
};
use crate::adapters::motion_tsx::geometry::{
    compute_jsx_elem_bbox, parse_origin, parse_tailwind_origin,
};
use crate::adapters::motion_tsx::smil::{ReturnCtx, build_smil_animations};
use crate::adapters::motion_tsx::value::{
    Env, JsVal, OrderedMap, call_val, eval_expr, extract_map_cb_body, fmt_num, jsx_tag_name,
    scalar_rest, unwrap_jsx_expr,
};

fn esc_text(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for ch in v.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn map_svg_attr(raw: &str) -> &str {
    match raw {
        "strokeWidth" => "stroke-width",
        "strokeLinecap" => "stroke-linecap",
        "strokeLinejoin" => "stroke-linejoin",
        "strokeDasharray" => "stroke-dasharray",
        "strokeDashoffset" => "stroke-dashoffset",
        "strokeMiterlimit" => "stroke-miterlimit",
        "strokeOpacity" => "stroke-opacity",
        "fillOpacity" => "fill-opacity",
        "fillRule" => "fill-rule",
        "clipRule" => "clip-rule",
        "clipPath" => "clip-path",
        "stopColor" => "stop-color",
        "stopOpacity" => "stop-opacity",
        "gradientUnits" => "gradientUnits",
        "gradientTransform" => "gradientTransform",
        "preserveAspectRatio" => "preserveAspectRatio",
        "viewBox" => "viewBox",
        "xlinkHref" => "href",
        "paintOrder" => "paint-order",
        "vectorEffect" => "vector-effect",
        "shapeRendering" => "shape-rendering",
        "textAnchor" => "text-anchor",
        "fontFamily" => "font-family",
        "fontSize" => "font-size",
        "fontWeight" => "font-weight",
        "dominantBaseline" => "dominant-baseline",
        "markerStart" => "marker-start",
        "markerMid" => "marker-mid",
        "markerEnd" => "marker-end",
        "maskUnits" => "maskUnits",
        "maskContentUnits" => "maskContentUnits",
        "patternUnits" => "patternUnits",
        "colorInterpolationFilters" => "color-interpolation-filters",
        other => other,
    }
}

fn is_skip_prop(raw: &str) -> bool {
    matches!(
        raw,
        "key"
            | "ref"
            | "className"
            | "style"
            | "variants"
            | "initial"
            | "animate"
            | "exit"
            | "transition"
            | "custom"
            | "whileHover"
            | "whileTap"
            | "whileFocus"
            | "onMouseEnter"
            | "onMouseLeave"
            | "onClick"
            | "onAnimationStart"
            | "onAnimationComplete"
            | "aria-hidden"
            | "role"
            | "tabIndex"
    ) || raw.starts_with("on")
}

#[derive(Clone, Copy)]
pub struct RenderCtx<'a, 'b> {
    pub return_plan: Option<&'b ReturnPlan>,
    pub choreography: Option<&'b Choreography<'a>>,
    pub inherited_ctrl: Option<&'b str>,
    pub parent_stagger: Option<&'b HashMap<String, StaggerConfig>>,
    pub stagger_index: isize,
    pub stagger_count: usize,
    pub in_text: bool,
    pub in_animate_presence: bool,
}

fn render_hover_presence_pair<'a>(
    active_branch: &'a Expression<'a>,
    inactive_branch: &'a Expression<'a>,
    env: &Env<'a>,
    view_box: [f64; 4],
    ctx: RenderCtx<'a, '_>,
) -> String {
    fn render_branch<'a>(
        expr: &'a Expression<'a>,
        cur_env: &Env<'a>,
        role: &str,
        view_box: [f64; 4],
        ctx: RenderCtx<'a, '_>,
    ) -> String {
        match expr {
            Expression::ParenthesizedExpression(p) => {
                render_branch(&p.expression, cur_env, role, view_box, ctx)
            }
            Expression::JSXFragment(f) => {
                let items = expand_jsx_children(&f.children, cur_env);
                items
                    .iter()
                    .map(|it| render_expanded_branch(&it.node, &it.env, role, view_box, ctx))
                    .collect()
            }
            Expression::JSXElement(el) => render_branch_el(el, cur_env, role, view_box, ctx),
            _ => String::new(),
        }
    }

    fn render_expanded_branch<'a>(
        node: &'a ExpandedNode<'a>,
        cur_env: &Env<'a>,
        role: &str,
        view_box: [f64; 4],
        ctx: RenderCtx<'a, '_>,
    ) -> String {
        match node {
            ExpandedNode::Child(JSXChild::Element(el)) => {
                render_branch_el(el, cur_env, role, view_box, ctx)
            }
            ExpandedNode::Expr(e) => render_branch(e, cur_env, role, view_box, ctx),
            _ => String::new(),
        }
    }

    fn render_branch_el<'a>(
        el: &'a JSXElement<'a>,
        item_env: &Env<'a>,
        role: &str,
        view_box: [f64; 4],
        ctx: RenderCtx<'a, '_>,
    ) -> String {
        let tag = jsx_tag_name(&el.opening_element.name);
        if !is_svg_tag(&tag) {
            let items = expand_jsx_children(&el.children, item_env);
            return items
                .iter()
                .map(|it| render_expanded_branch(&it.node, &it.env, role, view_box, ctx))
                .collect();
        }
        let mut attrs: OrderedMap<String> = OrderedMap::new();
        let mut inline_animate = JsVal::Undefined;
        let mut inline_exit = JsVal::Undefined;
        for attr in &el.opening_element.attributes {
            let JSXAttributeItem::Attribute(a) = attr else {
                continue;
            };
            let JSXAttributeName::Identifier(id) = &a.name else {
                continue;
            };
            let raw_name = id.name.as_str();
            let raw_val = match &a.value {
                None => JsVal::Bool(true),
                Some(JSXAttributeValue::StringLiteral(s)) => {
                    JsVal::Str(s.value.display().to_string())
                }
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    unwrap_jsx_expr(&c.expression).map_or(JsVal::Undefined, |e| eval_expr(e, item_env))
                }
                _ => JsVal::Undefined,
            };
            if raw_name == "initial" {
                continue;
            }
            if raw_name == "animate" {
                inline_animate = raw_val;
                continue;
            }
            if raw_name == "exit" {
                inline_exit = raw_val;
                continue;
            }
            if is_skip_prop(raw_name) {
                continue;
            }
            if raw_val.is_nullish()
                || matches!(
                    raw_val,
                    JsVal::Obj(_) | JsVal::Arr(_) | JsVal::Fn(_) | JsVal::Builtin(_)
                )
            {
                continue;
            }
            attrs.insert(map_svg_attr(raw_name).to_string(), raw_val.to_js_string());
        }
        let anim_tr = inline_animate
            .get_prop("transition")
            .and_then(JsVal::as_obj);
        let own_delay = anim_tr
            .and_then(|t| t.get("delay"))
            .and_then(JsVal::as_num)
            .filter(|&d| d > 0.0)
            .unwrap_or(0.0);
        let own_dur = anim_tr
            .and_then(|t| t.get("duration"))
            .and_then(JsVal::as_num)
            .filter(|&d| d > 0.0)
            .unwrap_or(0.3);
        let opaque_exit = inline_exit
            .as_obj()
            .and_then(|o| o.get("opacity"))
            .map(scalar_rest)
            .is_some_and(|v| v.as_num() == Some(1.0));
        let mut anims = Vec::new();
        if role == "active" {
            let t_in = 0.15 + own_delay;
            let t_in_end = t_in + own_dur;
            let t_out = (t_in_end + 0.4).max(1.05);
            let t_end = t_out + 0.2;
            attrs.insert("opacity".into(), "0".into());
            let k3 = if opaque_exit {
                (t_end - 0.01) / t_end
            } else {
                t_out / t_end
            };
            anims.push(format!(
                r#"<animate attributeName="opacity" values="0;0;1;1;0" dur="{}s" keyTimes="0;{};{};{};1" fill="freeze"/>"#,
                fmt_num(t_end),
                fmt_num(t_in / t_end),
                fmt_num(t_in_end / t_end),
                fmt_num(k3),
            ));
        } else {
            let t_hide_end: f64 = 0.15;
            let t_back = 1.2 + own_delay;
            let t_back_end = t_back + own_dur;
            if opaque_exit {
                let t_drop = t_hide_end.min(0.12);
                anims.push(format!(
                    r#"<animate attributeName="opacity" values="1;1;0;0;1" dur="{}s" keyTimes="0;{};{};{};1" fill="freeze"/>"#,
                    fmt_num(t_back_end),
                    fmt_num((t_drop - 0.01) / t_back_end),
                    fmt_num(t_drop / t_back_end),
                    fmt_num(t_back / t_back_end),
                ));
            } else {
                anims.push(format!(
                    r#"<animate attributeName="opacity" values="1;0;0;1" dur="{}s" keyTimes="0;{};{};1" fill="freeze"/>"#,
                    fmt_num(t_back_end),
                    fmt_num(t_hide_end / t_back_end),
                    fmt_num(t_back / t_back_end),
                ));
            }
            if inline_animate.get_prop("pathLength").is_some() {
                attrs.insert("pathLength".into(), "1".into());
                attrs.insert("stroke-dasharray".into(), "1".into());
                anims.push(format!(
                    r#"<animate attributeName="stroke-dashoffset" values="0;0;1;0" dur="{}s" keyTimes="0;{};{};1" fill="freeze"/>"#,
                    fmt_num(t_back_end),
                    fmt_num(t_hide_end / t_back_end),
                    fmt_num(t_back / t_back_end),
                ));
            }
        }
        let child_ctx = RenderCtx {
            in_animate_presence: false,
            ..ctx
        };
        let nested: String = el
            .children
            .iter()
            .map(|c| render_jsx_child(c, item_env, view_box, child_ctx))
            .collect();
        let attr_str: String = attrs
            .iter()
            .map(|(k, v)| format!(r#" {k}="{}""#, escape_xml_attr(v)))
            .collect();
        format!("<{tag}{attr_str}>{}{nested}</{tag}>", anims.join(""))
    }

    format!(
        "{}{}",
        render_branch(inactive_branch, env, "inactive", view_box, ctx),
        render_branch(active_branch, env, "active", view_box, ctx),
    )
}

fn render_jsx_text(raw: &str, in_text: bool) -> String {
    if !in_text {
        return String::new();
    }
    let has_newline = raw.contains('\n') || raw.contains('\r');
    let text = if has_newline {
        let lines: Vec<&str> = raw.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
        let last = lines.len().saturating_sub(1);
        let mut cleaned = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let mut s = line.replace('\t', " ");
            if i > 0 {
                s = s.trim_start().to_string();
            }
            if i < last {
                s = s.trim_end().to_string();
            }
            if !s.is_empty() {
                cleaned.push(s);
            }
        }
        cleaned.join(" ")
    } else {
        let mut out = String::with_capacity(raw.len());
        let mut in_sp = false;
        for ch in raw.chars() {
            if ch == ' ' || ch == '\t' {
                if !in_sp {
                    out.push(' ');
                    in_sp = true;
                }
            } else {
                out.push(ch);
                in_sp = false;
            }
        }
        out
    };
    if text.is_empty() {
        String::new()
    } else {
        esc_text(&text)
    }
}

fn render_jsx_expr<'a>(
    expr: &'a Expression<'a>,
    env: &Env<'a>,
    view_box: [f64; 4],
    ctx: RenderCtx<'a, '_>,
) -> String {
    if ctx.in_text {
        let val = eval_expr(expr, env);
        if matches!(val, JsVal::Str(_) | JsVal::Num(_)) {
            return esc_text(&val.to_js_string());
        }
    }
    match expr {
        Expression::JSXElement(el) => render_jsx_elem(el, env, view_box, false, ctx),
        Expression::JSXFragment(f) => f
            .children
            .iter()
            .map(|c| render_jsx_child(c, env, view_box, ctx))
            .collect(),
        Expression::ParenthesizedExpression(p) => render_jsx_expr(&p.expression, env, view_box, ctx),
        Expression::CallExpression(c) => {
            if let Expression::StaticMemberExpression(m) = &c.callee
                && m.property.name == "map"
                && let Some(cb) = c.arguments.first().and_then(|a| a.as_expression())
                && let JsVal::Arr(arr) = eval_expr(&m.object, env)
                && let Some((p0, p1, body)) = extract_map_cb_body(cb)
            {
                let mut out = String::new();
                for (i, item) in arr.iter().enumerate() {
                    let mut item_env = env.clone();
                    if let Some(n0) = p0 {
                        item_env.insert(n0.to_string(), item.clone());
                    }
                    if let Some(n1) = p1 {
                        item_env.insert(n1.to_string(), JsVal::Num(i as f64));
                    }
                    out.push_str(&render_jsx_expr(body, &item_env, view_box, ctx));
                }
                return out;
            }
            String::new()
        }
        Expression::ConditionalExpression(c) => {
            if ctx.in_animate_presence
                && let Some(hs) = ctx.choreography.and_then(|ch| ch.hover_state.as_ref())
                && matches!(&c.test, Expression::Identifier(id) if id.name.as_str() == hs.var_name)
            {
                return render_hover_presence_pair(&c.consequent, &c.alternate, env, view_box, ctx);
            }
            let branch = if eval_expr(&c.test, env).is_truthy() {
                &c.consequent
            } else {
                &c.alternate
            };
            render_jsx_expr(branch, env, view_box, ctx)
        }
        Expression::LogicalExpression(l) if l.operator == LogicalOperator::And => {
            if eval_expr(&l.left, env).is_truthy() {
                render_jsx_expr(&l.right, env, view_box, ctx)
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

fn render_jsx_child<'a>(
    ch: &'a JSXChild<'a>,
    env: &Env<'a>,
    view_box: [f64; 4],
    ctx: RenderCtx<'a, '_>,
) -> String {
    match ch {
        JSXChild::Text(t) => render_jsx_text(t.value.as_str(), ctx.in_text),
        JSXChild::Fragment(f) => f
            .children
            .iter()
            .map(|c| render_jsx_child(c, env, view_box, ctx))
            .collect(),
        JSXChild::ExpressionContainer(c) => unwrap_jsx_expr(&c.expression)
            .map_or_else(String::new, |e| render_jsx_expr(e, env, view_box, ctx)),
        JSXChild::Element(el) => render_jsx_elem(el, env, view_box, false, ctx),
        _ => String::new(),
    }
}

fn render_expanded<'a>(
    node: &'a ExpandedNode<'a>,
    env: &Env<'a>,
    view_box: [f64; 4],
    ctx: RenderCtx<'a, '_>,
) -> String {
    match node {
        ExpandedNode::Child(c) => render_jsx_child(c, env, view_box, ctx),
        ExpandedNode::Expr(e) => render_jsx_expr(e, env, view_box, ctx),
    }
}

pub fn render_jsx_elem<'a>(
    el: &'a JSXElement<'a>,
    env: &Env<'a>,
    view_box: [f64; 4],
    is_root: bool,
    ctx: RenderCtx<'a, '_>,
) -> String {
    let tag = jsx_tag_name(&el.opening_element.name);
    if !is_svg_tag(&tag) {
        let is_presence = matches!(
            &el.opening_element.name,
            JSXElementName::Identifier(id) if id.name == "AnimatePresence"
        ) || matches!(
            &el.opening_element.name,
            JSXElementName::IdentifierReference(id) if id.name == "AnimatePresence"
        );
        let next_ctx = if is_presence {
            RenderCtx {
                in_animate_presence: true,
                ..ctx
            }
        } else {
            ctx
        };
        return el
            .children
            .iter()
            .map(|c| render_jsx_child(c, env, view_box, next_ctx))
            .collect();
    }

    let mut attrs: OrderedMap<String> = OrderedMap::new();
    let mut variants_val = JsVal::Undefined;
    let mut custom_val = JsVal::Undefined;
    let mut inline_animate = JsVal::Undefined;
    let mut inline_initial = JsVal::Undefined;
    let mut element_tr = JsVal::Undefined;
    let mut style_obj = JsVal::Undefined;
    let mut class_name_val = JsVal::Undefined;

    let own_ctrl = get_ctrl_binding_name(el, ctx.choreography.map(|c| &c.controllers));
    let active_ctrl = own_ctrl.as_deref().or(ctx.inherited_ctrl);

    for attr in &el.opening_element.attributes {
        let JSXAttributeItem::Attribute(a) = attr else {
            continue;
        };
        let JSXAttributeName::Identifier(id) = &a.name else {
            continue;
        };
        let raw_name = id.name.as_str();
        let raw_val = match &a.value {
            None => JsVal::Bool(true),
            Some(JSXAttributeValue::StringLiteral(s)) => {
                JsVal::Str(s.value.display().to_string())
            }
            Some(JSXAttributeValue::ExpressionContainer(c)) => {
                unwrap_jsx_expr(&c.expression).map_or(JsVal::Undefined, |e| eval_expr(e, env))
            }
            _ => JsVal::Undefined,
        };
        match raw_name {
            "variants" => {
                variants_val = raw_val;
                continue;
            }
            "custom" => {
                custom_val = raw_val;
                continue;
            }
            "animate" => {
                inline_animate = raw_val;
                continue;
            }
            "initial" => {
                inline_initial = raw_val;
                continue;
            }
            "transition" => {
                element_tr = raw_val;
                continue;
            }
            "style" => {
                style_obj = raw_val;
                continue;
            }
            "className" => {
                class_name_val = raw_val;
                continue;
            }
            _ => {}
        }
        if is_skip_prop(raw_name) {
            continue;
        }
        if raw_val.is_nullish()
            || matches!(
                raw_val,
                JsVal::Obj(_) | JsVal::Arr(_) | JsVal::Fn(_) | JsVal::Builtin(_)
            )
        {
            continue;
        }
        attrs.insert(map_svg_attr(raw_name).to_string(), raw_val.to_js_string());
    }

    if is_root {
        if !attrs.contains_key("xmlns") {
            attrs.insert("xmlns".into(), "http://www.w3.org/2000/svg".into());
        }
        if !attrs.contains_key("viewBox") {
            attrs.insert("viewBox".into(), "0 0 24 24".into());
        }
        if !attrs.contains_key("width") {
            attrs.insert("width".into(), "24".into());
        }
        if !attrs.contains_key("height") {
            attrs.insert("height".into(), "24".into());
        }
    }

    let mut current_view_box = view_box;
    if is_root && let Some(vb) = attrs.get("viewBox") {
        let nums: Vec<f64> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect();
        if nums.len() == 4 {
            current_view_box = [nums[0], nums[1], nums[2], nums[3]];
        }
    }

    let ctrl_plan = active_ctrl
        .and_then(|c| ctx.choreography.and_then(|ch| ch.plans_by_ctrl.get(c)));

    let inline_initial_obj = inline_initial.as_obj();
    let mut variant_normal_obj: Option<OrderedMap<JsVal<'a>>> = None;
    let mut normal_target: Option<OrderedMap<JsVal<'a>>> = inline_initial_obj.cloned();
    let mut animate_target: Option<OrderedMap<JsVal<'a>>> = inline_animate.as_obj().cloned();
    let mut rotate_origin_specs: Option<Vec<OrderedMap<JsVal<'a>>>> = None;
    let mut extra_stages: Vec<OrderedMap<JsVal<'a>>> = Vec::new();
    let mut child_stagger_map: Option<HashMap<String, StaggerConfig>> = None;

    let stagger_delay_for = |stage_name: &str| -> f64 {
        let Some(cfg) = ctx.parent_stagger.and_then(|m| m.get(stage_name)) else {
            return 0.0;
        };
        if ctx.stagger_index < 0 {
            return 0.0;
        }
        let idx = if cfg.stagger_direction < 0.0 {
            (ctx.stagger_count as isize - 1 - ctx.stagger_index).max(0) as usize
        } else {
            ctx.stagger_index as usize
        };
        cfg.delay_children + idx as f64 * cfg.stagger_children
    };

    if let Some(v_obj) = variants_val.as_obj() {
        let stop_key = ctrl_plan.and_then(|p| p.stop_variant.as_deref());
        let init_key = inline_initial.as_str();
        let n_raw = stop_key
            .and_then(|k| v_obj.get(k))
            .or_else(|| init_key.and_then(|k| v_obj.get(k)))
            .or_else(|| v_obj.get("normal"))
            .or_else(|| v_obj.get("initial"))
            .or_else(|| v_obj.get("rest"))
            .or_else(|| v_obj.get("visible"))
            .or_else(|| v_obj.get("default"));
        if let Some(nr) = n_raw {
            let resolved = call_val(nr, &custom_val);
            if let Some(r_obj) = resolved.as_obj() {
                variant_normal_obj = Some(r_obj.clone());
                let merged_norm = if let Some(init_obj) = inline_initial_obj {
                    let mut m = init_obj.clone();
                    for (k, v) in r_obj.iter() {
                        m.insert(k.to_string(), v.clone());
                    }
                    m
                } else {
                    r_obj.clone()
                };
                normal_target = Some(merged_norm);
            }
        }
        for v_key in v_obj.keys() {
            if let Some(cfg) = get_stage_stagger_config(v_obj, v_key, &custom_val) {
                child_stagger_map
                    .get_or_insert_with(HashMap::new)
                    .insert(v_key.to_string(), cfg);
            }
        }
    }

    if let Some(plan) = ctrl_plan
        && !plan.steps.is_empty()
    {
        let mut resolved_steps = Vec::new();
        for step in &plan.steps {
            match &step.kind {
                StepKind::Variant(v_name) => {
                    if let Some(v_obj) = variants_val.as_obj()
                        && let Some(raw) = v_obj.get(v_name)
                    {
                        let obj = call_val(raw, &custom_val);
                        if let Some(t) = obj.as_obj() {
                            resolved_steps.push(ResolvedStep {
                                target: t.clone(),
                                transition_override: step.transition_override.clone(),
                                start_offset: Some(step.start_offset),
                                stagger_delay: stagger_delay_for(v_name),
                            });
                        }
                    }
                }
                StepKind::InlineFn(fn_wrap) if own_ctrl.as_deref() == active_ctrl => {
                    let obj = call_val(&JsVal::Fn(Box::new(fn_wrap.clone())), &custom_val);
                    if let Some(t) = obj.as_obj() {
                        resolved_steps.push(ResolvedStep {
                            target: t.clone(),
                            transition_override: step.transition_override.clone(),
                            start_offset: Some(step.start_offset),
                            stagger_delay: 0.0,
                        });
                    }
                }
                _ => {}
            }
        }
        if let Some(m) = merge_timed_steps(resolved_steps, normal_target.as_ref(), element_tr.as_obj()) {
            animate_target = Some(m.target);
            rotate_origin_specs = m.rotate_origin_specs;
            extra_stages = m.extra_stages;
        }
    } else if let Some(v_obj) = variants_val.as_obj() {
        let a_raw = v_obj
            .get("animate")
            .or_else(|| v_obj.get("hover"))
            .or_else(|| v_obj.get("active"));
        if let Some(ar) = a_raw {
            let resolved = call_val(ar, &custom_val);
            if let Some(r_obj) = resolved.as_obj() {
                let stage_name = if v_obj.contains_key("animate") {
                    "animate"
                } else if v_obj.contains_key("hover") {
                    "hover"
                } else {
                    "active"
                };
                let st_delay = stagger_delay_for(stage_name);
                let mut target = r_obj.clone();
                if st_delay > 0.0 {
                    let next_tr = merge_transition_override(
                        target.get("transition").and_then(JsVal::as_obj),
                        None,
                        st_delay,
                    );
                    target.insert("transition".into(), JsVal::Obj(next_tr));
                }
                animate_target = Some(target);
            }
        } else {
            let rest_keys: Vec<&str> = v_obj
                .keys()
                .filter(|&k| !matches!(k, "normal" | "initial" | "rest"))
                .collect();
            if !rest_keys.is_empty() {
                let mut resolved_steps = Vec::new();
                for k in rest_keys {
                    if let Some(raw) = v_obj.get(k) {
                        let obj = call_val(raw, &custom_val);
                        if let Some(t) = obj.as_obj() {
                            resolved_steps.push(ResolvedStep {
                                target: t.clone(),
                                transition_override: None,
                                start_offset: None,
                                stagger_delay: stagger_delay_for(k),
                            });
                        }
                    }
                }
                if let Some(m) =
                    merge_timed_steps(resolved_steps, normal_target.as_ref(), element_tr.as_obj())
                {
                    animate_target = Some(m.target);
                    rotate_origin_specs = m.rotate_origin_specs;
                    extra_stages = m.extra_stages;
                }
            }
        }
    }

    let mut origin_spec = OrderedMap::new();
    let tw_origin = parse_tailwind_origin(class_name_val.as_str());
    if let Some(tw) = tw_origin {
        origin_spec.insert("transformOrigin".into(), JsVal::Str(tw.to_string()));
    }
    const ORIGIN_KEYS: &[&str] = &["transformBox", "transformOrigin", "originX", "originY"];
    for src in [
        normal_target.as_ref(),
        animate_target.as_ref(),
        style_obj.as_obj(),
    ] {
        if let Some(m) = src {
            for &k in ORIGIN_KEYS {
                if let Some(v) = m.get(k) {
                    origin_spec.insert(k.to_string(), v.clone());
                }
            }
        }
    }

    let needs_origin = animate_target.as_ref().is_some_and(|at| {
        at.contains_key("rotate")
            || at.contains_key("rotateX")
            || at.contains_key("rotateY")
            || at.contains_key("scale")
            || at.contains_key("scaleX")
            || at.contains_key("scaleY")
            || at.contains_key("skewX")
            || at.contains_key("skewY")
            || extra_stages.iter().any(|st| {
                st.contains_key("rotate")
                    || st.contains_key("scale")
                    || st.contains_key("scaleX")
                    || st.contains_key("scaleY")
            })
    });
    let elem_bbox = if needs_origin {
        compute_jsx_elem_bbox(el, env, false)
    } else {
        None
    };
    let origin = parse_origin(&origin_spec, current_view_box, elem_bbox, is_root);
    let rotate_origins: Option<Vec<[f64; 2]>> = rotate_origin_specs.as_ref().map(|specs| {
        specs
            .iter()
            .map(|step_spec| {
                let mut merged_spec = OrderedMap::new();
                if let Some(tw) = tw_origin {
                    merged_spec.insert("transformOrigin".into(), JsVal::Str(tw.to_string()));
                }
                for src in [Some(step_spec), style_obj.as_obj()] {
                    if let Some(m) = src {
                        for &k in ORIGIN_KEYS {
                            if let Some(v) = m.get(k) {
                                merged_spec.insert(k.to_string(), v.clone());
                            }
                        }
                    }
                }
                parse_origin(&merged_spec, current_view_box, elem_bbox, is_root)
            })
            .collect()
    });

    let return_ctx = match (ctx.return_plan, variant_normal_obj.as_ref()) {
        (Some(rp), Some(vn)) => Some(ReturnCtx {
            ret_start: rp.ret_start,
            variant_normal: vn,
        }),
        _ => None,
    };

    let smil = build_smil_animations(
        normal_target.as_ref(),
        animate_target.as_ref(),
        element_tr.as_obj(),
        origin,
        &mut attrs,
        &tag,
        current_view_box,
        return_ctx.as_ref(),
        rotate_origins.as_deref(),
        if extra_stages.is_empty() {
            None
        } else {
            Some(extra_stages.as_slice())
        },
    );

    let (inner_anim_children, outer_translate_wrappers) = if smil.scale_wrappers.is_empty() {
        let mut combined = smil.translate_wrappers;
        combined.extend(smil.anim_children);
        (combined, Vec::new())
    } else {
        (smil.anim_children, smil.translate_wrappers)
    };

    let child_in_text = ctx.in_text || tag == "text" || tag == "tspan";
    let rendered_children: String = if let Some(ref csm) = child_stagger_map {
        let expanded = expand_jsx_children(&el.children, env);
        let ctrls = ctx.choreography.map(|c| &c.controllers);
        let total_animated = expanded
            .iter()
            .filter(|item| inherits_parent_stagger(&item.node, ctrls, active_ctrl))
            .count();
        let mut mot_idx = 0isize;
        expanded
            .iter()
            .map(|item| {
                let is_mot = inherits_parent_stagger(&item.node, ctrls, active_ctrl);
                let idx = if is_mot {
                    let c = mot_idx;
                    mot_idx += 1;
                    c
                } else {
                    -1
                };
                render_expanded(
                    &item.node,
                    &item.env,
                    current_view_box,
                    RenderCtx {
                        return_plan: ctx.return_plan,
                        choreography: ctx.choreography,
                        inherited_ctrl: active_ctrl,
                        parent_stagger: if is_mot { Some(csm) } else { None },
                        stagger_index: idx,
                        stagger_count: total_animated,
                        in_text: child_in_text,
                        in_animate_presence: ctx.in_animate_presence,
                    },
                )
            })
            .collect()
    } else {
        let child_ctx = RenderCtx {
            return_plan: ctx.return_plan,
            choreography: ctx.choreography,
            inherited_ctrl: active_ctrl,
            parent_stagger: None,
            stagger_index: -1,
            stagger_count: 0,
            in_text: child_in_text,
            in_animate_presence: ctx.in_animate_presence,
        };
        el.children
            .iter()
            .map(|c| render_jsx_child(c, env, current_view_box, child_ctx))
            .collect()
    };

    let attr_str: String = attrs
        .iter()
        .map(|(k, v)| format!(r#" {k}="{}""#, escape_xml_attr(v)))
        .collect();

    if is_root {
        let mut inner = rendered_children;
        if !inner_anim_children.is_empty() {
            inner = format!("<g>{}{inner}</g>", inner_anim_children.join(""));
        }
        for w in &smil.scale_wrappers {
            let inner_tf = w
                .initial_transform
                .as_deref()
                .map(|t| format!(r#" transform="{t}""#))
                .unwrap_or_default();
            inner = format!(
                r#"<g transform="translate({} {})"><g{inner_tf}>{}<g transform="translate({} {})">{inner}</g></g></g>"#,
                fmt_num(w.ox),
                fmt_num(w.oy),
                w.tag,
                fmt_num(-w.ox),
                fmt_num(-w.oy)
            );
        }
        if !outer_translate_wrappers.is_empty() {
            inner = format!("<g>{}{inner}</g>", outer_translate_wrappers.join(""));
        }
        return format!("<svg{attr_str}>{inner}</svg>");
    }

    let all_inner = format!("{}{rendered_children}", inner_anim_children.join(""));
    let mut elem = if !all_inner.is_empty() {
        format!("<{tag}{attr_str}>{all_inner}</{tag}>")
    } else {
        format!("<{tag}{attr_str}/>")
    };
    for w in &smil.scale_wrappers {
        let inner_tf = w
            .initial_transform
            .as_deref()
            .map(|t| format!(r#" transform="{t}""#))
            .unwrap_or_default();
        elem = format!(
            r#"<g transform="translate({} {})"><g{inner_tf}>{}<g transform="translate({} {})">{elem}</g></g></g>"#,
            fmt_num(w.ox),
            fmt_num(w.oy),
            w.tag,
            fmt_num(-w.ox),
            fmt_num(-w.oy)
        );
    }
    if !outer_translate_wrappers.is_empty() {
        elem = format!("<g>{}{elem}</g>", outer_translate_wrappers.join(""));
    }
    elem
}
