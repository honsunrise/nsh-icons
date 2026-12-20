//! Collection metadata, indexed icon storage and lookups.

use crate::Icon;

/// The uncompressed size of one icon record in a collection index.
const RECORD_LEN: usize = 24;

/// Metadata shared by every data package of a collection.
///
/// The values are generated from the applied publisher license policy, so
/// `license`, `license_url`, `source` and `license_file` describe the
/// third-party assets rather than the wrapper code.
#[derive(Clone, Copy, Debug)]
pub struct CollectionMeta {
    /// The collection prefix, for example `"lucide"` or `"fa6-solid"`.
    pub prefix: &'static str,
    /// The upstream set name.
    pub name: &'static str,
    /// The upstream author, as recorded by the policy.
    pub author: &'static str,
    /// The normalised SPDX license of the icon assets.
    pub license: &'static str,
    /// A human-readable license URL.
    pub license_url: &'static str,
    /// The upstream source repository or page.
    pub source: &'static str,
    /// Repository-relative path of the retained license text.
    pub license_file: &'static str,
    /// Whether the set is a palette (multi-colour) set.
    pub palette: bool,
    /// The upstream display category, or `""` when it has none.
    pub category: &'static str,
    /// Upstream search tags.
    pub tags: &'static [&'static str],
    /// The upstream icon set version, or `""` when it has none.
    pub version: &'static str,
}

enum CollectionData {
    Leaf {
        category_sets: &'static [&'static [&'static str]],
        index: &'static [u8],
        names: &'static [u8],
        payload: &'static [u8],
        no_derivatives: &'static [&'static str],
    },
    Merged {
        parts: &'static [&'static Collection],
    },
}

/// One publisher collection: static metadata plus compact, indexed icon data.
///
/// A collection is normally a `static` value exported by a generated data
/// package. All lookups are read-only and allocation-free; an icon's SVG is
/// decompressed only when it is rendered.
pub struct Collection {
    /// The collection prefix, for example `"lucide"` or `"fa6-solid"`.
    pub prefix: &'static str,
    /// The upstream set name.
    pub name: &'static str,
    /// The upstream author, as recorded by the policy.
    pub author: &'static str,
    /// The normalised SPDX license of the icon assets.
    pub license: &'static str,
    /// A human-readable license URL.
    pub license_url: &'static str,
    /// The upstream source repository or page.
    pub source: &'static str,
    /// Repository-relative path of the retained license text.
    pub license_file: &'static str,
    /// Whether the set is a palette (multi-colour) set.
    pub palette: bool,
    /// The upstream display category, or `""` when it has none.
    pub category: &'static str,
    /// Upstream search tags.
    pub tags: &'static [&'static str],
    /// The upstream icon set version, or `""` when it has none.
    pub version: &'static str,
    data: CollectionData,
}

impl Collection {
    /// Builds a collection from generated, already-sorted index data.
    ///
    /// `index` holds fixed-size little-endian records, `names` holds the
    /// concatenated UTF-8 icon names and `payload` holds the concatenated
    /// zlib-compressed SVG documents. The generator writes all three.
    pub const fn new(
        meta: CollectionMeta,
        category_sets: &'static [&'static [&'static str]],
        index: &'static [u8],
        names: &'static [u8],
        payload: &'static [u8],
    ) -> Self {
        Self {
            prefix: meta.prefix,
            name: meta.name,
            author: meta.author,
            license: meta.license,
            license_url: meta.license_url,
            source: meta.source,
            license_file: meta.license_file,
            palette: meta.palette,
            category: meta.category,
            tags: meta.tags,
            version: meta.version,
            data: CollectionData::Leaf {
                category_sets,
                index,
                names,
                payload,
                no_derivatives: &[],
            },
        }
    }

    /// Marks sorted catalog icon names in this leaf collection whose upstream
    /// license forbids derivative works (for example `CC-BY-ND-*`), disabling
    /// automatic monochrome normalization, recoloring, and stroke rewriting.
    pub const fn with_no_derivatives(mut self, names: &'static [&'static str]) -> Self {
        if let CollectionData::Leaf { no_derivatives, .. } = &mut self.data {
            *no_derivatives = names;
        }
        self
    }

    /// Builds a collection whose icons live in several data packages.
    ///
    /// Lookups and iteration visit every part. Icons returned from the merged
    /// collection belong to the part that stores them, which keeps their
    /// identity stable whether they are reached through the merged collection
    /// or through the part's own `COLLECTION`.
    pub const fn merged(meta: CollectionMeta, parts: &'static [&'static Collection]) -> Self {
        Self {
            prefix: meta.prefix,
            name: meta.name,
            author: meta.author,
            license: meta.license,
            license_url: meta.license_url,
            source: meta.source,
            license_file: meta.license_file,
            palette: meta.palette,
            category: meta.category,
            tags: meta.tags,
            version: meta.version,
            data: CollectionData::Merged { parts },
        }
    }

    /// The number of icons and aliases, including hidden ones.
    pub fn len(&self) -> usize {
        match &self.data {
            CollectionData::Leaf { index, .. } => index.len() / RECORD_LEN,
            CollectionData::Merged { parts } => parts.iter().map(|part| part.len()).sum(),
        }
    }

    /// Whether the collection contains no icons.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Iterates over every icon in ascending [`Icon::name`] order.
    pub fn icons(&'static self) -> Icons {
        let mut iter = Icons {
            current: None,
            index: 0,
            stack: Vec::new(),
        };
        iter.descend(self);
        iter
    }

    /// Looks up an icon or authored alias by its exact catalog name.
    ///
    /// Aliases are materialised as icons with their parent's resolved SVG.
    pub fn icon(&'static self, name: &str) -> Option<Icon> {
        match &self.data {
            CollectionData::Leaf { .. } => self.leaf_icon(name),
            CollectionData::Merged { parts } => {
                parts.iter().find_map(|part| part.icon(name))
            }
        }
    }

    fn leaf_icon(&'static self, name: &str) -> Option<Icon> {
        let mut low = 0;
        let mut high = self.len();
        while low < high {
            let middle = low + (high - low) / 2;
            match self.name(middle).cmp(name) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => return Some(Icon::new(self, middle)),
            }
        }
        None
    }

    fn leaf(&self) -> (&'static [u8], &'static [u8], &'static [u8], &'static [&'static [&'static str]]) {
        match &self.data {
            CollectionData::Leaf {
                category_sets,
                index,
                names,
                payload,
                ..
            } => (*index, *names, *payload, *category_sets),
            CollectionData::Merged { .. } => {
                panic!("a merged collection has no leaf records")
            }
        }
    }

    pub(crate) fn record(&self, index: usize) -> Record {
        let (bytes, ..) = self.leaf();
        let start = index * RECORD_LEN;
        let record = &bytes[start..start + RECORD_LEN];
        Record {
            name_offset: read_u32(record, 0),
            name_len: read_u16(record, 4),
            category_set: read_u16(record, 6),
            raw_offset: read_u32(record, 8),
            raw_len: read_u32(record, 12),
            static_offset: read_u32(record, 16),
            static_len: read_u32(record, 20),
        }
    }

    pub(crate) fn name(&self, index: usize) -> &'static str {
        let (_, names, ..) = self.leaf();
        let record = self.record(index);
        let start = record.name_offset as usize;
        let end = start + usize::from(record.name_len);
        std::str::from_utf8(&names[start..end]).expect("generated icon names are valid UTF-8")
    }

    pub(crate) fn categories(&self, index: usize) -> &'static [&'static str] {
        let (_, _, _, category_sets) = self.leaf();
        let set = self.record(index).category_set;
        category_sets[usize::from(set)]
    }

    pub(crate) fn compressed(&self, index: usize, static_pose: bool) -> &'static [u8] {
        let (_, _, payload, _) = self.leaf();
        let record = self.record(index);
        let (start, len) = if static_pose && record.static_len != 0 {
            (record.static_offset, record.static_len)
        } else {
            (record.raw_offset, record.raw_len)
        };
        let start = start as usize;
        &payload[start..start + len as usize]
    }

    pub(crate) fn is_animated(&self, index: usize) -> bool {
        self.record(index).static_len != 0
    }

    pub(crate) fn is_no_derivatives(&self, index: usize) -> bool {
        if let CollectionData::Leaf { no_derivatives, .. } = &self.data
            && !no_derivatives.is_empty()
        {
            let name = self.name(index);
            return no_derivatives.binary_search(&name).is_ok();
        }
        license_is_strictly_nd(self.license)
    }
}

fn license_is_strictly_nd(license: &str) -> bool {
    let mut saw_id = false;
    for raw in license.split(|c: char| c.is_ascii_whitespace() || matches!(c, '(' | ')')) {
        if raw.is_empty()
            || raw.eq_ignore_ascii_case("AND")
            || raw.eq_ignore_ascii_case("OR")
            || raw.eq_ignore_ascii_case("WITH")
        {
            continue;
        }
        saw_id = true;
        let is_nd = raw
            .split('-')
            .any(|part| part.eq_ignore_ascii_case("ND"));
        if !is_nd {
            return false;
        }
    }
    saw_id
}

#[derive(Clone, Copy)]
pub(crate) struct Record {
    name_offset: u32,
    name_len: u16,
    category_set: u16,
    raw_offset: u32,
    raw_len: u32,
    static_offset: u32,
    static_len: u32,
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Iterator over a collection's icons.
///
/// Yielded icons borrow the `'static` collection they belong to.
#[derive(Clone)]
pub struct Icons {
    current: Option<&'static Collection>,
    index: usize,
    stack: Vec<&'static [&'static Collection]>,
}

impl Icons {
    fn descend(&mut self, mut collection: &'static Collection) {
        loop {
            match &collection.data {
                CollectionData::Leaf { .. } => {
                    self.current = Some(collection);
                    self.index = 0;
                    return;
                }
                CollectionData::Merged { parts } => match parts.split_first() {
                    Some((first, rest)) => {
                        if !rest.is_empty() {
                            self.stack.push(rest);
                        }
                        collection = *first;
                    }
                    None => {
                        self.current = None;
                        self.index = 0;
                        return;
                    }
                },
            }
        }
    }
}

impl Iterator for Icons {
    type Item = Icon;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(collection) = self.current {
                if self.index < collection.len() {
                    let index = self.index;
                    self.index += 1;
                    return Some(Icon::new(collection, index));
                }
                self.current = None;
            }
            let slice = self.stack.pop()?;
            let (first, rest) = slice.split_first()?;
            if !rest.is_empty() {
                self.stack.push(rest);
            }
            self.descend(*first);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_META: CollectionMeta = CollectionMeta {
        prefix: "test",
        name: "Test",
        author: "Test",
        license: "MIT",
        license_url: "",
        source: "",
        license_file: "",
        palette: false,
        category: "General",
        tags: &[],
        version: "",
    };

    const EMPTY_CATS: &[&[&str]] = &[&[]];
    // One 24-byte record: name_offset=0, name_len=1 ("a"), cat=0, raw_offset=0, raw_len=0, static=0,0
    const REC_A: [u8; RECORD_LEN] = [
        0, 0, 0, 0, // name_offset
        1, 0, // name_len
        0, 0, // category_set
        0, 0, 0, 0, // raw_offset
        0, 0, 0, 0, // raw_len
        0, 0, 0, 0, // static_offset
        0, 0, 0, 0, // static_len
    ];
    const REC_B: [u8; RECORD_LEN] = [
        0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];

    static LEAF_A: Collection = Collection::new(TEST_META, EMPTY_CATS, &REC_A, b"a", b"");
    static LEAF_EMPTY: Collection = Collection::new(TEST_META, EMPTY_CATS, &[], b"", b"");
    static LEAF_B: Collection = Collection::new(TEST_META, EMPTY_CATS, &REC_B, b"b", b"");
    static INNER_PARTS: &[&Collection] = &[&LEAF_EMPTY, &LEAF_A];
    static INNER_MERGED: Collection = Collection::merged(TEST_META, INNER_PARTS);
    static EMPTY_MERGED: Collection = Collection::merged(TEST_META, &[]);
    static OUTER_PARTS: &[&Collection] = &[&EMPTY_MERGED, &INNER_MERGED, &LEAF_B];
    static OUTER_MERGED: Collection = Collection::merged(TEST_META, OUTER_PARTS);

    #[test]
    fn nested_merged_collection_icons_yield_leaf_icons_without_panic() {
        let names: Vec<&str> = OUTER_MERGED.icons().map(|icon| icon.name()).collect();
        assert_eq!(names, vec!["a", "b"]);
        assert_eq!(OUTER_MERGED.len(), 2);
    }
}
