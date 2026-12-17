use std::collections::BTreeMap;
use std::sync::OnceLock;

use oxc_ast::ast::{
    Expression, JSXElement, JSXElementName, JSXExpression, Statement,
};
use quick_xml::Reader;
use quick_xml::events::Event;
use regex::Regex;

pub fn escape_xml_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn escape_xml_attr_no_gt(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn format_js_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let v = if value == 0.0 { 0.0 } else { value };
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

pub fn format_fixed_trim(value: f64, decimals: usize) -> String {
    let factor = 10f64.powi(decimals as i32);
    let rounded = (value * factor).round() / factor;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    if rounded.fract() == 0.0 && rounded.abs() < 1e15 {
        format!("{}", rounded as i64)
    } else {
        let s = format!("{rounded:.decimals$}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn kebab_basic(value: &str) -> String {
    static CAMEL: OnceLock<Regex> = OnceLock::new();
    static SEP: OnceLock<Regex> = OnceLock::new();
    let camel = CAMEL.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let sep = SEP.get_or_init(|| Regex::new(r"[_\s]+").unwrap());
    let s = camel.replace_all(value, "$1-$2");
    sep.replace_all(&s, "-").to_ascii_lowercase()
}

pub fn kebab_acronyms(value: &str) -> String {
    static ACR: OnceLock<Regex> = OnceLock::new();
    static CAMEL: OnceLock<Regex> = OnceLock::new();
    static SEP: OnceLock<Regex> = OnceLock::new();
    let acr = ACR.get_or_init(|| Regex::new(r"([A-Z]+)([A-Z][a-z])").unwrap());
    let camel = CAMEL.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let sep = SEP.get_or_init(|| Regex::new(r"[_\s]+").unwrap());
    let s1 = acr.replace_all(value, "$1-$2");
    let s2 = camel.replace_all(&s1, "$1-$2");
    sep.replace_all(&s2, "-").to_ascii_lowercase()
}

pub fn kebab_camel_first(value: &str) -> String {
    static CAMEL: OnceLock<Regex> = OnceLock::new();
    static ACR: OnceLock<Regex> = OnceLock::new();
    static SEP: OnceLock<Regex> = OnceLock::new();
    let camel = CAMEL.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let acr = ACR.get_or_init(|| Regex::new(r"([A-Z]+)([A-Z][a-z])").unwrap());
    let sep = SEP.get_or_init(|| Regex::new(r"[_\s]+").unwrap());
    let s1 = camel.replace_all(value, "$1-$2");
    let s2 = acr.replace_all(&s1, "$1-$2");
    sep.replace_all(&s2, "-").to_ascii_lowercase()
}

pub fn camel_to_kebab_attr(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

pub struct ParsedSvgFont {
    pub font_attrs: BTreeMap<String, String>,
    pub face_attrs: BTreeMap<String, String>,
    pub glyphs: Vec<BTreeMap<String, String>>,
}

pub fn parse_svg_font(xml: &str, file: &str) -> Result<ParsedSvgFont, String> {
    let mut reader = Reader::from_str(xml);
    let mut font_attrs = BTreeMap::new();
    let mut face_attrs = BTreeMap::new();
    let mut glyphs = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let qname = e.name();
                let tag: &str = qname.as_ref();
                if tag == "font" || tag == "font-face" || tag == "glyph" {
                    let mut attrs = BTreeMap::new();
                    for a in e.attributes() {
                        let a = a.map_err(|err| format!("{file}: {err}"))?;
                        let k = a.key.as_ref().to_owned();
                        // W3C XML 1.0 §3.3.3 attribute-value normalization: literal CR/LF/TAB -> space
                        // before entity/character-reference unescaping.
                        let raw_val: &str = a.value.as_ref();
                        let mut normalized = String::with_capacity(raw_val.len());
                        let mut chars = raw_val.chars().peekable();
                        while let Some(ch) = chars.next() {
                            match ch {
                                '\r' => {
                                    if chars.peek() == Some(&'\n') {
                                        chars.next();
                                    }
                                    normalized.push(' ');
                                }
                                '\n' | '\t' => normalized.push(' '),
                                _ => normalized.push(ch),
                            }
                        }
                        let v = quick_xml::escape::unescape(&normalized)
                            .map_err(|err| format!("{file}: {err}"))?
                            .into_owned();
                        attrs.insert(k, v);
                    }
                    match tag {
                        "font" => font_attrs.extend(attrs),
                        "font-face" => face_attrs.extend(attrs),
                        "glyph" => glyphs.push(attrs),
                        _ => {}
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(format!("{file}: {err}")),
            _ => {}
        }
    }
    Ok(ParsedSvgFont {
        font_attrs,
        face_attrs,
        glyphs,
    })
}

pub fn jsx_ident_name<'a>(name: &'a JSXElementName<'a>) -> Option<&'a str> {
    match name {
        JSXElementName::Identifier(id) => Some(id.name.as_str()),
        JSXElementName::IdentifierReference(id) => Some(id.name.as_str()),
        _ => None,
    }
}

pub fn find_jsx_elements_by_tag<'a>(
    stmts: &'a [Statement<'a>],
    target_tag: &str,
    out: &mut Vec<&'a JSXElement<'a>>,
) {
    for stmt in stmts {
        visit_stmt_for_jsx(stmt, target_tag, out);
    }
}

fn visit_stmt_for_jsx<'a>(
    stmt: &'a Statement<'a>,
    target_tag: &str,
    out: &mut Vec<&'a JSXElement<'a>>,
) {
    match stmt {
        Statement::ReturnStatement(r) => {
            if let Some(arg) = &r.argument {
                visit_expr_for_jsx(arg, target_tag, out);
            }
        }
        Statement::ExpressionStatement(e) => visit_expr_for_jsx(&e.expression, target_tag, out),
        Statement::BlockStatement(b) => {
            for s in &b.body {
                visit_stmt_for_jsx(s, target_tag, out);
            }
        }
        Statement::IfStatement(i) => {
            visit_expr_for_jsx(&i.test, target_tag, out);
            visit_stmt_for_jsx(&i.consequent, target_tag, out);
            if let Some(alt) = &i.alternate {
                visit_stmt_for_jsx(alt, target_tag, out);
            }
        }
        Statement::VariableDeclaration(v) => {
            for d in &v.declarations {
                if let Some(init) = &d.init {
                    visit_expr_for_jsx(init, target_tag, out);
                }
            }
        }
        Statement::FunctionDeclaration(f) => {
            if let Some(body) = &f.body {
                for s in &body.statements {
                    visit_stmt_for_jsx(s, target_tag, out);
                }
            }
        }
        Statement::ExportDefaultDeclaration(e) => {
            use oxc_ast::ast::ExportDefaultDeclarationKind;
            match &e.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                    if let Some(body) = &f.body {
                        for s in &body.statements {
                            visit_stmt_for_jsx(s, target_tag, out);
                        }
                    }
                }
                other => {
                    if let Some(expr) = other.as_expression() {
                        visit_expr_for_jsx(expr, target_tag, out);
                    }
                }
            }
        }
        Statement::ExportDeclaration(e) => match &e.declaration {
            oxc_ast::ast::Declaration::VariableDeclaration(v) => {
                for d in &v.declarations {
                    if let Some(init) = &d.init {
                        visit_expr_for_jsx(init, target_tag, out);
                    }
                }
            }
            oxc_ast::ast::Declaration::FunctionDeclaration(f) => {
                if let Some(body) = &f.body {
                    for s in &body.statements {
                        visit_stmt_for_jsx(s, target_tag, out);
                    }
                }
            }
            _ => {}
        },
        _ => {}
    }
}

pub fn visit_expr_for_jsx<'a>(
    expr: &'a Expression<'a>,
    target_tag: &str,
    out: &mut Vec<&'a JSXElement<'a>>,
) {
    match expr {
        Expression::JSXElement(el) => {
            if jsx_ident_name(&el.opening_element.name) == Some(target_tag) {
                out.push(el);
                return;
            }
            for child in &el.children {
                visit_jsx_child(child, target_tag, out);
            }
        }
        Expression::JSXFragment(frag) => {
            for child in &frag.children {
                visit_jsx_child(child, target_tag, out);
            }
        }
        Expression::ParenthesizedExpression(p) => visit_expr_for_jsx(&p.expression, target_tag, out),
        Expression::ArrowFunctionExpression(f) => match &f.body {
            oxc_ast::ast::ArrowFunctionBody::FunctionBody(b) => {
                for s in &b.statements {
                    visit_stmt_for_jsx(s, target_tag, out);
                }
            }
            other => {
                if let Some(e) = other.as_expression() {
                    visit_expr_for_jsx(e, target_tag, out);
                }
            }
        },
        Expression::FunctionExpression(f) => {
            if let Some(body) = &f.body {
                for s in &body.statements {
                    visit_stmt_for_jsx(s, target_tag, out);
                }
            }
        }
        Expression::CallExpression(c) => {
            visit_expr_for_jsx(&c.callee, target_tag, out);
            for arg in &c.arguments {
                if let Some(e) = arg.as_expression() {
                    visit_expr_for_jsx(e, target_tag, out);
                }
            }
        }
        Expression::ConditionalExpression(c) => {
            visit_expr_for_jsx(&c.consequent, target_tag, out);
            visit_expr_for_jsx(&c.alternate, target_tag, out);
        }
        Expression::LogicalExpression(l) => {
            visit_expr_for_jsx(&l.left, target_tag, out);
            visit_expr_for_jsx(&l.right, target_tag, out);
        }
        Expression::TSAsExpression(t) => visit_expr_for_jsx(&t.expression, target_tag, out),
        Expression::TSSatisfiesExpression(t) => visit_expr_for_jsx(&t.expression, target_tag, out),
        Expression::TSNonNullExpression(t) => visit_expr_for_jsx(&t.expression, target_tag, out),
        Expression::ObjectExpression(o) => {
            for prop in &o.properties {
                if let oxc_ast::ast::ObjectPropertyKind::ObjectProperty(p) = prop {
                    visit_expr_for_jsx(&p.value, target_tag, out);
                }
            }
        }
        Expression::ArrayExpression(a) => {
            for el in &a.elements {
                if let Some(e) = el.as_expression() {
                    visit_expr_for_jsx(e, target_tag, out);
                }
            }
        }
        _ => {}
    }
}

fn visit_jsx_child<'a>(
    child: &'a oxc_ast::ast::JSXChild<'a>,
    target_tag: &str,
    out: &mut Vec<&'a JSXElement<'a>>,
) {
    match child {
        oxc_ast::ast::JSXChild::Element(el) => {
            if jsx_ident_name(&el.opening_element.name) == Some(target_tag) {
                out.push(el);
                return;
            }
            for c in &el.children {
                visit_jsx_child(c, target_tag, out);
            }
        }
        oxc_ast::ast::JSXChild::Fragment(f) => {
            for c in &f.children {
                visit_jsx_child(c, target_tag, out);
            }
        }
        oxc_ast::ast::JSXChild::ExpressionContainer(c) => {
            if let Some(e) = c.expression.as_expression() {
                visit_expr_for_jsx(e, target_tag, out);
            }
        }
        _ => {}
    }
}

pub fn unwrap_jsx_expr<'a>(expr: &'a JSXExpression<'a>) -> Option<&'a Expression<'a>> {
    expr.as_expression()
}
