//! Deterministic hash-based URL routing for every catalog icon and Standard Icon.
//!
//! Canonical routes (hash fragments work uniformly on static hosts, GitHub Pages
//! sub-paths, local servers, and native URL schemes without server rewrites):
//! - `#/icons/<library>` — browse a specific icon collection
//! - `#/icons/<library>/<icon>` — open the inspector for a specific icon
//! - `#/standard/<set>/<icon>` — Standard Icons static view
//! - `#/standard/animated/<set>/<icon>` — Standard Icons animated view

/// Parsed application route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Catalog {
        library: String,
        icon: Option<String>,
    },
    Standard {
        animated: bool,
        set: String,
        icon: String,
    },
}

impl Route {
    /// Parses a full URL (`https://host/path/#/icons/lucide/search`) or bare hash (`#/icons/...`).
    pub fn parse(raw: &str) -> Option<Self> {
        let fragment = match raw.find('#') {
            Some(pos) => &raw[pos + 1..],
            None => raw,
        };
        let path = fragment.trim_start_matches('/').trim_end_matches('/');
        if path.is_empty() {
            return None;
        }
        let segs: Vec<String> = path
            .split('/')
            .filter(|s| !s.is_empty())
            .map(percent_decode)
            .collect();
        match segs.as_slice() {
            [kind, lib] if kind == "icons" => Some(Self::Catalog {
                library: lib.clone(),
                icon: None,
            }),
            [kind, lib, icon] if kind == "icons" => Some(Self::Catalog {
                library: lib.clone(),
                icon: Some(icon.clone()),
            }),
            [kind, mode, set, icon] if kind == "standard" && mode == "animated" => {
                Some(Self::Standard {
                    animated: true,
                    set: set.clone(),
                    icon: icon.clone(),
                })
            }
            [kind, mode, set] if kind == "standard" && mode == "animated" => Some(Self::Standard {
                animated: true,
                set: set.clone(),
                icon: "search".to_owned(),
            }),
            [kind, mode] if kind == "standard" && mode == "animated" => Some(Self::Standard {
                animated: true,
                set: "kubai-line".to_owned(),
                icon: "search".to_owned(),
            }),
            [kind, set, icon] if kind == "standard" => Some(Self::Standard {
                animated: false,
                set: set.clone(),
                icon: icon.clone(),
            }),
            [kind, set] if kind == "standard" => Some(Self::Standard {
                animated: false,
                set: set.clone(),
                icon: "search".to_owned(),
            }),
            [kind] if kind == "standard" => Some(Self::Standard {
                animated: false,
                set: "kubai-line".to_owned(),
                icon: "search".to_owned(),
            }),
            _ => None,
        }
    }

    /// Formats the canonical hash fragment (`#/...`).
    pub fn to_hash(&self) -> String {
        match self {
            Self::Catalog {
                library,
                icon: None,
            } => format!("#/icons/{}", percent_encode(library)),
            Self::Catalog {
                library,
                icon: Some(icon),
            } => format!(
                "#/icons/{}/{}",
                percent_encode(library),
                percent_encode(icon)
            ),
            Self::Standard {
                animated: false,
                set,
                icon,
            } => format!(
                "#/standard/{}/{}",
                percent_encode(set),
                percent_encode(icon)
            ),
            Self::Standard {
                animated: true,
                set,
                icon,
            } => format!(
                "#/standard/animated/{}/{}",
                percent_encode(set),
                percent_encode(icon)
            ),
        }
    }

    /// Builds a full shareable URL by combining the current page base (if known)
    /// with this route's canonical hash fragment.
    pub fn permalink(&self, page_url: Option<&str>) -> String {
        let hash = self.to_hash();
        match page_url {
            Some(base) if !base.is_empty() => {
                let prefix = base.split('#').next().unwrap_or(base);
                format!("{prefix}{hash}")
            }
            _ => hash,
        }
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_and_standard_routes_roundtrip_deterministically() {
        let cases = [
            (
                Route::Catalog {
                    library: "lucide".into(),
                    icon: None,
                },
                "#/icons/lucide",
            ),
            (
                Route::Catalog {
                    library: "lucide".into(),
                    icon: Some("search".into()),
                },
                "#/icons/lucide/search",
            ),
            (
                Route::Catalog {
                    library: "kubai-line".into(),
                    icon: Some("arrow-right".into()),
                },
                "#/icons/kubai-line/arrow-right",
            ),
            (
                Route::Standard {
                    animated: false,
                    set: "kubai".into(),
                    icon: "home".into(),
                },
                "#/standard/kubai/home",
            ),
            (
                Route::Standard {
                    animated: true,
                    set: "heroicons-animated".into(),
                    icon: "bell".into(),
                },
                "#/standard/animated/heroicons-animated/bell",
            ),
        ];

        for (route, expected_hash) in cases {
            let hash = route.to_hash();
            assert_eq!(hash, expected_hash);
            assert_eq!(Route::parse(&hash), Some(route.clone()));
            let full = route.permalink(Some("https://honsunrise.github.io/nsh-icons/#/old"));
            assert_eq!(
                full,
                format!("https://honsunrise.github.io/nsh-icons/{expected_hash}")
            );
            assert_eq!(Route::parse(&full), Some(route));
        }
    }

    #[test]
    fn percent_encoding_handles_special_icon_names() {
        let route = Route::Catalog {
            library: "logos".into(),
            icon: Some("c++ icon".into()),
        };
        let hash = route.to_hash();
        assert_eq!(hash, "#/icons/logos/c%2B%2B%20icon");
        assert_eq!(Route::parse(&hash), Some(route));
    }

    #[test]
    fn short_animated_standard_routes_stay_in_animated_mode() {
        assert_eq!(
            Route::parse("#/standard/animated"),
            Some(Route::Standard {
                animated: true,
                set: "kubai-line".into(),
                icon: "search".into(),
            })
        );
        assert_eq!(
            Route::parse("#/standard/animated/kubai"),
            Some(Route::Standard {
                animated: true,
                set: "kubai".into(),
                icon: "search".into(),
            })
        );
    }
}
