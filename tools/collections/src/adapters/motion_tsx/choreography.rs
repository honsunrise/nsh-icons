use std::collections::{HashMap, HashSet};

use oxc_ast::ast::{
    ArrowFunctionBody, BindingPattern, Declaration, ExportDefaultDeclarationKind, Expression,
    JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement, JSXElementName,
    JSXExpression, LogicalOperator, ObjectPropertyKind, PropertyKey, Statement, UnaryOperator,
};

use crate::adapters::motion_tsx::smil::{
    EaseSpec, clamp01, ease_to_jsval, jsval_to_ease, resolve_transition,
};
use crate::adapters::motion_tsx::value::{
    Env, FnNode, FnWrap, JsVal, OrderedMap, call_val, eval_expr, extract_map_cb_body, jsx_tag_name,
    scalar_rest, unwrap_jsx_expr,
};

pub fn is_svg_tag(tag: &str) -> bool {
    matches!(
        tag,
        "svg"
            | "g"
            | "path"
            | "circle"
            | "rect"
            | "line"
            | "polyline"
            | "polygon"
            | "ellipse"
            | "defs"
            | "clipPath"
            | "mask"
            | "linearGradient"
            | "radialGradient"
            | "stop"
            | "use"
            | "symbol"
            | "text"
            | "tspan"
            | "pattern"
            | "filter"
            | "feGaussianBlur"
            | "feOffset"
            | "feMerge"
            | "feMergeNode"
            | "feBlend"
            | "feColorMatrix"
            | "feComposite"
            | "feFlood"
            | "title"
            | "desc"
    )
}

#[derive(Clone, Copy, Debug)]
pub struct StaggerConfig {
    pub stagger_children: f64,
    pub delay_children: f64,
    pub stagger_direction: f64,
}

#[derive(Clone)]
pub struct HoverState {
    pub var_name: String,
    pub setter_name: String,
}

#[derive(Clone)]
pub enum StepKind<'a> {
    Variant(String),
    InlineFn(FnWrap<'a>),
}

#[derive(Clone)]
pub struct ChoreographyStep<'a> {
    pub ctrl: String,
    pub kind: StepKind<'a>,
    pub transition_override: Option<OrderedMap<JsVal<'a>>>,
    pub start_offset: f64,
}

#[derive(Clone, Default)]
pub struct CtrlPlan<'a> {
    pub stop_variant: Option<String>,
    pub steps: Vec<ChoreographyStep<'a>>,
}

pub struct Choreography<'a> {
    pub controllers: HashSet<String>,
    pub hover_state: Option<HoverState>,
    pub plans_by_ctrl: HashMap<String, CtrlPlan<'a>>,
}

pub struct ReturnPlan {
    pub ret_start: f64,
}

pub enum ExpandedNode<'a> {
    Child(&'a JSXChild<'a>),
    Expr(&'a Expression<'a>),
}

pub struct ExpandedItem<'a> {
    pub node: ExpandedNode<'a>,
    pub env: Env<'a>,
}

pub fn unwrap_fn_node<'a>(expr: &'a Expression<'a>) -> Option<FnNode<'a>> {
    match expr {
        Expression::ArrowFunctionExpression(f) => Some(FnNode::Arrow(f)),
        Expression::FunctionExpression(f) => Some(FnNode::Func(f)),
        Expression::CallExpression(c) => {
            if let Expression::Identifier(id) = &c.callee
                && id.name == "useCallback"
                && let Some(first) = c.arguments.first().and_then(|a| a.as_expression())
            {
                return unwrap_fn_node(first);
            }
            None
        }
        Expression::ParenthesizedExpression(p) => unwrap_fn_node(&p.expression),
        Expression::TSAsExpression(t) => unwrap_fn_node(&t.expression),
        _ => None,
    }
}

pub fn get_jsx_attr_expr<'a>(el: &'a JSXElement<'a>, name: &str) -> Option<&'a JSXAttributeValue<'a>> {
    for attr in &el.opening_element.attributes {
        if let JSXAttributeItem::Attribute(a) = attr
            && let JSXAttributeName::Identifier(id) = &a.name
            && id.name == name
        {
            return a.value.as_ref();
        }
    }
    None
}

pub fn get_jsx_attr_val<'a>(el: &'a JSXElement<'a>, name: &str, env: &Env<'a>) -> JsVal<'a> {
    for attr in &el.opening_element.attributes {
        if let JSXAttributeItem::Attribute(a) = attr
            && let JSXAttributeName::Identifier(id) = &a.name
            && id.name == name
        {
            return match &a.value {
                None => JsVal::Bool(true),
                Some(JSXAttributeValue::StringLiteral(s)) => {
                    JsVal::Str(s.value.display().to_string())
                }
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    unwrap_jsx_expr(&c.expression).map_or(JsVal::Undefined, |e| eval_expr(e, env))
                }
                _ => JsVal::Undefined,
            };
        }
    }
    JsVal::Undefined
}

pub fn get_ctrl_binding_name(
    el: &JSXElement<'_>,
    controllers: Option<&HashSet<String>>,
) -> Option<String> {
    let val = get_jsx_attr_expr(el, "animate")?;
    if let JSXAttributeValue::ExpressionContainer(c) = val
        && let JSXExpression::Identifier(id) = &c.expression
        && controllers.is_none_or(|set| set.contains(id.name.as_str()))
    {
        return Some(id.name.to_string());
    }
    None
}

pub fn get_stage_stagger_config<'a>(
    variants: &OrderedMap<JsVal<'a>>,
    stage_name: &str,
    custom_val: &JsVal<'a>,
) -> Option<StaggerConfig> {
    let raw = variants.get(stage_name)?;
    let obj = call_val(raw, custom_val);
    let tr = obj.get_prop("transition")?.as_obj()?;
    let stagger_children = tr
        .get("staggerChildren")
        .and_then(JsVal::as_num)
        .filter(|&v| v > 0.0)
        .unwrap_or(0.0);
    let delay_children = tr
        .get("delayChildren")
        .and_then(JsVal::as_num)
        .filter(|&v| v > 0.0)
        .unwrap_or(0.0);
    let stagger_direction = tr
        .get("staggerDirection")
        .and_then(JsVal::as_num)
        .unwrap_or(1.0);
    if stagger_children == 0.0 && delay_children == 0.0 {
        return None;
    }
    Some(StaggerConfig {
        stagger_children,
        delay_children,
        stagger_direction,
    })
}

pub fn expand_jsx_children<'a>(children: &'a [JSXChild<'a>], env: &Env<'a>) -> Vec<ExpandedItem<'a>> {
    let mut out = Vec::new();
    for child in children {
        match child {
            JSXChild::Fragment(f) => {
                out.extend(expand_jsx_children(&f.children, env));
            }
            JSXChild::Element(el) if !is_svg_tag(&jsx_tag_name(&el.opening_element.name)) => {
                out.extend(expand_jsx_children(&el.children, env));
            }
            JSXChild::ExpressionContainer(c) => {
                if let Some(Expression::CallExpression(call)) = unwrap_jsx_expr(&c.expression)
                    && let Expression::StaticMemberExpression(m) = &call.callee
                    && m.property.name == "map"
                    && let Some(cb) = call.arguments.first().and_then(|a| a.as_expression())
                    && let JsVal::Arr(arr) = eval_expr(&m.object, env)
                    && let Some((p0, p1, body)) = extract_map_cb_body(cb)
                {
                    for (i, item) in arr.iter().enumerate() {
                        let mut item_env = env.clone();
                        if let Some(n0) = p0 {
                            item_env.insert(n0.to_string(), item.clone());
                        }
                        if let Some(n1) = p1 {
                            item_env.insert(n1.to_string(), JsVal::Num(i as f64));
                        }
                        out.push(ExpandedItem {
                            node: ExpandedNode::Expr(body),
                            env: item_env,
                        });
                    }
                    continue;
                }
                out.push(ExpandedItem {
                    node: ExpandedNode::Child(child),
                    env: env.clone(),
                });
            }
            _ => {
                out.push(ExpandedItem {
                    node: ExpandedNode::Child(child),
                    env: env.clone(),
                });
            }
        }
    }
    out
}

pub fn expanded_as_jsx_elem<'a>(node: &'a ExpandedNode<'a>) -> Option<&'a JSXElement<'a>> {
    match node {
        ExpandedNode::Child(JSXChild::Element(el)) => Some(el),
        ExpandedNode::Expr(Expression::JSXElement(el)) => Some(el),
        ExpandedNode::Expr(Expression::ParenthesizedExpression(p)) => {
            if let Expression::JSXElement(el) = &p.expression {
                Some(el)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn is_motion_jsx_elem(el: &JSXElement<'_>) -> bool {
    if let JSXElementName::MemberExpression(m) = &el.opening_element.name
        && let oxc_ast::ast::JSXMemberExpressionObject::IdentifierReference(id) = &m.object
    {
        return id.name == "motion" || id.name == "m";
    }
    false
}

pub fn inherits_parent_stagger(
    node: &ExpandedNode<'_>,
    controllers: Option<&HashSet<String>>,
    parent_ctrl: Option<&str>,
) -> bool {
    let Some(el) = expanded_as_jsx_elem(node) else {
        return false;
    };
    if !is_motion_jsx_elem(el) {
        return false;
    }
    let own = get_ctrl_binding_name(el, controllers);
    own.is_none() || own.as_deref() == parent_ctrl
}

pub fn merge_transition_override<'a>(
    base_tr: Option<&OrderedMap<JsVal<'a>>>,
    override_tr: Option<&OrderedMap<JsVal<'a>>>,
    extra_delay: f64,
) -> OrderedMap<JsVal<'a>> {
    let mut out = OrderedMap::new();
    if let Some(b) = base_tr {
        for (k, v) in b.iter() {
            out.insert(k.to_string(), v.clone());
        }
    }
    if let Some(ov) = override_tr {
        for (k, v) in ov.iter() {
            if let (Some(v_obj), Some(existing_obj)) = (v.as_obj(), out.get(k).and_then(JsVal::as_obj)) {
                let mut merged = existing_obj.clone();
                for (ek, ev) in v_obj.iter() {
                    merged.insert(ek.to_string(), ev.clone());
                }
                out.insert(k.to_string(), JsVal::Obj(merged));
            } else {
                out.insert(k.to_string(), v.clone());
            }
        }
    }
    if extra_delay > 0.0 {
        let prev = out
            .get("delay")
            .and_then(JsVal::as_num)
            .filter(|&d| d >= 0.0)
            .unwrap_or(0.0);
        out.insert("delay".into(), JsVal::Num(prev + extra_delay));
        let keys: Vec<String> = out.keys().map(String::from).collect();
        for k in keys {
            if let Some(sub) = out.get(&k).and_then(JsVal::as_obj)
                && let Some(d) = sub.get("delay").and_then(JsVal::as_num)
            {
                let mut next_sub = sub.clone();
                next_sub.insert("delay".into(), JsVal::Num(d + extra_delay));
                out.insert(k, JsVal::Obj(next_sub));
            }
        }
    }
    out
}

pub struct StepPropTiming<'a> {
    pub delay: f64,
    pub duration: f64,
    pub repeat: f64,
    pub ease: Option<EaseSpec>,
    pub eff_tr: OrderedMap<JsVal<'a>>,
    pub prop_tr: Option<OrderedMap<JsVal<'a>>>,
}

pub fn resolve_step_prop_timing<'a>(
    target_obj: Option<&OrderedMap<JsVal<'a>>>,
    override_tr: Option<&OrderedMap<JsVal<'a>>>,
    element_tr: Option<&OrderedMap<JsVal<'a>>>,
    prop_key: &str,
    default_dur: f64,
) -> StepPropTiming<'a> {
    let eff_tr = merge_transition_override(
        target_obj
            .and_then(|o| o.get("transition"))
            .and_then(JsVal::as_obj),
        override_tr,
        0.0,
    );
    let prop_tr = eff_tr.get(prop_key).and_then(JsVal::as_obj).cloned();
    let el_prop_tr = element_tr.and_then(|t| t.get(prop_key)).and_then(JsVal::as_obj);

    let delay = prop_tr
        .as_ref()
        .and_then(|p| p.get("delay"))
        .and_then(JsVal::as_num)
        .filter(|&d| d >= 0.0)
        .or_else(|| {
            eff_tr
                .get("delay")
                .and_then(JsVal::as_num)
                .filter(|&d| d >= 0.0)
        })
        .or_else(|| {
            el_prop_tr
                .and_then(|p| p.get("delay"))
                .and_then(JsVal::as_num)
                .filter(|&d| d >= 0.0)
        })
        .or_else(|| {
            element_tr
                .and_then(|t| t.get("delay"))
                .and_then(JsVal::as_num)
                .filter(|&d| d >= 0.0)
        })
        .unwrap_or(0.0);

    let explicit_dur = prop_tr
        .as_ref()
        .and_then(|p| p.get("duration"))
        .and_then(JsVal::as_num)
        .or_else(|| eff_tr.get("duration").and_then(JsVal::as_num))
        .or_else(|| {
            el_prop_tr
                .and_then(|p| p.get("duration"))
                .and_then(JsVal::as_num)
        })
        .or_else(|| {
            element_tr
                .and_then(|t| t.get("duration"))
                .and_then(JsVal::as_num)
        });

    let is_spring = prop_tr
        .as_ref()
        .and_then(|p| p.get("type"))
        .and_then(JsVal::as_str)
        == Some("spring")
        || eff_tr.get("type").and_then(JsVal::as_str) == Some("spring")
        || el_prop_tr
            .and_then(|p| p.get("type"))
            .and_then(JsVal::as_str)
            == Some("spring")
        || element_tr
            .and_then(|t| t.get("type"))
            .and_then(JsVal::as_str)
            == Some("spring");

    let duration = explicit_dur.unwrap_or(if is_spring { 0.45 } else { default_dur });

    let parse_rep = |v: Option<&JsVal<'_>>| -> Option<f64> {
        match v? {
            JsVal::Num(n) => Some(*n),
            JsVal::Str(s) if s == "Infinity" => Some(f64::INFINITY),
            _ => None,
        }
    };
    let repeat = parse_rep(prop_tr.as_ref().and_then(|p| p.get("repeat")))
        .or_else(|| parse_rep(eff_tr.get("repeat")))
        .or_else(|| parse_rep(el_prop_tr.and_then(|p| p.get("repeat"))))
        .or_else(|| parse_rep(element_tr.and_then(|t| t.get("repeat"))))
        .unwrap_or(0.0);

    let ease = prop_tr
        .as_ref()
        .and_then(|p| p.get("ease"))
        .and_then(jsval_to_ease)
        .or_else(|| eff_tr.get("ease").and_then(jsval_to_ease))
        .or_else(|| {
            el_prop_tr
                .and_then(|p| p.get("ease"))
                .and_then(jsval_to_ease)
        })
        .or_else(|| {
            element_tr
                .and_then(|t| t.get("ease"))
                .and_then(jsval_to_ease)
        });

    StepPropTiming {
        delay,
        duration,
        repeat,
        ease,
        eff_tr,
        prop_tr,
    }
}

pub fn scan_return_choreography<'a>(root: &'a JSXElement<'a>, env: &Env<'a>) -> Option<ReturnPlan> {
    let mut has_explicit_return = false;
    let mut max_fwd_end = 0.0f64;

    fn visit_el<'a>(
        el: &'a JSXElement<'a>,
        cur_env: &Env<'a>,
        has_ret: &mut bool,
        max_end: &mut f64,
    ) {
        let variants_val = get_jsx_attr_val(el, "variants", cur_env);
        let custom_val = get_jsx_attr_val(el, "custom", cur_env);
        let element_tr = get_jsx_attr_val(el, "transition", cur_env);
        if let Some(v_obj) = variants_val.as_obj() {
            let n_raw = v_obj
                .get("normal")
                .or_else(|| v_obj.get("initial"))
                .or_else(|| v_obj.get("rest"));
            let a_raw = v_obj
                .get("animate")
                .or_else(|| v_obj.get("hover"))
                .or_else(|| v_obj.get("active"));
            if let (Some(nr), Some(ar)) = (n_raw, a_raw) {
                let n_val = call_val(nr, &custom_val);
                let a_val = call_val(ar, &custom_val);
                if let (Some(n_obj), Some(a_obj)) = (n_val.as_obj(), a_val.as_obj()) {
                    for (k, v) in n_obj.iter() {
                        if k != "transition" && v.as_arr().is_some_and(|a| a.len() >= 2) {
                            *has_ret = true;
                        }
                    }
                    let tr = resolve_transition("x", Some(a_obj), element_tr.as_obj());
                    if !tr.repeat.is_infinite() && !(tr.repeat > 0.0) {
                        *max_end = max_end.max(tr.delay + tr.duration.max(0.12));
                    }
                }
            }
        }
        for c in &el.children {
            visit_child(c, cur_env, has_ret, max_end);
        }
    }

    fn visit_child<'a>(
        ch: &'a JSXChild<'a>,
        cur_env: &Env<'a>,
        has_ret: &mut bool,
        max_end: &mut f64,
    ) {
        match ch {
            JSXChild::Element(el) => visit_el(el, cur_env, has_ret, max_end),
            JSXChild::Fragment(f) => {
                for c in &f.children {
                    visit_child(c, cur_env, has_ret, max_end);
                }
            }
            JSXChild::ExpressionContainer(c) => {
                if let Some(e) = unwrap_jsx_expr(&c.expression) {
                    visit_expr(e, cur_env, has_ret, max_end);
                }
            }
            _ => {}
        }
    }

    fn visit_expr<'a>(
        expr: &'a Expression<'a>,
        cur_env: &Env<'a>,
        has_ret: &mut bool,
        max_end: &mut f64,
    ) {
        match expr {
            Expression::JSXElement(el) => visit_el(el, cur_env, has_ret, max_end),
            Expression::JSXFragment(f) => {
                for c in &f.children {
                    visit_child(c, cur_env, has_ret, max_end);
                }
            }
            Expression::ParenthesizedExpression(p) => {
                visit_expr(&p.expression, cur_env, has_ret, max_end);
            }
            Expression::CallExpression(c) => {
                if let Expression::StaticMemberExpression(m) = &c.callee
                    && m.property.name == "map"
                    && let Some(cb) = c.arguments.first().and_then(|a| a.as_expression())
                    && let JsVal::Arr(arr) = eval_expr(&m.object, cur_env)
                    && let Some((p0, p1, body)) = extract_map_cb_body(cb)
                {
                    for (i, item) in arr.iter().enumerate() {
                        let mut item_env = cur_env.clone();
                        if let Some(n0) = p0 {
                            item_env.insert(n0.to_string(), item.clone());
                        }
                        if let Some(n1) = p1 {
                            item_env.insert(n1.to_string(), JsVal::Num(i as f64));
                        }
                        visit_expr(body, &item_env, has_ret, max_end);
                    }
                }
            }
            Expression::ConditionalExpression(c) => {
                let branch = if eval_expr(&c.test, cur_env).is_truthy() {
                    &c.consequent
                } else {
                    &c.alternate
                };
                visit_expr(branch, cur_env, has_ret, max_end);
            }
            Expression::LogicalExpression(l) if l.operator == LogicalOperator::And => {
                if eval_expr(&l.left, cur_env).is_truthy() {
                    visit_expr(&l.right, cur_env, has_ret, max_end);
                }
            }
            _ => {}
        }
    }

    visit_el(root, env, &mut has_explicit_return, &mut max_fwd_end);
    if !has_explicit_return || max_fwd_end <= 0.0 {
        return None;
    }
    Some(ReturnPlan {
        ret_start: max_fwd_end + 0.25,
    })
}

fn compute_step_end_time<'a>(
    step: &ChoreographyStep<'a>,
    svg_node: &'a JSXElement<'a>,
    env: &Env<'a>,
    controllers: &HashSet<String>,
) -> f64 {
    let mut max_end = 0.0f64;
    let mut matched = false;

    #[allow(clippy::too_many_arguments)]
    fn visit_el<'a>(
        el: &'a JSXElement<'a>,
        cur_env: &Env<'a>,
        inherited_ctrl: Option<&str>,
        parent_stagger: Option<StaggerConfig>,
        stagger_idx: isize,
        stagger_total: usize,
        step: &ChoreographyStep<'a>,
        controllers: &HashSet<String>,
        max_end: &mut f64,
        matched: &mut bool,
    ) {
        let own_ctrl = get_ctrl_binding_name(el, Some(controllers));
        let active_ctrl = own_ctrl.as_deref().or(inherited_ctrl);
        let variants_val = get_jsx_attr_val(el, "variants", cur_env);
        let custom_val = get_jsx_attr_val(el, "custom", cur_env);
        let element_tr = get_jsx_attr_val(el, "transition", cur_env);

        let mut child_stagger_cfg = None;
        if active_ctrl == Some(step.ctrl.as_str()) {
            let target_val = match &step.kind {
                StepKind::Variant(v_name) => {
                    if let Some(v_obj) = variants_val.as_obj()
                        && let Some(raw) = v_obj.get(v_name)
                    {
                        child_stagger_cfg = get_stage_stagger_config(v_obj, v_name, &custom_val);
                        Some(call_val(raw, &custom_val))
                    } else {
                        None
                    }
                }
                StepKind::InlineFn(fn_wrap) if own_ctrl.as_deref() == Some(step.ctrl.as_str()) => {
                    Some(call_val(&JsVal::Fn(Box::new(fn_wrap.clone())), &custom_val))
                }
                _ => None,
            };
            if let Some(target_obj) = target_val.as_ref().and_then(JsVal::as_obj) {
                let anim_keys: Vec<&str> = target_obj
                    .keys()
                    .filter(|&k| {
                        !matches!(
                            k,
                            "transition" | "transformOrigin" | "transformBox" | "originX" | "originY"
                        )
                    })
                    .collect();
                if !anim_keys.is_empty() {
                    *matched = true;
                    let mut st_delay = 0.0;
                    if let Some(cfg) = parent_stagger
                        && stagger_idx >= 0
                    {
                        let idx = if cfg.stagger_direction < 0.0 {
                            (stagger_total as isize - 1 - stagger_idx).max(0) as usize
                        } else {
                            stagger_idx as usize
                        };
                        st_delay = cfg.delay_children + idx as f64 * cfg.stagger_children;
                    }
                    for pk in anim_keys {
                        let t = resolve_step_prop_timing(
                            Some(target_obj),
                            step.transition_override.as_ref(),
                            element_tr.as_obj(),
                            pk,
                            0.3,
                        );
                        let plays = if t.repeat.is_infinite() {
                            1.0
                        } else if t.repeat > 0.0 {
                            t.repeat + 1.0
                        } else {
                            1.0
                        };
                        *max_end = max_end.max(st_delay + t.delay + t.duration * plays);
                    }
                }
            }
        }

        let expanded = expand_jsx_children(&el.children, cur_env);
        let total = if child_stagger_cfg.is_some() {
            expanded
                .iter()
                .filter(|item| inherits_parent_stagger(&item.node, Some(controllers), active_ctrl))
                .count()
        } else {
            0
        };
        let mut m_cursor = 0isize;
        for item in &expanded {
            let is_mot = child_stagger_cfg.is_some()
                && inherits_parent_stagger(&item.node, Some(controllers), active_ctrl);
            let idx = if is_mot {
                let cur = m_cursor;
                m_cursor += 1;
                cur
            } else {
                -1
            };
            visit_expanded(
                &item.node,
                &item.env,
                active_ctrl,
                if is_mot { child_stagger_cfg } else { None },
                idx,
                total,
                step,
                controllers,
                max_end,
                matched,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn visit_expanded<'a>(
        node: &'a ExpandedNode<'a>,
        cur_env: &Env<'a>,
        inherited_ctrl: Option<&str>,
        parent_stagger: Option<StaggerConfig>,
        stagger_idx: isize,
        stagger_total: usize,
        step: &ChoreographyStep<'a>,
        controllers: &HashSet<String>,
        max_end: &mut f64,
        matched: &mut bool,
    ) {
        match node {
            ExpandedNode::Child(JSXChild::Element(el)) => visit_el(
                el,
                cur_env,
                inherited_ctrl,
                parent_stagger,
                stagger_idx,
                stagger_total,
                step,
                controllers,
                max_end,
                matched,
            ),
            ExpandedNode::Child(JSXChild::ExpressionContainer(c)) => {
                if let Some(e) = unwrap_jsx_expr(&c.expression) {
                    visit_expr(
                        e,
                        cur_env,
                        inherited_ctrl,
                        parent_stagger,
                        stagger_idx,
                        stagger_total,
                        step,
                        controllers,
                        max_end,
                        matched,
                    );
                }
            }
            ExpandedNode::Expr(e) => visit_expr(
                e,
                cur_env,
                inherited_ctrl,
                parent_stagger,
                stagger_idx,
                stagger_total,
                step,
                controllers,
                max_end,
                matched,
            ),
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn visit_expr<'a>(
        expr: &'a Expression<'a>,
        cur_env: &Env<'a>,
        inherited_ctrl: Option<&str>,
        parent_stagger: Option<StaggerConfig>,
        stagger_idx: isize,
        stagger_total: usize,
        step: &ChoreographyStep<'a>,
        controllers: &HashSet<String>,
        max_end: &mut f64,
        matched: &mut bool,
    ) {
        match expr {
            Expression::JSXElement(el) => visit_el(
                el,
                cur_env,
                inherited_ctrl,
                parent_stagger,
                stagger_idx,
                stagger_total,
                step,
                controllers,
                max_end,
                matched,
            ),
            Expression::ParenthesizedExpression(p) => visit_expr(
                &p.expression,
                cur_env,
                inherited_ctrl,
                parent_stagger,
                stagger_idx,
                stagger_total,
                step,
                controllers,
                max_end,
                matched,
            ),
            Expression::ConditionalExpression(c) => {
                let branch = if eval_expr(&c.test, cur_env).is_truthy() {
                    &c.consequent
                } else {
                    &c.alternate
                };
                visit_expr(
                    branch,
                    cur_env,
                    inherited_ctrl,
                    parent_stagger,
                    stagger_idx,
                    stagger_total,
                    step,
                    controllers,
                    max_end,
                    matched,
                );
            }
            Expression::LogicalExpression(l) if l.operator == LogicalOperator::And => {
                if eval_expr(&l.left, cur_env).is_truthy() {
                    visit_expr(
                        &l.right,
                        cur_env,
                        inherited_ctrl,
                        parent_stagger,
                        stagger_idx,
                        stagger_total,
                        step,
                        controllers,
                        max_end,
                        matched,
                    );
                }
            }
            _ => {}
        }
    }

    visit_el(
        svg_node,
        env,
        None,
        None,
        -1,
        0,
        step,
        controllers,
        &mut max_end,
        &mut matched,
    );
    if matched { max_end } else { 0.0 }
}

enum FnRef<'a> {
    Node(FnNode<'a>),
    Name(String),
}

struct ScanState<'a> {
    controllers: HashSet<String>,
    local_fns: HashMap<String, FnNode<'a>>,
    hover_state: Option<HoverState>,
    start_fn: Option<FnRef<'a>>,
    stop_fn: Option<FnRef<'a>>,
    enter_fn: Option<FnNode<'a>>,
    leave_fn: Option<FnNode<'a>>,
    effect_fns: Vec<FnNode<'a>>,
}

fn scan_ast_for_hooks<'a>(stmts: &'a [Statement<'a>], env: &Env<'a>, st: &mut ScanState<'a>) {
    for stmt in stmts {
        scan_stmt(stmt, env, st);
    }
}

fn scan_stmt<'a>(stmt: &'a Statement<'a>, env: &Env<'a>, st: &mut ScanState<'a>) {
    match stmt {
        Statement::VariableDeclaration(vd) => scan_vardecl(vd, env, st),
        Statement::FunctionDeclaration(f) => {
            if let Some(b) = &f.body {
                scan_ast_for_hooks(&b.statements, env, st);
            }
        }
        Statement::ExportDeclaration(e) => match &e.declaration {
            Declaration::VariableDeclaration(vd) => scan_vardecl(vd, env, st),
            Declaration::FunctionDeclaration(f) => {
                if let Some(b) = &f.body {
                    scan_ast_for_hooks(&b.statements, env, st);
                }
            }
            _ => {}
        },
        Statement::ExportDefaultDeclaration(e) => match &e.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                if let Some(b) = &f.body {
                    scan_ast_for_hooks(&b.statements, env, st);
                }
            }
            other => {
                if let Some(expr) = other.as_expression() {
                    scan_expr(expr, env, st);
                }
            }
        },
        Statement::BlockStatement(b) => scan_ast_for_hooks(&b.body, env, st),
        Statement::IfStatement(i) => {
            scan_stmt(&i.consequent, env, st);
            if let Some(alt) = &i.alternate {
                scan_stmt(alt, env, st);
            }
        }
        Statement::ExpressionStatement(e) => scan_expr(&e.expression, env, st),
        Statement::ReturnStatement(r) => {
            if let Some(arg) = &r.argument {
                scan_expr(arg, env, st);
            }
        }
        Statement::TryStatement(t) => {
            scan_ast_for_hooks(&t.block.body, env, st);
            if let Some(h) = &t.handler {
                scan_ast_for_hooks(&h.body.body, env, st);
            }
        }
        _ => {}
    }
}

fn scan_vardecl<'a>(
    vd: &'a oxc_ast::ast::VariableDeclaration<'a>,
    env: &Env<'a>,
    st: &mut ScanState<'a>,
) {
    for d in &vd.declarations {
        if let Some(init) = &d.init {
            match &d.id {
                BindingPattern::BindingIdentifier(id) => {
                    if let Expression::CallExpression(call) = init
                        && let Expression::Identifier(callee) = &call.callee
                        && callee.name == "useAnimation"
                    {
                        st.controllers.insert(id.name.to_string());
                    }
                    if let Some(fn_node) = unwrap_fn_node(init) {
                        st.local_fns.insert(id.name.to_string(), fn_node);
                        if id.name == "handleMouseEnter" {
                            st.enter_fn = Some(fn_node);
                        }
                        if id.name == "handleMouseLeave" {
                            st.leave_fn = Some(fn_node);
                        }
                    }
                }
                BindingPattern::ArrayPattern(ap) => {
                    if ap.elements.len() >= 2
                        && let (
                            oxc_ast::ast::ArrayPatternElement::BindingIdentifier(v_id),
                            oxc_ast::ast::ArrayPatternElement::BindingIdentifier(s_id),
                        ) = (&ap.elements[0], &ap.elements[1])
                        && let Expression::CallExpression(call) = init
                        && let Expression::Identifier(callee) = &call.callee
                        && callee.name == "useState"
                        && let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression())
                        && matches!(eval_expr(arg0, env), JsVal::Bool(false))
                    {
                        st.hover_state = Some(HoverState {
                            var_name: v_id.name.to_string(),
                            setter_name: s_id.name.to_string(),
                        });
                    }
                }
                _ => {}
            }
            scan_expr(init, env, st);
        }
    }
}

fn scan_expr<'a>(expr: &'a Expression<'a>, env: &Env<'a>, st: &mut ScanState<'a>) {
    match expr {
        Expression::CallExpression(call) => {
            if let Expression::Identifier(callee) = &call.callee
                && callee.name == "useEffect"
                && let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression())
                && let Some(fn_node) = unwrap_fn_node(arg0)
            {
                st.effect_fns.push(fn_node);
            }
            scan_expr(&call.callee, env, st);
            for arg in &call.arguments {
                if let Some(e) = arg.as_expression() {
                    scan_expr(e, env, st);
                }
            }
        }
        Expression::ObjectExpression(obj) => {
            for prop in &obj.properties {
                if let ObjectPropertyKind::ObjectProperty(p) = prop {
                    if let PropertyKey::StaticIdentifier(id) = &p.key {
                        if id.name == "startAnimation" {
                            if let Some(fn_node) = unwrap_fn_node(&p.value) {
                                st.start_fn = Some(FnRef::Node(fn_node));
                            } else if let Expression::Identifier(ref_id) = &p.value {
                                st.start_fn = Some(FnRef::Name(ref_id.name.to_string()));
                            }
                        } else if id.name == "stopAnimation" {
                            if let Some(fn_node) = unwrap_fn_node(&p.value) {
                                st.stop_fn = Some(FnRef::Node(fn_node));
                            } else if let Expression::Identifier(ref_id) = &p.value {
                                st.stop_fn = Some(FnRef::Name(ref_id.name.to_string()));
                            }
                        }
                    }
                    scan_expr(&p.value, env, st);
                }
            }
        }
        Expression::ArrowFunctionExpression(f) => match &f.body {
            ArrowFunctionBody::FunctionBody(b) => scan_ast_for_hooks(&b.statements, env, st),
            other => {
                if let Some(e) = other.as_expression() {
                    scan_expr(e, env, st);
                }
            }
        },
        Expression::FunctionExpression(f) => {
            if let Some(b) = &f.body {
                scan_ast_for_hooks(&b.statements, env, st);
            }
        }
        Expression::ParenthesizedExpression(p) => scan_expr(&p.expression, env, st),
        Expression::TSAsExpression(t) => scan_expr(&t.expression, env, st),
        Expression::TSSatisfiesExpression(t) => scan_expr(&t.expression, env, st),
        Expression::ArrayExpression(a) => {
            for el in &a.elements {
                if let Some(e) = el.as_expression() {
                    scan_expr(e, env, st);
                }
            }
        }
        _ => {}
    }
}

fn collect_stop_calls_fn<'a>(
    fn_node: FnNode<'a>,
    env: &Env<'a>,
    controllers: &HashSet<String>,
    local_fns: &HashMap<String, FnNode<'a>>,
    stop_variants: &mut HashMap<String, String>,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    match fn_node {
        FnNode::Arrow(f) => match &f.body {
            ArrowFunctionBody::FunctionBody(b) => {
                for s in &b.statements {
                    collect_stop_stmt(s, env, controllers, local_fns, stop_variants, depth);
                }
            }
            other => {
                if let Some(e) = other.as_expression() {
                    collect_stop_expr(e, env, controllers, local_fns, stop_variants, depth);
                }
            }
        },
        FnNode::Func(f) => {
            if let Some(b) = &f.body {
                for s in &b.statements {
                    collect_stop_stmt(s, env, controllers, local_fns, stop_variants, depth);
                }
            }
        }
    }
}

fn collect_stop_stmt<'a>(
    stmt: &'a Statement<'a>,
    env: &Env<'a>,
    controllers: &HashSet<String>,
    local_fns: &HashMap<String, FnNode<'a>>,
    stop_variants: &mut HashMap<String, String>,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    match stmt {
        Statement::ExpressionStatement(e) => {
            collect_stop_expr(&e.expression, env, controllers, local_fns, stop_variants, depth)
        }
        Statement::ReturnStatement(r) => {
            if let Some(e) = &r.argument {
                collect_stop_expr(e, env, controllers, local_fns, stop_variants, depth);
            }
        }
        Statement::BlockStatement(b) => {
            for s in &b.body {
                collect_stop_stmt(s, env, controllers, local_fns, stop_variants, depth);
            }
        }
        Statement::IfStatement(i) => {
            collect_stop_stmt(&i.consequent, env, controllers, local_fns, stop_variants, depth);
            if let Some(alt) = &i.alternate {
                collect_stop_stmt(alt, env, controllers, local_fns, stop_variants, depth);
            }
        }
        Statement::TryStatement(t) => {
            for s in &t.block.body {
                collect_stop_stmt(s, env, controllers, local_fns, stop_variants, depth);
            }
        }
        Statement::VariableDeclaration(vd) => {
            for d in &vd.declarations {
                if let Some(init) = &d.init {
                    collect_stop_expr(init, env, controllers, local_fns, stop_variants, depth);
                }
            }
        }
        _ => {}
    }
}

fn collect_stop_expr<'a>(
    expr: &'a Expression<'a>,
    env: &Env<'a>,
    controllers: &HashSet<String>,
    local_fns: &HashMap<String, FnNode<'a>>,
    stop_variants: &mut HashMap<String, String>,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    match expr {
        Expression::AwaitExpression(a) => {
            collect_stop_expr(&a.argument, env, controllers, local_fns, stop_variants, depth)
        }
        Expression::ParenthesizedExpression(p) => {
            collect_stop_expr(&p.expression, env, controllers, local_fns, stop_variants, depth)
        }
        Expression::CallExpression(call) => {
            if let Expression::StaticMemberExpression(m) = &call.callee
                && let Expression::Identifier(obj) = &m.object
                && m.property.name == "start"
                && controllers.contains(obj.name.as_str())
                && let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression())
                && let JsVal::Str(v_name) = eval_expr(arg0, env)
            {
                stop_variants
                    .entry(obj.name.to_string())
                    .or_insert(v_name);
            } else if let Expression::Identifier(id) = &call.callee
                && let Some(&helper) = local_fns.get(id.name.as_str())
            {
                collect_stop_calls_fn(
                    helper,
                    env,
                    controllers,
                    local_fns,
                    stop_variants,
                    depth + 1,
                );
            }
            collect_stop_expr(&call.callee, env, controllers, local_fns, stop_variants, depth);
            for a in &call.arguments {
                if let Some(e) = a.as_expression() {
                    collect_stop_expr(e, env, controllers, local_fns, stop_variants, depth);
                }
            }
        }
        Expression::ArrayExpression(arr) => {
            for el in &arr.elements {
                if let Some(e) = el.as_expression() {
                    collect_stop_expr(e, env, controllers, local_fns, stop_variants, depth);
                }
            }
        }
        Expression::ArrowFunctionExpression(f) => {
            collect_stop_calls_fn(
                FnNode::Arrow(f),
                env,
                controllers,
                local_fns,
                stop_variants,
                depth,
            );
        }
        Expression::FunctionExpression(f) => {
            collect_stop_calls_fn(
                FnNode::Func(f),
                env,
                controllers,
                local_fns,
                stop_variants,
                depth,
            );
        }
        _ => {}
    }
}

pub fn extract_choreography<'a>(
    stmts: &'a [Statement<'a>],
    svg_node: &'a JSXElement<'a>,
    env: &Env<'a>,
) -> Choreography<'a> {
    let mut scan_st = ScanState {
        controllers: HashSet::new(),
        local_fns: HashMap::new(),
        hover_state: None,
        start_fn: None,
        stop_fn: None,
        enter_fn: None,
        leave_fn: None,
        effect_fns: Vec::new(),
    };
    scan_ast_for_hooks(stmts, env, &mut scan_st);

    let start_fn_node = scan_st.start_fn.and_then(|r| match r {
        FnRef::Node(n) => Some(n),
        FnRef::Name(name) => scan_st.local_fns.get(&name).copied(),
    });
    let stop_fn_node = scan_st.stop_fn.and_then(|r| match r {
        FnRef::Node(n) => Some(n),
        FnRef::Name(name) => scan_st.local_fns.get(&name).copied(),
    });

    let mut stop_variants: HashMap<String, String> = HashMap::new();
    if let Some(sf) = stop_fn_node {
        collect_stop_calls_fn(
            sf,
            env,
            &scan_st.controllers,
            &scan_st.local_fns,
            &mut stop_variants,
            0,
        );
    } else if let Some(lf) = scan_st.leave_fn {
        collect_stop_calls_fn(
            lf,
            env,
            &scan_st.controllers,
            &scan_st.local_fns,
            &mut stop_variants,
            0,
        );
    }

    struct ExecCtx<'a, 'b> {
        svg_node: &'a JSXElement<'a>,
        env: &'b Env<'a>,
        controllers: &'b HashSet<String>,
        local_fns: &'b HashMap<String, FnNode<'a>>,
        hover_state: Option<&'b HoverState>,
        stop_variants: &'b HashMap<String, String>,
        plans_by_ctrl: HashMap<String, CtrlPlan<'a>>,
        hover_triggered: bool,
    }

    impl<'a, 'b> ExecCtx<'a, 'b> {
        fn push_step(&mut self, step: ChoreographyStep<'a>) {
            let plan = self
                .plans_by_ctrl
                .entry(step.ctrl.clone())
                .or_insert_with(|| CtrlPlan {
                    stop_variant: self.stop_variants.get(&step.ctrl).cloned(),
                    steps: Vec::new(),
                });
            plan.steps.push(step);
        }

        fn exec_fn_body(
            &mut self,
            fn_node: FnNode<'a>,
            start_time: f64,
            depth: usize,
            outer_scope: &HashMap<String, FnNode<'a>>,
        ) -> f64 {
            if depth > 8 {
                return 0.0;
            }
            match fn_node {
                FnNode::Arrow(f) => match &f.body {
                    ArrowFunctionBody::FunctionBody(b) => {
                        self.exec_stmts(&b.statements, start_time, depth, outer_scope)
                    }
                    other => match other.as_expression() {
                        Some(Expression::AwaitExpression(a)) => {
                            self.exec_call_expr(&a.argument, start_time, true, depth, outer_scope)
                        }
                        Some(e) => self.exec_call_expr(e, start_time, true, depth, outer_scope),
                        None => 0.0,
                    },
                },
                FnNode::Func(f) => match &f.body {
                    Some(b) => self.exec_stmts(&b.statements, start_time, depth, outer_scope),
                    None => 0.0,
                },
            }
        }

        fn exec_stmts(
            &mut self,
            stmts: &'a [Statement<'a>],
            start_time: f64,
            depth: usize,
            outer_scope: &HashMap<String, FnNode<'a>>,
        ) -> f64 {
            if depth > 8 {
                return 0.0;
            }
            let mut local_scope = outer_scope.clone();
            let mut cursor = start_time;
            for stmt in stmts {
                match stmt {
                    Statement::VariableDeclaration(vd) => {
                        for d in &vd.declarations {
                            if let BindingPattern::BindingIdentifier(id) = &d.id
                                && let Some(init) = &d.init
                                && let Some(fn_node) = unwrap_fn_node(init)
                            {
                                local_scope.insert(id.name.to_string(), fn_node);
                            }
                        }
                    }
                    Statement::ExpressionStatement(e) => match &e.expression {
                        Expression::AwaitExpression(a) => {
                            cursor +=
                                self.exec_call_expr(&a.argument, cursor, true, depth, &local_scope);
                        }
                        Expression::AssignmentExpression(asgn) => {
                            if matches!(asgn.right, Expression::CallExpression(_)) {
                                self.exec_call_expr(
                                    &asgn.right,
                                    cursor,
                                    false,
                                    depth,
                                    &local_scope,
                                );
                            }
                        }
                        other => {
                            cursor +=
                                self.exec_call_expr(other, cursor, false, depth, &local_scope);
                        }
                    },
                    Statement::ReturnStatement(r) => {
                        if let Some(arg) = &r.argument {
                            match arg {
                                Expression::AwaitExpression(a) => {
                                    cursor += self.exec_call_expr(
                                        &a.argument,
                                        cursor,
                                        true,
                                        depth,
                                        &local_scope,
                                    );
                                }
                                other => {
                                    cursor += self.exec_call_expr(
                                        other,
                                        cursor,
                                        false,
                                        depth,
                                        &local_scope,
                                    );
                                }
                            }
                        }
                    }
                    Statement::TryStatement(t) => {
                        cursor += self.exec_stmts(&t.block.body, cursor, depth + 1, &local_scope);
                    }
                    Statement::BlockStatement(b) => {
                        cursor += self.exec_stmts(&b.body, cursor, depth + 1, &local_scope);
                    }
                    Statement::IfStatement(i) => {
                        let is_hover_check = self.hover_state.is_some_and(|hs| {
                            matches!(&i.test, Expression::Identifier(id) if id.name.as_str() == hs.var_name)
                        });
                        let is_ctrl_ident = |name: &str| {
                            let low = name.to_ascii_lowercase();
                            low.contains("iscontrolled") || low.contains("isrefcontrolled")
                        };
                        let is_ctrl_guard = matches!(
                            &i.test,
                            Expression::StaticMemberExpression(m)
                                if matches!(&m.object, Expression::Identifier(id) if is_ctrl_ident(id.name.as_str()))
                        );
                        let is_neg_ctrl_guard = matches!(
                            &i.test,
                            Expression::UnaryExpression(u)
                                if u.operator == UnaryOperator::LogicalNot
                                    && matches!(
                                        &u.argument,
                                        Expression::StaticMemberExpression(m)
                                            if matches!(&m.object, Expression::Identifier(id) if is_ctrl_ident(id.name.as_str()))
                                    )
                        );
                        if is_hover_check || is_neg_ctrl_guard {
                            cursor += self.exec_stmt(&i.consequent, cursor, depth + 1, &local_scope);
                        } else if is_ctrl_guard
                            && let Some(alt) = &i.alternate
                        {
                            cursor += self.exec_stmt(alt, cursor, depth + 1, &local_scope);
                        }
                    }
                    _ => {}
                }
            }
            cursor - start_time
        }

        fn exec_stmt(
            &mut self,
            stmt: &'a Statement<'a>,
            start_time: f64,
            depth: usize,
            outer_scope: &HashMap<String, FnNode<'a>>,
        ) -> f64 {
            match stmt {
                Statement::BlockStatement(b) => {
                    self.exec_stmts(&b.body, start_time, depth, outer_scope)
                }
                other => self.exec_stmts(std::slice::from_ref(other), start_time, depth, outer_scope),
            }
        }

        fn exec_call_expr(
            &mut self,
            expr: &'a Expression<'a>,
            base_time: f64,
            awaited: bool,
            depth: usize,
            local_scope: &HashMap<String, FnNode<'a>>,
        ) -> f64 {
            if depth > 8 {
                return 0.0;
            }
            let Expression::CallExpression(call) = expr else {
                return 0.0;
            };
            // `.catch(...)`
            if let Expression::StaticMemberExpression(m) = &call.callee
                && m.property.name == "catch"
            {
                return self.exec_call_expr(&m.object, base_time, awaited, depth, local_scope);
            }
            // `.then(() => ...)`
            if let Expression::StaticMemberExpression(m) = &call.callee
                && m.property.name == "then"
                && let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression())
            {
                let first_dur =
                    self.exec_call_expr(&m.object, base_time, true, depth, local_scope);
                if let Some(cb) = unwrap_fn_node(arg0) {
                    let after_dur =
                        self.exec_fn_body(cb, base_time + first_dur, depth + 1, local_scope);
                    return first_dur + after_dur;
                }
                return first_dur;
            }
            // `Promise.all([...])`
            if let Expression::StaticMemberExpression(m) = &call.callee
                && let Expression::Identifier(obj) = &m.object
                && obj.name == "Promise"
                && m.property.name == "all"
                && let Some(Expression::ArrayExpression(arr)) =
                    call.arguments.first().and_then(|a| a.as_expression())
            {
                let mut max_branch = 0.0f64;
                for el in &arr.elements {
                    if let Some(e) = el.as_expression() {
                        let d = self.exec_call_expr(e, base_time, true, depth + 1, local_scope);
                        if d > max_branch {
                            max_branch = d;
                        }
                    }
                }
                return if awaited { max_branch } else { 0.0 };
            }
            // `setTimeout(() => ..., ms)`
            if let Expression::Identifier(id) = &call.callee
                && id.name == "setTimeout"
                && call.arguments.len() >= 2
                && let (Some(a0), Some(a1)) = (
                    call.arguments[0].as_expression(),
                    call.arguments[1].as_expression(),
                )
            {
                if let (Some(cb), Some(ms)) =
                    (unwrap_fn_node(a0), eval_expr(a1, self.env).as_num())
                    && ms >= 0.0
                {
                    self.exec_fn_body(cb, base_time + ms / 1000.0, depth + 1, local_scope);
                }
                return 0.0;
            }
            // `setIsHovered(true)`
            if let Some(hs) = self.hover_state
                && let Expression::Identifier(id) = &call.callee
                && id.name.as_str() == hs.setter_name
                && let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression())
            {
                if matches!(eval_expr(arg0, self.env), JsVal::Bool(true)) {
                    self.hover_triggered = true;
                }
                return 0.0;
            }
            // `ctrl.start(arg0, arg1?)`
            if let Expression::StaticMemberExpression(m) = &call.callee
                && let Expression::Identifier(obj) = &m.object
                && m.property.name == "start"
                && self.controllers.contains(obj.name.as_str())
                && let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression())
            {
                let tr_override = call
                    .arguments
                    .get(1)
                    .and_then(|a| a.as_expression())
                    .and_then(|e| eval_expr(e, self.env).as_obj().cloned());
                let step = match arg0 {
                    Expression::ArrowFunctionExpression(f) => Some(ChoreographyStep {
                        ctrl: obj.name.to_string(),
                        kind: StepKind::InlineFn(FnWrap {
                            node: FnNode::Arrow(f),
                            env: self.env.clone(),
                        }),
                        transition_override: tr_override,
                        start_offset: base_time,
                    }),
                    Expression::FunctionExpression(f) => Some(ChoreographyStep {
                        ctrl: obj.name.to_string(),
                        kind: StepKind::InlineFn(FnWrap {
                            node: FnNode::Func(f),
                            env: self.env.clone(),
                        }),
                        transition_override: tr_override,
                        start_offset: base_time,
                    }),
                    other => {
                        if let JsVal::Str(v_name) = eval_expr(other, self.env) {
                            Some(ChoreographyStep {
                                ctrl: obj.name.to_string(),
                                kind: StepKind::Variant(v_name),
                                transition_override: tr_override,
                                start_offset: base_time,
                            })
                        } else {
                            None
                        }
                    }
                };
                if let Some(st) = step {
                    let end_dur = if awaited {
                        compute_step_end_time(&st, self.svg_node, self.env, self.controllers)
                    } else {
                        0.0
                    };
                    self.push_step(st);
                    return end_dur;
                }
                return 0.0;
            }
            // Local helper function call
            if let Expression::Identifier(id) = &call.callee
                && let Some(&helper) = local_scope
                    .get(id.name.as_str())
                    .or_else(|| self.local_fns.get(id.name.as_str()))
            {
                let dur = self.exec_fn_body(helper, base_time, depth + 1, local_scope);
                return if awaited { dur } else { 0.0 };
            }
            0.0
        }
    }

    let mut ctx = ExecCtx {
        svg_node,
        env,
        controllers: &scan_st.controllers,
        local_fns: &scan_st.local_fns,
        hover_state: scan_st.hover_state.as_ref(),
        stop_variants: &stop_variants,
        plans_by_ctrl: HashMap::new(),
        hover_triggered: false,
    };

    if let Some(entry_fn) = start_fn_node.or(scan_st.enter_fn) {
        ctx.exec_fn_body(entry_fn, 0.0, 0, &scan_st.local_fns);
    }
    if ctx.hover_triggered && scan_st.hover_state.is_some() {
        for &eff in &scan_st.effect_fns {
            ctx.exec_fn_body(eff, 0.0, 0, &scan_st.local_fns);
        }
    }
    for (ctrl, v_name) in &stop_variants {
        ctx.plans_by_ctrl.entry(ctrl.clone()).or_insert_with(|| CtrlPlan {
            stop_variant: Some(v_name.clone()),
            steps: Vec::new(),
        });
    }

    let plans_by_ctrl = ctx.plans_by_ctrl;
    let hover_triggered = ctx.hover_triggered;
    let hover_state = if hover_triggered {
        scan_st.hover_state
    } else {
        None
    };

    Choreography {
        controllers: scan_st.controllers,
        hover_state,
        plans_by_ctrl,
    }
}

pub struct ResolvedStep<'a> {
    pub target: OrderedMap<JsVal<'a>>,
    pub transition_override: Option<OrderedMap<JsVal<'a>>>,
    pub start_offset: Option<f64>,
    pub stagger_delay: f64,
}

pub struct MergedAnimate<'a> {
    pub target: OrderedMap<JsVal<'a>>,
    pub rotate_origin_specs: Option<Vec<OrderedMap<JsVal<'a>>>>,
    pub extra_stages: Vec<OrderedMap<JsVal<'a>>>,
}

fn is_infinite_step(s: &ResolvedStep<'_>) -> bool {
    let Some(tr) = s.target.get("transition").and_then(JsVal::as_obj) else {
        return false;
    };
    let is_inf = |v: Option<&JsVal<'_>>| match v {
        Some(JsVal::Num(n)) => n.is_infinite(),
        Some(JsVal::Str(s)) => s == "Infinity",
        _ => false,
    };
    if is_inf(tr.get("repeat")) {
        return true;
    }
    tr.values()
        .any(|v| v.as_obj().is_some_and(|sub| is_inf(sub.get("repeat"))))
}

pub fn merge_timed_steps<'a>(
    resolved_steps: Vec<ResolvedStep<'a>>,
    normal_target: Option<&OrderedMap<JsVal<'a>>>,
    element_transition: Option<&OrderedMap<JsVal<'a>>>,
) -> Option<MergedAnimate<'a>> {
    if resolved_steps.is_empty() {
        return None;
    }
    if resolved_steps.len() == 1 {
        let s = resolved_steps.into_iter().next().unwrap();
        let total_delay = s.start_offset.unwrap_or(0.0) + s.stagger_delay;
        let mut target = s.target;
        if s.transition_override.is_some() || total_delay != 0.0 {
            let next_tr = merge_transition_override(
                target.get("transition").and_then(JsVal::as_obj),
                s.transition_override.as_ref(),
                total_delay,
            );
            target.insert("transition".into(), JsVal::Obj(next_tr));
        }
        return Some(MergedAnimate {
            target,
            rotate_origin_specs: None,
            extra_stages: Vec::new(),
        });
    }

    let mut extra_stages: Vec<OrderedMap<JsVal<'a>>> = Vec::new();
    let mut finite_steps: Vec<ResolvedStep<'a>> = Vec::new();
    let mut finite_touched_props: HashSet<String> = HashSet::new();

    for (i, s) in resolved_steps.into_iter().enumerate() {
        if i > 0 && is_infinite_step(&s) {
            let total_delay = s.start_offset.unwrap_or(0.0) + s.stagger_delay;
            let mut stage_target = s.target.clone();
            let keys: Vec<String> = stage_target.keys().map(String::from).collect();
            for pk in keys {
                if pk == "transition" {
                    continue;
                }
                if finite_touched_props.contains(&pk)
                    && stage_target.get(&pk).is_some_and(|v| v.as_arr().is_none())
                {
                    stage_target.remove(&pk);
                }
            }
            let next_tr = merge_transition_override(
                stage_target.get("transition").and_then(JsVal::as_obj),
                s.transition_override.as_ref(),
                total_delay,
            );
            stage_target.insert("transition".into(), JsVal::Obj(next_tr));
            extra_stages.push(stage_target);
        } else {
            for pk in s.target.keys() {
                if pk != "transition" {
                    finite_touched_props.insert(pk.to_string());
                }
            }
            finite_steps.push(s);
        }
    }

    if finite_steps.len() == 1 {
        let s = finite_steps.into_iter().next().unwrap();
        let total_delay = s.start_offset.unwrap_or(0.0) + s.stagger_delay;
        let mut target = s.target;
        if s.transition_override.is_some() || total_delay != 0.0 {
            let next_tr = merge_transition_override(
                target.get("transition").and_then(JsVal::as_obj),
                s.transition_override.as_ref(),
                total_delay,
            );
            target.insert("transition".into(), JsVal::Obj(next_tr));
        }
        return Some(MergedAnimate {
            target,
            rotate_origin_specs: None,
            extra_stages,
        });
    }

    let mut merged = OrderedMap::new();
    let mut prop_order: Vec<String> = Vec::new();
    let mut prop_seen: HashSet<String> = HashSet::new();
    const ORIGIN_KEYS: &[&str] = &["transformBox", "transformOrigin", "originX", "originY"];

    for s in &finite_steps {
        for (pk, pv) in s.target.iter() {
            if ORIGIN_KEYS.contains(&pk) {
                merged.insert(pk.to_string(), pv.clone());
            } else if pk != "transition" && prop_seen.insert(pk.to_string()) {
                prop_order.push(pk.to_string());
            }
        }
    }

    let empty_norm = OrderedMap::new();
    let norm_obj = normal_target.unwrap_or(&empty_norm);
    let mut prop_transitions = OrderedMap::new();
    let mut rotate_origin_specs_out: Option<Vec<OrderedMap<JsVal<'a>>>> = None;
    let has_explicit_offsets = finite_steps.iter().any(|s| s.start_offset.is_some());

    let copy_origin_keys = |dst: &mut OrderedMap<JsVal<'a>>, src: &OrderedMap<JsVal<'a>>| {
        for &k in ORIGIN_KEYS {
            if let Some(v) = src.get(k) {
                dst.insert(k.to_string(), v.clone());
            }
        }
    };

    for pk in prop_order {
        let mut keyframes: Vec<(f64, JsVal<'a>)> = Vec::new();
        let mut seg_eases: Vec<EaseSpec> = Vec::new();
        let mut rot_specs: Option<Vec<OrderedMap<JsVal<'a>>>> =
            if pk == "rotate" { Some(Vec::new()) } else { None };
        let mut cursor = 0.0f64;
        let mut cur_origin_spec = OrderedMap::new();
        copy_origin_keys(&mut cur_origin_spec, norm_obj);
        if let Some(nv) = norm_obj.get(&pk) {
            keyframes.push((0.0, scalar_rest(nv).clone()));
            if let Some(rs) = &mut rot_specs {
                rs.push(cur_origin_spec.clone());
            }
        }

        let last_step_idx = finite_steps.len() - 1;
        for (step_idx, s) in finite_steps.iter().enumerate() {
            copy_origin_keys(&mut cur_origin_spec, &s.target);
            let timing = resolve_step_prop_timing(
                Some(&s.target),
                s.transition_override.as_ref(),
                element_transition,
                &pk,
                0.35,
            );
            let raw_delay = timing.delay + s.stagger_delay;

            let Some(val) = s.target.get(&pk) else {
                if !has_explicit_offsets {
                    cursor += raw_delay + timing.duration;
                }
                continue;
            };

            let step_start = if has_explicit_offsets {
                cursor.max(s.start_offset.unwrap_or(0.0) + raw_delay)
            } else {
                cursor + raw_delay
            };
            let step_dur = timing.duration;

            if step_dur == 0.0 && val.as_arr().is_none() {
                if step_start == 0.0 && keyframes.len() == 1 && keyframes[0].0 == 0.0 {
                    keyframes[0] = (0.0, val.clone());
                    if let Some(rs) = &mut rot_specs {
                        rs[0] = cur_origin_spec.clone();
                    }
                } else {
                    if let Some((last_t, last_v)) = keyframes.last().cloned()
                        && step_start > last_t + 1e-4
                    {
                        keyframes.push((step_start, last_v));
                        seg_eases.push(EaseSpec::Name("linear".into()));
                        if let Some(rs) = &mut rot_specs {
                            rs.push(cur_origin_spec.clone());
                        }
                    }
                    keyframes.push((step_start, val.clone()));
                    if keyframes.len() > 1 {
                        seg_eases.push(EaseSpec::Name("linear".into()));
                    }
                    if let Some(rs) = &mut rot_specs {
                        rs.push(cur_origin_spec.clone());
                    }
                }
                cursor = step_start;
                continue;
            }

            if let Some(arr) = val.as_arr()
                && arr.len() >= 2
            {
                let raw_times = timing
                    .prop_tr
                    .as_ref()
                    .and_then(|p| p.get("times"))
                    .or_else(|| timing.eff_tr.get("times"))
                    .and_then(JsVal::as_arr)
                    .map(|a| a.iter().filter_map(JsVal::as_num).collect::<Vec<_>>());
                let step_times: Vec<f64> = match raw_times {
                    Some(ts) if ts.len() == arr.len() => ts,
                    _ => (0..arr.len())
                        .map(|i| i as f64 / (arr.len() - 1) as f64)
                        .collect(),
                };
                if step_start == 0.0 && keyframes.len() == 1 && keyframes[0].0 == 0.0 {
                    keyframes.clear();
                    if let Some(rs) = &mut rot_specs {
                        rs.clear();
                    }
                } else if let Some((last_t, last_v)) = keyframes.last().cloned()
                    && step_start > last_t + 1e-4
                {
                    keyframes.push((step_start, last_v));
                    seg_eases.push(EaseSpec::Name("linear".into()));
                    if let Some(rs) = &mut rot_specs {
                        rs.push(cur_origin_spec.clone());
                    }
                }
                for (vi, item) in arr.iter().enumerate() {
                    let t = step_start + step_times[vi] * step_dur;
                    if vi == 0
                        && let Some((last_t, last_v)) = keyframes.last()
                        && (last_t - t).abs() < 1e-4
                        && last_v.strict_eq(item)
                    {
                        continue;
                    }
                    if !keyframes.is_empty() {
                        seg_eases.push(if vi == 0 {
                            EaseSpec::Name("linear".into())
                        } else {
                            timing
                                .ease
                                .clone()
                                .unwrap_or_else(|| EaseSpec::Name("linear".into()))
                        });
                    }
                    keyframes.push((t, item.clone()));
                    if let Some(rs) = &mut rot_specs {
                        rs.push(cur_origin_spec.clone());
                    }
                }
                cursor = step_start + step_dur;
            } else {
                let target_scalar = match val.as_arr() {
                    Some(a) => a.first().cloned().unwrap_or(JsVal::Undefined),
                    None => val.clone(),
                };
                if step_idx == last_step_idx
                    && keyframes
                        .last()
                        .is_some_and(|(_, lv)| lv.strict_eq(&target_scalar))
                {
                    continue;
                }
                if keyframes.is_empty() {
                    keyframes.push((step_start, target_scalar));
                    if let Some(rs) = &mut rot_specs {
                        rs.push(cur_origin_spec.clone());
                    }
                    cursor = step_start + step_dur;
                } else {
                    if let Some((last_t, last_v)) = keyframes.last().cloned()
                        && step_start > last_t + 1e-4
                    {
                        keyframes.push((step_start, last_v));
                        seg_eases.push(EaseSpec::Name("linear".into()));
                        if let Some(rs) = &mut rot_specs {
                            rs.push(cur_origin_spec.clone());
                        }
                    }
                    cursor = step_start + step_dur;
                    keyframes.push((cursor, target_scalar));
                    seg_eases.push(
                        timing
                            .ease
                            .clone()
                            .unwrap_or_else(|| EaseSpec::Name("linear".into())),
                    );
                    if let Some(rs) = &mut rot_specs {
                        rs.push(cur_origin_spec.clone());
                    }
                }
            }
        }

        if keyframes.len() >= 2 {
            let total_dur = keyframes.last().unwrap().0.max(0.12);
            let uniq: HashSet<String> = keyframes.iter().map(|(_, v)| v.to_js_string()).collect();
            if uniq.len() <= 1 {
                continue;
            }
            merged.insert(
                pk.clone(),
                JsVal::Arr(keyframes.iter().map(|(_, v)| v.clone()).collect()),
            );
            if let Some(rs) = rot_specs
                && rs.len() == keyframes.len()
            {
                rotate_origin_specs_out = Some(rs);
            }
            let any_non_linear = seg_eases
                .iter()
                .any(|e| !matches!(e, EaseSpec::Name(s) if s == "linear"));
            let mut pt = OrderedMap::new();
            pt.insert("duration".into(), JsVal::Num(total_dur));
            pt.insert("delay".into(), JsVal::Num(0.0));
            pt.insert(
                "times".into(),
                JsVal::Arr(
                    keyframes
                        .iter()
                        .map(|(t, _)| JsVal::Num(clamp01(t / total_dur)))
                        .collect(),
                ),
            );
            if any_non_linear {
                pt.insert("ease".into(), ease_to_jsval(&EaseSpec::List(seg_eases)));
            }
            prop_transitions.insert(pk, JsVal::Obj(pt));
        }
    }

    merged.insert("transition".into(), JsVal::Obj(prop_transitions));
    Some(MergedAnimate {
        target: merged,
        rotate_origin_specs: rotate_origin_specs_out,
        extra_stages,
    })
}
