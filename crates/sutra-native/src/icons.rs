//! Lucide line icons (https://lucide.dev, ISC license — see
//! assets/licenses/lucide-ISC.txt), rendered from the original SVG
//! path data by a small built-in parser/flattener. No icon font, no
//! extra dependencies. One stroke weight, round caps/joins, 24-unit
//! design box exactly as Lucide ships them.

use std::sync::OnceLock;

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke};

/// Icon size system (round 9 audit): three sizes only, app-wide.
/// Small = tabs, inline marks, chevrons, close ×. Medium = sidebar
/// icon row, panel headers, buttons, view switch. Large = empty
/// states only, never chrome.
pub const ICON_SM: f32 = 14.0;
pub const ICON_MD: f32 = 16.0;
pub const ICON_LG: f32 = 18.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Search,
    Calendar,
    Tasks,
    Board,
    Page,
    Plus,
    Clock,
    Star,
    Sun,
    Moon,
    Glass,
    PanelLeft,
    PanelRight,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    MoreHorizontal,
    MoreVertical,
    X,
    Sync,
    Code,
    Split,
    Eye,
    Gear,
    FolderPlus,
    Import,
    Help,
    Switch,
    Timer,
    Play,
    Pause,
    Detach,
    Dock,
    // Polish Part 6: panel detach/dock as one icon.
    Expand,
    Compress,
    // Polish Part 5: All notes Grid layout switch.
    LayoutGrid,
    ListChecks,
    Grip,
    Sliders,
    Folder,
    Pin,
    Trash,
    EyeOff,
    // Step 3 picker icons (note/folder icons in warm colours).
    Heart,
    Bookmark,
    Flag,
    Image,
    Lightbulb,
    Rocket,
    Sparkles,
    Target,
    Trophy,
    Zap,
    Leaf,
    Coffee,
    Globe,
    MapPin,
    Music,
    Camera,
    Briefcase,
    Book,
    Layers,
    Palette,
    // Step 4 block-menu icons.
    Type,
    List,
    ListOrdered,
    Quote,
    Minus,
    Table,
    Link,
    Copy,
    CopyPlus,
    // Icon refresh: expanded Lucide set (picker + chrome).
    Check,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Pencil,
    Archive,
    Download,
    Upload,
    Bell,
    Lock,
    Shield,
    Info,
    User,
    Users,
    Mail,
    MessageCircle,
    Share,
    ExternalLink,
    Undo,
    Redo,
    Key,
    Compass,
    Clipboard,
    Notebook,
    File,
    FolderOpen,
    ChartColumn,
    TrendingUp,
    Wallet,
    CreditCard,
    GraduationCap,
    Award,
    Building,
    ShoppingBag,
    CalendarCheck,
    ListTodo,
    Flame,
    Utensils,
    Dumbbell,
    Car,
    Plane,
    Mountain,
    TreePine,
    Flower,
    Gift,
    Cake,
    Cat,
    Dog,
    HeartPulse,
    Bed,
    Shirt,
    Backpack,
    Tent,
    Ship,
    Train,
    Umbrella,
    Wind,
    Cloud,
    Snowflake,
    Thermometer,
    Video,
    Mic,
    Headphones,
    Smartphone,
    Laptop,
    Monitor,
    Wifi,
    Database,
    Cpu,
    Printer,
    Film,
    Gamepad,
    PenTool,
    Brush,
    Scissors,
    Wand,
    Hash,
    AtSign,
    Percent,
    DollarSign,
}

/// Original Lucide SVG inner markup per icon (24×24 viewBox,
/// stroke-width 2, round caps/joins in the source files).
const LUCIDE: &[(Icon, &str)] = &[
    (Icon::Home, r#"<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8" /> <path d="M3 10a2 2 0 0 1 .709-1.528l7-6a2 2 0 0 1 2.582 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />"#), // house
    (Icon::Search, r#"<path d="m21 21-4.34-4.34" /> <circle cx="11" cy="11" r="8" />"#), // search
    (Icon::Calendar, r#"<path d="M8 2v3" /> <path d="M16 2v3" /> <rect x="3" y="3" width="18" height="18" rx="2" /> <path d="M3 9h18" />"#), // calendar
    (Icon::Tasks, r#"<path d="M21 10.656V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h12.344" /> <path d="m9 11 3 3L22 4" />"#), // square-check-big
    (Icon::Board, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M8 7v7" /> <path d="M12 7v4" /> <path d="M16 7v9" />"#), // square-kanban
    (Icon::Page, r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" /> <path d="M14 2v5a1 1 0 0 0 1 1h5" /> <path d="M10 9H8" /> <path d="M16 13H8" /> <path d="M16 17H8" />"#), // file-text
    (Icon::Plus, r#"<path d="M5 12h14" /> <path d="M12 5v14" />"#), // plus
    (Icon::Clock, r#"<circle cx="12" cy="12" r="10" /> <path d="M12 6v6l4 2" />"#), // clock
    (Icon::Star, r#"<path d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.12 2.12 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.12 2.12 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.12 2.12 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.12 2.12 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.12 2.12 0 0 0 1.597-1.16z" />"#), // star
    (Icon::Sun, r#"<circle cx="12" cy="12" r="4" /> <path d="M12 2v2" /> <path d="M12 20v2" /> <path d="m4.93 4.93 1.41 1.41" /> <path d="m17.66 17.66 1.41 1.41" /> <path d="M2 12h2" /> <path d="M20 12h2" /> <path d="m6.34 17.66-1.41 1.41" /> <path d="m19.07 4.93-1.41 1.41" />"#), // sun
    (Icon::Moon, r#"<path d="M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401" />"#), // moon
    (Icon::Glass, r#"<circle cx="15" cy="9" r="7" /> <circle cx="9" cy="15" r="7" />"#), // blend
    (Icon::PanelLeft, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M9 3v18" />"#), // panel-left
    (Icon::PanelRight, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M15 3v18" />"#), // panel-right
    (Icon::ChevronLeft, r#"<path d="m15 18-6-6 6-6" />"#), // chevron-left
    (Icon::ChevronRight, r#"<path d="m9 18 6-6-6-6" />"#), // chevron-right
    (Icon::ChevronDown, r#"<path d="m6 9 6 6 6-6" />"#), // chevron-down
    (Icon::ChevronUp, r#"<path d="m18 15-6-6-6 6" />"#), // chevron-up
    (Icon::MoreHorizontal, r#"<circle cx="12" cy="12" r="1" /> <circle cx="19" cy="12" r="1" /> <circle cx="5" cy="12" r="1" />"#), // ellipsis
    (Icon::MoreVertical, r#"<circle cx="12" cy="12" r="1" /> <circle cx="12" cy="5" r="1" /> <circle cx="12" cy="19" r="1" />"#), // ellipsis-vertical
    (Icon::X, r#"<path d="M18 6 6 18" /> <path d="m6 6 12 12" />"#), // x
    (Icon::Sync, r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" /> <path d="M21 3v5h-5" /> <path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" /> <path d="M8 16H3v5" />"#), // refresh-cw
    (Icon::Code, r#"<path d="m18 16 4-4-4-4" /> <path d="m6 8-4 4 4 4" /> <path d="m14.5 4-5 16" />"#), // code-xml
    (Icon::Split, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M12 3v18" />"#), // columns-2
    (Icon::Eye, r#"<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" /> <circle cx="12" cy="12" r="3" />"#), // eye
    (Icon::EyeOff, r#"<path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.8 10.8 0 0 1-1.444 2.49" /> <path d="M14.084 14.158a3 3 0 0 1-4.242-4.242" /> <path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143" /> <path d="m2 2 20 20" />"#), // eye-off
    (Icon::Gear, r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915" /> <circle cx="12" cy="12" r="3" />"#), // settings
    (Icon::FolderPlus, r#"<path d="M12 10v6" /> <path d="M9 13h6" /> <path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />"#), // folder-plus
    (Icon::Import, r#"<path d="M12 3v12" /> <path d="m8 11 4 4 4-4" /> <path d="M8 5H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-4" />"#), // import
    (Icon::Help, r#"<circle cx="12" cy="12" r="10" /> <path d="M9 9.5a3 2.5 0 0 1 6 0c0 2-2 2-3 3.5" /> <path d="M12 17h.01" />"#), // circle-help
    (Icon::Switch, r#"<path d="m9 7-5 5 5 5" /> <path d="m15 7 5 5-5 5" />"#), // chevrons-left-right
    (Icon::Timer, r#"<line x1="10" x2="14" y1="2" y2="2" /> <line x1="12" x2="15" y1="14" y2="11" /> <circle cx="12" cy="14" r="8" />"#), // timer
    (Icon::Play, r#"<path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z" />"#), // play
    (Icon::Pause, r#"<rect x="14" y="3" width="5" height="18" rx="1" /> <rect x="5" y="3" width="5" height="18" rx="1" />"#), // pause
    (Icon::Detach, r#"<path d="M15 3h6v6" /> <path d="M10 14 21 3" /> <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />"#), // square-arrow-out-up-right
    // panel-right-close: the chevron into the rail keeps Dock
    // distinct from the plain panel glyphs used for collapse.
    (Icon::Dock, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M15 3v18" /> <path d="m8 9 3 3-3 3" />"#), // panel-right-close
    (Icon::Expand, r#"<path d="M8 3H5a2 2 0 0 0-2 2v3" /> <path d="M21 8V5a2 2 0 0 0-2-2h-3" /> <path d="M3 16v3a2 2 0 0 0 2 2h3" /> <path d="M16 21h3a2 2 0 0 0 2-2v-3" />"#), // maximize
    (Icon::LayoutGrid, r#"<rect width="7" height="7" x="3" y="3" rx="1" /> <rect width="7" height="7" x="14" y="3" rx="1" /> <rect width="7" height="7" x="14" y="14" rx="1" /> <rect width="7" height="7" x="3" y="14" rx="1" />"#), // layout-grid
    (Icon::Compress, r#"<path d="M8 3v3a2 2 0 0 1-2 2H3" /> <path d="M21 8h-3a2 2 0 0 1-2-2V3" /> <path d="M3 16h3a2 2 0 0 1 2 2v3" /> <path d="M16 21v-3a2 2 0 0 1 2-2h3" />"#), // minimize
    (Icon::ListChecks, r#"<path d="M13 5h8" /> <path d="M13 12h8" /> <path d="M13 19h8" /> <path d="m3 17 2 2 4-4" /> <path d="m3 7 2 2 4-4" />"#), // list-checks
    (Icon::Grip, r#"<circle cx="9" cy="12" r="1" /> <circle cx="9" cy="5" r="1" /> <circle cx="9" cy="19" r="1" /> <circle cx="15" cy="12" r="1" /> <circle cx="15" cy="5" r="1" /> <circle cx="15" cy="19" r="1" />"#), // grip-vertical
    (Icon::Sliders, r#"<path d="M10 5H3" /> <path d="M12 19H3" /> <path d="M14 3v4" /> <path d="M16 17v4" /> <path d="M21 12h-9" /> <path d="M21 19h-5" /> <path d="M21 5h-7" /> <path d="M8 10v4" /> <path d="M8 12H3" />"#), // sliders-horizontal
    (Icon::Folder, r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />"#), // folder
    (Icon::Pin, r#"<path d="M12 17v5" /> <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />"#), // pin (simplified Lucide)
    (Icon::Trash, r#"<path d="M3 6h18" /> <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" /> <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" /> <line x1="10" x2="10" y1="11" y2="17" /> <line x1="14" x2="14" y1="11" y2="17" />"#), // trash-2
    (Icon::Heart, r#"<path d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5" />"#), // heart
    (Icon::Bookmark, r#"<path d="M17 3a2 2 0 0 1 2 2v15a1 1 0 0 1-1.496.868l-4.512-2.578a2 2 0 0 0-1.984 0l-4.512 2.578A1 1 0 0 1 5 20V5a2 2 0 0 1 2-2z" />"#), // bookmark
    (Icon::Flag, r#"<path d="M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528" />"#), // flag
    (Icon::Image, r#"<rect width="18" height="18" x="3" y="3" rx="2" ry="2" /> <circle cx="9" cy="9" r="2" /> <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />"#), // image
    (Icon::Lightbulb, r#"<path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5" /> <path d="M9 18h6" /> <path d="M10 22h4" />"#), // lightbulb
    (Icon::Rocket, r#"<path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5" /> <path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09" /> <path d="M9 12a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.4 22.4 0 0 1-4 2z" /> <path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 .05 5 .05" />"#), // rocket
    (Icon::Sparkles, r#"<path d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z" /> <path d="M20 2v4" /> <path d="M22 4h-4" /> <circle cx="4" cy="20" r="2" />"#), // sparkles
    (Icon::Target, r#"<circle cx="12" cy="12" r="10" /> <circle cx="12" cy="12" r="6" /> <circle cx="12" cy="12" r="2" />"#), // target
    (Icon::Trophy, r#"<path d="M10 14.66V17a1 1 0 0 1-1 1 2 2 0 0 0-2 2v2" /> <path d="M14 14.66V17a1 1 0 0 0 1 1 2 2 0 0 1 2 2v2" /> <path d="M17.916 10H19.5A2.5 2.5 0 0 0 22 7.5V5a1 1 0 0 0-1-1h-3" /> <path d="M4 22h16" /> <path d="M6 9a6 6 0 0 0 12 0V3a1 1 0 0 0-1-1H7a1 1 0 0 0-1 1z" /> <path d="M6.084 10H4.5A2.5 2.5 0 0 1 2 7.5V5a1 1 0 0 1 1-1h3" />"#), // trophy
    (Icon::Zap, r#"<path d="M15.914 4a1.5 1.5 0 0 0-2.474-1.561l-9 9A1.5 1.5 0 0 0 5.5 14h4.002a.5.5 0 0 1 .471.666L8.086 20a1.5 1.5 0 0 0 2.475 1.56l9-9A1.5 1.5 0 0 0 18.5 10h-3.997a.5.5 0 0 1-.472-.667z" />"#), // zap
    (Icon::Leaf, r#"<path d="M11 20a10 10 0 0 0 10-10 25.9 25.9 0 0 0-1.04-7.281 1 1 0 0 0-1.755-.325C15.833 5.5 13 5.5 9.8 6.1A7 7 0 0 0 11 20" /> <path d="M2 21a5 5 0 0 1 2.911-4.544C7.613 15.212 8.351 15.24 11 13" />"#), // leaf
    (Icon::Coffee, r#"<path d="M10 2v2" /> <path d="M14 2v2" /> <path d="M16 8a1 1 0 0 1 1 1v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1h14a4 4 0 1 1 0 8h-1" /> <path d="M6 2v2" />"#), // coffee
    (Icon::Globe, r#"<circle cx="12" cy="12" r="10" /> <path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20" /> <path d="M2 12h20" />"#), // globe
    (Icon::MapPin, r#"<path d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0" /> <circle cx="12" cy="10" r="3" />"#), // map-pin
    (Icon::Music, r#"<path d="M9 18V5l12-2v13" /> <circle cx="6" cy="18" r="3" /> <circle cx="18" cy="16" r="3" />"#), // music
    (Icon::Camera, r#"<path d="M13.997 4a2 2 0 0 1 1.76 1.05l.486.9A2 2 0 0 0 18.003 7H20a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h1.997a2 2 0 0 0 1.759-1.048l.489-.904A2 2 0 0 1 10.004 4z" /> <circle cx="12" cy="13" r="3" />"#), // camera
    (Icon::Briefcase, r#"<path d="M16 20V4a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v16" /> <rect width="20" height="14" x="2" y="6" rx="2" />"#), // briefcase
    (Icon::Book, r#"<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20" />"#), // book
    (Icon::Layers, r#"<path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z" /> <path d="M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12" /> <path d="M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17" />"#), // layers
    (Icon::Palette, r#"<path d="M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z" /> <circle cx="13.5" cy="6.5" r=".5" fill="currentColor" /> <circle cx="17.5" cy="10.5" r=".5" fill="currentColor" /> <circle cx="6.5" cy="12.5" r=".5" fill="currentColor" /> <circle cx="8.5" cy="7.5" r=".5" fill="currentColor" />"#), // palette
    (Icon::Type, r#"<path d="M12 4v16" /> <path d="M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2" /> <path d="M9 20h6" />"#), // type
    (Icon::List, r#"<path d="M3 5h.01" /> <path d="M3 12h.01" /> <path d="M3 19h.01" /> <path d="M8 5h13" /> <path d="M8 12h13" /> <path d="M8 19h13" />"#), // list
    (Icon::ListOrdered, r#"<path d="M11 5h10" /> <path d="M11 12h10" /> <path d="M11 19h10" /> <path d="M4 4h1v5" /> <path d="M4 9h2" /> <path d="M6.5 20H3.4c0-1 2.6-1.925 2.6-3.5a1.5 1.5 0 0 0-2.6-1.02" />"#), // list-ordered
    (Icon::Quote, r#"<path d="M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z" /> <path d="M5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z" />"#), // quote
    (Icon::Minus, r#"<path d="M5 12h14" />"#), // minus
    (Icon::Table, r#"<path d="M12 3v18" /> <rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M3 9h18" /> <path d="M3 15h18" />"#), // table
    (Icon::Link, r#"<path d="m11 6 1.5-1.5a5 5 0 0 1 8.415 3.51A5 5 0 0 1 19.5 11.5L18 13" /> <path d="m13 18-1.5 1.5a5 5 0 0 1-8.415-3.51A5 5 0 0 1 4.5 12.5L6 11" /> <path d="m9 15 6-6" />"#), // link
    (Icon::Copy, r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2" /> <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />"#), // copy
    (Icon::CopyPlus, r#"<line x1="15" x2="15" y1="12" y2="18" /> <line x1="12" x2="18" y1="15" y2="15" /> <rect width="14" height="14" x="8" y="8" rx="2" ry="2" /> <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />"#), // copy-plus
    (Icon::Check, r#"<path d="M20 6 9 17l-5-5" />"#), // check
    (Icon::ArrowUp, r#"<path d="m5 12 7-7 7 7" /> <path d="M12 19V5" />"#), // arrow-up
    (Icon::ArrowDown, r#"<path d="M12 5v14" /> <path d="m19 12-7 7-7-7" />"#), // arrow-down
    (Icon::ArrowLeft, r#"<path d="m12 19-7-7 7-7" /> <path d="M19 12H5" />"#), // arrow-left
    (Icon::ArrowRight, r#"<path d="M5 12h14" /> <path d="m12 5 7 7-7 7" />"#), // arrow-right
    (Icon::Pencil, r#"<path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z" /> <path d="m15 5 4 4" />"#), // pencil
    (Icon::Archive, r#"<rect width="20" height="5" x="2" y="3" rx="1" /> <path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8" /> <path d="M10 12h4" />"#), // archive
    (Icon::Download, r#"<path d="M12 15V3" /> <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /> <path d="m7 10 5 5 5-5" />"#), // download
    (Icon::Upload, r#"<path d="M12 3v12" /> <path d="m17 8-5-5-5 5" /> <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />"#), // upload
    (Icon::Bell, r#"<path d="M10.268 21a2 2 0 0 0 3.464 0" /> <path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326" />"#), // bell
    (Icon::Lock, r#"<rect width="18" height="11" x="3" y="11" rx="2" ry="2" /> <path d="M7 11V7a5 5 0 0 1 10 0v4" />"#), // lock
    (Icon::Shield, r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" />"#), // shield
    (Icon::Info, r#"<circle cx="12" cy="12" r="10" /> <path d="M12 16v-4" /> <path d="M12 8h.01" />"#), // info
    (Icon::User, r#"<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2" /> <circle cx="12" cy="7" r="4" />"#), // user
    (Icon::Users, r#"<path d="M14 22v-1a3 3 0 0 0-3-3H5a3 3 0 0 0-3 3v1" /> <path d="M22 16v-1a3 3 0 0 0-3-3h-4" /> <circle cx="16" cy="5" r="3" /> <circle cx="8" cy="11" r="3" />"#), // users
    (Icon::Mail, r#"<path d="m22 7-8.991 5.727a2 2 0 0 1-2.009 0L2 7" /> <rect x="2" y="4" width="20" height="16" rx="2" />"#), // mail
    (Icon::MessageCircle, r#"<path d="M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719" />"#), // message-circle
    (Icon::Share, r#"<circle cx="18" cy="5" r="3" /> <circle cx="6" cy="12" r="3" /> <circle cx="18" cy="19" r="3" /> <line x1="8.59" x2="15.42" y1="13.51" y2="17.49" /> <line x1="15.41" x2="8.59" y1="6.51" y2="10.49" />"#), // share-2
    (Icon::ExternalLink, r#"<path d="M15 3h6v6" /> <path d="M10 14 21 3" /> <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />"#), // external-link
    (Icon::Undo, r#"<path d="M9 14 4 9l5-5" /> <path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5 5.5 5.5 0 0 1-5.5 5.5H11" />"#), // undo-2
    (Icon::Redo, r#"<path d="m15 14 5-5-5-5" /> <path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5 5.5 5.5 0 0 0 9.5 20H13" />"#), // redo-2
    (Icon::Key, r#"<path d="m2 21 9.6-9.6" /> <path d="m7.5 15.5 2.3 2.3a1 1 0 0 1 0 1.4l-2.1 2.1a1 1 0 0 1-1.4 0L4 19" /> <circle cx="15.5" cy="7.5" r="5.5" />"#), // key
    (Icon::Compass, r#"<circle cx="12" cy="12" r="10" /> <path d="m16.24 7.76-1.804 5.411a2 2 0 0 1-1.265 1.265L7.76 16.24l1.804-5.411a2 2 0 0 1 1.265-1.265z" />"#), // compass
    (Icon::Clipboard, r#"<rect width="8" height="4" x="8" y="2" rx="1" ry="1" /> <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" />"#), // clipboard
    (Icon::Notebook, r#"<path d="M2 6h4" /> <path d="M2 10h4" /> <path d="M2 14h4" /> <path d="M2 18h4" /> <rect width="16" height="20" x="4" y="2" rx="2" /> <path d="M16 2v20" />"#), // notebook
    (Icon::File, r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" /> <path d="M14 2v5a1 1 0 0 0 1 1h5" />"#), // file
    (Icon::FolderOpen, r#"<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2" />"#), // folder-open
    (Icon::ChartColumn, r#"<path d="M3 3v16a2 2 0 0 0 2 2h16" /> <path d="M18 17V9" /> <path d="M13 17V5" /> <path d="M8 17v-3" />"#), // chart-column
    (Icon::TrendingUp, r#"<path d="M16 7h6v6" /> <path d="m22 7-8.5 8.5-5-5L2 17" />"#), // trending-up
    (Icon::Wallet, r#"<path d="M19 7V4a1 1 0 0 0-1-1H5a2 2 0 0 0 0 4h15a1 1 0 0 1 1 1v4h-3a2 2 0 0 0 0 4h3a1 1 0 0 0 1-1v-2a1 1 0 0 0-1-1" /> <path d="M3 5v14a2 2 0 0 0 2 2h15a1 1 0 0 0 1-1v-4" />"#), // wallet
    (Icon::CreditCard, r#"<rect width="20" height="14" x="2" y="5" rx="2" /> <line x1="2" x2="22" y1="10" y2="10" /> <path d="M6 14h2" />"#), // credit-card
    (Icon::GraduationCap, r#"<path d="M21.42 10.922a1 1 0 0 0-.019-1.838L12.83 5.18a2 2 0 0 0-1.66 0L2.6 9.08a1 1 0 0 0 0 1.832l8.57 3.908a2 2 0 0 0 1.66 0z" /> <path d="M22 10v6" /> <path d="M6 12.5V16a6 3 0 0 0 12 0v-3.5" />"#), // graduation-cap
    (Icon::Award, r#"<path d="m15.477 12.89 1.515 8.526a.5.5 0 0 1-.81.47l-3.58-2.687a1 1 0 0 0-1.197 0l-3.586 2.686a.5.5 0 0 1-.81-.469l1.514-8.526" /> <circle cx="12" cy="8" r="6" />"#), // award
    (Icon::Building, r#"<path d="M12 10h.01" /> <path d="M12 14h.01" /> <path d="M12 6h.01" /> <path d="M16 10h.01" /> <path d="M16 14h.01" /> <path d="M16 6h.01" /> <path d="M8 10h.01" /> <path d="M8 14h.01" /> <path d="M8 6h.01" /> <path d="M9 22v-3a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v3" /> <rect x="4" y="2" width="16" height="20" rx="2" />"#), // building
    (Icon::ShoppingBag, r#"<path d="M16 10a4 4 0 0 1-8 0" /> <path d="M3.103 6.034h17.794" /> <path d="M3.4 5.467a2 2 0 0 0-.4 1.2V20a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V6.667a2 2 0 0 0-.4-1.2l-2-2.667A2 2 0 0 0 17 2H7a2 2 0 0 0-1.6.8z" />"#), // shopping-bag
    (Icon::CalendarCheck, r#"<path d="M8 2v3" /> <path d="M16 2v3" /> <rect x="3" y="3" width="18" height="18" rx="2" /> <path d="M3 9h18" /> <path d="m9 15 2 2 4-4" />"#), // calendar-check
    (Icon::ListTodo, r#"<path d="M13 5h8" /> <path d="M13 12h8" /> <path d="M13 19h8" /> <path d="m3 17 2 2 4-4" /> <rect x="3" y="4" width="6" height="6" rx="1" />"#), // list-todo
    (Icon::Flame, r#"<path d="M12 3q1 4 4 6.5t3 5.5a1 1 0 0 1-14 0 5 5 0 0 1 1-3 1 1 0 0 0 5 0c0-2-1.5-3-1.5-5q0-2 2.5-4" />"#), // flame
    (Icon::Utensils, r#"<path d="M3 2v7c0 1.1.9 2 2 2h4a2 2 0 0 0 2-2V2" /> <path d="M7 2v20" /> <path d="M21 15V2a5 5 0 0 0-5 5v6c0 1.1.9 2 2 2zm0 0v7" />"#), // utensils
    (Icon::Dumbbell, r#"<path d="M17.596 12.768a2 2 0 1 0 2.829-2.829l-1.768-1.767a2 2 0 0 0 2.828-2.829l-2.828-2.828a2 2 0 0 0-2.829 2.828l-1.767-1.768a2 2 0 1 0-2.829 2.829z" /> <path d="m2.5 21.5 1.4-1.4" /> <path d="m20.1 3.9 1.4-1.4" /> <path d="M5.343 21.485a2 2 0 1 0 2.829-2.828l1.767 1.768a2 2 0 1 0 2.829-2.829l-6.364-6.364a2 2 0 1 0-2.829 2.829l1.768 1.767a2 2 0 0 0-2.828 2.829z" /> <path d="m9.6 14.4 4.8-4.8" />"#), // dumbbell
    (Icon::Car, r#"<path d="M19 17h2c.6 0 1-.4 1-1v-3c0-.9-.7-1.7-1.5-1.9C18.7 10.6 16 10 16 10s-1.3-1.4-2.2-2.3c-.5-.4-1.1-.7-1.8-.7H5c-.6 0-1.1.4-1.4.9l-1.4 2.9A3.7 3.7 0 0 0 2 12v4c0 .6.4 1 1 1h2" /> <circle cx="7" cy="17" r="2" /> <path d="M9 17h6" /> <circle cx="17" cy="17" r="2" />"#), // car
    (Icon::Plane, r#"<path d="M17.8 19.2 16 11l3.5-3.5C21 6 21.5 4 21 3c-1-.5-3 0-4.5 1.5L13 8 4.8 6.2c-.5-.1-.9.1-1.1.5l-.3.5c-.2.5-.1 1 .3 1.3L9 12l-2 3H4l-1 1 3 2 2 3 1-1v-3l3-2 3.5 5.3c.3.4.8.5 1.3.3l.5-.2c.4-.3.6-.7.5-1.2" />"#), // plane
    (Icon::Mountain, r#"<path d="M9.895 2.553a1 1 0 0 0-1.777-.021l-.061.135-6 17A1 1 0 0 0 3 21h18a1 1 0 0 0 .942-1.336l-5-14a1 1 0 0 0-1.717-.296l-1.208 1.993a1 1 0 0 1-1.752-.067z" />"#), // mountain
    (Icon::TreePine, r#"<path d="m17 14 3 3.3a1 1 0 0 1-.7 1.7H4.7a1 1 0 0 1-.7-1.7L7 14h-.3a1 1 0 0 1-.7-1.7L9 9h-.2A1 1 0 0 1 8 7.3L12 3l4 4.3a1 1 0 0 1-.8 1.7H15l3 3.3a1 1 0 0 1-.7 1.7z" /> <path d="M12 22v-3" />"#), // tree-pine
    (Icon::Flower, r#"<path d="M12 5a3 3 0 1 1 3 3m-3-3a3 3 0 1 0-3 3m3-3v1M9 8a3 3 0 1 0 3 3M9 8h1m5 0a3 3 0 1 1-3 3m3-3h-1m-2 3v-1" /> <circle cx="12" cy="8" r="2" /> <path d="M12 10v12" /> <path d="M12 22c4.2 0 7-1.667 7-5-4.2 0-7 1.667-7 5" /> <path d="M12 22c-4.2 0-7-1.667-7-5 4.2 0 7 1.667 7 5" />"#), // flower-2
    (Icon::Gift, r#"<path d="M12 7v14" /> <path d="M20 11v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-8" /> <path d="M7.5 7a1 1 0 0 1 0-5A4.8 8 0 0 1 12 7a4.8 8 0 0 1 4.5-5 1 1 0 0 1 0 5" /> <rect x="3" y="7" width="18" height="4" rx="1" />"#), // gift
    (Icon::Cake, r#"<path d="M20 21v-8a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8" /> <path d="M4 16s.5-1 2-1 2.5 2 4 2 2.5-2 4-2 2.5 2 4 2 2-1 2-1" /> <path d="M2 21h20" /> <path d="M7 8v3" /> <path d="M12 8v3" /> <path d="M17 8v3" /> <path d="M7 4h.01" /> <path d="M12 4h.01" /> <path d="M17 4h.01" />"#), // cake
    (Icon::Cat, r#"<path d="M12 5c.67 0 1.35.09 2 .26 1.78-2 5.03-2.84 6.42-2.26 1.4.58-.42 7-.42 7 .57 1.07 1 2.24 1 3.44C21 17.9 16.97 21 12 21s-9-3-9-7.56c0-1.25.5-2.4 1-3.44 0 0-1.89-6.42-.5-7s4.72.23 6.5 2.23A9 9 0 0 1 12 5" /> <path d="M8 14v.5" /> <path d="M16 14v.5" /> <path d="M11.25 16.25h1.5L12 17z" />"#), // cat
    (Icon::Dog, r#"<path d="M11.25 16.25h1.5L12 17z" /> <path d="M16 14v.5" /> <path d="M4.42 11.247A13.2 13.2 0 0 0 4 14.556C4 18.728 7.582 21 12 21s8-2.272 8-6.444a11.7 11.7 0 0 0-.493-3.309" /> <path d="M8 14v.5" /> <path d="M8.5 8.5c-.384 1.05-1.083 2.028-2.344 2.5-1.931.722-3.576-.297-3.656-1-.113-.994 1.177-6.53 4-7 1.923-.321 3.651.845 3.651 2.235A7.5 7.5 0 0 1 14 5.277c0-1.39 1.844-2.598 3.767-2.277 2.823.47 4.113 6.006 4 7-.08.703-1.725 1.722-3.656 1-1.261-.472-1.855-1.45-2.239-2.5" />"#), // dog
    (Icon::HeartPulse, r#"<path d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5" /> <path d="M3.22 13H9.5l.5-1 2 4.5 2-7 1.5 3.5h5.27" />"#), // heart-pulse
    (Icon::Bed, r#"<path d="M2 20v-8a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v8" /> <path d="M4 10V6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v4" /> <path d="M12 4v6" /> <path d="M2 18h20" />"#), // bed-double
    (Icon::Shirt, r#"<path d="M20.38 3.46 16 2a4 4 0 0 1-8 0L3.62 3.46a2 2 0 0 0-1.34 2.23l.58 3.47a1 1 0 0 0 .99.84H6v10c0 1.1.9 2 2 2h8a2 2 0 0 0 2-2V10h2.15a1 1 0 0 0 .99-.84l.58-3.47a2 2 0 0 0-1.34-2.23" />"#), // shirt
    (Icon::Backpack, r#"<path d="M4 10a4 4 0 0 1 4-4h8a4 4 0 0 1 4 4v10a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z" /> <path d="M8 10h8" /> <path d="M8 18h8" /> <path d="M8 22v-6a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v6" /> <path d="M9 6V4a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2" />"#), // backpack
    (Icon::Tent, r#"<path d="M3.5 21 14 3" /> <path d="M20.5 21 10 3" /> <path d="M15.5 21 12 15l-3.5 6" /> <path d="M2 21h20" />"#), // tent
    (Icon::Ship, r#"<path d="M12 2v2" /> <path d="M12 9.189V13" /> <path d="M19 12V6a2 2 0 0 0-2-2H7a2 2 0 0 0-2 2v6" /> <path d="M19.38 19A11.6 11.6 0 0 0 21 13l-8.188-3.639a2 2 0 0 0-1.624 0L3 13.001a11.6 11.6 0 0 0 2.81 7.76" /> <path d="M2 20c.6.5 1.2 1 2.5 1 2.5 0 2.5-2 5-2 1.3 0 1.9.5 2.5 1s1.2 1 2.5 1c2.5 0 2.5-2 5-2 1.3 0 1.9.5 2.5 1" />"#), // ship
    (Icon::Train, r#"<path d="M8 3.1V7a4 4 0 0 0 8 0V3.1" /> <path d="m9 15-1-1" /> <path d="m15 15 1-1" /> <path d="M9 19c-2.8 0-5-2.2-5-5v-4a8 8 0 0 1 16 0v4c0 2.8-2.2 5-5 5Z" /> <path d="m8 19-2 3" /> <path d="m16 19 2 3" />"#), // train-front
    (Icon::Umbrella, r#"<path d="M12 13v7a2 2 0 0 0 4 0" /> <path d="M12 2v2" /> <path d="M20.992 13a1 1 0 0 0 .97-1.274 10.284 10.284 0 0 0-19.923 0A1 1 0 0 0 3 13z" />"#), // umbrella
    (Icon::Wind, r#"<path d="M12.8 19.6A2 2 0 1 0 14 16H2" /> <path d="M17.5 8a2.5 2.5 0 1 1 2 4H2" /> <path d="M9.8 4.4A2 2 0 1 1 11 8H2" />"#), // wind
    (Icon::Cloud, r#"<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9" />"#), // cloud
    (Icon::Snowflake, r#"<path d="m10 20-1.25-2.5L6 18" /> <path d="M10 4 8.75 6.5 6 6" /> <path d="m14 20 1.25-2.5L18 18" /> <path d="m14 4 1.25 2.5L18 6" /> <path d="m17 21-3-6h-4" /> <path d="m17 3-3 6 1.5 3" /> <path d="M2 12h6.5L10 9" /> <path d="m20 10-1.5 2 1.5 2" /> <path d="M22 12h-6.5L14 15" /> <path d="m4 10 1.5 2L4 14" /> <path d="m7 21 3-6-1.5-3" /> <path d="m7 3 3 6h4" />"#), // snowflake
    (Icon::Thermometer, r#"<path d="M14 4v10.54a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0" />"#), // thermometer
    (Icon::Video, r#"<path d="m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5" /> <rect x="2" y="6" width="14" height="12" rx="2" />"#), // video
    (Icon::Mic, r#"<path d="M12 19v3" /> <path d="M19 10v2a7 7 0 0 1-14 0v-2" /> <rect x="9" y="2" width="6" height="13" rx="3" />"#), // mic
    (Icon::Headphones, r#"<path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3" />"#), // headphones
    (Icon::Smartphone, r#"<rect x="6" y="2" width="12" height="20" rx="2" ry="2" /> <path d="M12 18h.01" />"#), // smartphone
    (Icon::Laptop, r#"<path d="M18 5a2 2 0 0 1 2 2v8.526a2 2 0 0 0 .212.897l1.068 2.127a1 1 0 0 1-.9 1.45H3.62a1 1 0 0 1-.9-1.45l1.068-2.127A2 2 0 0 0 4 15.526V7a2 2 0 0 1 2-2z" /> <path d="M20.054 15.987H3.946" />"#), // laptop
    (Icon::Monitor, r#"<rect width="20" height="14" x="2" y="3" rx="2" /> <line x1="8" x2="16" y1="21" y2="21" /> <line x1="12" x2="12" y1="17" y2="21" />"#), // monitor
    (Icon::Wifi, r#"<path d="M12 20h.01" /> <path d="M2 8.82a15 15 0 0 1 20 0" /> <path d="M5 12.859a10 10 0 0 1 14 0" /> <path d="M8.5 16.429a5 5 0 0 1 7 0" />"#), // wifi
    (Icon::Database, r#"<ellipse cx="12" cy="5" rx="9" ry="3" /> <path d="M3 5v14a9 3 0 0 0 18 0V5" /> <path d="M3 12a9 3 0 0 0 18 0" />"#), // database
    (Icon::Cpu, r#"<path d="M12 20v2" /> <path d="M12 2v2" /> <path d="M17 20v2" /> <path d="M17 2v2" /> <path d="M2 12h2" /> <path d="M2 17h2" /> <path d="M2 7h2" /> <path d="M20 12h2" /> <path d="M20 17h2" /> <path d="M20 7h2" /> <path d="M7 20v2" /> <path d="M7 2v2" /> <rect x="4" y="4" width="16" height="16" rx="2" /> <rect x="8" y="8" width="8" height="8" rx="1" />"#), // cpu
    (Icon::Printer, r#"<path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2" /> <path d="M6 9V3a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v6" /> <rect x="6" y="14" width="12" height="8" rx="1" />"#), // printer
    (Icon::Film, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M7 3v18" /> <path d="M3 7.5h4" /> <path d="M3 12h18" /> <path d="M3 16.5h4" /> <path d="M17 3v18" /> <path d="M17 7.5h4" /> <path d="M17 16.5h4" />"#), // film
    (Icon::Gamepad, r#"<line x1="6" x2="10" y1="11" y2="11" /> <line x1="8" x2="8" y1="9" y2="13" /> <line x1="15" x2="15.01" y1="12" y2="12" /> <line x1="18" x2="18.01" y1="10" y2="10" /> <path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59l-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258q-.01-.075-.017-.151A4 4 0 0 0 17.32 5" />"#), // gamepad-2
    (Icon::PenTool, r#"<path d="m18 13-.654-4.736a4 4 0 0 0-2.756-3.266l-9.163-2.9a2 2 0 0 0-2.017.493l-.82.819a2 2 0 0 0-.492 2.017l2.9 9.163a4 4 0 0 0 3.266 2.756L13 18" /> <path d="M18.648 12.352a1.205 1.205 0 0 1 1.704 0l1.296 1.296a1.205 1.205 0 0 1 0 1.704l-6.296 6.296a1.205 1.205 0 0 1-1.704 0l-1.296-1.296a1.205 1.205 0 0 1 0-1.704z" /> <path d="m3 3 6.586 6.586" /> <circle cx="11" cy="11" r="2" />"#), // pen-tool
    (Icon::Brush, r#"<path d="m11 10 3 3" /> <path d="M6.5 21A3.5 3.5 0 1 0 3 17.5a2.62 2.62 0 0 1-.708 1.792A1 1 0 0 0 3 21z" /> <path d="M9.969 17.031 21.378 5.624a1 1 0 0 0-3.002-3.002L6.967 14.031" />"#), // brush
    (Icon::Scissors, r#"<circle cx="6" cy="6" r="3" /> <path d="M8.12 8.12 12 12" /> <path d="M20 4 8.12 15.88" /> <circle cx="6" cy="18" r="3" /> <path d="M14.8 14.8 20 20" />"#), // scissors
    (Icon::Wand, r#"<path d="m21.64 3.64-1.28-1.28a1.21 1.21 0 0 0-1.72 0L2.36 18.64a1.21 1.21 0 0 0 0 1.72l1.28 1.28a1.2 1.2 0 0 0 1.72 0L21.64 5.36a1.2 1.2 0 0 0 0-1.72" /> <path d="m14 7 3 3" /> <path d="M5 6v4" /> <path d="M19 14v4" /> <path d="M10 2v2" /> <path d="M7 8H3" /> <path d="M21 16h-4" /> <path d="M11 3H9" />"#), // wand-sparkles
    (Icon::Hash, r#"<line x1="4" x2="20" y1="9" y2="9" /> <line x1="4" x2="20" y1="15" y2="15" /> <line x1="10" x2="8" y1="3" y2="21" /> <line x1="16" x2="14" y1="3" y2="21" />"#), // hash
    (Icon::AtSign, r#"<circle cx="12" cy="12" r="4" /> <path d="M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8" />"#), // at-sign
    (Icon::Percent, r#"<line x1="19" x2="5" y1="5" y2="19" /> <circle cx="6.5" cy="6.5" r="2.5" /> <circle cx="17.5" cy="17.5" r="2.5" />"#), // percent
    (Icon::DollarSign, r#"<path d="M12 3v18" /> <path d="M17 5H9.5a1 1 0 0 0 0 7h5a1 1 0 0 1 0 7H6" />"#), // dollar-sign
];

type Polyline = Vec<(f32, f32)>;

fn geometry() -> &'static Vec<Vec<Polyline>> {
    static CACHE: OnceLock<Vec<Vec<Polyline>>> = OnceLock::new();
    CACHE.get_or_init(|| LUCIDE.iter().map(|(_, svg)| parse_svg(svg)).collect())
}

/// Paint `icon` centred in `rect`, scaled from Lucide's 24-unit box.
pub fn paint(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    paint_sized(p, icon, rect, color, None);
}

/// Paint with an explicit stroke width — the 56px note-page
/// icon needs a heavier stroke than chrome icons, whose
/// width is clamped for 14-18px glyphs.
pub fn paint_sized(
    p: &Painter,
    icon: Icon,
    rect: Rect,
    color: Color32,
    stroke_width: Option<f32>,
) {
    let Some(idx) = LUCIDE.iter().position(|(i, _)| *i == icon) else {
        return;
    };
    let size = rect.width().min(rect.height());
    let scale = size / 24.0;
    let origin = rect.center() - egui::vec2(size / 2.0, size / 2.0);
    // One optical weight at every size: ~1.4 px at ICON_SM,
    // ~1.6 px at ICON_MD, ~1.8 px at ICON_LG.
    let width = stroke_width.unwrap_or_else(|| (2.4 * scale).clamp(1.3, 2.0));
    let stroke = Stroke::new(width, color);
    for line in &geometry()[idx] {
        if line.len() < 2 {
            // Single point (e.g. the dot in circle-help): round cap.
            if let Some(&(x, y)) = line.first() {
                p.circle_filled(
                    Pos2::new(origin.x + x * scale, origin.y + y * scale),
                    width / 2.0,
                    color,
                );
            }
            continue;
        }
        let pts: Vec<Pos2> = line
            .iter()
            .map(|&(x, y)| Pos2::new(origin.x + x * scale, origin.y + y * scale))
            .collect();
        // Round caps: filled circles at both ends (egui strokes are
        // butt-capped); joins tessellate continuously.
        if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
            if first != last {
                p.circle_filled(*first, width / 2.0, color);
                p.circle_filled(*last, width / 2.0, color);
            }
        }
        p.add(Shape::line(pts, stroke));
    }
}

/// Chevron glyph painted at exactly `rect` size (callers pass an
/// ICON_SM rect centred in their hit area). No hidden expansion —
/// that was the round-8 "huge icons" bug (26 px button, 42 px glyph).
pub fn chevron(p: &Painter, rect: Rect, color: Color32, down: bool) {
    paint(
        p,
        if down {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        },
        rect,
        color,
    );
}

/// Chevron rotating with fold progress: t=0 points right
/// (shut), t=1 points down (open), in-between angles during
/// the ~200ms height glide (Round 5 Part A).
pub fn chevron_rot(p: &Painter, rect: Rect, color: Color32, t: f32) {
    let t = t.clamp(0.0, 1.0);
    // Down-chevron points in the 24 box, rotated about the
    // centre by -90deg * (1-t).
    let ang = -std::f32::consts::FRAC_PI_2 * (1.0 - t);
    let (sin, cos) = ang.sin_cos();
    let scale = rect.width() / 24.0;
    let pt = |x: f32, y: f32| {
        let (dx, dy) = (x - 12.0, y - 12.0);
        egui::pos2(
            rect.center().x + (dx * cos - dy * sin) * scale,
            rect.center().y + (dx * sin + dy * cos) * scale,
        )
    };
    let stroke = egui::Stroke::new(2.0 * scale, color);
    p.line_segment([pt(6.0, 9.0), pt(12.0, 15.0)], stroke);
    p.line_segment([pt(12.0, 15.0), pt(18.0, 9.0)], stroke);
}

pub fn chevron_left(p: &Painter, rect: Rect, color: Color32) {
    paint(p, Icon::ChevronLeft, rect, color);
}

// ---------------------------------------------------------------------
// Minimal SVG geometry parser: path (M L H V C S Q T A Z, absolute and
// relative), circle, rect (with rx), line, polyline, polygon.
// Curves and arcs are flattened to polylines in 24-box coordinates.
// ---------------------------------------------------------------------

fn attr(tag: &str, name: &str) -> Option<f32> {
    let pat = format!("{name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')? + start;
    tag[start..end].trim().parse().ok()
}

fn attr_str<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

fn parse_svg(svg: &str) -> Vec<Polyline> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[..gt];
        if let Some(stripped) = tag.strip_prefix("<path") {
            if let Some(d) = attr_str(stripped, "d") {
                out.extend(parse_path(d));
            }
        } else if tag.starts_with("<circle") {
            if let (Some(cx), Some(cy), Some(r)) =
                (attr(tag, "cx"), attr(tag, "cy"), attr(tag, "r"))
            {
                out.push(circle_points(cx, cy, r, r));
            }
        } else if tag.starts_with("<rect") {
            let (x, y) = (attr(tag, "x").unwrap_or(0.0), attr(tag, "y").unwrap_or(0.0));
            if let (Some(w), Some(h)) = (attr(tag, "width"), attr(tag, "height")) {
                out.push(rounded_rect(x, y, w, h, attr(tag, "rx").unwrap_or(0.0)));
            }
        } else if tag.starts_with("<line") {
            if let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                attr(tag, "x1"),
                attr(tag, "y1"),
                attr(tag, "x2"),
                attr(tag, "y2"),
            ) {
                out.push(vec![(x1, y1), (x2, y2)]);
            }
        } else if tag.starts_with("<polyline") || tag.starts_with("<polygon") {
            if let Some(points) = attr_str(tag, "points") {
                let nums: Vec<f32> = points
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse().ok())
                    .collect();
                let mut line: Polyline =
                    nums.chunks_exact(2).map(|c| (c[0], c[1])).collect();
                if tag.starts_with("<polygon") {
                    if let Some(first) = line.first().copied() {
                        line.push(first);
                    }
                }
                if line.len() > 1 {
                    out.push(line);
                }
            }
        }
        rest = &rest[gt + 1..];
    }
    out
}

fn circle_points(cx: f32, cy: f32, rx: f32, ry: f32) -> Polyline {
    let n = 40;
    (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Polyline {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
    }
    let mut pts = Vec::new();
    let corners = [
        (x + w - r, y + r, -90.0f32),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, 90.0),
        (x + r, y + r, 180.0),
    ];
    for (cx, cy, start_deg) in corners {
        for i in 0..=6 {
            let a = (start_deg + i as f32 * 15.0).to_radians();
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    if let Some(first) = pts.first().copied() {
        pts.push(first);
    }
    pts
}

struct Cursor<'a> {
    chars: Vec<char>,
    pos: usize,
    _src: std::marker::PhantomData<&'a ()>,
}

impl Cursor<'_> {
    fn skip_sep(&mut self) {
        while self.pos < self.chars.len()
            && (self.chars[self.pos].is_whitespace() || self.chars[self.pos] == ',')
        {
            self.pos += 1;
        }
    }
    fn peek(&mut self) -> Option<char> {
        self.skip_sep();
        self.chars.get(self.pos).copied()
    }
    fn number(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.pos;
        if matches!(self.chars.get(self.pos), Some('+' | '-')) {
            self.pos += 1;
        }
        let mut seen_digit = false;
        let mut seen_dot = false;
        while let Some(&c) = self.chars.get(self.pos) {
            if c.is_ascii_digit() {
                seen_digit = true;
                self.pos += 1;
            } else if c == '.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if matches!(self.chars.get(self.pos), Some('e' | 'E')) {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.chars.get(self.pos), Some('+' | '-')) {
                self.pos += 1;
            }
            if self.chars.get(self.pos).is_some_and(|c| c.is_ascii_digit()) {
                while self.chars.get(self.pos).is_some_and(|c| c.is_ascii_digit()) {
                    self.pos += 1;
                }
            } else {
                self.pos = save;
            }
        }
        if !seen_digit {
            self.pos = start;
            return None;
        }
        self.chars[start..self.pos]
            .iter()
            .collect::<String>()
            .parse()
            .ok()
    }
    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        match self.chars.get(self.pos) {
            Some('0') => {
                self.pos += 1;
                Some(false)
            }
            Some('1') => {
                self.pos += 1;
                Some(true)
            }
            _ => None,
        }
    }
}

fn parse_path(d: &str) -> Vec<Polyline> {
    let mut cur = Cursor {
        chars: d.chars().collect(),
        pos: 0,
        _src: std::marker::PhantomData,
    };
    let mut out: Vec<Polyline> = Vec::new();
    let mut line: Polyline = Vec::new();
    let mut pos = (0.0f32, 0.0f32);
    let mut start = pos;
    let mut prev_cubic_ctrl: Option<(f32, f32)> = None;
    let mut prev_quad_ctrl: Option<(f32, f32)> = None;
    let mut cmd = 'M';

    let flush = |line: &mut Polyline, out: &mut Vec<Polyline>| {
        if !line.is_empty() {
            out.push(std::mem::take(line));
        }
    };

    while let Some(c) = cur.peek() {
        if c.is_ascii_alphabetic() {
            cmd = c;
            cur.pos += 1;
            if cmd == 'Z' || cmd == 'z' {
                if !line.is_empty() {
                    line.push(start);
                    flush(&mut line, &mut out);
                }
                pos = start;
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { pos } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                let (Some(x), Some(y)) = (cur.number(), cur.number()) else { break };
                flush(&mut line, &mut out);
                pos = (base.0 + x, base.1 + y);
                start = pos;
                line.push(pos);
                // Subsequent coordinate pairs are implicit linetos.
                cmd = if rel { 'l' } else { 'L' };
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'L' => {
                let (Some(x), Some(y)) = (cur.number(), cur.number()) else { break };
                pos = (base.0 + x, base.1 + y);
                line.push(pos);
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'H' => {
                let Some(x) = cur.number() else { break };
                pos.0 = base.0 + x;
                line.push(pos);
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'V' => {
                let Some(y) = cur.number() else { break };
                pos.1 = base.1 + y;
                line.push(pos);
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'C' | 'S' => {
                let (c1, c2, end) = if cmd.to_ascii_uppercase() == 'C' {
                    let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                        cur.number(),
                        cur.number(),
                        cur.number(),
                        cur.number(),
                        cur.number(),
                        cur.number(),
                    ) else {
                        break;
                    };
                    (
                        (base.0 + x1, base.1 + y1),
                        (base.0 + x2, base.1 + y2),
                        (base.0 + x, base.1 + y),
                    )
                } else {
                    let (Some(x2), Some(y2), Some(x), Some(y)) =
                        (cur.number(), cur.number(), cur.number(), cur.number())
                    else {
                        break;
                    };
                    let c1 = match prev_cubic_ctrl {
                        Some(pc) => (2.0 * pos.0 - pc.0, 2.0 * pos.1 - pc.1),
                        None => pos,
                    };
                    (c1, (base.0 + x2, base.1 + y2), (base.0 + x, base.1 + y))
                };
                flatten_cubic(&mut line, pos, c1, c2, end);
                prev_cubic_ctrl = Some(c2);
                prev_quad_ctrl = None;
                pos = end;
            }
            'Q' | 'T' => {
                let (ctrl, end) = if cmd.to_ascii_uppercase() == 'Q' {
                    let (Some(x1), Some(y1), Some(x), Some(y)) =
                        (cur.number(), cur.number(), cur.number(), cur.number())
                    else {
                        break;
                    };
                    ((base.0 + x1, base.1 + y1), (base.0 + x, base.1 + y))
                } else {
                    let (Some(x), Some(y)) = (cur.number(), cur.number()) else { break };
                    let ctrl = match prev_quad_ctrl {
                        Some(pc) => (2.0 * pos.0 - pc.0, 2.0 * pos.1 - pc.1),
                        None => pos,
                    };
                    (ctrl, (base.0 + x, base.1 + y))
                };
                flatten_quad(&mut line, pos, ctrl, end);
                prev_quad_ctrl = Some(ctrl);
                prev_cubic_ctrl = None;
                pos = end;
            }
            'A' => {
                let (Some(rx), Some(ry), Some(rot)) =
                    (cur.number(), cur.number(), cur.number())
                else {
                    break;
                };
                let (Some(large), Some(sweep)) = (cur.flag(), cur.flag()) else { break };
                let (Some(x), Some(y)) = (cur.number(), cur.number()) else { break };
                let end = (base.0 + x, base.1 + y);
                flatten_arc(&mut line, pos, rx, ry, rot, large, sweep, end);
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
                pos = end;
            }
            _ => break,
        }
    }
    flush(&mut line, &mut out);
    out
}

fn flatten_cubic(
    line: &mut Polyline,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
) {
    let n = 20;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        line.push((
            a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
            a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
        ));
    }
}

fn flatten_quad(line: &mut Polyline, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)) {
    let n = 14;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        line.push((
            u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
            u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
        ));
    }
}

/// SVG elliptical arc (endpoint parametrisation) flattened.
#[allow(clippy::too_many_arguments)]
fn flatten_arc(
    line: &mut Polyline,
    from: (f32, f32),
    rx_in: f32,
    ry_in: f32,
    rot_deg: f32,
    large: bool,
    sweep: bool,
    to: (f32, f32),
) {
    if from == to {
        return;
    }
    let (mut rx, mut ry) = (rx_in.abs(), ry_in.abs());
    if rx == 0.0 || ry == 0.0 {
        line.push(to);
        return;
    }
    let phi = rot_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx = (from.0 - to.0) / 2.0;
    let dy = (from.1 - to.1) / 2.0;
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;
    // Scale radii up if too small to reach.
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut co = if den == 0.0 { 0.0 } else { (num / den).sqrt() };
    if large == sweep {
        co = -co;
    }
    let cxp = co * rx * y1p / ry;
    let cyp = -co * ry * x1p / rx;
    let cx = cos_phi * cxp - sin_phi * cyp + (from.0 + to.0) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (from.1 + to.1) / 2.0;

    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };
    let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = angle(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }
    let n = ((dtheta.abs() / (std::f32::consts::PI / 14.0)).ceil() as usize).clamp(4, 40);
    for i in 1..=n {
        let t = theta1 + dtheta * (i as f32 / n as f32);
        let (sin_t, cos_t) = t.sin_cos();
        line.push((
            cx + rx * cos_t * cos_phi - ry * sin_t * sin_phi,
            cy + rx * cos_t * sin_phi + ry * sin_t * cos_phi,
        ));
    }
    if let Some(last) = line.last_mut() {
        *last = to;
    }
}


impl Icon {
    /// Stable kebab-case name stored in frontmatter
    /// (`lucide:star:#d97757`) and `.lifeos/` folder icons.
    pub fn name(self) -> &'static str {
        match self {
            Icon::Home => "home",
            Icon::Search => "search",
            Icon::Calendar => "calendar",
            Icon::Tasks => "tasks",
            Icon::Board => "board",
            Icon::Page => "page",
            Icon::Plus => "plus",
            Icon::Clock => "clock",
            Icon::Star => "star",
            Icon::Sun => "sun",
            Icon::Moon => "moon",
            Icon::Glass => "glass",
            Icon::PanelLeft => "panel-left",
            Icon::PanelRight => "panel-right",
            Icon::ChevronLeft => "chevron-left",
            Icon::ChevronRight => "chevron-right",
            Icon::ChevronDown => "chevron-down",
            Icon::ChevronUp => "chevron-up",
            Icon::MoreHorizontal => "dots",
            Icon::MoreVertical => "dots-vertical",
            Icon::X => "x",
            Icon::Sync => "sync",
            Icon::Code => "code",
            Icon::Split => "split",
            Icon::Eye => "eye",
            Icon::Gear => "gear",
            Icon::FolderPlus => "folder-plus",
            Icon::Import => "import",
            Icon::Help => "help",
            Icon::Switch => "switch",
            Icon::Timer => "timer",
            Icon::Play => "play",
            Icon::Pause => "pause",
            Icon::Detach => "detach",
            Icon::Dock => "dock",
            Icon::Expand => "expand",
            Icon::LayoutGrid => "layout-grid",
            Icon::Compress => "compress",
            Icon::ListChecks => "list-checks",
            Icon::Grip => "grip",
            Icon::Sliders => "sliders",
            Icon::Folder => "folder",
            Icon::Pin => "pin",
            Icon::Trash => "trash",
            Icon::EyeOff => "eye-off",
            Icon::Heart => "heart",
            Icon::Bookmark => "bookmark",
            Icon::Flag => "flag",
            Icon::Image => "image",
            Icon::Lightbulb => "lightbulb",
            Icon::Rocket => "rocket",
            Icon::Sparkles => "sparkles",
            Icon::Target => "target",
            Icon::Trophy => "trophy",
            Icon::Zap => "zap",
            Icon::Leaf => "leaf",
            Icon::Coffee => "coffee",
            Icon::Globe => "globe",
            Icon::MapPin => "map-pin",
            Icon::Music => "music",
            Icon::Camera => "camera",
            Icon::Briefcase => "briefcase",
            Icon::Book => "book",
            Icon::Layers => "layers",
            Icon::Palette => "palette",
            Icon::Type => "type",
            Icon::List => "list",
            Icon::ListOrdered => "list-ordered",
            Icon::Quote => "quote",
            Icon::Minus => "minus",
            Icon::Table => "table",
            Icon::Link => "link",
            Icon::Copy => "copy",
            Icon::CopyPlus => "copy-plus",
            Icon::Check => "check",
            Icon::ArrowUp => "arrow-up",
            Icon::ArrowDown => "arrow-down",
            Icon::ArrowLeft => "arrow-left",
            Icon::ArrowRight => "arrow-right",
            Icon::Pencil => "pencil",
            Icon::Archive => "archive",
            Icon::Download => "download",
            Icon::Upload => "upload",
            Icon::Bell => "bell",
            Icon::Lock => "lock",
            Icon::Shield => "shield",
            Icon::Info => "info",
            Icon::User => "user",
            Icon::Users => "users",
            Icon::Mail => "mail",
            Icon::MessageCircle => "message",
            Icon::Share => "share",
            Icon::ExternalLink => "external",
            Icon::Undo => "undo",
            Icon::Redo => "redo",
            Icon::Key => "key",
            Icon::Compass => "compass",
            Icon::Clipboard => "clipboard",
            Icon::Notebook => "notebook",
            Icon::File => "file",
            Icon::FolderOpen => "folder-open",
            Icon::ChartColumn => "chart",
            Icon::TrendingUp => "trending",
            Icon::Wallet => "wallet",
            Icon::CreditCard => "card",
            Icon::GraduationCap => "graduation",
            Icon::Award => "award",
            Icon::Building => "building",
            Icon::ShoppingBag => "shopping",
            Icon::CalendarCheck => "calendar-check",
            Icon::ListTodo => "list-todo",
            Icon::Flame => "flame",
            Icon::Utensils => "utensils",
            Icon::Dumbbell => "dumbbell",
            Icon::Car => "car",
            Icon::Plane => "plane",
            Icon::Mountain => "mountain",
            Icon::TreePine => "tree",
            Icon::Flower => "flower",
            Icon::Gift => "gift",
            Icon::Cake => "cake",
            Icon::Cat => "cat",
            Icon::Dog => "dog",
            Icon::HeartPulse => "heart-pulse",
            Icon::Bed => "bed",
            Icon::Shirt => "shirt",
            Icon::Backpack => "backpack",
            Icon::Tent => "tent",
            Icon::Ship => "ship",
            Icon::Train => "train",
            Icon::Umbrella => "umbrella",
            Icon::Wind => "wind",
            Icon::Cloud => "cloud",
            Icon::Snowflake => "snowflake",
            Icon::Thermometer => "thermometer",
            Icon::Video => "video",
            Icon::Mic => "mic",
            Icon::Headphones => "headphones",
            Icon::Smartphone => "phone",
            Icon::Laptop => "laptop",
            Icon::Monitor => "monitor",
            Icon::Wifi => "wifi",
            Icon::Database => "database",
            Icon::Cpu => "cpu",
            Icon::Printer => "printer",
            Icon::Film => "film",
            Icon::Gamepad => "gamepad",
            Icon::PenTool => "pen-tool",
            Icon::Brush => "brush",
            Icon::Scissors => "scissors",
            Icon::Wand => "wand",
            Icon::Hash => "hash",
            Icon::AtSign => "at",
            Icon::Percent => "percent",
            Icon::DollarSign => "dollar",
        }
    }

    pub fn from_name(name: &str) -> Option<Icon> {
        let name = name.trim().to_ascii_lowercase();
        LUCIDE
            .iter()
            .map(|(icon, _)| *icon)
            .find(|icon| icon.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_names_are_unique_and_round_trip() {
        let mut seen = std::collections::HashSet::new();
        for (icon, _) in LUCIDE {
            assert!(seen.insert(icon.name()), "duplicate name {}", icon.name());
            assert_eq!(Icon::from_name(icon.name()), Some(*icon));
        }
        // Icon refresh: 70 before, 81 added; Polish Part 6
        // added expand/compress for panel detach/dock;
        // Polish Part 5 added layout-grid.
        assert_eq!(LUCIDE.len(), 155); // + ellipsis-vertical (compact density)
    }

    #[test]
    fn every_lucide_icon_parses_to_geometry() {
        for (icon, svg) in LUCIDE {
            let geo = parse_svg(svg);
            assert!(!geo.is_empty(), "icon {icon:?} produced no geometry");
            for line in &geo {
                for &(x, y) in line {
                    assert!(
                        (-1.0..=25.0).contains(&x) && (-1.0..=25.0).contains(&y),
                        "icon {icon:?} point ({x},{y}) outside 24 box"
                    );
                }
            }
        }
    }
}

impl std::fmt::Debug for Icon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Icon({})", *self as usize)
    }
}
