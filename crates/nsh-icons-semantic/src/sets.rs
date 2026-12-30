//! Curated, actively maintained UI icon sets participating in the semantic intersection.

use core::fmt;
use core::str::FromStr;

use crate::SemanticIcon;

/// A curated, permissive-licensed UI icon set supported by the semantic intersection.
///
/// Every [`SemanticIcon`] has a verified mapping in every [`IconSet`] variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum IconSet {
    /// Kubai Layered (`nsh-icons-kubai`, prefix `"kubai"`).
    Kubai = 0,
    /// Kubai Duotone (`nsh-icons-kubai`, prefix `"kubai-duotone"`).
    KubaiDuotone = 1,
    /// Kubai Line (`nsh-icons-kubai`, prefix `"kubai-line"`).
    KubaiLine = 2,
    /// Lucide (`nsh-icons-lucide`, prefix `"lucide"`).
    Lucide = 3,
    /// Tabler Icons (`nsh-icons-tabler`, prefix `"tabler"`).
    Tabler = 4,
    /// Phosphor Icons (`nsh-icons-ph`, prefix `"ph"`).
    Phosphor = 5,
    /// Remix Icon (`nsh-icons-ri`, prefix `"ri"`).
    Remix = 6,
    /// MingCute (`nsh-icons-mingcute`, prefix `"mingcute"`).
    MingCute = 7,
    /// Google Material Symbols (`nsh-icons-material-symbols`, prefix `"material-symbols"`).
    MaterialSymbols = 8,
    /// Microsoft Fluent UI System Icons (`nsh-icons-fluent`, prefix `"fluent"`).
    Fluent = 9,
    /// Hugeicons (`nsh-icons-hugeicons`, prefix `"hugeicons"`).
    Hugeicons = 10,
    /// Material Design Icons (`nsh-icons-mdi`, prefix `"mdi"`).
    Mdi = 11,
    /// Energy Icons (`nsh-icons-energy-icons`, prefix `"energy-icons"`).
    EnergyIcons = 12,
    /// Boxicons (`nsh-icons-boxicons`, prefix `"boxicons"`).
    Boxicons = 13,
    /// Withicons Clay (`nsh-icons-withicons-clay`, prefix `"withicons-clay"`).
    WithiconsClay = 14,
    /// Withicons Glass (`nsh-icons-withicons-glass`, prefix `"withicons-glass"`).
    WithiconsGlass = 15,
    /// Withicons Soft 3D (`nsh-icons-withicons-soft3d`, prefix `"withicons-soft3d"`).
    WithiconsSoft3d = 16,
    /// Withicons Bento (`nsh-icons-withicons-bento`, prefix `"withicons-bento"`).
    WithiconsBento = 17,
    /// Withicons Pastel (`nsh-icons-withicons-pastel`, prefix `"withicons-pastel"`).
    WithiconsPastel = 18,
    /// Withicons Liquid (`nsh-icons-withicons-liquid`, prefix `"withicons-liquid"`).
    WithiconsLiquid = 19,
    /// Withicons Sticker (`nsh-icons-withicons-sticker`, prefix `"withicons-sticker"`).
    WithiconsSticker = 20,
    /// Withicons Retro (`nsh-icons-withicons-retro`, prefix `"withicons-retro"`).
    WithiconsRetro = 21,
}

impl IconSet {
    /// Number of curated icon sets in the intersection.
    pub const COUNT: usize = 22;

    /// All curated icon sets in canonical priority order.
    pub const ALL: &'static [IconSet] = &[
        IconSet::Kubai,
        IconSet::KubaiDuotone,
        IconSet::KubaiLine,
        IconSet::Lucide,
        IconSet::Tabler,
        IconSet::Phosphor,
        IconSet::Remix,
        IconSet::MingCute,
        IconSet::MaterialSymbols,
        IconSet::Fluent,
        IconSet::Hugeicons,
        IconSet::Mdi,
        IconSet::EnergyIcons,
        IconSet::Boxicons,
        IconSet::WithiconsClay,
        IconSet::WithiconsGlass,
        IconSet::WithiconsSoft3d,
        IconSet::WithiconsBento,
        IconSet::WithiconsPastel,
        IconSet::WithiconsLiquid,
        IconSet::WithiconsSticker,
        IconSet::WithiconsRetro,
    ];

    /// Converts a raw `u8` discriminant back into an [`IconSet`].
    pub(crate) const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Kubai),
            1 => Some(Self::KubaiDuotone),
            2 => Some(Self::KubaiLine),
            3 => Some(Self::Lucide),
            4 => Some(Self::Tabler),
            5 => Some(Self::Phosphor),
            6 => Some(Self::Remix),
            7 => Some(Self::MingCute),
            8 => Some(Self::MaterialSymbols),
            9 => Some(Self::Fluent),
            10 => Some(Self::Hugeicons),
            11 => Some(Self::Mdi),
            12 => Some(Self::EnergyIcons),
            13 => Some(Self::Boxicons),
            14 => Some(Self::WithiconsClay),
            15 => Some(Self::WithiconsGlass),
            16 => Some(Self::WithiconsSoft3d),
            17 => Some(Self::WithiconsBento),
            18 => Some(Self::WithiconsPastel),
            19 => Some(Self::WithiconsLiquid),
            20 => Some(Self::WithiconsSticker),
            21 => Some(Self::WithiconsRetro),
            _ => None,
        }
    }

    /// Returns the collection prefix used in `nsh-icon://<prefix>/<name>` URIs.
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Kubai => "kubai",
            Self::KubaiDuotone => "kubai-duotone",
            Self::KubaiLine => "kubai-line",
            Self::Lucide => "lucide",
            Self::Tabler => "tabler",
            Self::Phosphor => "ph",
            Self::Remix => "ri",
            Self::MingCute => "mingcute",
            Self::MaterialSymbols => "material-symbols",
            Self::Fluent => "fluent",
            Self::Hugeicons => "hugeicons",
            Self::Mdi => "mdi",
            Self::EnergyIcons => "energy-icons",
            Self::Boxicons => "boxicons",
            Self::WithiconsClay => "withicons-clay",
            Self::WithiconsGlass => "withicons-glass",
            Self::WithiconsSoft3d => "withicons-soft3d",
            Self::WithiconsBento => "withicons-bento",
            Self::WithiconsPastel => "withicons-pastel",
            Self::WithiconsLiquid => "withicons-liquid",
            Self::WithiconsSticker => "withicons-sticker",
            Self::WithiconsRetro => "withicons-retro",
        }
    }

    /// Returns the human-readable upstream display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Kubai => "Kubai",
            Self::KubaiDuotone => "Kubai Duotone",
            Self::KubaiLine => "Kubai Line",
            Self::Lucide => "Lucide",
            Self::Tabler => "Tabler Icons",
            Self::Phosphor => "Phosphor",
            Self::Remix => "Remix Icon",
            Self::MingCute => "MingCute",
            Self::MaterialSymbols => "Material Symbols",
            Self::Fluent => "Fluent UI System Icons",
            Self::Hugeicons => "Hugeicons",
            Self::Mdi => "Material Design Icons",
            Self::EnergyIcons => "Energy Icons",
            Self::Boxicons => "Boxicons",
            Self::WithiconsClay => "Withicons Clay",
            Self::WithiconsGlass => "Withicons Glass",
            Self::WithiconsSoft3d => "Withicons Soft 3D",
            Self::WithiconsBento => "Withicons Bento",
            Self::WithiconsPastel => "Withicons Pastel",
            Self::WithiconsLiquid => "Withicons Liquid",
            Self::WithiconsSticker => "Withicons Sticker",
            Self::WithiconsRetro => "Withicons Retro",
        }
    }

    /// Returns the Cargo / `nshm` crate name that supplies this icon set.
    pub const fn crate_name(self) -> &'static str {
        match self {
            Self::Kubai | Self::KubaiDuotone | Self::KubaiLine => "nsh-icons-kubai",
            Self::Lucide => "nsh-icons-lucide",
            Self::Tabler => "nsh-icons-tabler",
            Self::Phosphor => "nsh-icons-ph",
            Self::Remix => "nsh-icons-ri",
            Self::MingCute => "nsh-icons-mingcute",
            Self::MaterialSymbols => "nsh-icons-material-symbols",
            Self::Fluent => "nsh-icons-fluent",
            Self::Hugeicons => "nsh-icons-hugeicons",
            Self::Mdi => "nsh-icons-mdi",
            Self::EnergyIcons => "nsh-icons-energy-icons",
            Self::Boxicons => "nsh-icons-boxicons",
            Self::WithiconsClay => "nsh-icons-withicons-clay",
            Self::WithiconsGlass => "nsh-icons-withicons-glass",
            Self::WithiconsSoft3d => "nsh-icons-withicons-soft3d",
            Self::WithiconsBento => "nsh-icons-withicons-bento",
            Self::WithiconsPastel => "nsh-icons-withicons-pastel",
            Self::WithiconsLiquid => "nsh-icons-withicons-liquid",
            Self::WithiconsSticker => "nsh-icons-withicons-sticker",
            Self::WithiconsRetro => "nsh-icons-withicons-retro",
        }
    }

    /// Looks up an [`IconSet`] by its collection prefix (for example `"lucide"` or `"ph"`).
    pub fn from_prefix(prefix: &str) -> Option<Self> {
        match prefix {
            "kubai" => Some(Self::Kubai),
            "kubai-duotone" => Some(Self::KubaiDuotone),
            "kubai-line" => Some(Self::KubaiLine),
            "lucide" => Some(Self::Lucide),
            "tabler" => Some(Self::Tabler),
            "ph" => Some(Self::Phosphor),
            "ri" => Some(Self::Remix),
            "mingcute" => Some(Self::MingCute),
            "material-symbols" => Some(Self::MaterialSymbols),
            "fluent" => Some(Self::Fluent),
            "hugeicons" => Some(Self::Hugeicons),
            "mdi" => Some(Self::Mdi),
            "energy-icons" => Some(Self::EnergyIcons),
            "boxicons" => Some(Self::Boxicons),
            "withicons-clay" => Some(Self::WithiconsClay),
            "withicons-glass" => Some(Self::WithiconsGlass),
            "withicons-soft3d" => Some(Self::WithiconsSoft3d),
            "withicons-bento" => Some(Self::WithiconsBento),
            "withicons-pastel" => Some(Self::WithiconsPastel),
            "withicons-liquid" => Some(Self::WithiconsLiquid),
            "withicons-sticker" => Some(Self::WithiconsSticker),
            "withicons-retro" => Some(Self::WithiconsRetro),
            _ => None,
        }
    }

    /// Returns the exact upstream icon name for `icon` inside this set.
    pub const fn icon_name(self, icon: SemanticIcon) -> &'static str {
        icon.name_in(self)
    }

    /// Returns the `nsh-icon://<prefix>/<name>` URI for `icon` inside this set.
    pub fn icon_uri(self, icon: SemanticIcon) -> String {
        icon.uri_in(self)
    }
}

impl fmt::Display for IconSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.prefix())
    }
}

impl FromStr for IconSet {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_prefix(s).ok_or(())
    }
}
