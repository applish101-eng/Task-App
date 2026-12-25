//! Font roles + system font enumeration (Settings → Fonts).
//!
//! Four roles, each a family name chosen in Settings and persisted in
//! ui.layout: Title (note title + Markdown headings), Paragraph
//! (rendered Markdown body), Interface (sidebar/tabs/panels/buttons —
//! egui's Proportional family), Code (inline code, code blocks, source
//! editor — egui's Monospace family). Default is Inter everywhere
//! (Code keeps egui's bundled mono until a family is picked).
//! Newsreader stays bundled and selectable for Paragraph/Title.
//!
//! System families are enumerated with fontdb (scans the OS font
//! directories: Windows %WINDIR%\Fonts, macOS /System/Library/Fonts +
//! ~/Library/Fonts, Linux /usr/share/fonts + ~/.fonts). The chosen
//! family's regular/bold/italic faces are loaded from disk into egui
//! at runtime; any failure falls back to Inter, never a crash.

use std::sync::OnceLock;

use eframe::egui;

#[derive(Clone, PartialEq)]
pub struct FontChoices {
    pub title: String,
    pub paragraph: String,
    pub interface: String,
    /// Empty = egui's bundled monospace (the default).
    pub code: String,
}

impl Default for FontChoices {
    fn default() -> Self {
        Self {
            title: "Inter".to_string(),
            paragraph: "Inter".to_string(),
            interface: "Inter".to_string(),
            code: String::new(),
        }
    }
}

fn database() -> &'static fontdb::Database {
    static DB: OnceLock<fontdb::Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    })
}

/// All selectable family names: bundled Inter + Newsreader first,
/// then every system family alphabetically.
pub fn family_names() -> &'static Vec<String> {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<String> = database()
            .faces()
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        for bundled in ["Newsreader", "Inter"] {
            names.retain(|n| !n.eq_ignore_ascii_case(bundled));
            names.insert(0, bundled.to_string());
        }
        names
    })
}

/// Load one face of `family` (best weight/style match) as egui font
/// data. Bundled families resolve to the embedded files; anything
/// else comes from the system font database. None = not found /
/// unreadable (caller falls back to Inter).
fn load_face(family: &str, bold: bool, italic: bool) -> Option<egui::FontData> {
    match family {
        "Inter" => {
            let bytes: &'static [u8] = if bold {
                include_bytes!("../assets/Inter-Bold.ttf")
            } else {
                include_bytes!("../assets/Inter.ttf")
            };
            return Some(egui::FontData::from_static(bytes));
        }
        "Newsreader" => {
            let bytes: &'static [u8] = if bold {
                include_bytes!("../assets/Newsreader-Bold.ttf")
            } else if italic {
                include_bytes!("../assets/Newsreader-Italic.ttf")
            } else {
                include_bytes!("../assets/Newsreader.ttf")
            };
            return Some(egui::FontData::from_static(bytes));
        }
        _ => {}
    }
    let db = database();
    let want_weight = if bold { 700 } else { 400 };
    let best = db
        .faces()
        .filter(|f| {
            f.families
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(family))
        })
        .min_by_key(|f| {
            let weight_diff = (f.weight.0 as i32 - want_weight).abs();
            let style_diff = match (italic, f.style) {
                (true, fontdb::Style::Italic | fontdb::Style::Oblique) => 0,
                (false, fontdb::Style::Normal) => 0,
                _ => 1,
            };
            (style_diff, weight_diff)
        })?;
    let bytes = match &best.source {
        fontdb::Source::File(path) => std::fs::read(path).ok()?,
        fontdb::Source::Binary(data) => data.as_ref().as_ref().to_vec(),
        fontdb::Source::SharedFile(_, data) => data.as_ref().as_ref().to_vec(),
    };
    let mut data = egui::FontData::from_owned(bytes);
    data.index = best.index;
    Some(data)
}

/// Build the full egui font definitions for the chosen roles.
/// Every role family falls back through Inter + Devanagari so Nepali
/// text and missing glyphs always render.
pub fn build_definitions(choices: &FontChoices) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let mut insert = |fonts: &mut egui::FontDefinitions, name: &str, data: egui::FontData| {
        fonts.font_data.insert(name.to_string(), data);
    };
    insert(
        &mut fonts,
        "Inter",
        egui::FontData::from_static(include_bytes!("../assets/Inter.ttf")),
    );
    insert(
        &mut fonts,
        "Inter-Bold",
        egui::FontData::from_static(include_bytes!("../assets/Inter-Bold.ttf")),
    );
    insert(
        &mut fonts,
        "noto_devanagari",
        egui::FontData::from_static(include_bytes!(
            "../assets/NotoSansDevanagari-Regular.ttf"
        )),
    );
    let fallback = || {
        vec![
            "Inter".to_string(),
            "noto_devanagari".to_string(),
        ]
    };

    // Register one role face under `key`; returns the font-data name
    // to put first in the family list, or None to use pure fallback.
    let mut role_face = |fonts: &mut egui::FontDefinitions,
                         key: &str,
                         family: &str,
                         bold: bool,
                         italic: bool|
     -> Option<String> {
        if family.is_empty() {
            return None;
        }
        let data = load_face(family, bold, italic)?;
        fonts.font_data.insert(key.to_string(), data);
        Some(key.to_string())
    };

    // Interface -> Proportional (all UI text).
    if let Some(name) = role_face(&mut fonts, "role-interface", &choices.interface, false, false)
    {
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.insert(0, "noto_devanagari".to_string());
            fam.insert(0, "Inter".to_string());
            fam.insert(0, name);
        }
    } else if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        fam.insert(0, "noto_devanagari".to_string());
        fam.insert(0, "Inter".to_string());
    }

    // Code -> Monospace (inline code, code blocks, source editor).
    if let Some(name) = role_face(&mut fonts, "role-code", &choices.code, false, false) {
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            fam.insert(0, name);
        }
    }
    if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        fam.push("noto_devanagari".to_string());
    }

    // Named role families: Title / Paragraph with bold + italic.
    for (role, family) in [
        ("Title", &choices.title),
        ("Paragraph", &choices.paragraph),
    ] {
        for (suffix, bold, italic) in [("", false, false), ("-Bold", true, false), ("-Italic", false, true)] {
            let key = format!("role-{}{}", role.to_lowercase(), suffix.to_lowercase());
            let first = role_face(&mut fonts, &key, family, bold, italic);
            let mut list = Vec::new();
            if let Some(name) = first {
                list.push(name);
            }
            if bold {
                list.push("Inter-Bold".to_string());
            }
            list.extend(fallback());
            fonts
                .families
                .insert(egui::FontFamily::Name(format!("{role}{suffix}").into()), list);
        }
    }

    // Legacy aliases (older code paths / saved state): Inter-Bold
    // family and the Newsreader serif trio stay available.
    fonts.families.insert(
        egui::FontFamily::Name("Inter-Bold".into()),
        vec![
            "Inter-Bold".to_string(),
            "Inter".to_string(),
            "noto_devanagari".to_string(),
        ],
    );
    for (family, bold, italic) in [
        ("Serif", false, false),
        ("Serif-Italic", false, true),
        ("Serif-Bold", true, false),
    ] {
        let key = format!("legacy-{}", family.to_lowercase());
        let mut list = Vec::new();
        if let Some(data) = load_face("Newsreader", bold, italic) {
            fonts.font_data.insert(key.clone(), data);
            list.push(key);
        }
        list.extend(fallback());
        fonts
            .families
            .insert(egui::FontFamily::Name(family.into()), list);
    }

    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_families_listed_and_loadable() {
        let names = family_names();
        assert_eq!(names[0], "Inter");
        assert_eq!(names[1], "Newsreader");
        assert!(load_face("Inter", true, false).is_some());
        assert!(load_face("Newsreader", false, true).is_some());
        assert!(load_face("No Such Family XYZ", false, false).is_none());
    }

    #[test]
    fn default_choices_build_inter_everywhere() {
        let defs = build_definitions(&FontChoices::default());
        for role in ["Title", "Title-Bold", "Paragraph", "Paragraph-Italic"] {
            assert!(
                defs.families
                    .contains_key(&egui::FontFamily::Name(role.into())),
                "missing family {role}"
            );
        }
        let prop = &defs.families[&egui::FontFamily::Proportional];
        assert_eq!(prop[0], "role-interface");
    }
}
