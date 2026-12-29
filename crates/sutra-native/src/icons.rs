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
    (Icon::X, r#"<path d="M18 6 6 18" /> <path d="m6 6 12 12" />"#), // x
    (Icon::Sync, r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" /> <path d="M21 3v5h-5" /> <path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" /> <path d="M8 16H3v5" />"#), // refresh-cw
    (Icon::Code, r#"<path d="m18 16 4-4-4-4" /> <path d="m6 8-4 4 4 4" /> <path d="m14.5 4-5 16" />"#), // code-xml
    (Icon::Split, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M12 3v18" />"#), // columns-2
    (Icon::Eye, r#"<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" /> <circle cx="12" cy="12" r="3" />"#), // eye
    (Icon::EyeOff, r#"<path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49" /> <path d="M14.084 14.158a3 3 0 0 1-4.242-4.242" /> <path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143" /> <path d="m2 2 20 20" />"#), // eye-off
    (Icon::Gear, r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915" /> <circle cx="12" cy="12" r="3" />"#), // settings
    (Icon::FolderPlus, r#"<path d="M12 10v6" /> <path d="M9 13h6" /> <path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />"#), // folder-plus
    (Icon::Import, r#"<path d="M12 3v12" /> <path d="m8 11 4 4 4-4" /> <path d="M8 5H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-4" />"#), // import
    (Icon::Help, r#"<circle cx="12" cy="12" r="10" /> <path d="M9 9.5a3 2.5 0 0 1 6 0c0 2-2 2-3 3.5" /> <path d="M12 17h.01" />"#), // circle-help
    (Icon::Switch, r#"<path d="m9 7-5 5 5 5" /> <path d="m15 7 5 5-5 5" />"#), // chevrons-left-right
    (Icon::Timer, r#"<line x1="10" x2="14" y1="2" y2="2" /> <line x1="12" x2="15" y1="14" y2="11" /> <circle cx="12" cy="14" r="8" />"#), // timer
    (Icon::Play, r#"<path d="M6 3l14 9-14 9V3z" />"#), // play
    (Icon::Pause, r#"<rect x="6" y="4" width="4" height="16" rx="1" /> <rect x="14" y="4" width="4" height="16" rx="1" />"#), // pause
    (Icon::Detach, r#"<path d="M15 3h6v6" /> <path d="M10 14 21 3" /> <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />"#), // square-arrow-out-up-right
    // panel-right-close: the chevron into the rail keeps Dock
    // distinct from the plain panel glyphs used for collapse.
    (Icon::Dock, r#"<rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M15 3v18" /> <path d="m8 9 3 3-3 3" />"#), // panel-right-close
    (Icon::ListChecks, r#"<path d="M3 17l2 2 4-4" /> <path d="M3 7l2 2 4-4" /> <path d="M13 6h8" /> <path d="M13 12h8" /> <path d="M13 18h8" />"#), // list-checks
    (Icon::Grip, r#"<circle cx="9" cy="5" r="1" /> <circle cx="9" cy="12" r="1" /> <circle cx="9" cy="19" r="1" /> <circle cx="15" cy="5" r="1" /> <circle cx="15" cy="12" r="1" /> <circle cx="15" cy="19" r="1" />"#), // grip-vertical
    (Icon::Sliders, r#"<line x1="21" x2="14" y1="4" y2="4" /> <line x1="10" x2="3" y1="4" y2="4" /> <line x1="21" x2="12" y1="12" y2="12" /> <line x1="8" x2="3" y1="12" y2="12" /> <line x1="21" x2="16" y1="20" y2="20" /> <line x1="12" x2="3" y1="20" y2="20" /> <line x1="14" x2="14" y1="2" y2="6" /> <line x1="8" x2="8" y1="10" y2="14" /> <line x1="16" x2="16" y1="18" y2="22" />"#), // sliders-horizontal
    (Icon::Folder, r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />"#), // folder
    (Icon::Pin, r#"<path d="M12 17v5" /> <path d="M9 3h6l1 7 3 3H5l3-3z" />"#), // pin (simplified Lucide)
    (Icon::Trash, r#"<path d="M3 6h18" /> <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" /> <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" /> <line x1="10" x2="10" y1="11" y2="17" /> <line x1="14" x2="14" y1="11" y2="17" />"#), // trash-2
    (Icon::Heart, r#"<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" />"#), // heart
    (Icon::Bookmark, r#"<path d="M19 21l-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z" />"#), // bookmark
    (Icon::Flag, r#"<path d="M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z" /> <line x1="4" x2="4" y1="22" y2="15" />"#), // flag
    (Icon::Image, r#"<rect x="3" y="3" width="18" height="18" rx="2" /> <circle cx="9" cy="9" r="2" /> <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />"#), // image
    (Icon::Lightbulb, r#"<path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5" /> <line x1="9" x2="15" y1="18" y2="18" /> <line x1="10" x2="14" y1="22" y2="22" />"#), // lightbulb
    (Icon::Rocket, r#"<path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09z" /> <path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z" /> <path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0" /> <path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5" />"#), // rocket
    (Icon::Sparkles, r#"<path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3L12 3Z" /> <line x1="5" x2="5" y1="3" y2="7" /> <line x1="3" x2="7" y1="5" y2="5" /> <line x1="19" x2="19" y1="17" y2="21" /> <line x1="17" x2="21" y1="19" y2="19" />"#), // sparkles
    (Icon::Target, r#"<circle cx="12" cy="12" r="10" /> <circle cx="12" cy="12" r="6" /> <circle cx="12" cy="12" r="2" />"#), // target
    (Icon::Trophy, r#"<path d="M6 9H4.5a2.5 2.5 0 0 1 0-5H6" /> <path d="M18 9h1.5a2.5 2.5 0 0 0 0-5H18" /> <path d="M4 22h16" /> <path d="M10 14.66V17c0 .55-.47.98-.97 1.21C7.85 18.75 7 20.24 7 22" /> <path d="M14 14.66V17c0 .55.47.98.97 1.21C16.15 18.75 17 20.24 17 22" /> <path d="M18 2H6v7a6 6 0 0 0 12 0V2Z" />"#), // trophy
    (Icon::Zap, r#"<path d="M13 2 3 14h9l-1 8 10-12h-9l1-8z" />"#), // zap
    (Icon::Leaf, r#"<path d="M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z" /> <path d="M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12" />"#), // leaf
    (Icon::Coffee, r#"<path d="M17 8h1a4 4 0 1 1 0 8h-1" /> <path d="M3 8h14v9a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4Z" /> <line x1="6" x2="6" y1="2" y2="4" /> <line x1="10" x2="10" y1="2" y2="4" /> <line x1="14" x2="14" y1="2" y2="4" />"#), // coffee
    (Icon::Globe, r#"<circle cx="12" cy="12" r="10" /> <path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20" /> <line x1="2" x2="22" y1="12" y2="12" />"#), // globe
    (Icon::MapPin, r#"<path d="M20 10c0 4.99-5.54 10.19-7.4 11.8a1 1 0 0 1-1.2 0C9.54 20.19 4 14.99 4 10a8 8 0 0 1 16 0Z" /> <circle cx="12" cy="10" r="3" />"#), // map-pin
    (Icon::Music, r#"<path d="M9 18V5l12-2v13" /> <circle cx="6" cy="18" r="3" /> <circle cx="18" cy="16" r="3" />"#), // music
    (Icon::Camera, r#"<path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z" /> <circle cx="12" cy="13" r="3" />"#), // camera
    (Icon::Briefcase, r#"<rect x="2" y="7" width="20" height="14" rx="2" /> <path d="M16 21V5a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v16" />"#), // briefcase
    (Icon::Book, r#"<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20" />"#), // book
    (Icon::Layers, r#"<path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z" /> <path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65" /> <path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65" />"#), // layers
    (Icon::Palette, r#"<circle cx="12" cy="12" r="10" /> <circle cx="8.5" cy="8.5" r="1" /> <circle cx="12" cy="7" r="1" /> <circle cx="15.5" cy="8.5" r="1" /> <circle cx="8" cy="13" r="1" />"#), // palette
    (Icon::Type, r#"<polyline points="4 7 4 4 20 4 20 7" /> <line x1="9" x2="15" y1="20" y2="20" /> <line x1="12" x2="12" y1="4" y2="20" />"#), // type
    (Icon::List, r#"<line x1="8" x2="21" y1="6" y2="6" /> <line x1="8" x2="21" y1="12" y2="12" /> <line x1="8" x2="21" y1="18" y2="18" /> <line x1="3" x2="3.01" y1="6" y2="6" /> <line x1="3" x2="3.01" y1="12" y2="12" /> <line x1="3" x2="3.01" y1="18" y2="18" />"#), // list
    (Icon::ListOrdered, r#"<line x1="10" x2="21" y1="6" y2="6" /> <line x1="10" x2="21" y1="12" y2="12" /> <line x1="10" x2="21" y1="18" y2="18" /> <path d="M4 6h1v4" /> <path d="M4 10h2" /> <path d="M6 18H4c0-1 2-2 2-3s-1-1.5-2-1" />"#), // list-ordered
    (Icon::Quote, r#"<path d="M4 6h6v7H6v5H4z" /> <path d="M14 6h6v7h-4v5h-2z" />"#), // quote
    (Icon::Minus, r#"<path d="M5 12h14" />"#), // minus
    (Icon::Table, r#"<path d="M12 3v18" /> <rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M3 9h18" /> <path d="M3 15h18" />"#), // table
    (Icon::Link, r#"<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" /> <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />"#), // link
    (Icon::Copy, r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2" /> <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />"#), // copy
    (Icon::CopyPlus, r#"<line x1="15" x2="15" y1="12" y2="18" /> <line x1="12" x2="18" y1="15" y2="15" /> <rect width="14" height="14" x="8" y="8" rx="2" /> <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />"#), // copy-plus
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
