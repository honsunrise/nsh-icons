//! Curated animated icon sets and verified animated semantic intersection.

use core::fmt;
use core::str::FromStr;
use core::sync::atomic::{AtomicU8, Ordering};

use nsh_icons_core::{
    COLLECTION_URI_SCHEME, Icon, RenderOptions, Rgb, emit_compiled_svg, registered_collections,
    resolve_custom_svg, resolve_icon,
};

use crate::{SemanticCategory, SemanticIcon};

/// Custom URI prefix handled by the animated semantic resolver
/// (`"nsh-icon://semantic-animated/<key>"`).
pub const ANIMATED_SEMANTIC_URI_PREFIX: &str = "semantic-animated";

/// A curated, permissive-licensed animated UI icon set participating in the
/// animated semantic intersection.
///
/// Every [`AnimatedSemanticIcon`] has a verified, natively animated mapping in
/// every [`AnimatedIconSet`] variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AnimatedIconSet {
    /// Kubai Layered (`nsh-icons-kubai`, prefix `"kubai"`).
    Kubai = 0,
    /// Kubai Duotone (`nsh-icons-kubai`, prefix `"kubai-duotone"`).
    KubaiDuotone = 1,
    /// Kubai Line (`nsh-icons-kubai`, prefix `"kubai-line"`).
    KubaiLine = 2,
    /// AnimateIcons (`nsh-icons-animateicons`, prefix `"animateicons"`).
    AnimateIcons = 3,
    /// Heroicons Animated (`nsh-icons-heroicons-animated`, prefix `"heroicons-animated"`).
    HeroiconsAnimated = 4,
}

impl AnimatedIconSet {
    /// Number of curated animated icon sets in the intersection.
    pub const COUNT: usize = 5;

    /// All curated animated icon sets in canonical priority order.
    pub const ALL: &'static [AnimatedIconSet] = &[
        AnimatedIconSet::Kubai,
        AnimatedIconSet::KubaiDuotone,
        AnimatedIconSet::KubaiLine,
        AnimatedIconSet::AnimateIcons,
        AnimatedIconSet::HeroiconsAnimated,
    ];

    pub(crate) const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Kubai),
            1 => Some(Self::KubaiDuotone),
            2 => Some(Self::KubaiLine),
            3 => Some(Self::AnimateIcons),
            4 => Some(Self::HeroiconsAnimated),
            _ => None,
        }
    }

    /// Returns the collection prefix used in `nsh-icon://<prefix>/<name>` URIs.
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Kubai => "kubai",
            Self::KubaiDuotone => "kubai-duotone",
            Self::KubaiLine => "kubai-line",
            Self::AnimateIcons => "animateicons",
            Self::HeroiconsAnimated => "heroicons-animated",
        }
    }

    /// Returns the human-readable upstream display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Kubai => "Kubai",
            Self::KubaiDuotone => "Kubai Duotone",
            Self::KubaiLine => "Kubai Line",
            Self::AnimateIcons => "AnimateIcons",
            Self::HeroiconsAnimated => "Heroicons Animated",
        }
    }

    /// Returns the Cargo / `nshm` crate name that supplies this animated icon set.
    pub const fn crate_name(self) -> &'static str {
        match self {
            Self::Kubai | Self::KubaiDuotone | Self::KubaiLine => "nsh-icons-kubai",
            Self::AnimateIcons => "nsh-icons-animateicons",
            Self::HeroiconsAnimated => "nsh-icons-heroicons-animated",
        }
    }

    /// Looks up an [`AnimatedIconSet`] by its collection prefix.
    pub fn from_prefix(prefix: &str) -> Option<Self> {
        match prefix {
            "kubai" => Some(Self::Kubai),
            "kubai-duotone" => Some(Self::KubaiDuotone),
            "kubai-line" => Some(Self::KubaiLine),
            "animateicons" => Some(Self::AnimateIcons),
            "heroicons-animated" => Some(Self::HeroiconsAnimated),
            _ => None,
        }
    }

    /// Returns the exact upstream icon name for `icon` inside this animated set.
    pub const fn icon_name(self, icon: AnimatedSemanticIcon) -> &'static str {
        icon.name_in(self)
    }

    /// Returns the `nsh-icon://<prefix>/<name>` URI for `icon` inside this animated set.
    pub fn icon_uri(self, icon: AnimatedSemanticIcon) -> String {
        icon.uri_in(self)
    }
}

impl fmt::Display for AnimatedIconSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.prefix())
    }
}

impl FromStr for AnimatedIconSet {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_prefix(s).ok_or(())
    }
}

/// A canonical animated UI icon guaranteed to exist and carry native motion across
/// all 5 curated [`AnimatedIconSet`]s (147 icons, 1-to-1 subset of [`SemanticIcon`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum AnimatedSemanticIcon {
    /// Canonical animated `home` icon (Navigation).
    Home = 0,
    /// Canonical animated `menu` icon (Navigation).
    Menu = 1,
    /// Canonical animated `arrow-left-right` icon (Navigation).
    ArrowLeftRight = 2,
    /// Canonical animated `arrow-up-down` icon (Navigation).
    ArrowUpDown = 3,
    /// Canonical animated `corner-down-right` icon (Navigation).
    CornerDownRight = 4,
    /// Canonical animated `external-link` icon (Navigation).
    ExternalLink = 5,
    /// Canonical animated `log-in` icon (Navigation).
    LogIn = 6,
    /// Canonical animated `log-out` icon (Navigation).
    LogOut = 7,
    /// Canonical animated `more-horizontal` icon (Navigation).
    MoreHorizontal = 8,
    /// Canonical animated `map` icon (Navigation).
    Map = 9,
    /// Canonical animated `map-pin` icon (Navigation).
    MapPin = 10,
    /// Canonical animated `globe` icon (Navigation).
    Globe = 11,
    /// Canonical animated `mouse-pointer` icon (Navigation).
    MousePointer = 12,
    /// Canonical animated `search` icon (Actions).
    Search = 13,
    /// Canonical animated `edit` icon (Actions).
    Edit = 14,
    /// Canonical animated `trash` icon (Actions).
    Trash = 15,
    /// Canonical animated `copy` icon (Actions).
    Copy = 16,
    /// Canonical animated `clipboard` icon (Actions).
    Clipboard = 17,
    /// Canonical animated `download` icon (Actions).
    Download = 18,
    /// Canonical animated `share` icon (Actions).
    Share = 19,
    /// Canonical animated `send` icon (Actions).
    Send = 20,
    /// Canonical animated `refresh` icon (Actions).
    Refresh = 21,
    /// Canonical animated `undo` icon (Actions).
    Undo = 22,
    /// Canonical animated `redo` icon (Actions).
    Redo = 23,
    /// Canonical animated `filter` icon (Actions).
    Filter = 24,
    /// Canonical animated `sliders` icon (Actions).
    Sliders = 25,
    /// Canonical animated `link` icon (Actions).
    Link = 26,
    /// Canonical animated `maximize` icon (Actions).
    Maximize = 27,
    /// Canonical animated `minimize` icon (Actions).
    Minimize = 28,
    /// Canonical animated `zoom-in` icon (Actions).
    ZoomIn = 29,
    /// Canonical animated `zoom-out` icon (Actions).
    ZoomOut = 30,
    /// Canonical animated `scissors` icon (Actions).
    Scissors = 31,
    /// Canonical animated `bookmark` icon (Actions).
    Bookmark = 32,
    /// Canonical animated `printer` icon (Actions).
    Printer = 33,
    /// Canonical animated `power` icon (Actions).
    Power = 34,
    /// Canonical animated `eye-dropper` icon (Actions).
    EyeDropper = 35,
    /// Canonical animated `info` icon (Status).
    Info = 36,
    /// Canonical animated `alert-circle` icon (Status).
    AlertCircle = 37,
    /// Canonical animated `alert-triangle` icon (Status).
    AlertTriangle = 38,
    /// Canonical animated `help-circle` icon (Status).
    HelpCircle = 39,
    /// Canonical animated `check-circle` icon (Status).
    CheckCircle = 40,
    /// Canonical animated `close-circle` icon (Status).
    CloseCircle = 41,
    /// Canonical animated `plus-circle` icon (Status).
    PlusCircle = 42,
    /// Canonical animated `minus-circle` icon (Status).
    MinusCircle = 43,
    /// Canonical animated `ban` icon (Status).
    Ban = 44,
    /// Canonical animated `star` icon (Status).
    Star = 45,
    /// Canonical animated `heart` icon (Status).
    Heart = 46,
    /// Canonical animated `flag` icon (Status).
    Flag = 47,
    /// Canonical animated `bell` icon (Status).
    Bell = 48,
    /// Canonical animated `bell-ring` icon (Status).
    BellRing = 49,
    /// Canonical animated `bell-off` icon (Status).
    BellOff = 50,
    /// Canonical animated `sparkles` icon (Status).
    Sparkles = 51,
    /// Canonical animated `flame` icon (Status).
    Flame = 52,
    /// Canonical animated `zap` icon (Status).
    Zap = 53,
    /// Canonical animated `lightbulb` icon (Status).
    Lightbulb = 54,
    /// Canonical animated `trophy` icon (Status).
    Trophy = 55,
    /// Canonical animated `file` icon (Files).
    File = 56,
    /// Canonical animated `file-text` icon (Files).
    FileText = 57,
    /// Canonical animated `file-plus` icon (Files).
    FilePlus = 58,
    /// Canonical animated `folder` icon (Files).
    Folder = 59,
    /// Canonical animated `folder-open` icon (Files).
    FolderOpen = 60,
    /// Canonical animated `folder-plus` icon (Files).
    FolderPlus = 61,
    /// Canonical animated `archive` icon (Files).
    Archive = 62,
    /// Canonical animated `book-open` icon (Files).
    BookOpen = 63,
    /// Canonical animated `package` icon (Files).
    Package = 64,
    /// Canonical animated `mail` icon (Communication).
    Mail = 65,
    /// Canonical animated `inbox` icon (Communication).
    Inbox = 66,
    /// Canonical animated `message` icon (Communication).
    Message = 67,
    /// Canonical animated `messages` icon (Communication).
    Messages = 68,
    /// Canonical animated `phone` icon (Communication).
    Phone = 69,
    /// Canonical animated `contact` icon (Communication).
    Contact = 70,
    /// Canonical animated `at-sign` icon (Communication).
    AtSign = 71,
    /// Canonical animated `megaphone` icon (Communication).
    Megaphone = 72,
    /// Canonical animated `rss` icon (Communication).
    Rss = 73,
    /// Canonical animated `user` icon (User).
    User = 74,
    /// Canonical animated `users` icon (User).
    Users = 75,
    /// Canonical animated `user-minus` icon (User).
    UserMinus = 76,
    /// Canonical animated `lock` icon (User).
    Lock = 77,
    /// Canonical animated `unlock` icon (User).
    Unlock = 78,
    /// Canonical animated `key` icon (User).
    Key = 79,
    /// Canonical animated `fingerprint` icon (User).
    Fingerprint = 80,
    /// Canonical animated `eye` icon (User).
    Eye = 81,
    /// Canonical animated `eye-off` icon (User).
    EyeOff = 82,
    /// Canonical animated `play` icon (Media).
    Play = 83,
    /// Canonical animated `pause` icon (Media).
    Pause = 84,
    /// Canonical animated `stop` icon (Media).
    Stop = 85,
    /// Canonical animated `fast-forward` icon (Media).
    FastForward = 86,
    /// Canonical animated `rewind` icon (Media).
    Rewind = 87,
    /// Canonical animated `volume` icon (Media).
    Volume = 88,
    /// Canonical animated `volume-mute` icon (Media).
    VolumeMute = 89,
    /// Canonical animated `mic` icon (Media).
    Mic = 90,
    /// Canonical animated `camera` icon (Media).
    Camera = 91,
    /// Canonical animated `image` icon (Media).
    Image = 92,
    /// Canonical animated `video` icon (Media).
    Video = 93,
    /// Canonical animated `film` icon (Media).
    Film = 94,
    /// Canonical animated `music` icon (Media).
    Music = 95,
    /// Canonical animated `radio` icon (Media).
    Radio = 96,
    /// Canonical animated `monitor` icon (Device).
    Monitor = 97,
    /// Canonical animated `tablet` icon (Device).
    Tablet = 98,
    /// Canonical animated `smartphone` icon (Device).
    Smartphone = 99,
    /// Canonical animated `tv` icon (Device).
    Tv = 100,
    /// Canonical animated `cpu` icon (Device).
    Cpu = 101,
    /// Canonical animated `server` icon (Device).
    Server = 102,
    /// Canonical animated `database` icon (Device).
    Database = 103,
    /// Canonical animated `cloud` icon (Device).
    Cloud = 104,
    /// Canonical animated `wifi` icon (Device).
    Wifi = 105,
    /// Canonical animated `signal` icon (Device).
    Signal = 106,
    /// Canonical animated `battery-low` icon (Device).
    BatteryLow = 107,
    /// Canonical animated `code` icon (Device).
    Code = 108,
    /// Canonical animated `terminal` icon (Device).
    Terminal = 109,
    /// Canonical animated `bug` icon (Device).
    Bug = 110,
    /// Canonical animated `rocket` icon (Device).
    Rocket = 111,
    /// Canonical animated `flask` icon (Device).
    Flask = 112,
    /// Canonical animated `grid` icon (Layout).
    Grid = 113,
    /// Canonical animated `layout-dashboard` icon (Layout).
    LayoutDashboard = 114,
    /// Canonical animated `list-checks` icon (Layout).
    ListChecks = 115,
    /// Canonical animated `table` icon (Layout).
    Table = 116,
    /// Canonical animated `layers` icon (Layout).
    Layers = 117,
    /// Canonical animated `sidebar` icon (Layout).
    Sidebar = 118,
    /// Canonical animated `window` icon (Layout).
    Window = 119,
    /// Canonical animated `component` icon (Layout).
    Component = 120,
    /// Canonical animated `calendar` icon (Commerce).
    Calendar = 121,
    /// Canonical animated `calendar-days` icon (Commerce).
    CalendarDays = 122,
    /// Canonical animated `clock` icon (Commerce).
    Clock = 123,
    /// Canonical animated `shopping-cart` icon (Commerce).
    ShoppingCart = 124,
    /// Canonical animated `shopping-bag` icon (Commerce).
    ShoppingBag = 125,
    /// Canonical animated `store` icon (Commerce).
    Store = 126,
    /// Canonical animated `credit-card` icon (Commerce).
    CreditCard = 127,
    /// Canonical animated `wallet` icon (Commerce).
    Wallet = 128,
    /// Canonical animated `banknote` icon (Commerce).
    Banknote = 129,
    /// Canonical animated `receipt` icon (Commerce).
    Receipt = 130,
    /// Canonical animated `tag` icon (Commerce).
    Tag = 131,
    /// Canonical animated `ticket` icon (Commerce).
    Ticket = 132,
    /// Canonical animated `gift` icon (Commerce).
    Gift = 133,
    /// Canonical animated `briefcase` icon (Commerce).
    Briefcase = 134,
    /// Canonical animated `building` icon (Commerce).
    Building = 135,
    /// Canonical animated `bar-chart` icon (Commerce).
    BarChart = 136,
    /// Canonical animated `pie-chart` icon (Commerce).
    PieChart = 137,
    /// Canonical animated `trending-up` icon (Commerce).
    TrendingUp = 138,
    /// Canonical animated `trending-down` icon (Commerce).
    TrendingDown = 139,
    /// Canonical animated `presentation` icon (Commerce).
    Presentation = 140,
    /// Canonical animated `truck` icon (Travel).
    Truck = 141,
    /// Canonical animated `sun` icon (Weather).
    Sun = 142,
    /// Canonical animated `moon` icon (Weather).
    Moon = 143,
    /// Canonical animated `settings` icon (System).
    Settings = 144,
    /// Canonical animated `wrench` icon (System).
    Wrench = 145,
    /// Canonical animated `graduation-cap` icon (System).
    GraduationCap = 146,
}

impl AnimatedSemanticIcon {
    /// Total number of verified animated semantic icons in the intersection.
    pub const COUNT: usize = 147;

    /// All verified animated semantic icons in canonical order.
    pub const ALL: &'static [AnimatedSemanticIcon] = &[
        AnimatedSemanticIcon::Home,
        AnimatedSemanticIcon::Menu,
        AnimatedSemanticIcon::ArrowLeftRight,
        AnimatedSemanticIcon::ArrowUpDown,
        AnimatedSemanticIcon::CornerDownRight,
        AnimatedSemanticIcon::ExternalLink,
        AnimatedSemanticIcon::LogIn,
        AnimatedSemanticIcon::LogOut,
        AnimatedSemanticIcon::MoreHorizontal,
        AnimatedSemanticIcon::Map,
        AnimatedSemanticIcon::MapPin,
        AnimatedSemanticIcon::Globe,
        AnimatedSemanticIcon::MousePointer,
        AnimatedSemanticIcon::Search,
        AnimatedSemanticIcon::Edit,
        AnimatedSemanticIcon::Trash,
        AnimatedSemanticIcon::Copy,
        AnimatedSemanticIcon::Clipboard,
        AnimatedSemanticIcon::Download,
        AnimatedSemanticIcon::Share,
        AnimatedSemanticIcon::Send,
        AnimatedSemanticIcon::Refresh,
        AnimatedSemanticIcon::Undo,
        AnimatedSemanticIcon::Redo,
        AnimatedSemanticIcon::Filter,
        AnimatedSemanticIcon::Sliders,
        AnimatedSemanticIcon::Link,
        AnimatedSemanticIcon::Maximize,
        AnimatedSemanticIcon::Minimize,
        AnimatedSemanticIcon::ZoomIn,
        AnimatedSemanticIcon::ZoomOut,
        AnimatedSemanticIcon::Scissors,
        AnimatedSemanticIcon::Bookmark,
        AnimatedSemanticIcon::Printer,
        AnimatedSemanticIcon::Power,
        AnimatedSemanticIcon::EyeDropper,
        AnimatedSemanticIcon::Info,
        AnimatedSemanticIcon::AlertCircle,
        AnimatedSemanticIcon::AlertTriangle,
        AnimatedSemanticIcon::HelpCircle,
        AnimatedSemanticIcon::CheckCircle,
        AnimatedSemanticIcon::CloseCircle,
        AnimatedSemanticIcon::PlusCircle,
        AnimatedSemanticIcon::MinusCircle,
        AnimatedSemanticIcon::Ban,
        AnimatedSemanticIcon::Star,
        AnimatedSemanticIcon::Heart,
        AnimatedSemanticIcon::Flag,
        AnimatedSemanticIcon::Bell,
        AnimatedSemanticIcon::BellRing,
        AnimatedSemanticIcon::BellOff,
        AnimatedSemanticIcon::Sparkles,
        AnimatedSemanticIcon::Flame,
        AnimatedSemanticIcon::Zap,
        AnimatedSemanticIcon::Lightbulb,
        AnimatedSemanticIcon::Trophy,
        AnimatedSemanticIcon::File,
        AnimatedSemanticIcon::FileText,
        AnimatedSemanticIcon::FilePlus,
        AnimatedSemanticIcon::Folder,
        AnimatedSemanticIcon::FolderOpen,
        AnimatedSemanticIcon::FolderPlus,
        AnimatedSemanticIcon::Archive,
        AnimatedSemanticIcon::BookOpen,
        AnimatedSemanticIcon::Package,
        AnimatedSemanticIcon::Mail,
        AnimatedSemanticIcon::Inbox,
        AnimatedSemanticIcon::Message,
        AnimatedSemanticIcon::Messages,
        AnimatedSemanticIcon::Phone,
        AnimatedSemanticIcon::Contact,
        AnimatedSemanticIcon::AtSign,
        AnimatedSemanticIcon::Megaphone,
        AnimatedSemanticIcon::Rss,
        AnimatedSemanticIcon::User,
        AnimatedSemanticIcon::Users,
        AnimatedSemanticIcon::UserMinus,
        AnimatedSemanticIcon::Lock,
        AnimatedSemanticIcon::Unlock,
        AnimatedSemanticIcon::Key,
        AnimatedSemanticIcon::Fingerprint,
        AnimatedSemanticIcon::Eye,
        AnimatedSemanticIcon::EyeOff,
        AnimatedSemanticIcon::Play,
        AnimatedSemanticIcon::Pause,
        AnimatedSemanticIcon::Stop,
        AnimatedSemanticIcon::FastForward,
        AnimatedSemanticIcon::Rewind,
        AnimatedSemanticIcon::Volume,
        AnimatedSemanticIcon::VolumeMute,
        AnimatedSemanticIcon::Mic,
        AnimatedSemanticIcon::Camera,
        AnimatedSemanticIcon::Image,
        AnimatedSemanticIcon::Video,
        AnimatedSemanticIcon::Film,
        AnimatedSemanticIcon::Music,
        AnimatedSemanticIcon::Radio,
        AnimatedSemanticIcon::Monitor,
        AnimatedSemanticIcon::Tablet,
        AnimatedSemanticIcon::Smartphone,
        AnimatedSemanticIcon::Tv,
        AnimatedSemanticIcon::Cpu,
        AnimatedSemanticIcon::Server,
        AnimatedSemanticIcon::Database,
        AnimatedSemanticIcon::Cloud,
        AnimatedSemanticIcon::Wifi,
        AnimatedSemanticIcon::Signal,
        AnimatedSemanticIcon::BatteryLow,
        AnimatedSemanticIcon::Code,
        AnimatedSemanticIcon::Terminal,
        AnimatedSemanticIcon::Bug,
        AnimatedSemanticIcon::Rocket,
        AnimatedSemanticIcon::Flask,
        AnimatedSemanticIcon::Grid,
        AnimatedSemanticIcon::LayoutDashboard,
        AnimatedSemanticIcon::ListChecks,
        AnimatedSemanticIcon::Table,
        AnimatedSemanticIcon::Layers,
        AnimatedSemanticIcon::Sidebar,
        AnimatedSemanticIcon::Window,
        AnimatedSemanticIcon::Component,
        AnimatedSemanticIcon::Calendar,
        AnimatedSemanticIcon::CalendarDays,
        AnimatedSemanticIcon::Clock,
        AnimatedSemanticIcon::ShoppingCart,
        AnimatedSemanticIcon::ShoppingBag,
        AnimatedSemanticIcon::Store,
        AnimatedSemanticIcon::CreditCard,
        AnimatedSemanticIcon::Wallet,
        AnimatedSemanticIcon::Banknote,
        AnimatedSemanticIcon::Receipt,
        AnimatedSemanticIcon::Tag,
        AnimatedSemanticIcon::Ticket,
        AnimatedSemanticIcon::Gift,
        AnimatedSemanticIcon::Briefcase,
        AnimatedSemanticIcon::Building,
        AnimatedSemanticIcon::BarChart,
        AnimatedSemanticIcon::PieChart,
        AnimatedSemanticIcon::TrendingUp,
        AnimatedSemanticIcon::TrendingDown,
        AnimatedSemanticIcon::Presentation,
        AnimatedSemanticIcon::Truck,
        AnimatedSemanticIcon::Sun,
        AnimatedSemanticIcon::Moon,
        AnimatedSemanticIcon::Settings,
        AnimatedSemanticIcon::Wrench,
        AnimatedSemanticIcon::GraduationCap,
    ];

    /// Returns the stable kebab-case canonical key (identical to [`SemanticIcon::key`]).
    pub const fn key(self) -> &'static str {
        self.as_semantic().key()
    }

    /// Returns the logical UI category for this icon.
    pub const fn category(self) -> SemanticCategory {
        self.as_semantic().category()
    }

    /// Converts this animated icon into its corresponding [`SemanticIcon`].
    pub const fn as_semantic(self) -> SemanticIcon {
        TO_SEMANTIC[self as usize]
    }

    /// Converts a [`SemanticIcon`] into an [`AnimatedSemanticIcon`] when it belongs
    /// to the curated animated intersection.
    pub const fn from_semantic(icon: SemanticIcon) -> Option<Self> {
        match icon {
            SemanticIcon::Home => Some(Self::Home),
            SemanticIcon::Menu => Some(Self::Menu),
            SemanticIcon::ArrowLeftRight => Some(Self::ArrowLeftRight),
            SemanticIcon::ArrowUpDown => Some(Self::ArrowUpDown),
            SemanticIcon::CornerDownRight => Some(Self::CornerDownRight),
            SemanticIcon::ExternalLink => Some(Self::ExternalLink),
            SemanticIcon::LogIn => Some(Self::LogIn),
            SemanticIcon::LogOut => Some(Self::LogOut),
            SemanticIcon::MoreHorizontal => Some(Self::MoreHorizontal),
            SemanticIcon::Map => Some(Self::Map),
            SemanticIcon::MapPin => Some(Self::MapPin),
            SemanticIcon::Globe => Some(Self::Globe),
            SemanticIcon::MousePointer => Some(Self::MousePointer),
            SemanticIcon::Search => Some(Self::Search),
            SemanticIcon::Edit => Some(Self::Edit),
            SemanticIcon::Trash => Some(Self::Trash),
            SemanticIcon::Copy => Some(Self::Copy),
            SemanticIcon::Clipboard => Some(Self::Clipboard),
            SemanticIcon::Download => Some(Self::Download),
            SemanticIcon::Share => Some(Self::Share),
            SemanticIcon::Send => Some(Self::Send),
            SemanticIcon::Refresh => Some(Self::Refresh),
            SemanticIcon::Undo => Some(Self::Undo),
            SemanticIcon::Redo => Some(Self::Redo),
            SemanticIcon::Filter => Some(Self::Filter),
            SemanticIcon::Sliders => Some(Self::Sliders),
            SemanticIcon::Link => Some(Self::Link),
            SemanticIcon::Maximize => Some(Self::Maximize),
            SemanticIcon::Minimize => Some(Self::Minimize),
            SemanticIcon::ZoomIn => Some(Self::ZoomIn),
            SemanticIcon::ZoomOut => Some(Self::ZoomOut),
            SemanticIcon::Scissors => Some(Self::Scissors),
            SemanticIcon::Bookmark => Some(Self::Bookmark),
            SemanticIcon::Printer => Some(Self::Printer),
            SemanticIcon::Power => Some(Self::Power),
            SemanticIcon::EyeDropper => Some(Self::EyeDropper),
            SemanticIcon::Info => Some(Self::Info),
            SemanticIcon::AlertCircle => Some(Self::AlertCircle),
            SemanticIcon::AlertTriangle => Some(Self::AlertTriangle),
            SemanticIcon::HelpCircle => Some(Self::HelpCircle),
            SemanticIcon::CheckCircle => Some(Self::CheckCircle),
            SemanticIcon::CloseCircle => Some(Self::CloseCircle),
            SemanticIcon::PlusCircle => Some(Self::PlusCircle),
            SemanticIcon::MinusCircle => Some(Self::MinusCircle),
            SemanticIcon::Ban => Some(Self::Ban),
            SemanticIcon::Star => Some(Self::Star),
            SemanticIcon::Heart => Some(Self::Heart),
            SemanticIcon::Flag => Some(Self::Flag),
            SemanticIcon::Bell => Some(Self::Bell),
            SemanticIcon::BellRing => Some(Self::BellRing),
            SemanticIcon::BellOff => Some(Self::BellOff),
            SemanticIcon::Sparkles => Some(Self::Sparkles),
            SemanticIcon::Flame => Some(Self::Flame),
            SemanticIcon::Zap => Some(Self::Zap),
            SemanticIcon::Lightbulb => Some(Self::Lightbulb),
            SemanticIcon::Trophy => Some(Self::Trophy),
            SemanticIcon::File => Some(Self::File),
            SemanticIcon::FileText => Some(Self::FileText),
            SemanticIcon::FilePlus => Some(Self::FilePlus),
            SemanticIcon::Folder => Some(Self::Folder),
            SemanticIcon::FolderOpen => Some(Self::FolderOpen),
            SemanticIcon::FolderPlus => Some(Self::FolderPlus),
            SemanticIcon::Archive => Some(Self::Archive),
            SemanticIcon::BookOpen => Some(Self::BookOpen),
            SemanticIcon::Package => Some(Self::Package),
            SemanticIcon::Mail => Some(Self::Mail),
            SemanticIcon::Inbox => Some(Self::Inbox),
            SemanticIcon::Message => Some(Self::Message),
            SemanticIcon::Messages => Some(Self::Messages),
            SemanticIcon::Phone => Some(Self::Phone),
            SemanticIcon::Contact => Some(Self::Contact),
            SemanticIcon::AtSign => Some(Self::AtSign),
            SemanticIcon::Megaphone => Some(Self::Megaphone),
            SemanticIcon::Rss => Some(Self::Rss),
            SemanticIcon::User => Some(Self::User),
            SemanticIcon::Users => Some(Self::Users),
            SemanticIcon::UserMinus => Some(Self::UserMinus),
            SemanticIcon::Lock => Some(Self::Lock),
            SemanticIcon::Unlock => Some(Self::Unlock),
            SemanticIcon::Key => Some(Self::Key),
            SemanticIcon::Fingerprint => Some(Self::Fingerprint),
            SemanticIcon::Eye => Some(Self::Eye),
            SemanticIcon::EyeOff => Some(Self::EyeOff),
            SemanticIcon::Play => Some(Self::Play),
            SemanticIcon::Pause => Some(Self::Pause),
            SemanticIcon::Stop => Some(Self::Stop),
            SemanticIcon::FastForward => Some(Self::FastForward),
            SemanticIcon::Rewind => Some(Self::Rewind),
            SemanticIcon::Volume => Some(Self::Volume),
            SemanticIcon::VolumeMute => Some(Self::VolumeMute),
            SemanticIcon::Mic => Some(Self::Mic),
            SemanticIcon::Camera => Some(Self::Camera),
            SemanticIcon::Image => Some(Self::Image),
            SemanticIcon::Video => Some(Self::Video),
            SemanticIcon::Film => Some(Self::Film),
            SemanticIcon::Music => Some(Self::Music),
            SemanticIcon::Radio => Some(Self::Radio),
            SemanticIcon::Monitor => Some(Self::Monitor),
            SemanticIcon::Tablet => Some(Self::Tablet),
            SemanticIcon::Smartphone => Some(Self::Smartphone),
            SemanticIcon::Tv => Some(Self::Tv),
            SemanticIcon::Cpu => Some(Self::Cpu),
            SemanticIcon::Server => Some(Self::Server),
            SemanticIcon::Database => Some(Self::Database),
            SemanticIcon::Cloud => Some(Self::Cloud),
            SemanticIcon::Wifi => Some(Self::Wifi),
            SemanticIcon::Signal => Some(Self::Signal),
            SemanticIcon::BatteryLow => Some(Self::BatteryLow),
            SemanticIcon::Code => Some(Self::Code),
            SemanticIcon::Terminal => Some(Self::Terminal),
            SemanticIcon::Bug => Some(Self::Bug),
            SemanticIcon::Rocket => Some(Self::Rocket),
            SemanticIcon::Flask => Some(Self::Flask),
            SemanticIcon::Grid => Some(Self::Grid),
            SemanticIcon::LayoutDashboard => Some(Self::LayoutDashboard),
            SemanticIcon::ListChecks => Some(Self::ListChecks),
            SemanticIcon::Table => Some(Self::Table),
            SemanticIcon::Layers => Some(Self::Layers),
            SemanticIcon::Sidebar => Some(Self::Sidebar),
            SemanticIcon::Window => Some(Self::Window),
            SemanticIcon::Component => Some(Self::Component),
            SemanticIcon::Calendar => Some(Self::Calendar),
            SemanticIcon::CalendarDays => Some(Self::CalendarDays),
            SemanticIcon::Clock => Some(Self::Clock),
            SemanticIcon::ShoppingCart => Some(Self::ShoppingCart),
            SemanticIcon::ShoppingBag => Some(Self::ShoppingBag),
            SemanticIcon::Store => Some(Self::Store),
            SemanticIcon::CreditCard => Some(Self::CreditCard),
            SemanticIcon::Wallet => Some(Self::Wallet),
            SemanticIcon::Banknote => Some(Self::Banknote),
            SemanticIcon::Receipt => Some(Self::Receipt),
            SemanticIcon::Tag => Some(Self::Tag),
            SemanticIcon::Ticket => Some(Self::Ticket),
            SemanticIcon::Gift => Some(Self::Gift),
            SemanticIcon::Briefcase => Some(Self::Briefcase),
            SemanticIcon::Building => Some(Self::Building),
            SemanticIcon::BarChart => Some(Self::BarChart),
            SemanticIcon::PieChart => Some(Self::PieChart),
            SemanticIcon::TrendingUp => Some(Self::TrendingUp),
            SemanticIcon::TrendingDown => Some(Self::TrendingDown),
            SemanticIcon::Presentation => Some(Self::Presentation),
            SemanticIcon::Truck => Some(Self::Truck),
            SemanticIcon::Sun => Some(Self::Sun),
            SemanticIcon::Moon => Some(Self::Moon),
            SemanticIcon::Settings => Some(Self::Settings),
            SemanticIcon::Wrench => Some(Self::Wrench),
            SemanticIcon::GraduationCap => Some(Self::GraduationCap),
            _ => None,
        }
    }

    /// Returns the exact upstream icon name inside `set`.
    pub const fn name_in(self, set: AnimatedIconSet) -> &'static str {
        ANIMATED_MAPPINGS[self as usize][set as usize]
    }

    /// Returns the `nsh-icon://<prefix>/<name>` URI inside `set`.
    pub fn uri_in(self, set: AnimatedIconSet) -> String {
        animated_uri_in(set, self)
    }

    /// Looks up an [`AnimatedSemanticIcon`] by its stable kebab-case key.
    pub fn from_key(key: &str) -> Option<Self> {
        SemanticIcon::from_key(key).and_then(Self::from_semantic)
    }
}

impl From<AnimatedSemanticIcon> for SemanticIcon {
    fn from(value: AnimatedSemanticIcon) -> Self {
        value.as_semantic()
    }
}

impl fmt::Display for AnimatedSemanticIcon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl FromStr for AnimatedSemanticIcon {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_key(s).ok_or(())
    }
}

static TO_SEMANTIC: [SemanticIcon; AnimatedSemanticIcon::COUNT] = [
    SemanticIcon::Home,
    SemanticIcon::Menu,
    SemanticIcon::ArrowLeftRight,
    SemanticIcon::ArrowUpDown,
    SemanticIcon::CornerDownRight,
    SemanticIcon::ExternalLink,
    SemanticIcon::LogIn,
    SemanticIcon::LogOut,
    SemanticIcon::MoreHorizontal,
    SemanticIcon::Map,
    SemanticIcon::MapPin,
    SemanticIcon::Globe,
    SemanticIcon::MousePointer,
    SemanticIcon::Search,
    SemanticIcon::Edit,
    SemanticIcon::Trash,
    SemanticIcon::Copy,
    SemanticIcon::Clipboard,
    SemanticIcon::Download,
    SemanticIcon::Share,
    SemanticIcon::Send,
    SemanticIcon::Refresh,
    SemanticIcon::Undo,
    SemanticIcon::Redo,
    SemanticIcon::Filter,
    SemanticIcon::Sliders,
    SemanticIcon::Link,
    SemanticIcon::Maximize,
    SemanticIcon::Minimize,
    SemanticIcon::ZoomIn,
    SemanticIcon::ZoomOut,
    SemanticIcon::Scissors,
    SemanticIcon::Bookmark,
    SemanticIcon::Printer,
    SemanticIcon::Power,
    SemanticIcon::EyeDropper,
    SemanticIcon::Info,
    SemanticIcon::AlertCircle,
    SemanticIcon::AlertTriangle,
    SemanticIcon::HelpCircle,
    SemanticIcon::CheckCircle,
    SemanticIcon::CloseCircle,
    SemanticIcon::PlusCircle,
    SemanticIcon::MinusCircle,
    SemanticIcon::Ban,
    SemanticIcon::Star,
    SemanticIcon::Heart,
    SemanticIcon::Flag,
    SemanticIcon::Bell,
    SemanticIcon::BellRing,
    SemanticIcon::BellOff,
    SemanticIcon::Sparkles,
    SemanticIcon::Flame,
    SemanticIcon::Zap,
    SemanticIcon::Lightbulb,
    SemanticIcon::Trophy,
    SemanticIcon::File,
    SemanticIcon::FileText,
    SemanticIcon::FilePlus,
    SemanticIcon::Folder,
    SemanticIcon::FolderOpen,
    SemanticIcon::FolderPlus,
    SemanticIcon::Archive,
    SemanticIcon::BookOpen,
    SemanticIcon::Package,
    SemanticIcon::Mail,
    SemanticIcon::Inbox,
    SemanticIcon::Message,
    SemanticIcon::Messages,
    SemanticIcon::Phone,
    SemanticIcon::Contact,
    SemanticIcon::AtSign,
    SemanticIcon::Megaphone,
    SemanticIcon::Rss,
    SemanticIcon::User,
    SemanticIcon::Users,
    SemanticIcon::UserMinus,
    SemanticIcon::Lock,
    SemanticIcon::Unlock,
    SemanticIcon::Key,
    SemanticIcon::Fingerprint,
    SemanticIcon::Eye,
    SemanticIcon::EyeOff,
    SemanticIcon::Play,
    SemanticIcon::Pause,
    SemanticIcon::Stop,
    SemanticIcon::FastForward,
    SemanticIcon::Rewind,
    SemanticIcon::Volume,
    SemanticIcon::VolumeMute,
    SemanticIcon::Mic,
    SemanticIcon::Camera,
    SemanticIcon::Image,
    SemanticIcon::Video,
    SemanticIcon::Film,
    SemanticIcon::Music,
    SemanticIcon::Radio,
    SemanticIcon::Monitor,
    SemanticIcon::Tablet,
    SemanticIcon::Smartphone,
    SemanticIcon::Tv,
    SemanticIcon::Cpu,
    SemanticIcon::Server,
    SemanticIcon::Database,
    SemanticIcon::Cloud,
    SemanticIcon::Wifi,
    SemanticIcon::Signal,
    SemanticIcon::BatteryLow,
    SemanticIcon::Code,
    SemanticIcon::Terminal,
    SemanticIcon::Bug,
    SemanticIcon::Rocket,
    SemanticIcon::Flask,
    SemanticIcon::Grid,
    SemanticIcon::LayoutDashboard,
    SemanticIcon::ListChecks,
    SemanticIcon::Table,
    SemanticIcon::Layers,
    SemanticIcon::Sidebar,
    SemanticIcon::Window,
    SemanticIcon::Component,
    SemanticIcon::Calendar,
    SemanticIcon::CalendarDays,
    SemanticIcon::Clock,
    SemanticIcon::ShoppingCart,
    SemanticIcon::ShoppingBag,
    SemanticIcon::Store,
    SemanticIcon::CreditCard,
    SemanticIcon::Wallet,
    SemanticIcon::Banknote,
    SemanticIcon::Receipt,
    SemanticIcon::Tag,
    SemanticIcon::Ticket,
    SemanticIcon::Gift,
    SemanticIcon::Briefcase,
    SemanticIcon::Building,
    SemanticIcon::BarChart,
    SemanticIcon::PieChart,
    SemanticIcon::TrendingUp,
    SemanticIcon::TrendingDown,
    SemanticIcon::Presentation,
    SemanticIcon::Truck,
    SemanticIcon::Sun,
    SemanticIcon::Moon,
    SemanticIcon::Settings,
    SemanticIcon::Wrench,
    SemanticIcon::GraduationCap,
];

static ANIMATED_MAPPINGS: [[&str; AnimatedIconSet::COUNT]; AnimatedSemanticIcon::COUNT] = [
    ["home", "home", "home", "house", "home"],
    ["menu", "menu", "menu", "menu", "bars-3"],
    [
        "arrow-left-right",
        "arrow-left-right",
        "arrow-left-right",
        "arrow-left-right",
        "arrows-right-left",
    ],
    [
        "arrow-up-down",
        "arrow-up-down",
        "arrow-up-down",
        "arrow-up-down",
        "arrows-up-down",
    ],
    [
        "corner-down-right",
        "corner-down-right",
        "corner-down-right",
        "corner-down-right",
        "arrow-turn-down-right",
    ],
    [
        "external-link",
        "external-link",
        "external-link",
        "external-link",
        "arrow-top-right-on-square",
    ],
    [
        "log-in",
        "log-in",
        "log-in",
        "log-in",
        "arrow-right-end-on-rectangle",
    ],
    [
        "log-out",
        "log-out",
        "log-out",
        "log-out",
        "arrow-right-start-on-rectangle",
    ],
    [
        "more-horizontal",
        "more-horizontal",
        "more-horizontal",
        "ellipsis",
        "ellipsis-horizontal",
    ],
    ["map", "map", "map", "map", "map"],
    ["map-pin", "map-pin", "map-pin", "map-pin", "map-pin"],
    ["globe", "globe", "globe", "globe", "globe-alt"],
    [
        "cursor",
        "cursor",
        "cursor",
        "mouse-pointer",
        "cursor-arrow-rays",
    ],
    ["search", "search", "search", "search", "magnifying-glass"],
    ["pencil", "pencil", "pencil", "pencil", "pencil"],
    ["trash", "trash", "trash", "trash", "trash"],
    ["copy", "copy", "copy", "copy", "document-duplicate"],
    [
        "clipboard",
        "clipboard",
        "clipboard",
        "clipboard",
        "clipboard",
    ],
    [
        "download",
        "download",
        "download",
        "download",
        "arrow-down-tray",
    ],
    ["share", "share", "share", "share", "share"],
    ["send", "send", "send", "send", "paper-airplane"],
    ["sync", "sync", "sync", "refresh-cw", "arrow-path"],
    ["undo", "undo", "undo", "undo", "arrow-uturn-left"],
    ["redo", "redo", "redo", "redo", "arrow-uturn-right"],
    ["filter", "filter", "filter", "filter", "funnel"],
    [
        "sliders",
        "sliders",
        "sliders",
        "sliders-horizontal",
        "adjustments-horizontal",
    ],
    ["link", "link", "link", "link", "link"],
    [
        "maximize",
        "maximize",
        "maximize",
        "maximize",
        "arrows-pointing-out",
    ],
    [
        "minimize",
        "minimize",
        "minimize",
        "minimize",
        "arrows-pointing-in",
    ],
    [
        "zoom-in",
        "zoom-in",
        "zoom-in",
        "zoom-in",
        "magnifying-glass-plus",
    ],
    [
        "zoom-out",
        "zoom-out",
        "zoom-out",
        "zoom-out",
        "magnifying-glass-minus",
    ],
    ["scissors", "scissors", "scissors", "scissors", "scissors"],
    ["bookmark", "bookmark", "bookmark", "bookmark", "bookmark"],
    ["printer", "printer", "printer", "printer", "printer"],
    ["power", "power", "power", "power", "power"],
    ["pipette", "pipette", "pipette", "pipette", "eye-dropper"],
    ["info", "info", "info", "info", "information-circle"],
    [
        "circle-alert",
        "circle-alert",
        "circle-alert",
        "circle-alert",
        "exclamation-circle",
    ],
    [
        "triangle-alert",
        "triangle-alert",
        "triangle-alert",
        "triangle-alert",
        "exclamation-triangle",
    ],
    [
        "circle-help",
        "circle-help",
        "circle-help",
        "circle-question-mark",
        "question-mark-circle",
    ],
    [
        "circle-check",
        "circle-check",
        "circle-check",
        "circle-check",
        "check-circle",
    ],
    ["circle-x", "circle-x", "circle-x", "circle-x", "x-circle"],
    [
        "circle-plus",
        "circle-plus",
        "circle-plus",
        "circle-plus",
        "plus-circle",
    ],
    [
        "circle-minus",
        "circle-minus",
        "circle-minus",
        "circle-minus",
        "minus-circle",
    ],
    ["ban", "ban", "ban", "ban", "no-symbol"],
    ["star", "star", "star", "star", "star"],
    ["heart", "heart", "heart", "heart", "heart"],
    ["flag", "flag", "flag", "flag", "flag"],
    ["bell", "bell", "bell", "bell", "bell"],
    [
        "bell-ring",
        "bell-ring",
        "bell-ring",
        "bell-ring",
        "bell-alert",
    ],
    ["bell-off", "bell-off", "bell-off", "bell-off", "bell-slash"],
    ["sparkles", "sparkles", "sparkles", "sparkles", "sparkles"],
    ["flame", "flame", "flame", "flame", "fire"],
    ["zap", "zap", "zap", "zap", "bolt"],
    [
        "lightbulb",
        "lightbulb",
        "lightbulb",
        "lightbulb",
        "light-bulb",
    ],
    ["trophy", "trophy", "trophy", "trophy", "trophy"],
    ["file", "file", "file", "file", "document"],
    [
        "file-text",
        "file-text",
        "file-text",
        "file-text",
        "document-text",
    ],
    [
        "file-plus",
        "file-plus",
        "file-plus",
        "file-plus",
        "document-plus",
    ],
    ["folder", "folder", "folder", "folder", "folder"],
    [
        "folder-open",
        "folder-open",
        "folder-open",
        "folder-open",
        "folder-open",
    ],
    [
        "folder-plus",
        "folder-plus",
        "folder-plus",
        "folder-plus",
        "folder-plus",
    ],
    ["archive", "archive", "archive", "archive", "archive-box"],
    [
        "book-open",
        "book-open",
        "book-open",
        "book-open",
        "book-open",
    ],
    ["package", "package", "package", "package", "cube"],
    ["mail", "mail", "mail", "mail", "envelope"],
    ["inbox", "inbox", "inbox", "inbox", "inbox"],
    [
        "message-circle",
        "message-circle",
        "message-circle",
        "message-circle",
        "chat-bubble-oval-left",
    ],
    [
        "messages-square",
        "messages-square",
        "messages-square",
        "messages-square",
        "chat-bubble-left-right",
    ],
    ["phone", "phone", "phone", "phone", "phone"],
    [
        "contact-book",
        "contact",
        "contact",
        "contact",
        "identification",
    ],
    ["at-sign", "at-sign", "at-sign", "at-sign", "at-symbol"],
    [
        "megaphone",
        "megaphone",
        "megaphone",
        "megaphone",
        "megaphone",
    ],
    ["rss", "rss", "rss", "rss", "rss"],
    ["user", "user", "user", "user", "user"],
    ["users", "users", "users", "users", "users"],
    [
        "user-minus",
        "user-minus",
        "user-minus",
        "user-minus",
        "user-minus",
    ],
    ["lock", "lock", "lock", "lock", "lock-closed"],
    [
        "lock-open",
        "lock-open",
        "lock-open",
        "lock-open",
        "lock-open",
    ],
    ["key", "key", "key", "key", "key"],
    [
        "fingerprint",
        "fingerprint",
        "fingerprint",
        "fingerprint-pattern",
        "finger-print",
    ],
    ["eye", "eye", "eye", "eye", "eye"],
    ["eye-off", "eye-off", "eye-off", "eye-off", "eye-slash"],
    ["play", "play", "play", "play", "play"],
    ["pause", "pause", "pause", "pause", "pause"],
    ["stop", "stop", "stop", "square", "stop"],
    [
        "fast-forward",
        "fast-forward",
        "fast-forward",
        "fast-forward",
        "forward",
    ],
    ["rewind", "rewind", "rewind", "rewind", "backward"],
    ["volume", "volume", "volume-2", "volume-2", "speaker-wave"],
    [
        "volume-off",
        "volume-x",
        "volume-x",
        "volume-x",
        "speaker-x-mark",
    ],
    ["mic", "mic", "mic", "mic", "microphone"],
    ["camera", "camera", "camera", "camera", "camera"],
    ["image", "image", "image", "image", "photo"],
    ["video", "video", "video", "video", "video-camera"],
    ["film", "film", "film", "film", "film"],
    ["music", "music", "music", "music", "musical-note"],
    ["radio", "radio", "radio", "radio", "radio"],
    [
        "monitor",
        "monitor",
        "monitor",
        "monitor",
        "computer-desktop",
    ],
    ["tablet", "tablet", "tablet", "tablet", "device-tablet"],
    [
        "smartphone",
        "smartphone",
        "smartphone",
        "smartphone",
        "device-phone-mobile",
    ],
    ["tv", "tv", "tv", "tv", "tv"],
    ["cpu", "cpu", "cpu", "cpu", "cpu-chip"],
    ["server", "server", "server", "server", "server"],
    [
        "database",
        "database",
        "database",
        "database",
        "circle-stack",
    ],
    ["cloud", "cloud", "cloud", "cloud", "cloud"],
    ["wifi", "wifi", "wifi", "wifi", "wifi"],
    ["signal", "signal", "signal", "signal", "signal"],
    [
        "battery-low",
        "battery-low",
        "battery-low",
        "battery-low",
        "battery-0",
    ],
    ["code", "code", "code", "code", "code-bracket"],
    [
        "terminal",
        "terminal",
        "terminal",
        "terminal",
        "command-line",
    ],
    ["bug", "bug", "bug", "bug", "bug-ant"],
    ["rocket", "rocket", "rocket", "rocket", "rocket-launch"],
    ["flask", "flask", "flask", "flask-conical", "beaker"],
    [
        "grid",
        "layout-grid",
        "layout-grid",
        "layout-grid",
        "squares-2x2",
    ],
    [
        "layout-dashboard",
        "layout-dashboard",
        "layout-dashboard",
        "layout-dashboard",
        "rectangle-group",
    ],
    [
        "list-checks",
        "list-checks",
        "list-checks",
        "list-checks",
        "clipboard-document-check",
    ],
    ["table", "table", "table", "table", "table-cells"],
    ["layers", "layers", "layers", "layers", "square-3-stack-3d"],
    [
        "sidebar",
        "sidebar",
        "sidebar",
        "panel-left",
        "view-columns",
    ],
    [
        "app-window",
        "app-window",
        "app-window",
        "app-window",
        "window",
    ],
    [
        "component",
        "component",
        "component",
        "component",
        "puzzle-piece",
    ],
    ["calendar", "calendar", "calendar", "calendar", "calendar"],
    [
        "calendar-days",
        "calendar-days",
        "calendar-days",
        "calendar-days",
        "calendar-days",
    ],
    ["clock", "clock", "clock", "clock", "clock"],
    [
        "shopping-cart",
        "shopping-cart",
        "shopping-cart",
        "shopping-cart",
        "shopping-cart",
    ],
    [
        "shopping-bag",
        "shopping-bag",
        "shopping-bag",
        "shopping-bag",
        "shopping-bag",
    ],
    ["store", "store", "store", "store", "building-storefront"],
    [
        "credit-card",
        "credit-card",
        "credit-card",
        "credit-card",
        "credit-card",
    ],
    ["wallet", "wallet", "wallet", "wallet", "wallet"],
    ["banknote", "banknote", "banknote", "banknote", "banknotes"],
    [
        "receipt",
        "receipt",
        "receipt",
        "receipt",
        "receipt-percent",
    ],
    ["tag", "tag", "tag", "tag", "tag"],
    ["ticket", "ticket", "ticket", "ticket", "ticket"],
    ["gift", "gift", "gift", "gift", "gift"],
    [
        "briefcase",
        "briefcase",
        "briefcase",
        "briefcase",
        "briefcase",
    ],
    [
        "building",
        "building",
        "building",
        "building",
        "building-office",
    ],
    [
        "chart-bar",
        "chart-bar",
        "chart-bar",
        "chart-bar",
        "chart-bar",
    ],
    [
        "chart-pie",
        "chart-pie",
        "chart-pie",
        "chart-pie",
        "chart-pie",
    ],
    [
        "trending-up",
        "trending-up",
        "trending-up",
        "trending-up",
        "arrow-trending-up",
    ],
    [
        "trending-down",
        "trending-down",
        "trending-down",
        "trending-down",
        "arrow-trending-down",
    ],
    [
        "presentation",
        "presentation",
        "presentation",
        "presentation",
        "presentation-chart-bar",
    ],
    ["truck", "truck", "truck", "truck", "truck"],
    ["sun", "sun", "sun", "sun", "sun"],
    ["moon", "moon", "moon", "moon", "moon"],
    [
        "settings",
        "settings",
        "settings",
        "settings",
        "cog-6-tooth",
    ],
    ["wrench", "wrench", "wrench", "wrench", "wrench"],
    [
        "graduation-cap",
        "graduation-cap",
        "graduation-cap",
        "graduation-cap",
        "academic-cap",
    ],
];

const UNSET: u8 = u8::MAX;
static ACTIVE_ANIMATED_SET: AtomicU8 = AtomicU8::new(UNSET);

/// Sets the process-wide active [`AnimatedIconSet`] used by animated semantic resolution.
pub fn set_active_animated_icon_set(set: AnimatedIconSet) {
    ACTIVE_ANIMATED_SET.store(set as u8, Ordering::Relaxed);
}

/// Clears the explicit active [`AnimatedIconSet`], restoring automatic detection.
pub fn clear_active_animated_icon_set() {
    ACTIVE_ANIMATED_SET.store(UNSET, Ordering::Relaxed);
}

/// Returns the explicitly configured active [`AnimatedIconSet`], if any.
pub fn configured_animated_icon_set() -> Option<AnimatedIconSet> {
    let raw = ACTIVE_ANIMATED_SET.load(Ordering::Relaxed);
    if raw == UNSET {
        None
    } else {
        AnimatedIconSet::from_u8(raw)
    }
}

/// Returns all curated [`AnimatedIconSet`]s currently registered in `nsh-icons-core`,
/// ordered by [`AnimatedIconSet::ALL`].
pub fn available_animated_icon_sets() -> Vec<AnimatedIconSet> {
    let collections = registered_collections();
    #[cfg(feature = "nsh")]
    let custom = nsh_icons_core::registered_custom_animated_prefixes();
    #[cfg(not(feature = "nsh"))]
    let custom = nsh_icons_core::registered_custom_prefixes();
    AnimatedIconSet::ALL
        .iter()
        .copied()
        .filter(|set| {
            let prefix = set.prefix();
            collections.iter().any(|c| c.prefix == prefix) || custom.contains(&prefix)
        })
        .collect()
}

/// Returns the effective active [`AnimatedIconSet`]: the explicitly configured set if
/// present, otherwise the first curated animated set registered in `nsh-icons-core`.
pub fn active_animated_icon_set() -> Option<AnimatedIconSet> {
    configured_animated_icon_set().or_else(|| available_animated_icon_sets().into_iter().next())
}

/// Formats the `nsh-icon://<prefix>/<name>` URI for `icon` in a specific animated `set`.
pub fn animated_uri_in(set: AnimatedIconSet, icon: AnimatedSemanticIcon) -> String {
    format!(
        "{}{}/{}",
        COLLECTION_URI_SCHEME,
        set.prefix(),
        icon.name_in(set)
    )
}

/// Formats the `nsh-icon://<prefix>/<name>` URI for `icon` using [`active_animated_icon_set`].
pub fn animated_uri(icon: AnimatedSemanticIcon) -> Option<String> {
    let set = active_animated_icon_set()?;
    Some(animated_uri_in(set, icon))
}

/// Resolves a compiled collection [`Icon`] from a specific animated `set`.
pub fn resolve_animated_in(set: AnimatedIconSet, icon: AnimatedSemanticIcon) -> Option<Icon> {
    resolve_icon(&animated_uri_in(set, icon))
}

/// Resolves a compiled collection [`Icon`] using [`active_animated_icon_set`].
pub fn resolve_animated(icon: AnimatedSemanticIcon) -> Option<Icon> {
    let set = active_animated_icon_set()?;
    resolve_animated_in(set, icon)
}

/// Resolves resting SVG markup for `icon` in a specific animated `set`.
pub fn resolve_animated_svg_in(
    set: AnimatedIconSet,
    icon: AnimatedSemanticIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let target = animated_uri_in(set, icon);
    if let Some(found) = resolve_icon(&target) {
        let compiled = found.compiled();
        let effective_color = if compiled.is_no_derivatives() {
            None
        } else {
            color
        };
        let effective_stroke = if compiled.is_no_derivatives() {
            None
        } else {
            stroke_width
        };
        return Some(emit_compiled_svg(
            &compiled,
            RenderOptions {
                time_ms: None,
                time_secs: None,
                color: effective_color,
                stroke_width: effective_stroke,
                apply_bleed: false,
                white_tint_mask: false,
            },
        ));
    }
    resolve_custom_svg(&target, color, stroke_width)
}

/// Resolves resting SVG markup for `icon` using [`active_animated_icon_set`].
pub fn resolve_animated_svg(
    icon: AnimatedSemanticIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let set = active_animated_icon_set()?;
    resolve_animated_svg_in(set, icon, color, stroke_width)
}
