//! Offline search aliases and shared query/index normalization. No UI locale
//! is required: every supported language participates in the same index.
use std::{collections::HashMap, sync::LazyLock};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const DICTIONARIES: &[&str] = &[
    include_str!("locales/cjk.tsv"),
    include_str!("locales/european.tsv"),
    include_str!("locales/world.tsv"),
];

struct Lexicon {
    groups: Vec<Vec<String>>,
    /// Normalized space-separated English keys (both single-word and multi-word
    /// compounds such as `"ice cream"` / `"heart pulse"`) mapped to alias groups.
    by_key: HashMap<String, Vec<usize>>,
    /// Maximum whitespace-separated word count of any key in `by_key`.
    max_key_words: usize,
    /// Reverse lookup `(normalized_alias, normalized_english_keys)` for query-side
    /// expansion across the compact global icon-name index.
    reverse: Vec<(String, Vec<String>)>,
}

static LEXICON: LazyLock<Lexicon> = LazyLock::new(|| {
    let mut lexicon = Lexicon {
        groups: Vec::new(),
        by_key: HashMap::new(),
        max_key_words: 1,
        reverse: Vec::new(),
    };
    let mut reverse_map: HashMap<String, Vec<String>> = HashMap::new();
    for dictionary in DICTIONARIES {
        for line in dictionary
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let (keys, translations) = line
                .split_once('\t')
                .expect("search dictionary has a key column");
            let aliases: Vec<String> = translations
                .split(['\t', '|'])
                .map(normalize)
                .filter(|term| !term.is_empty())
                .collect();
            let norm_keys: Vec<String> = keys
                .split('|')
                .map(normalize)
                .filter(|k| !k.is_empty())
                .collect();
            for alias in &aliases {
                let entry = reverse_map.entry(alias.clone()).or_default();
                for k in &norm_keys {
                    if !entry.contains(k) {
                        entry.push(k.clone());
                    }
                }
            }
            let group = lexicon.groups.len();
            lexicon.groups.push(aliases);
            for k in norm_keys {
                let words = k.split_whitespace().count();
                if words > lexicon.max_key_words {
                    lexicon.max_key_words = words;
                }
                let entry = lexicon.by_key.entry(k).or_default();
                if !entry.contains(&group) {
                    entry.push(group);
                }
            }
        }
    }
    lexicon.reverse = reverse_map.into_iter().collect();
    lexicon
});

/// Query parsed once per keystroke for fast cross-collection matching across all 475k names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpandedQuery {
    terms: Vec<ExpandedTerm>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExpandedTerm {
    raw: String,
    translated_keys: Vec<String>,
}

fn alias_matches_term(alias: &str, term: &str) -> bool {
    if term.is_ascii() {
        alias == term
            || (term.len() >= 3 && alias.split_whitespace().any(|word| word.starts_with(term)))
    } else {
        alias.contains(term)
    }
}

impl ExpandedQuery {
    pub fn parse(raw_query: &str) -> Self {
        let normalized = normalize(raw_query);
        let mut terms = Vec::new();
        for token in normalized.split_whitespace() {
            let mut translated = Vec::new();
            for (alias, keys) in &LEXICON.reverse {
                if alias_matches_term(alias, token) {
                    for key in keys {
                        if key != token && !translated.contains(key) {
                            translated.push(key.clone());
                        }
                    }
                }
            }
            terms.push(ExpandedTerm {
                raw: token.to_owned(),
                translated_keys: translated,
            });
        }
        Self { terms }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Matches a normalized icon name (lowercase, hyphens/underscores folded to spaces).
    /// Direct user tokens use substring matching; reverse-translated English keys match
    /// whole word tokens so e.g. `"文件"` (`file`) does not false-match `"profile"`.
    pub fn matches_name(&self, normalized_name: &str) -> bool {
        self.terms.iter().all(|term| {
            normalized_name.contains(term.raw.as_str())
                || term
                    .translated_keys
                    .iter()
                    .any(|key| contains_whole_token(normalized_name, key))
        })
    }
}

fn contains_whole_token(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let nlen = needle.len();
    if nlen == 0 || nlen > bytes.len() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let left_ok = idx == 0 || bytes[idx - 1] == b' ';
        let right_idx = idx + nlen;
        let right_ok = right_idx == bytes.len() || bytes[right_idx] == b' ';
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// Reuses scratch space across the catalog; translation strings are normalized
/// once, not again for every icon or every keystroke.
#[derive(Default)]
pub struct IndexBuilder {
    groups: Vec<usize>,
    phrase_buf: String,
}

impl IndexBuilder {
    pub fn build(&mut self, name: &str, source: &str) -> String {
        let mut index = normalize(source);
        self.groups.clear();
        let norm_name = normalize(name);
        if let Some(groups) = LEXICON.by_key.get(norm_name.as_str()) {
            self.groups.extend_from_slice(groups);
        }
        let words: Vec<&str> = index.split_whitespace().collect();
        let max_n = LEXICON.max_key_words.min(words.len());
        for i in 0..words.len() {
            if let Some(groups) = LEXICON.by_key.get(words[i]) {
                self.groups.extend_from_slice(groups);
            }
            if max_n >= 2 {
                self.phrase_buf.clear();
                self.phrase_buf.push_str(words[i]);
                let upper = (i + max_n).min(words.len());
                for &word in &words[i + 1..upper] {
                    self.phrase_buf.push(' ');
                    self.phrase_buf.push_str(word);
                    if let Some(groups) = LEXICON.by_key.get(self.phrase_buf.as_str()) {
                        self.groups.extend_from_slice(groups);
                    }
                }
            }
        }
        self.groups.sort_unstable();
        self.groups.dedup();
        let extra: usize = self
            .groups
            .iter()
            .flat_map(|&id| &LEXICON.groups[id])
            .map(|alias| alias.len() + 1)
            .sum();
        index.reserve(extra);
        for &id in &self.groups {
            for alias in &LEXICON.groups[id] {
                index.push('\n');
                index.push_str(alias);
            }
        }
        index
    }
}

/// Space-separated terms combine with AND, including mixed-language queries.
/// Direct base-name matching retains partial-name substring behavior, while
/// translated alias lines follow the same whole-word / 3+ char prefix contract
/// as [`ExpandedQuery`] so local and global search stay consistent.
pub fn matches(index: &str, normalized_query: &str) -> bool {
    let (base, aliases) = match index.split_once('\n') {
        Some((base, aliases)) => (base, aliases),
        None => (index, ""),
    };
    normalized_query.split_whitespace().all(|term| {
        base.contains(term)
            || (!aliases.is_empty() && aliases.lines().any(|alias| alias_matches_term(alias, term)))
    })
}

/// Compatibility normalization covers full-width Latin and half-width kana.
/// Only Latin accents are ignored: Japanese voicing, Cyrillic breve and Indic
/// vowel marks must not disappear. Internal text need not be recomposed.
pub fn normalize(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut latin = false;
    let mut space = false;
    for ch in text.nfkd().flat_map(char::to_lowercase) {
        if is_combining_mark(ch) {
            if !latin {
                if space && !result.is_empty() {
                    result.push(' ');
                }
                space = false;
                result.push(ch);
            }
            continue;
        }
        latin = ch.is_ascii_alphabetic()
            || matches!(ch, '\u{00c0}'..='\u{024f}' | '\u{1e00}'..='\u{1eff}');
        if ch.is_whitespace()
            || matches!(
                ch,
                '-' | '_'
                    | '.'
                    | ','
                    | ':'
                    | '/'
                    | '\\'
                    | '|'
                    | '\u{2010}'
                    | '\u{2011}'
                    | '\u{2013}'
                    | '\u{2014}'
                    | '\u{2212}'
            )
        {
            space = true;
            continue;
        }
        if space && !result.is_empty() {
            result.push(' ');
        }
        space = false;
        if ch == 'ß' {
            result.push_str("ss");
        } else if matches!(ch, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
        {
            result.push(*TRADITIONAL_TO_SIMPLIFIED.get(&ch).unwrap_or(&ch));
        } else {
            result.push(ch);
        }
    }
    result
}

// OpenCC 1.4.2 character data, Apache-2.0. This is search folding, not a
// phrase converter; locale vocabulary supplies regional synonyms separately.
static TRADITIONAL_TO_SIMPLIFIED: LazyLock<HashMap<char, char>> = LazyLock::new(|| {
    include_str!("data/TSCharacters.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut columns = line.split_whitespace();
            let source = columns.next().expect("OpenCC source");
            let target = columns.next().expect("OpenCC target");
            let mut from = source.chars();
            let mut to = target.chars();
            let pair = (
                from.next().expect("source character"),
                to.next().expect("target character"),
            );
            assert!(
                from.next().is_none() && to.next().is_none(),
                "OpenCC character table contains a phrase"
            );
            pair
        })
        .collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_width_latin_accents_and_chinese_script() {
        assert_eq!(normalize(" ＦＯＬＤＥＲ＿ＣＬＯＣＫ "), "folder clock");
        assert_eq!(normalize("ÉTOILE"), normalize("e\u{301}toile"));
        assert_eq!(normalize("Straße"), normalize("STRASSE"));
        assert_eq!(
            normalize("資料夾 時鐘 設定 搜尋"),
            normalize("资料夹 时钟 设定 搜寻")
        );
    }

    #[test]
    fn preserves_meaningful_non_latin_marks() {
        assert_eq!(normalize("ｶﾞ"), normalize("ガ"));
        assert_ne!(normalize("ガ"), normalize("カ"));
        assert_ne!(normalize("й"), normalize("и"));
        assert_ne!(normalize("किताब"), normalize("कतब"));
        assert_eq!(normalize("폴더"), normalize("폴더"));
    }

    #[test]
    fn matches_all_query_terms_without_requiring_language_or_order() {
        let index = normalize("folder plus 文件夹 添加 dossier ajouter");
        assert!(matches(&index, &normalize("添加 folder")));
        assert!(matches(&index, &normalize("dossier plus")));
        assert!(!matches(&index, &normalize("folder supprimer")));
    }

    #[test]
    fn does_not_translate_a_token_embedded_in_an_unrelated_word() {
        let index = IndexBuilder::default().build("profile", "profile");
        assert!(!matches(&index, &normalize("文件")));

        let expanded = ExpandedQuery::parse("文件");
        assert!(expanded.matches_name("file text"));
        assert!(expanded.matches_name("folder open"));
        assert!(!expanded.matches_name("profile"));
    }

    #[test]
    fn expanded_query_supports_mixed_language_cross_set_matching() {
        let q = ExpandedQuery::parse("文件夹 plus");
        assert!(q.matches_name("folder plus"));
        assert!(!q.matches_name("folder minus"));
        assert!(!q.matches_name("user plus"));

        // Short Latin tokens must not match substrings inside foreign aliases (e.g. `pi` in `abspielen` -> `play`).
        let pi = ExpandedQuery::parse("pi");
        assert!(!pi.matches_name("play"));
        assert!(pi.matches_name("pie chart"));

        let single = ExpandedQuery::parse("f");
        assert!(single.terms[0].translated_keys.is_empty());

        // Diacritic queries normalize cleanly to ASCII.
        let pinata = ExpandedQuery::parse("piñata");
        assert!(pinata.matches_name("pinata"));
    }

    #[test]
    fn punctuation_folding_matches_global_search_pack_tokens() {
        assert_eq!(normalize("socket.io"), "socket io");
        assert_eq!(normalize("draw.io"), "draw io");
        assert_eq!(normalize("foo:bar/baz"), "foo bar baz");

        let socket_q = ExpandedQuery::parse("socket.io");
        assert!(socket_q.matches_name("socket io"));
        let local_idx = IndexBuilder::default().build("socket.io", "socket.io");
        assert!(matches(&local_idx, &normalize("socket.io")));
    }

    #[test]
    fn local_and_global_search_agree_on_ascii_alias_prefix_rules() {
        let local_house = IndexBuilder::default().build("house", "house");
        for (query, expected) in [
            ("maison", true),
            ("mai", true),
            ("aison", false),
            ("house", true),
            ("ous", true),
        ] {
            let local_hit = matches(&local_house, &normalize(query));
            let global_hit = ExpandedQuery::parse(query).matches_name("house");
            assert_eq!(
                local_hit, expected,
                "local search mismatch for query `{query}`"
            );
            assert_eq!(
                global_hit, expected,
                "global search mismatch for query `{query}`"
            );
        }

        let local_play = IndexBuilder::default().build("play", "play");
        assert!(!matches(&local_play, &normalize("pi")));
        assert!(!ExpandedQuery::parse("pi").matches_name("play"));
    }

    #[test]
    fn local_and_global_search_agree_on_compound_multi_word_keys() {
        // Regression for A5: "冰淇淋" maps to `ice-cream` (2 words), which must match
        // `ice-cream-bowl` / `ice-cream-cone` in BOTH local IndexBuilder and ExpandedQuery.
        let local_bowl = IndexBuilder::default().build("ice-cream-bowl", "ice-cream-bowl");
        assert!(matches(&local_bowl, &normalize("冰淇淋")));
        assert!(ExpandedQuery::parse("冰淇淋").matches_name("ice cream bowl"));

        // Adjacent unrelated words must not false-match.
        let local_ice = IndexBuilder::default().build("ice-cube", "ice-cube");
        assert!(!matches(&local_ice, &normalize("冰淇淋")));
        assert!(!ExpandedQuery::parse("冰淇淋").matches_name("ice cube"));
    }
}
