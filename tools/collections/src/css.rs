//! Standards-compliant CSS parsing and selector matching for the static-pose
//! SVG generator, backed by `cssparser` and `selectors`.

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroUsize;
use std::ptr::NonNull;

use cssparser::{
    AtRuleParser, BasicParseError, CowRcStr, DeclarationParser, ParseError, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, SourcePosition, StyleSheetParser,
    ToCss, Token, parse_important,
};
use precomputed_hash::PrecomputedHash;
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::bloom::BloomFilter;
use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};
use selectors::matching::{ElementSelectorFlags, matches_selector};
use selectors::parser::{
    Combinator, Component, NonTSPseudoClass, ParseRelative, Parser as SelectorParserTrait,
    PseudoElement, SelectorImpl, SelectorList, SelectorParseErrorKind,
};
use selectors::visitor::SelectorVisitor;
use selectors::{Element, OpaqueElement};

#[inline]
fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

#[derive(Clone, Debug, Default, Eq)]
struct CssAtom {
    text: String,
    hash: u32,
}

impl CssAtom {
    #[inline]
    fn as_str(&self) -> &str {
        self.text.as_str()
    }
}

impl PartialEq for CssAtom {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.text == other.text
    }
}

impl std::hash::Hash for CssAtom {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.text.hash(state);
    }
}

impl<'a> From<&'a str> for CssAtom {
    #[inline]
    fn from(value: &'a str) -> Self {
        Self {
            text: value.to_owned(),
            hash: fnv1a_32(value.as_bytes()),
        }
    }
}

impl Borrow<str> for CssAtom {
    #[inline]
    fn borrow(&self) -> &str {
        self.text.as_str()
    }
}

impl AsRef<str> for CssAtom {
    #[inline]
    fn as_ref(&self) -> &str {
        self.text.as_str()
    }
}

impl PrecomputedHash for CssAtom {
    #[inline]
    fn precomputed_hash(&self) -> u32 {
        self.hash
    }
}

impl ToCss for CssAtom {
    fn to_css<W>(&self, dest: &mut W) -> fmt::Result
    where
        W: fmt::Write,
    {
        dest.write_str(&self.text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GenPseudoClass(String);

impl NonTSPseudoClass for GenPseudoClass {
    fn is_active_or_hover(&self) -> bool {
        self.0.eq_ignore_ascii_case("hover") || self.0.eq_ignore_ascii_case("active")
    }

    fn is_user_action_state(&self) -> bool {
        true
    }
}

impl ToCss for GenPseudoClass {
    fn to_css<W>(&self, dest: &mut W) -> fmt::Result
    where
        W: fmt::Write,
    {
        dest.write_str(":")?;
        dest.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum GenPseudoElement {}

impl PseudoElement for GenPseudoElement {}

impl ToCss for GenPseudoElement {
    fn to_css<W>(&self, _dest: &mut W) -> fmt::Result
    where
        W: fmt::Write,
    {
        match *self {}
    }
}

#[derive(Clone, Debug)]
struct GenSelectorImpl;

impl SelectorImpl for GenSelectorImpl {
    type ExtraMatchingData<'a> = ();
    type AttrValue = CssAtom;
    type Identifier = CssAtom;
    type LocalName = CssAtom;
    type NamespaceUrl = CssAtom;
    type NamespacePrefix = CssAtom;
    type BorrowedNamespaceUrl = str;
    type BorrowedLocalName = str;
    type NonTSPseudoClass = GenPseudoClass;
    type PseudoElement = GenPseudoElement;
}

struct GenSelectorParser;

impl<'i> SelectorParserTrait<'i> for GenSelectorParser {
    type Impl = GenSelectorImpl;
    type Error = SelectorParseErrorKind;

    fn parse_is_and_where(&self) -> bool {
        true
    }

    fn parse_nth_child_of(&self) -> bool {
        true
    }

    fn parse_non_ts_pseudo_class(
        &self,
        name: &str,
    ) -> Result<GenPseudoClass, ParseError<Self::Error>> {
        if name.eq_ignore_ascii_case("hover")
            || name.eq_ignore_ascii_case("focus")
            || name.eq_ignore_ascii_case("active")
            || name.eq_ignore_ascii_case("focus-within")
            || name.eq_ignore_ascii_case("focus-visible")
            || name.eq_ignore_ascii_case("visited")
            || name.eq_ignore_ascii_case("link")
            || name.eq_ignore_ascii_case("target")
        {
            return Ok(GenPseudoClass(name.to_ascii_lowercase()));
        }
        Err(ParseError::custom(
            SelectorParseErrorKind::UnsupportedPseudoClassOrElement,
        ))
    }

    fn namespace_for_prefix(&self, prefix: &CssAtom) -> Option<CssAtom> {
        Some(prefix.clone())
    }
}

#[derive(Clone, Copy, Debug)]
struct GenElement<'a> {
    tag: &'a str,
    attrs: &'a BTreeMap<String, String>,
    ancestors: &'a [(String, BTreeMap<String, String>)],
}

impl<'a> Element for GenElement<'a> {
    type Impl = GenSelectorImpl;

    #[inline]
    fn opaque(&self) -> OpaqueElement {
        let depth_id = self.ancestors.len() + 1;
        OpaqueElement::from_ptr(NonNull::without_provenance(
            NonZeroUsize::new(depth_id).expect("non-zero depth"),
        ))
    }

    #[inline]
    fn parent_element(&self) -> Option<Self> {
        let (last, rest) = self.ancestors.split_last()?;
        Some(Self {
            tag: last.0.as_str(),
            attrs: &last.1,
            ancestors: rest,
        })
    }

    #[inline]
    fn parent_node_is_shadow_root(&self) -> bool {
        false
    }

    #[inline]
    fn containing_shadow_host(&self) -> Option<Self> {
        None
    }

    #[inline]
    fn is_pseudo_element(&self) -> bool {
        false
    }

    #[inline]
    fn prev_sibling_element(&self) -> Option<Self> {
        None
    }

    #[inline]
    fn next_sibling_element(&self) -> Option<Self> {
        None
    }

    #[inline]
    fn first_element_child(&self) -> Option<Self> {
        None
    }

    #[inline]
    fn is_html_element_in_html_document(&self) -> bool {
        false
    }

    #[inline]
    fn has_local_name(&self, local_name: &str) -> bool {
        let tag_local = self.tag.rsplit_once(':').map_or(self.tag, |(_, l)| l);
        tag_local == local_name
    }

    #[inline]
    fn has_namespace(&self, ns: &str) -> bool {
        if ns.is_empty() {
            !self.tag.contains(':')
        } else {
            self.tag.split_once(':').is_some_and(|(p, _)| p == ns)
        }
    }

    #[inline]
    fn is_same_type(&self, other: &Self) -> bool {
        self.tag == other.tag
    }

    fn attr_matches(
        &self,
        ns: &NamespaceConstraint<&CssAtom>,
        local_name: &CssAtom,
        operation: &AttrSelectorOperation<&CssAtom>,
    ) -> bool {
        let local = local_name.as_str();
        match ns {
            NamespaceConstraint::Specific(u) if u.as_str().is_empty() => self
                .attrs
                .iter()
                .any(|(k, v)| !k.contains(':') && k == local && operation.eval_str(v)),
            NamespaceConstraint::Any => self.attrs.iter().any(|(k, v)| {
                let k_local = k.rsplit_once(':').map_or(k.as_str(), |(_, l)| l);
                k_local == local && operation.eval_str(v)
            }),
            NamespaceConstraint::Specific(prefix) => {
                let want = format!("{}:{local}", prefix.as_str());
                self.attrs
                    .iter()
                    .any(|(k, v)| k == &want && operation.eval_str(v))
            }
        }
    }

    #[inline]
    fn match_non_ts_pseudo_class(
        &self,
        _pc: &GenPseudoClass,
        _context: &mut MatchingContext<Self::Impl>,
    ) -> bool {
        false
    }

    #[inline]
    fn match_pseudo_element(
        &self,
        pe: &GenPseudoElement,
        _context: &mut MatchingContext<Self::Impl>,
    ) -> bool {
        match *pe {}
    }

    #[inline]
    fn apply_selector_flags(&self, _flags: ElementSelectorFlags) {}

    #[inline]
    fn is_link(&self) -> bool {
        false
    }

    #[inline]
    fn is_html_slot_element(&self) -> bool {
        false
    }

    #[inline]
    fn has_id(&self, id: &CssAtom, case_sensitivity: CaseSensitivity) -> bool {
        self.attrs
            .get("id")
            .is_some_and(|v| case_sensitivity.eq(v.as_bytes(), id.as_str().as_bytes()))
    }

    #[inline]
    fn has_class(&self, name: &CssAtom, case_sensitivity: CaseSensitivity) -> bool {
        self.attrs.get("class").is_some_and(|c| {
            c.split(selectors::attr::SELECTOR_WHITESPACE)
                .any(|tok| case_sensitivity.eq(tok.as_bytes(), name.as_str().as_bytes()))
        })
    }

    #[inline]
    fn has_custom_state(&self, _name: &CssAtom) -> bool {
        false
    }

    #[inline]
    fn imported_part(&self, _name: &CssAtom) -> Option<CssAtom> {
        None
    }

    #[inline]
    fn is_part(&self, _name: &CssAtom) -> bool {
        false
    }

    #[inline]
    fn is_empty(&self) -> bool {
        false
    }

    #[inline]
    fn is_root(&self) -> bool {
        self.ancestors.is_empty()
    }

    #[inline]
    fn add_element_unique_hashes(&self, _filter: &mut BloomFilter) -> bool {
        false
    }
}

#[inline]
fn unpack_specificity(packed: u32) -> (u16, u16, u16) {
    let mask = (1u32 << 10) - 1;
    (
        (packed >> 20) as u16,
        ((packed >> 10) & mask) as u16,
        (packed & mask) as u16,
    )
}

fn parse_selector_list(sel: &str) -> Option<SelectorList<GenSelectorImpl>> {
    let mut parser = Parser::new(sel);
    SelectorList::parse(&GenSelectorParser, &mut parser, ParseRelative::No).ok()
}

fn selector_list_requires_siblings_or_unsupported(list: &SelectorList<GenSelectorImpl>) -> bool {
    struct UnsupportedVisitor {
        unsupported: bool,
    }
    impl SelectorVisitor for UnsupportedVisitor {
        type Impl = GenSelectorImpl;

        fn visit_complex_selector(&mut self, combinator_to_right: Option<Combinator>) -> bool {
            if matches!(
                combinator_to_right,
                Some(Combinator::NextSibling | Combinator::LaterSibling)
            ) {
                self.unsupported = true;
                return false;
            }
            true
        }

        fn visit_simple_selector(&mut self, comp: &Component<GenSelectorImpl>) -> bool {
            if matches!(
                comp,
                Component::Nth(_)
                    | Component::NthOf(_)
                    | Component::Empty
                    | Component::NonTSPseudoClass(_)
            ) {
                self.unsupported = true;
                return false;
            }
            true
        }
    }
    let mut visitor = UnsupportedVisitor { unsupported: false };
    for s in list.slice() {
        s.visit(&mut visitor);
        if visitor.unsupported {
            return true;
        }
    }
    false
}

/// Returns `true` when `sel` uses sibling combinators, structural child/empty pseudo-classes,
/// dynamic pseudo-classes, or unsupported selector syntax that cannot be conclusively decided
/// from the ancestor stack alone (so callers should fail closed).
pub(crate) fn selector_requires_siblings_or_unsupported(sel: &str) -> bool {
    let Some(list) = parse_selector_list(sel) else {
        return true;
    };
    selector_list_requires_siblings_or_unsupported(&list)
}

pub(crate) fn selector_specificity_for_elem(
    selector: &str,
    tag: &str,
    attrs: &BTreeMap<String, String>,
    ancestors: &[(String, BTreeMap<String, String>)],
) -> Option<(u16, u16, u16)> {
    let list = parse_selector_list(selector)?;
    if selector_list_requires_siblings_or_unsupported(&list) {
        return None;
    }
    let el = GenElement {
        tag,
        attrs,
        ancestors,
    };
    let mut caches = SelectorCaches::default();
    let mut ctx = MatchingContext::new(
        MatchingMode::Normal,
        None,
        &mut caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    );
    let mut best: Option<u32> = None;
    for s in list.slice() {
        if matches_selector(s, 0, None, el, &mut ctx) {
            let spec = s.specificity();
            best = Some(best.map_or(spec, |cur| cur.max(spec)));
        }
    }
    best.map(unpack_specificity)
}

fn scan_tokens_for_attr_selector(input: &mut Parser<'_>, attr_name: &str) -> bool {
    while let Ok(tok) = input.next() {
        match tok {
            Token::SquareBracketBlock => {
                let matched = input
                    .parse_nested_block(|nested| -> Result<bool, ParseError<()>> {
                        let mut hit = false;
                        if let Ok(first) = nested.next() {
                            match first {
                                Token::Delim('|') => {
                                    if let Ok(Token::Ident(name)) = nested.next() {
                                        hit = name.as_ref() == attr_name;
                                    }
                                }
                                Token::Delim('*') => {
                                    if nested.expect_delim('|').is_ok()
                                        && let Ok(Token::Ident(name)) = nested.next()
                                    {
                                        hit = name.as_ref() == attr_name;
                                    }
                                }
                                Token::Ident(first_ident) => {
                                    let first_owned = first_ident.to_string();
                                    let state = nested.state();
                                    if matches!(
                                        nested.next_including_whitespace(),
                                        Ok(Token::Delim('|'))
                                    ) && matches!(
                                        nested.next_including_whitespace(),
                                        Ok(Token::Ident(_))
                                    ) {
                                        hit = false;
                                    } else {
                                        nested.reset(&state);
                                        hit = first_owned == attr_name;
                                    }
                                }
                                _ => {}
                            }
                        }
                        while nested.next().is_ok() {}
                        Ok(hit)
                    })
                    .unwrap_or(false);
                if matched {
                    return true;
                }
            }
            Token::ParenthesisBlock | Token::Function(_) | Token::CurlyBracketBlock => {
                let matched = input
                    .parse_nested_block(|nested| -> Result<bool, ParseError<()>> {
                        let hit = scan_tokens_for_attr_selector(nested, attr_name);
                        while nested.next().is_ok() {}
                        Ok(hit)
                    })
                    .unwrap_or(false);
                if matched {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

pub(crate) fn selector_mentions_attr(sel: &str, attr_name: &str) -> bool {
    if !sel.contains('[') {
        return false;
    }
    if let Some(list) = parse_selector_list(sel) {
        struct AttrVisitor<'a> {
            target: &'a str,
            found: bool,
        }
        impl SelectorVisitor for AttrVisitor<'_> {
            type Impl = GenSelectorImpl;

            fn visit_attribute_selector(
                &mut self,
                namespace: &NamespaceConstraint<&CssAtom>,
                local_name: &CssAtom,
                _local_name_lower: &CssAtom,
            ) -> bool {
                let matches_unprefixed_ns = match namespace {
                    NamespaceConstraint::Any => true,
                    NamespaceConstraint::Specific(u) => u.as_str().is_empty(),
                };
                if matches_unprefixed_ns && local_name.as_str() == self.target {
                    self.found = true;
                    return false;
                }
                true
            }
        }
        let mut visitor = AttrVisitor {
            target: attr_name,
            found: false,
        };
        for s in list.slice() {
            s.visit(&mut visitor);
            if visitor.found {
                return true;
            }
        }
        return false;
    }
    let mut parser = Parser::new(sel);
    scan_tokens_for_attr_selector(&mut parser, attr_name)
}

/// Returns `true` when an `@media` prelude unconditionally applies (empty or contains
/// a bare `all` / `only all` media query branch).
pub(crate) fn is_unconditional_media_prelude(prelude: &str) -> bool {
    let trimmed = prelude.trim();
    if trimmed.is_empty() {
        return true;
    }
    for branch in split_css_selector_list(trimmed) {
        let mut parser = Parser::new(branch);
        let mut idents: Vec<String> = Vec::new();
        let mut simple = true;
        while let Ok(tok) = parser.next() {
            match tok {
                Token::Ident(s) => idents.push(s.as_ref().to_ascii_lowercase()),
                _ => {
                    simple = false;
                    break;
                }
            }
        }
        if simple
            && (idents.is_empty()
                || (idents.len() == 1 && idents[0] == "all")
                || (idents.len() == 2 && idents[0] == "only" && idents[1] == "all"))
        {
            return true;
        }
    }
    false
}

#[inline]
pub(crate) fn css_prop_eq(a: &str, b: &str) -> bool {
    if a.starts_with("--") || b.starts_with("--") {
        a == b
    } else {
        a.eq_ignore_ascii_case(b)
    }
}

fn consume_one_component(input: &mut Parser<'_>) -> Result<SourcePosition, BasicParseError> {
    match input.next() {
        Ok(
            Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock,
        ) => {
            let _ = input.parse_nested_block(|nested| -> Result<(), ParseError<()>> {
                while nested.next().is_ok() {}
                Ok(())
            });
            Ok(input.position())
        }
        Ok(_) => Ok(input.position()),
        Err(e) => Err(e),
    }
}

pub(crate) fn split_css_selector_list(sel_raw: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut parser = Parser::new(sel_raw);
    parser.skip_whitespace();
    let mut seg_start = parser.position();
    let mut seg_end = seg_start;
    loop {
        match parser.next() {
            Ok(Token::Comma) => {
                let piece = parser.slice(seg_start..seg_end).trim();
                if !piece.is_empty() {
                    out.push(piece);
                }
                parser.skip_whitespace();
                seg_start = parser.position();
                seg_end = seg_start;
            }
            Ok(
                Token::Function(_)
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::CurlyBracketBlock,
            ) => {
                let _ = parser.parse_nested_block(|nested| -> Result<(), ParseError<()>> {
                    while nested.next().is_ok() {}
                    Ok(())
                });
                seg_end = parser.position();
            }
            Ok(_) => {
                seg_end = parser.position();
            }
            Err(_) => break,
        }
    }
    let last = parser.slice(seg_start..seg_end).trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

pub(crate) struct CssDecl<'i> {
    pub name: String,
    pub value: &'i str,
    pub important: bool,
    pub raw: &'i str,
}

struct CssDeclListParser;

impl<'i> DeclarationParser<'i> for CssDeclListParser {
    type Declaration = CssDecl<'i>;
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        declaration_start: &ParserState,
    ) -> Result<Self::Declaration, ParseError<Self::Error>> {
        let prop = if name.starts_with("--") {
            name.as_ref().to_owned()
        } else {
            name.as_ref().to_ascii_lowercase()
        };
        input.skip_whitespace();
        let val_start = input.position();
        let mut val_end = val_start;
        let mut important = false;
        let mut raw_end = val_start;
        loop {
            let state = input.state();
            if input.try_parse(parse_important).is_ok() && input.is_exhausted() {
                important = true;
                raw_end = input.position();
                break;
            }
            input.reset(&state);
            match consume_one_component(input) {
                Ok(pos) => {
                    val_end = pos;
                    raw_end = pos;
                }
                Err(_) => break,
            }
        }
        let value = input.slice(val_start..val_end).trim();
        let raw = input.slice(declaration_start.position()..raw_end).trim();
        Ok(CssDecl {
            name: prop,
            value,
            important,
            raw,
        })
    }
}

impl<'i> AtRuleParser<'i> for CssDeclListParser {
    type Prelude = ();
    type AtRule = CssDecl<'i>;
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for CssDeclListParser {
    type Prelude = ();
    type QualifiedRule = CssDecl<'i>;
    type Error = ();
}

impl<'i> RuleBodyItemParser<'i, CssDecl<'i>, ()> for CssDeclListParser {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}

pub(crate) fn parse_css_decls<'i>(raw: &'i str) -> Vec<CssDecl<'i>> {
    let mut parser = Parser::new(raw);
    let mut decl_parser = CssDeclListParser;
    RuleBodyParser::new(&mut parser, &mut decl_parser)
        .filter_map(Result::ok)
        .collect()
}

pub(crate) enum CssSheetItem<'i> {
    QualifiedRule {
        prelude: &'i str,
        body: &'i str,
    },
    AtRule {
        name: String,
        prelude: &'i str,
        block: Option<&'i str>,
    },
}

struct SheetRuleParser;

impl<'i> QualifiedRuleParser<'i> for SheetRuleParser {
    type Prelude = &'i str;
    type QualifiedRule = CssSheetItem<'i>;
    type Error = ();

    fn parse_prelude(
        &mut self,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        input.skip_whitespace();
        let start = input.position();
        let mut end = start;
        while let Ok(pos) = consume_one_component(input) {
            end = pos;
        }
        Ok(input.slice(start..end).trim())
    }

    fn parse_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::QualifiedRule, ParseError<Self::Error>> {
        let start = input.position();
        while consume_one_component(input).is_ok() {}
        let body = input.slice_from(start);
        Ok(CssSheetItem::QualifiedRule { prelude, body })
    }
}

impl<'i> AtRuleParser<'i> for SheetRuleParser {
    type Prelude = (String, &'i str);
    type AtRule = CssSheetItem<'i>;
    type Error = ();

    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        input.skip_whitespace();
        let start = input.position();
        let mut end = start;
        while let Ok(pos) = consume_one_component(input) {
            end = pos;
        }
        Ok((name.as_ref().to_owned(), input.slice(start..end).trim()))
    }

    fn rule_without_block(
        &mut self,
        (name, prelude): Self::Prelude,
        _start: &ParserState,
    ) -> Result<Self::AtRule, ()> {
        Ok(CssSheetItem::AtRule {
            name,
            prelude,
            block: None,
        })
    }

    fn parse_block(
        &mut self,
        (name, prelude): Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::AtRule, ParseError<Self::Error>> {
        let body_start = input.position();
        while consume_one_component(input).is_ok() {}
        let body = input.slice_from(body_start);
        Ok(CssSheetItem::AtRule {
            name,
            prelude,
            block: Some(body),
        })
    }
}

pub(crate) fn parse_stylesheet_items<'i>(css: &'i str) -> Vec<CssSheetItem<'i>> {
    let mut parser = Parser::new(css);
    let mut rule_parser = SheetRuleParser;
    StyleSheetParser::new(&mut parser, &mut rule_parser)
        .filter_map(Result::ok)
        .collect()
}

#[inline]
fn is_keyframes_at_rule(name: &str) -> bool {
    name.eq_ignore_ascii_case("keyframes")
        || name.eq_ignore_ascii_case("-webkit-keyframes")
        || name.eq_ignore_ascii_case("-moz-keyframes")
        || name.eq_ignore_ascii_case("-ms-keyframes")
        || name.eq_ignore_ascii_case("-o-keyframes")
}

#[inline]
fn is_grouping_at_rule(name: &str) -> bool {
    name.eq_ignore_ascii_case("media")
        || name.eq_ignore_ascii_case("supports")
        || name.eq_ignore_ascii_case("layer")
        || name.eq_ignore_ascii_case("container")
        || name.eq_ignore_ascii_case("scope")
}

fn should_keep_static_decl(prop: &str, has_static_transform: bool) -> bool {
    let base = prop
        .strip_prefix("-webkit-")
        .or_else(|| prop.strip_prefix("-moz-"))
        .or_else(|| prop.strip_prefix("-ms-"))
        .or_else(|| prop.strip_prefix("-o-"))
        .unwrap_or(prop);
    if base == "animation"
        || base.starts_with("animation-")
        || base == "transition"
        || base.starts_with("transition-")
    {
        return false;
    }
    if !has_static_transform && (base == "transform-origin" || base == "transform-box") {
        return false;
    }
    true
}

/// Removes animation/transition declarations (and redundant `transform-origin`/`transform-box`
/// when no static `transform` remains) from an inline `style` value using `cssparser`.
///
/// Returns `input` unchanged if no declaration was removed.
pub(crate) fn strip_animation_from_inline_style(input: &str) -> String {
    let decls = parse_css_decls(input);
    let has_static_tf = decls
        .iter()
        .any(|d| d.name == "transform" || d.name == "-webkit-transform");
    let kept: Vec<&str> = decls
        .iter()
        .filter(|d| should_keep_static_decl(&d.name, has_static_tf))
        .map(|d| d.raw)
        .collect();
    if kept.len() == decls.len() {
        return input.to_owned();
    }
    kept.join(";")
}

/// Removes `@keyframes` rules and animation/transition declarations from a `<style>`
/// stylesheet using `cssparser`.
pub(crate) fn strip_animation_from_stylesheet(css: &str) -> String {
    let items = parse_stylesheet_items(css);
    let sheet_has_static_tf = sheet_items_have_static_transform(&items);
    let mut out = String::new();
    emit_filtered_sheet_items(&items, sheet_has_static_tf, &mut out);
    out
}

fn sheet_items_have_static_transform(items: &[CssSheetItem<'_>]) -> bool {
    for item in items {
        match item {
            CssSheetItem::QualifiedRule { body, .. } => {
                if parse_css_decls(body)
                    .iter()
                    .any(|d| d.name == "transform" || d.name == "-webkit-transform")
                {
                    return true;
                }
            }
            CssSheetItem::AtRule {
                name,
                block: Some(block),
                ..
            } if is_grouping_at_rule(name) => {
                let nested = parse_stylesheet_items(block);
                if sheet_items_have_static_transform(&nested) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn emit_filtered_sheet_items(
    items: &[CssSheetItem<'_>],
    sheet_has_static_tf: bool,
    out: &mut String,
) {
    for item in items {
        match item {
            CssSheetItem::QualifiedRule { prelude, body } => {
                let decls = parse_css_decls(body);
                let kept: Vec<&str> = decls
                    .iter()
                    .filter(|d| should_keep_static_decl(&d.name, sheet_has_static_tf))
                    .map(|d| d.raw)
                    .collect();
                if !kept.is_empty() {
                    out.push_str(prelude);
                    out.push('{');
                    out.push_str(&kept.join(";"));
                    out.push('}');
                }
            }
            CssSheetItem::AtRule { name, .. } if is_keyframes_at_rule(name) => {}
            CssSheetItem::AtRule {
                name,
                prelude,
                block: Some(block),
                ..
            } if is_grouping_at_rule(name) => {
                let nested = parse_stylesheet_items(block);
                let mut inner = String::new();
                emit_filtered_sheet_items(&nested, sheet_has_static_tf, &mut inner);
                if !inner.is_empty() {
                    out.push('@');
                    out.push_str(name);
                    if !prelude.is_empty() {
                        out.push(' ');
                        out.push_str(prelude);
                    }
                    out.push('{');
                    out.push_str(&inner);
                    out.push('}');
                }
            }
            CssSheetItem::AtRule {
                name,
                prelude,
                block: Some(block),
            } => {
                out.push('@');
                out.push_str(name);
                if !prelude.is_empty() {
                    out.push(' ');
                    out.push_str(prelude);
                }
                out.push('{');
                out.push_str(block);
                out.push('}');
            }
            CssSheetItem::AtRule {
                name,
                prelude,
                block: None,
                ..
            } => {
                out.push('@');
                out.push_str(name);
                if !prelude.is_empty() {
                    out.push(' ');
                    out.push_str(prelude);
                }
                out.push(';');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_selectors_match_escapes_namespaces_and_ancestors() {
        let mut g_attrs = BTreeMap::new();
        g_attrs.insert("data-key".into(), "a.b".into());
        let mut p_attrs = BTreeMap::new();
        p_attrs.insert("id".into(), "x.1".into());
        p_attrs.insert("class".into(), "foo bar".into());
        p_attrs.insert("xlink:href".into(), "#t".into());

        let anc = vec![("g".to_string(), g_attrs)];
        assert_eq!(
            selector_specificity_for_elem(r##"g[data-key=a\2e b i] > path#x\2e 1.foo[xlink|href="#t"]"##, "path", &p_attrs, &anc),
            Some((1, 3, 2))
        );
        assert!(selector_requires_siblings_or_unsupported("path + rect"));
        assert!(selector_requires_siblings_or_unsupported("path:first-child"));
        assert!(selector_requires_siblings_or_unsupported("path:hover"));
        assert!(!selector_requires_siblings_or_unsupported("g > path[style]"));

        // R40-06: SVG/XML tag and attribute names are case-sensitive.
        assert_eq!(
            selector_specificity_for_elem("PATH", "path", &p_attrs, &anc),
            None
        );
        assert_eq!(
            selector_specificity_for_elem("G > path", "path", &p_attrs, &anc),
            None
        );
        assert_eq!(
            selector_specificity_for_elem("g[DATA-KEY] > path", "path", &p_attrs, &anc),
            None
        );
    }

    #[test]
    fn generator_decls_preserve_custom_prop_case_and_decode_escapes() {
        let decls = parse_css_decls(r##"--Ink: #123; c\6flor: red !important;"##);
        assert_eq!(decls.len(), 2);
        assert_eq!(decls[0].name, "--Ink");
        assert_eq!(decls[0].value, "#123");
        assert_eq!(decls[1].name, "color");
        assert_eq!(decls[1].value, "red");
        assert!(decls[1].important);
    }
}
