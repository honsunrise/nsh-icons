use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;

use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, BinaryOperator, BindingPattern, Declaration,
    ExportDefaultDeclarationKind, Expression, Function, JSXChild, JSXElement, JSXElementName,
    JSXExpression, LogicalOperator, ObjectPropertyKind, PropertyKey, Statement, UnaryOperator,
};

#[derive(Clone, Debug)]
pub struct OrderedMap<V> {
    entries: Vec<(String, V)>,
}

impl<V> Default for OrderedMap<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<V> OrderedMap<V> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&self, key: &str) -> Option<&V> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }
    pub fn insert(&mut self, key: String, val: V) {
        if let Some((_, existing)) = self.entries.iter_mut().find(|(k, _)| k == &key) {
            *existing = val;
        } else {
            self.entries.push((key, val));
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<V> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(pos).1)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().map(|(_, v)| v)
    }
}

#[derive(Clone, Copy)]
pub enum FnNode<'a> {
    Arrow(&'a ArrowFunctionExpression<'a>),
    Func(&'a Function<'a>),
}

#[derive(Clone)]
pub struct FnWrap<'a> {
    pub node: FnNode<'a>,
    pub env: Env<'a>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    CubicBezier,
    MathAbs,
    MathCeil,
    MathCos,
    MathFloor,
    MathMax,
    MathMin,
    MathPow,
    MathRandom,
    MathRound,
    MathSin,
    MathSqrt,
}

#[derive(Clone)]
pub enum JsVal<'a> {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsVal<'a>>),
    Obj(OrderedMap<JsVal<'a>>),
    Fn(Box<FnWrap<'a>>),
    Builtin(Builtin),
}

#[derive(Clone)]
pub struct Env<'a> {
    pub vars: OrderedMap<JsVal<'a>>,
    pub prng_step: Rc<Cell<usize>>,
}

impl<'a> Env<'a> {
    pub fn get(&self, key: &str) -> Option<&JsVal<'a>> {
        self.vars.get(key)
    }
    pub fn insert(&mut self, key: String, val: JsVal<'a>) {
        self.vars.insert(key, val);
    }
    pub fn next_random(&self) -> f64 {
        let step = self.prng_step.get() + 1;
        self.prng_step.set(step);
        let frac = (step as f64 * 0.61803398875) % 1.0;
        js_round((0.15 + frac * 0.8) * 1000.0) / 1000.0
    }
}

pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

pub fn fmt_num(n: f64) -> String {
    if !n.is_finite() {
        return "0".to_string();
    }
    if n.abs() < 1e-4 {
        return "0".to_string();
    }
    let r = js_round(n * 1000.0) / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    if r.fract() == 0.0 && r.abs() < 1e15 {
        format!("{}", r as i64)
    } else {
        let s = format!("{r:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn parse_float_prefix(s: &str) -> Option<f64> {
    let s = s.trim_start();
    let bytes = s.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut has_digit = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        has_digit = true;
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            has_digit = true;
            i += 1;
        }
    }
    if !has_digit {
        return None;
    }
    let exp_start = i;
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let digit_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == digit_start {
            i = exp_start;
        }
    }
    s[..i].parse::<f64>().ok().filter(|v| v.is_finite())
}

pub fn parse_motion_num(val: &JsVal<'_>, span: f64, fallback: f64) -> f64 {
    match val {
        JsVal::Num(n) => {
            if n.is_finite() {
                *n
            } else {
                fallback
            }
        }
        JsVal::Str(s) => {
            let trimmed = s.trim().to_ascii_lowercase();
            if trimmed.ends_with('%') {
                return parse_float_prefix(&trimmed)
                    .map(|p| (p / 100.0) * span)
                    .unwrap_or(fallback);
            }
            if trimmed.ends_with("turn") {
                return parse_float_prefix(&trimmed)
                    .map(|p| p * 360.0)
                    .unwrap_or(fallback);
            }
            if trimmed.ends_with("rad") {
                return parse_float_prefix(&trimmed)
                    .map(|p| (p * 180.0) / PI)
                    .unwrap_or(fallback);
            }
            parse_float_prefix(&trimmed).unwrap_or(fallback)
        }
        _ => fallback,
    }
}

impl<'a> JsVal<'a> {
    pub fn is_undefined(&self) -> bool {
        matches!(self, JsVal::Undefined)
    }
    pub fn is_nullish(&self) -> bool {
        matches!(self, JsVal::Undefined | JsVal::Null)
    }
    pub fn is_truthy(&self) -> bool {
        match self {
            JsVal::Undefined | JsVal::Null => false,
            JsVal::Bool(b) => *b,
            JsVal::Num(n) => *n != 0.0 && !n.is_nan(),
            JsVal::Str(s) => !s.is_empty(),
            JsVal::Arr(_) | JsVal::Obj(_) | JsVal::Fn(_) | JsVal::Builtin(_) => true,
        }
    }
    pub fn as_num(&self) -> Option<f64> {
        match self {
            JsVal::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub fn as_obj(&self) -> Option<&OrderedMap<JsVal<'a>>> {
        match self {
            JsVal::Obj(m) => Some(m),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&[JsVal<'a>]> {
        match self {
            JsVal::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
    pub fn get_prop(&self, key: &str) -> Option<&JsVal<'a>> {
        match self {
            JsVal::Obj(m) => m.get(key),
            _ => None,
        }
    }
    pub fn to_js_string(&self) -> String {
        match self {
            JsVal::Undefined => "undefined".to_string(),
            JsVal::Null => "null".to_string(),
            JsVal::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            JsVal::Num(n) => {
                if n.is_nan() {
                    "NaN".to_string()
                } else if n.is_infinite() {
                    if n.is_sign_positive() {
                        "Infinity".to_string()
                    } else {
                        "-Infinity".to_string()
                    }
                } else if *n == 0.0 {
                    "0".to_string()
                } else if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            JsVal::Str(s) => s.clone(),
            JsVal::Arr(arr) => arr
                .iter()
                .map(|v| {
                    if v.is_nullish() {
                        String::new()
                    } else {
                        v.to_js_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(","),
            JsVal::Obj(_) => "[object Object]".to_string(),
            JsVal::Fn(_) | JsVal::Builtin(_) => "function".to_string(),
        }
    }
    pub fn strict_eq(&self, other: &JsVal<'a>) -> bool {
        match (self, other) {
            (JsVal::Undefined, JsVal::Undefined) => true,
            (JsVal::Null, JsVal::Null) => true,
            (JsVal::Bool(a), JsVal::Bool(b)) => a == b,
            (JsVal::Num(a), JsVal::Num(b)) => a == b,
            (JsVal::Str(a), JsVal::Str(b)) => a == b,
            _ => false,
        }
    }
    pub fn loose_eq(&self, other: &JsVal<'a>) -> bool {
        if self.strict_eq(other) {
            return true;
        }
        match (self, other) {
            (JsVal::Null, JsVal::Undefined) | (JsVal::Undefined, JsVal::Null) => true,
            (JsVal::Num(a), JsVal::Str(b)) => b.trim().parse::<f64>().ok() == Some(*a),
            (JsVal::Str(a), JsVal::Num(b)) => a.trim().parse::<f64>().ok() == Some(*b),
            (JsVal::Bool(a), other) => JsVal::Num(if *a { 1.0 } else { 0.0 }).loose_eq(other),
            (other, JsVal::Bool(b)) => other.loose_eq(&JsVal::Num(if *b { 1.0 } else { 0.0 })),
            _ => false,
        }
    }
}

pub fn scalar_rest<'a, 'b>(val: &'b JsVal<'a>) -> &'b JsVal<'a> {
    match val {
        JsVal::Arr(arr) => arr.last().unwrap_or(&JsVal::Undefined),
        other => other,
    }
}

pub fn to_val_array<'a>(val: &JsVal<'a>, fallback_start: &JsVal<'a>) -> Vec<JsVal<'a>> {
    if let JsVal::Arr(arr) = val {
        return arr.clone();
    }
    let start = scalar_rest(fallback_start);
    if !start.is_undefined() && !start.strict_eq(val) {
        return vec![start.clone(), val.clone()];
    }
    vec![val.clone()]
}

pub fn eval_expr<'a>(expr: &'a Expression<'a>, env: &Env<'a>) -> JsVal<'a> {
    match expr {
        Expression::NumericLiteral(n) => JsVal::Num(n.value),
        Expression::StringLiteral(s) => JsVal::Str(s.value.display().to_string()),
        Expression::BooleanLiteral(b) => JsVal::Bool(b.value),
        Expression::NullLiteral(_) => JsVal::Null,
        Expression::TemplateLiteral(t) => {
            let mut out = String::new();
            for (i, q) in t.quasis.iter().enumerate() {
                if let Some(c) = q.value.cooked {
                    out.push_str(&c.display().to_string());
                } else {
                    out.push_str(q.value.raw.as_str());
                }
                if let Some(e) = t.expressions.get(i) {
                    let v = eval_expr(e, env);
                    if v.is_undefined() {
                        return JsVal::Undefined;
                    }
                    out.push_str(&v.to_js_string());
                }
            }
            JsVal::Str(out)
        }
        Expression::Identifier(id) => {
            if let Some(v) = env.get(id.name.as_str()) {
                return v.clone();
            }
            if id.name == "Infinity" {
                return JsVal::Num(f64::INFINITY);
            }
            JsVal::Undefined
        }
        Expression::UnaryExpression(u) => {
            let arg = eval_expr(&u.argument, env);
            match u.operator {
                UnaryOperator::UnaryNegation => arg.as_num().map_or(JsVal::Undefined, |n| JsVal::Num(-n)),
                UnaryOperator::UnaryPlus => arg.as_num().map_or(JsVal::Undefined, JsVal::Num),
                UnaryOperator::LogicalNot => JsVal::Bool(!arg.is_truthy()),
                _ => JsVal::Undefined,
            }
        }
        Expression::BinaryExpression(b) => {
            let l = eval_expr(&b.left, env);
            let r = eval_expr(&b.right, env);
            let l_is_lit_undef =
                matches!(&b.left, Expression::Identifier(id) if id.name == "undefined");
            let r_is_lit_undef =
                matches!(&b.right, Expression::Identifier(id) if id.name == "undefined");
            if matches!(
                b.operator,
                BinaryOperator::StrictEquality
                    | BinaryOperator::StrictInequality
                    | BinaryOperator::Equality
                    | BinaryOperator::Inequality
                    | BinaryOperator::LessThan
                    | BinaryOperator::LessEqualThan
                    | BinaryOperator::GreaterThan
                    | BinaryOperator::GreaterEqualThan
            ) {
                if (l.is_undefined() && !l_is_lit_undef) || (r.is_undefined() && !r_is_lit_undef) {
                    return JsVal::Undefined;
                }
                return match b.operator {
                    BinaryOperator::StrictEquality => JsVal::Bool(l.strict_eq(&r)),
                    BinaryOperator::StrictInequality => JsVal::Bool(!l.strict_eq(&r)),
                    BinaryOperator::Equality => JsVal::Bool(l.loose_eq(&r)),
                    BinaryOperator::Inequality => JsVal::Bool(!l.loose_eq(&r)),
                    BinaryOperator::LessThan => cmp_vals(&l, &r, |a, b| a < b, |a, b| a < b),
                    BinaryOperator::LessEqualThan => {
                        cmp_vals(&l, &r, |a, b| a <= b, |a, b| a <= b)
                    }
                    BinaryOperator::GreaterThan => cmp_vals(&l, &r, |a, b| a > b, |a, b| a > b),
                    BinaryOperator::GreaterEqualThan => {
                        cmp_vals(&l, &r, |a, b| a >= b, |a, b| a >= b)
                    }
                    _ => JsVal::Undefined,
                };
            }
            if let (Some(ln), Some(rn)) = (l.as_num(), r.as_num()) {
                return match b.operator {
                    BinaryOperator::Addition => JsVal::Num(ln + rn),
                    BinaryOperator::Subtraction => JsVal::Num(ln - rn),
                    BinaryOperator::Multiplication => JsVal::Num(ln * rn),
                    BinaryOperator::Division => JsVal::Num(if rn == 0.0 { 0.0 } else { ln / rn }),
                    BinaryOperator::Remainder => JsVal::Num(if rn == 0.0 { 0.0 } else { ln % rn }),
                    _ => JsVal::Undefined,
                };
            }
            if b.operator == BinaryOperator::Addition
                && (matches!(l, JsVal::Str(_)) || matches!(r, JsVal::Str(_)))
                && !l.is_undefined()
                && !r.is_undefined()
            {
                return JsVal::Str(format!("{}{}", l.to_js_string(), r.to_js_string()));
            }
            JsVal::Undefined
        }
        Expression::LogicalExpression(l) => {
            let left = eval_expr(&l.left, env);
            match l.operator {
                LogicalOperator::And => {
                    if left.is_truthy() {
                        eval_expr(&l.right, env)
                    } else {
                        left
                    }
                }
                LogicalOperator::Or => {
                    if left.is_truthy() {
                        left
                    } else {
                        eval_expr(&l.right, env)
                    }
                }
                LogicalOperator::Coalesce => {
                    if left.is_nullish() {
                        eval_expr(&l.right, env)
                    } else {
                        left
                    }
                }
            }
        }
        Expression::CallExpression(c) => {
            let callee = eval_expr(&c.callee, env);
            match callee {
                JsVal::Fn(f) => {
                    let args: Vec<JsVal<'a>> = c
                        .arguments
                        .iter()
                        .map(|a| a.as_expression().map_or(JsVal::Undefined, |e| eval_expr(e, env)))
                        .collect();
                    call_fn_args(&f, &args)
                }
                JsVal::Builtin(b) => {
                    let args: Vec<JsVal<'a>> = c
                        .arguments
                        .iter()
                        .map(|a| a.as_expression().map_or(JsVal::Undefined, |e| eval_expr(e, env)))
                        .collect();
                    if args.iter().any(JsVal::is_undefined) {
                        return JsVal::Undefined;
                    }
                    eval_builtin(b, &args, env)
                }
                _ => JsVal::Undefined,
            }
        }
        Expression::ConditionalExpression(c) => {
            if eval_expr(&c.test, env).is_truthy() {
                eval_expr(&c.consequent, env)
            } else {
                eval_expr(&c.alternate, env)
            }
        }
        Expression::ArrayExpression(arr) => {
            let mut out = Vec::new();
            for el in &arr.elements {
                match el {
                    oxc_ast::ast::ArrayExpressionElement::SpreadElement(sp) => {
                        if let JsVal::Arr(items) = eval_expr(&sp.argument, env) {
                            out.extend(items);
                        }
                    }
                    oxc_ast::ast::ArrayExpressionElement::Elision(_) => {}
                    other => {
                        if let Some(e) = other.as_expression() {
                            let v = eval_expr(e, env);
                            if !v.is_undefined() {
                                out.push(v);
                            }
                        }
                    }
                }
            }
            JsVal::Arr(out)
        }
        Expression::ObjectExpression(obj) => {
            let mut map = OrderedMap::new();
            for prop in &obj.properties {
                match prop {
                    ObjectPropertyKind::SpreadProperty(sp) => {
                        if let JsVal::Obj(m) = eval_expr(&sp.argument, env) {
                            for (k, v) in m.iter() {
                                map.insert(k.to_string(), v.clone());
                            }
                        }
                    }
                    ObjectPropertyKind::ObjectProperty(p) => {
                        let key = match &p.key {
                            PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
                            PropertyKey::StaticStringLiteral(s) | PropertyKey::StringLiteral(s) => {
                                Some(s.value.display().to_string())
                            }
                            PropertyKey::StaticNumericLiteral(n) | PropertyKey::NumericLiteral(n) => {
                                Some(JsVal::Num(n.value).to_js_string())
                            }
                            other => other.as_expression().and_then(|e| {
                                let v = eval_expr(e, env);
                                if v.is_undefined() {
                                    None
                                } else {
                                    Some(v.to_js_string())
                                }
                            }),
                        };
                        let Some(k) = key else {
                            continue;
                        };
                        if k == "__proto__" {
                            continue;
                        }
                        let v = eval_expr(&p.value, env);
                        if !v.is_undefined() {
                            map.insert(k, v);
                        }
                    }
                    ObjectPropertyKind::MethodProperty(_) => {}
                }
            }
            JsVal::Obj(map)
        }
        Expression::StaticMemberExpression(m) => {
            let obj = eval_expr(&m.object, env);
            match obj {
                JsVal::Obj(map) => map.get(m.property.name.as_str()).cloned().unwrap_or(JsVal::Undefined),
                JsVal::Arr(arr) if m.property.name == "length" => JsVal::Num(arr.len() as f64),
                _ => JsVal::Undefined,
            }
        }
        Expression::ComputedMemberExpression(m) => {
            let obj = eval_expr(&m.object, env);
            let key = eval_expr(&m.expression, env);
            match obj {
                JsVal::Obj(map) => {
                    if key.is_undefined() {
                        return JsVal::Undefined;
                    }
                    map.get(&key.to_js_string()).cloned().unwrap_or(JsVal::Undefined)
                }
                JsVal::Arr(arr) => {
                    if let Some(n) = key.as_num()
                        && n >= 0.0
                        && n.fract() == 0.0
                        && (n as usize) < arr.len()
                    {
                        arr[n as usize].clone()
                    } else {
                        JsVal::Undefined
                    }
                }
                _ => JsVal::Undefined,
            }
        }
        Expression::ArrowFunctionExpression(f) => JsVal::Fn(Box::new(FnWrap {
            node: FnNode::Arrow(f),
            env: env.clone(),
        })),
        Expression::FunctionExpression(f) => JsVal::Fn(Box::new(FnWrap {
            node: FnNode::Func(f),
            env: env.clone(),
        })),
        Expression::TSAsExpression(t) => eval_expr(&t.expression, env),
        Expression::TSTypeAssertion(t) => eval_expr(&t.expression, env),
        Expression::TSSatisfiesExpression(t) => eval_expr(&t.expression, env),
        Expression::TSNonNullExpression(t) => eval_expr(&t.expression, env),
        Expression::ParenthesizedExpression(p) => eval_expr(&p.expression, env),
        _ => JsVal::Undefined,
    }
}

fn cmp_vals<'a>(
    l: &JsVal<'a>,
    r: &JsVal<'a>,
    num_cmp: fn(f64, f64) -> bool,
    str_cmp: fn(&str, &str) -> bool,
) -> JsVal<'a> {
    match (l, r) {
        (JsVal::Num(a), JsVal::Num(b)) => JsVal::Bool(num_cmp(*a, *b)),
        (JsVal::Str(a), JsVal::Str(b)) => JsVal::Bool(str_cmp(a, b)),
        _ => JsVal::Bool(false),
    }
}

fn eval_builtin<'a>(b: Builtin, args: &[JsVal<'a>], env: &Env<'a>) -> JsVal<'a> {
    let nums = || -> Option<Vec<f64>> {
        let mut out = Vec::with_capacity(args.len());
        for a in args {
            out.push(a.as_num()?);
        }
        Some(out)
    };
    match b {
        Builtin::CubicBezier => {
            if args.len() >= 4
                && args[..4]
                    .iter()
                    .all(|v| v.as_num().is_some_and(f64::is_finite))
            {
                JsVal::Arr(args[..4].to_vec())
            } else {
                JsVal::Undefined
            }
        }
        Builtin::MathAbs => args
            .first()
            .and_then(JsVal::as_num)
            .map_or(JsVal::Undefined, |n| JsVal::Num(n.abs())),
        Builtin::MathCeil => args
            .first()
            .and_then(JsVal::as_num)
            .map_or(JsVal::Undefined, |n| JsVal::Num(n.ceil())),
        Builtin::MathCos => args
            .first()
            .and_then(JsVal::as_num)
            .map_or(JsVal::Undefined, |n| JsVal::Num(libm::cos(n))),
        Builtin::MathFloor => args
            .first()
            .and_then(JsVal::as_num)
            .map_or(JsVal::Undefined, |n| JsVal::Num(n.floor())),
        Builtin::MathMax => nums().map_or(JsVal::Undefined, |ns| {
            JsVal::Num(ns.into_iter().fold(f64::NEG_INFINITY, f64::max))
        }),
        Builtin::MathMin => nums().map_or(JsVal::Undefined, |ns| {
            JsVal::Num(ns.into_iter().fold(f64::INFINITY, f64::min))
        }),
        Builtin::MathPow => match (
            args.first().and_then(JsVal::as_num),
            args.get(1).and_then(JsVal::as_num),
        ) {
            (Some(a), Some(b)) => JsVal::Num(libm::pow(a, b)),
            _ => JsVal::Undefined,
        },
        Builtin::MathRandom => JsVal::Num(env.next_random()),
        Builtin::MathRound => args
            .first()
            .and_then(JsVal::as_num)
            .map_or(JsVal::Undefined, |n| JsVal::Num(js_round(n))),
        Builtin::MathSin => args
            .first()
            .and_then(JsVal::as_num)
            .map_or(JsVal::Undefined, |n| JsVal::Num(libm::sin(n))),
        Builtin::MathSqrt => args
            .first()
            .and_then(JsVal::as_num)
            .map_or(JsVal::Undefined, |n| JsVal::Num(n.sqrt())),
    }
}

pub fn bind_param<'a>(pat: &'a BindingPattern<'a>, val: &JsVal<'a>, local: &mut Env<'a>) {
    match pat {
        BindingPattern::BindingIdentifier(id) => {
            local.insert(id.name.to_string(), val.clone());
        }
        BindingPattern::AssignmentPattern(ap) => {
            let resolved = if val.is_undefined() {
                eval_expr(&ap.right, local)
            } else {
                val.clone()
            };
            bind_param(&ap.left, &resolved, local);
        }
        BindingPattern::ArrayPattern(arr_pat) => {
            if let JsVal::Arr(arr) = val {
                for (i, el) in arr_pat.elements.iter().enumerate() {
                    if let Some(sub) = el.as_binding_pattern() {
                        let v = arr.get(i).cloned().unwrap_or(JsVal::Undefined);
                        bind_param(sub, &v, local);
                    }
                }
            }
        }
        BindingPattern::ObjectPattern(obj_pat) => {
            if let JsVal::Obj(map) = val {
                for prop in &obj_pat.properties {
                    let key = match &prop.key {
                        PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
                        PropertyKey::StaticStringLiteral(s) | PropertyKey::StringLiteral(s) => {
                            Some(s.value.display().to_string())
                        }
                        _ => None,
                    };
                    if let Some(k) = key {
                        let v = map.get(&k).cloned().unwrap_or(JsVal::Undefined);
                        bind_param(&prop.value, &v, local);
                    }
                }
            }
        }
    }
}

pub fn call_fn_args<'a>(fn_wrap: &FnWrap<'a>, args: &[JsVal<'a>]) -> JsVal<'a> {
    let mut local = fn_wrap.env.clone();
    match fn_wrap.node {
        FnNode::Arrow(f) => {
            for (i, p) in f.params.items.iter().enumerate() {
                let mut v = args.get(i).cloned().unwrap_or(JsVal::Undefined);
                if v.is_undefined()
                    && let Some(init) = &p.initializer
                {
                    v = eval_expr(init, &local);
                }
                bind_param(&p.pattern, &v, &mut local);
            }
            match &f.body {
                ArrowFunctionBody::FunctionBody(b) => eval_fn_body(&b.statements, &mut local),
                other => other
                    .as_expression()
                    .map_or(JsVal::Undefined, |e| eval_expr(e, &local)),
            }
        }
        FnNode::Func(f) => {
            for (i, p) in f.params.items.iter().enumerate() {
                let mut v = args.get(i).cloned().unwrap_or(JsVal::Undefined);
                if v.is_undefined()
                    && let Some(init) = &p.initializer
                {
                    v = eval_expr(init, &local);
                }
                bind_param(&p.pattern, &v, &mut local);
            }
            match &f.body {
                Some(b) => eval_fn_body(&b.statements, &mut local),
                None => JsVal::Undefined,
            }
        }
    }
}

fn eval_fn_body<'a>(stmts: &'a [Statement<'a>], local: &mut Env<'a>) -> JsVal<'a> {
    for stmt in stmts {
        match stmt {
            Statement::VariableDeclaration(vd) => {
                for decl in &vd.declarations {
                    if let BindingPattern::BindingIdentifier(id) = &decl.id
                        && let Some(init) = &decl.init
                    {
                        let v = eval_expr(init, local);
                        if !v.is_undefined() {
                            local.insert(id.name.to_string(), v);
                        }
                    }
                }
            }
            Statement::ReturnStatement(r) => {
                return r
                    .argument
                    .as_ref()
                    .map_or(JsVal::Undefined, |e| eval_expr(e, local));
            }
            _ => {}
        }
    }
    JsVal::Undefined
}

pub fn call_val<'a>(val: &JsVal<'a>, arg: &JsVal<'a>) -> JsVal<'a> {
    match val {
        JsVal::Fn(f) => call_fn_args(f, std::slice::from_ref(arg)),
        other => other.clone(),
    }
}

pub fn collect_decls<'a>(stmts: &'a [Statement<'a>]) -> Env<'a> {
    let mut vars = OrderedMap::new();
    vars.insert("size".into(), JsVal::Num(24.0));
    vars.insert("duration".into(), JsVal::Num(1.0));
    vars.insert("color".into(), JsVal::Str("currentColor".into()));
    vars.insert("strokeWidth".into(), JsVal::Num(2.0));
    vars.insert("isAnimated".into(), JsVal::Bool(true));
    vars.insert("reduced".into(), JsVal::Bool(false));
    vars.insert("shouldReduceMotion".into(), JsVal::Bool(false));
    for ease in [
        "linear",
        "easeIn",
        "easeOut",
        "easeInOut",
        "circIn",
        "circOut",
        "circInOut",
        "backIn",
        "backOut",
        "backInOut",
        "anticipate",
    ] {
        vars.insert(ease.into(), JsVal::Str(ease.into()));
    }
    vars.insert("cubicBezier".into(), JsVal::Builtin(Builtin::CubicBezier));

    let mut math_obj = OrderedMap::new();
    math_obj.insert("abs".into(), JsVal::Builtin(Builtin::MathAbs));
    math_obj.insert("ceil".into(), JsVal::Builtin(Builtin::MathCeil));
    math_obj.insert("cos".into(), JsVal::Builtin(Builtin::MathCos));
    math_obj.insert("floor".into(), JsVal::Builtin(Builtin::MathFloor));
    math_obj.insert("max".into(), JsVal::Builtin(Builtin::MathMax));
    math_obj.insert("min".into(), JsVal::Builtin(Builtin::MathMin));
    math_obj.insert("pow".into(), JsVal::Builtin(Builtin::MathPow));
    math_obj.insert("random".into(), JsVal::Builtin(Builtin::MathRandom));
    math_obj.insert("round".into(), JsVal::Builtin(Builtin::MathRound));
    math_obj.insert("sin".into(), JsVal::Builtin(Builtin::MathSin));
    math_obj.insert("sqrt".into(), JsVal::Builtin(Builtin::MathSqrt));
    math_obj.insert("PI".into(), JsVal::Num(PI));
    vars.insert("Math".into(), JsVal::Obj(math_obj));

    let mut num_obj = OrderedMap::new();
    num_obj.insert("POSITIVE_INFINITY".into(), JsVal::Num(f64::INFINITY));
    num_obj.insert("NEGATIVE_INFINITY".into(), JsVal::Num(f64::NEG_INFINITY));
    vars.insert("Number".into(), JsVal::Obj(num_obj));

    let mut env = Env {
        vars,
        prng_step: Rc::new(Cell::new(0)),
    };
    scan_stmts_for_decls(stmts, &mut env);
    env
}

fn scan_stmts_for_decls<'a>(stmts: &'a [Statement<'a>], env: &mut Env<'a>) {
    for stmt in stmts {
        scan_stmt_for_decls(stmt, env);
    }
}

fn scan_stmt_for_decls<'a>(stmt: &'a Statement<'a>, env: &mut Env<'a>) {
    match stmt {
        Statement::VariableDeclaration(vd) => {
            for d in &vd.declarations {
                if let BindingPattern::BindingIdentifier(id) = &d.id
                    && let Some(init) = &d.init
                {
                    let val = eval_expr(init, env);
                    if !val.is_undefined() {
                        env.insert(id.name.to_string(), val);
                    }
                }
                if let Some(init) = &d.init {
                    scan_expr_for_decls(init, env);
                }
            }
        }
        Statement::FunctionDeclaration(f) => {
            if let Some(b) = &f.body {
                scan_stmts_for_decls(&b.statements, env);
            }
        }
        Statement::ExportDeclaration(e) => match &e.declaration {
            Declaration::VariableDeclaration(vd) => {
                for d in &vd.declarations {
                    if let BindingPattern::BindingIdentifier(id) = &d.id
                        && let Some(init) = &d.init
                    {
                        let val = eval_expr(init, env);
                        if !val.is_undefined() {
                            env.insert(id.name.to_string(), val);
                        }
                    }
                    if let Some(init) = &d.init {
                        scan_expr_for_decls(init, env);
                    }
                }
            }
            Declaration::FunctionDeclaration(f) => {
                if let Some(b) = &f.body {
                    scan_stmts_for_decls(&b.statements, env);
                }
            }
            _ => {}
        },
        Statement::ExportDefaultDeclaration(e) => match &e.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                if let Some(b) = &f.body {
                    scan_stmts_for_decls(&b.statements, env);
                }
            }
            other => {
                if let Some(expr) = other.as_expression() {
                    scan_expr_for_decls(expr, env);
                }
            }
        },
        Statement::BlockStatement(b) => scan_stmts_for_decls(&b.body, env),
        Statement::IfStatement(i) => {
            scan_stmt_for_decls(&i.consequent, env);
            if let Some(alt) = &i.alternate {
                scan_stmt_for_decls(alt, env);
            }
        }
        Statement::ExpressionStatement(e) => scan_expr_for_decls(&e.expression, env),
        Statement::ReturnStatement(r) => {
            if let Some(arg) = &r.argument {
                scan_expr_for_decls(arg, env);
            }
        }
        _ => {}
    }
}

fn scan_expr_for_decls<'a>(expr: &'a Expression<'a>, env: &mut Env<'a>) {
    match expr {
        Expression::ArrowFunctionExpression(f) => match &f.body {
            ArrowFunctionBody::FunctionBody(b) => scan_stmts_for_decls(&b.statements, env),
            other => {
                if let Some(e) = other.as_expression() {
                    scan_expr_for_decls(e, env);
                }
            }
        },
        Expression::FunctionExpression(f) => {
            if let Some(b) = &f.body {
                scan_stmts_for_decls(&b.statements, env);
            }
        }
        Expression::CallExpression(c) => {
            scan_expr_for_decls(&c.callee, env);
            for arg in &c.arguments {
                if let Some(e) = arg.as_expression() {
                    scan_expr_for_decls(e, env);
                }
            }
        }
        Expression::ParenthesizedExpression(p) => scan_expr_for_decls(&p.expression, env),
        Expression::TSAsExpression(t) => scan_expr_for_decls(&t.expression, env),
        Expression::TSSatisfiesExpression(t) => scan_expr_for_decls(&t.expression, env),
        Expression::ObjectExpression(o) => {
            for prop in &o.properties {
                if let ObjectPropertyKind::ObjectProperty(p) = prop {
                    scan_expr_for_decls(&p.value, env);
                }
            }
        }
        _ => {}
    }
}

pub fn jsx_tag_name(name: &JSXElementName<'_>) -> String {
    match name {
        JSXElementName::Identifier(id) => id.name.to_string(),
        JSXElementName::IdentifierReference(id) => id.name.to_string(),
        JSXElementName::MemberExpression(m) => {
            let obj = jsx_member_obj(&m.object);
            let prop = m.property.name.as_str();
            if obj == "motion" || obj == "m" {
                prop.to_string()
            } else {
                format!("{obj}.{prop}")
            }
        }
        JSXElementName::NamespacedName(ns) => {
            format!("{}:{}", ns.namespace.name, ns.name.name)
        }
        JSXElementName::ThisExpression(_) => "this".to_string(),
    }
}

fn jsx_member_obj(obj: &oxc_ast::ast::JSXMemberExpressionObject<'_>) -> String {
    match obj {
        oxc_ast::ast::JSXMemberExpressionObject::IdentifierReference(id) => id.name.to_string(),
        oxc_ast::ast::JSXMemberExpressionObject::MemberExpression(m) => {
            format!("{}.{}", jsx_member_obj(&m.object), m.property.name)
        }
        oxc_ast::ast::JSXMemberExpressionObject::ThisExpression(_) => "this".to_string(),
    }
}

pub fn find_first_svg<'a>(stmts: &'a [Statement<'a>]) -> Option<&'a JSXElement<'a>> {
    for stmt in stmts {
        if let Some(el) = find_svg_in_stmt(stmt) {
            return Some(el);
        }
    }
    None
}

fn find_svg_in_stmt<'a>(stmt: &'a Statement<'a>) -> Option<&'a JSXElement<'a>> {
    match stmt {
        Statement::ReturnStatement(r) => r.argument.as_ref().and_then(find_svg_in_expr),
        Statement::ExpressionStatement(e) => find_svg_in_expr(&e.expression),
        Statement::BlockStatement(b) => find_first_svg(&b.body),
        Statement::IfStatement(i) => find_svg_in_stmt(&i.consequent)
            .or_else(|| i.alternate.as_ref().and_then(find_svg_in_stmt)),
        Statement::VariableDeclaration(v) => v
            .declarations
            .iter()
            .filter_map(|d| d.init.as_ref())
            .find_map(find_svg_in_expr),
        Statement::FunctionDeclaration(f) => {
            f.body.as_ref().and_then(|b| find_first_svg(&b.statements))
        }
        Statement::ExportDeclaration(e) => match &e.declaration {
            Declaration::VariableDeclaration(v) => v
                .declarations
                .iter()
                .filter_map(|d| d.init.as_ref())
                .find_map(find_svg_in_expr),
            Declaration::FunctionDeclaration(f) => {
                f.body.as_ref().and_then(|b| find_first_svg(&b.statements))
            }
            _ => None,
        },
        Statement::ExportDefaultDeclaration(e) => match &e.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                f.body.as_ref().and_then(|b| find_first_svg(&b.statements))
            }
            other => other.as_expression().and_then(find_svg_in_expr),
        },
        _ => None,
    }
}

fn find_svg_in_expr<'a>(expr: &'a Expression<'a>) -> Option<&'a JSXElement<'a>> {
    match expr {
        Expression::JSXElement(el) => find_svg_in_jsx_el(el),
        Expression::JSXFragment(f) => f.children.iter().find_map(find_svg_in_jsx_child),
        Expression::ParenthesizedExpression(p) => find_svg_in_expr(&p.expression),
        Expression::ArrowFunctionExpression(f) => match &f.body {
            ArrowFunctionBody::FunctionBody(b) => find_first_svg(&b.statements),
            other => other.as_expression().and_then(find_svg_in_expr),
        },
        Expression::FunctionExpression(f) => {
            f.body.as_ref().and_then(|b| find_first_svg(&b.statements))
        }
        Expression::CallExpression(c) => find_svg_in_expr(&c.callee).or_else(|| {
            c.arguments
                .iter()
                .filter_map(|a| a.as_expression())
                .find_map(find_svg_in_expr)
        }),
        Expression::ConditionalExpression(c) => {
            find_svg_in_expr(&c.consequent).or_else(|| find_svg_in_expr(&c.alternate))
        }
        Expression::LogicalExpression(l) => {
            find_svg_in_expr(&l.left).or_else(|| find_svg_in_expr(&l.right))
        }
        Expression::TSAsExpression(t) => find_svg_in_expr(&t.expression),
        Expression::TSSatisfiesExpression(t) => find_svg_in_expr(&t.expression),
        Expression::TSNonNullExpression(t) => find_svg_in_expr(&t.expression),
        _ => None,
    }
}

fn find_svg_in_jsx_el<'a>(el: &'a JSXElement<'a>) -> Option<&'a JSXElement<'a>> {
    if jsx_tag_name(&el.opening_element.name) == "svg" {
        return Some(el);
    }
    el.children.iter().find_map(find_svg_in_jsx_child)
}

fn find_svg_in_jsx_child<'a>(ch: &'a JSXChild<'a>) -> Option<&'a JSXElement<'a>> {
    match ch {
        JSXChild::Element(el) => find_svg_in_jsx_el(el),
        JSXChild::Fragment(f) => f.children.iter().find_map(find_svg_in_jsx_child),
        JSXChild::ExpressionContainer(c) => {
            c.expression.as_expression().and_then(find_svg_in_expr)
        }
        _ => None,
    }
}

pub fn extract_map_cb_body<'a>(
    cb: &'a Expression<'a>,
) -> Option<(Option<&'a str>, Option<&'a str>, &'a Expression<'a>)> {
    match cb {
        Expression::ArrowFunctionExpression(f) => {
            let p0 = f.params.items.first().and_then(|p| match &p.pattern {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            });
            let p1 = f.params.items.get(1).and_then(|p| match &p.pattern {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            });
            let body = match &f.body {
                ArrowFunctionBody::FunctionBody(b) => b.statements.iter().find_map(|s| match s {
                    Statement::ReturnStatement(r) => r.argument.as_ref(),
                    _ => None,
                })?,
                other => other.as_expression()?,
            };
            Some((p0, p1, body))
        }
        Expression::FunctionExpression(f) => {
            let p0 = f.params.items.first().and_then(|p| match &p.pattern {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            });
            let p1 = f.params.items.get(1).and_then(|p| match &p.pattern {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            });
            let body = f.body.as_ref()?.statements.iter().find_map(|s| match s {
                Statement::ReturnStatement(r) => r.argument.as_ref(),
                _ => None,
            })?;
            Some((p0, p1, body))
        }
        _ => None,
    }
}

pub fn unwrap_jsx_expr<'a>(expr: &'a JSXExpression<'a>) -> Option<&'a Expression<'a>> {
    expr.as_expression()
}
