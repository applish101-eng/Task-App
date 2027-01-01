//! Graph view: notes as dots, [[wikilinks]] and Markdown
//! links as lines. Native egui painter only — no WebView.
//!
//! - Read-only: the graph never edits a note. Clicking a
//!   dot opens it; a faded missing-note dot offers to
//!   create it.
//! - Force-directed layout that settles and then stops:
//!   no repaint while settled (idle ~0). Animations Off
//!   (and Subtle) settle synchronously, no animated frames.
//! - Scanning/parsing runs off-thread; painting culls to
//!   the visible canvas, so 2,000 notes stay light.
//! - Positions, zoom/pan and filters persist per vault in
//!   `.lifeos/graph.json`; rescans merge by note path, so
//!   updates never reshuffle the layout.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, Sense, Stroke};

use crate::app::{SutraApp, TabView};
use crate::icons::Icon;
use crate::theme::Palette;
use crate::tokens;

#[derive(Clone, Debug)]
pub struct GraphNode {
    /// Stable key: vault rel path, or `missing:<lower title>`.
    pub key: String,
    pub rel: Option<String>,
    pub title: String,
    /// Top-level folder ("" for vault root / missing).
    pub folder: String,
    pub degree: usize,
    pub pos: [f32; 2],
    pub vel: [f32; 2],
}

#[derive(Clone, Debug, Default)]
struct RawGraph {
    nodes: Vec<(String, Option<String>, String, String)>, // key, rel, title, folder
    edges: Vec<(String, String)>,
    note_count: usize,
}

pub struct GraphState {
    nodes: Vec<GraphNode>,
    edges: Vec<(usize, usize)>,
    index: HashMap<String, usize>,
    rx: Option<Receiver<RawGraph>>,
    loading: bool,
    loaded_root: String,
    pub was_active: bool,
    note_count: usize,
    // view transform (world -> screen: centre + pan + pos*zoom)
    zoom: f32,
    pan: [f32; 2],
    // controls / filters (persisted)
    controls_open: bool,
    search: String,
    folder_filter: Option<String>,
    show_unlinked: bool,
    spacing: f32,
    link_strength: f32,
    dot_size: f32,
    local: bool,
    local_root: Option<String>,
    depth: usize,
    // interaction
    hover: Option<usize>,
    drag_node: Option<usize>,
    drag_pan: bool,
    press_pos: Option<egui::Pos2>,
    create_offer: Option<(String, egui::Pos2, Option<Rect>)>,
    // simulation
    alpha: f32,
    settled: bool,
    prefs_loaded_root: String,
    save_due: Option<Instant>,
    status: String,
}

impl Default for GraphState {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            index: HashMap::new(),
            rx: None,
            loading: false,
            loaded_root: String::new(),
            was_active: false,
            note_count: 0,
            zoom: 1.0,
            pan: [0.0, 0.0],
            controls_open: true,
            search: String::new(),
            folder_filter: None,
            show_unlinked: true,
            spacing: 1.0,
            link_strength: 1.0,
            dot_size: 1.0,
            local: false,
            local_root: None,
            depth: 2,
            hover: None,
            drag_node: None,
            drag_pan: false,
            press_pos: None,
            create_offer: None,
            alpha: 0.0,
            settled: true,
            prefs_loaded_root: String::new(),
            save_due: None,
            status: String::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Link parsing (pure, unit-tested)
// ---------------------------------------------------------------------------

/// Strip fenced code blocks and inline code so example
/// links in code never become graph edges.
fn strip_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push('\n');
            continue;
        }
        let mut in_code = false;
        for ch in line.chars() {
            if ch == '`' {
                in_code = !in_code;
                out.push(' ');
            } else if in_code {
                out.push(' ');
            } else {
                out.push(ch);
            }
        }
        out.push('\n');
    }
    out
}

/// Raw link targets in one note: wikilink targets and
/// Markdown link destinations ending in .md.
pub fn parse_link_targets(text: &str) -> (Vec<String>, Vec<String>) {
    let clean = strip_code(text);
    let chars: Vec<char> = clean.chars().collect();
    let mut wiki = Vec::new();
    let mut md = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        // [[target]] / [[target|alias]] (not ![[embed]])
        if chars[i] == '['
            && chars.get(i + 1) == Some(&'[')
            && (i == 0 || chars[i - 1] != '!')
        {
            if let Some(close) = chars[i + 2..]
                .windows(2)
                .position(|w| w[0] == ']' && w[1] == ']')
                .map(|p| i + 2 + p)
            {
                let inner: String = chars[i + 2..close].iter().collect();
                let target = inner.split('|').next().unwrap_or("").trim();
                // [[Note#Heading]] links the note.
                let target = target.split('#').next().unwrap_or("").trim();
                if !target.is_empty() {
                    wiki.push(target.to_string());
                }
                i = close + 2;
                continue;
            }
        }
        // [label](dest.md) (not ![image])
        if chars[i] == '[' && (i == 0 || chars[i - 1] != '!') {
            if let Some(close) = chars[i..]
                .windows(2)
                .position(|w| w[0] == ']' && w[1] == '(')
                .map(|p| i + p)
            {
                if let Some(paren) =
                    chars[close + 2..].iter().position(|&c| c == ')').map(|p| close + 2 + p)
                {
                    let dest: String = chars[close + 2..paren].iter().collect();
                    let dest = dest.trim().trim_start_matches('<').trim_end_matches('>');
                    let dest = dest.split('#').next().unwrap_or("");
                    if dest.to_lowercase().ends_with(".md")
                        && !dest.contains("://")
                    {
                        md.push(dest.replace("%20", " "));
                    }
                    i = paren + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    (wiki, md)
}

/// Resolve a wikilink target to a note rel path: path form
/// first, then stem (same folder preferred, shortest path).
pub fn resolve_wiki_target(
    target: &str,
    notes: &[String],
    from_rel: &str,
) -> Option<String> {
    let t = target.trim().trim_end_matches(".md").to_lowercase();
    if let Some(rel) = notes
        .iter()
        .find(|r| r.trim_end_matches(".md").to_lowercase() == t)
    {
        return Some(rel.clone());
    }
    let from_folder = from_rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut candidates: Vec<&String> = notes
        .iter()
        .filter(|r| {
            r.rsplit('/')
                .next()
                .unwrap_or(r)
                .trim_end_matches(".md")
                .to_lowercase()
                == t
        })
        .collect();
    candidates.sort_by_key(|r| {
        let folder = r.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        (folder != from_folder, r.len())
    });
    candidates.first().map(|r| (*r).clone())
}

/// Resolve a Markdown link destination relative to its note.
pub fn resolve_md_dest(dest: &str, from_rel: &str, notes: &HashSet<String>) -> Option<String> {
    let mut parts: Vec<String> = from_rel
        .rsplit_once('/')
        .map(|(d, _)| d.split('/').map(|s| s.to_string()).collect())
        .unwrap_or_default();
    for part in dest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p.to_string()),
        }
    }
    let rel = parts.join("/");
    if notes.contains(&rel) {
        Some(rel)
    } else {
        // Case-insensitive fallback.
        notes
            .iter()
            .find(|r| r.to_lowercase() == rel.to_lowercase())
            .cloned()
    }
}

fn scan_vault(root: PathBuf) -> RawGraph {
    let mut rels: Vec<String> = Vec::new();
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if name == ".trash" || name == ".lifeos" || name.starts_with('.') {
                    continue;
                }
                walk(&path, root, out);
            } else if name.to_lowercase().ends_with(".md") {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    walk(&root, &root, &mut rels);
    rels.sort();
    let note_set: HashSet<String> = rels.iter().cloned().collect();
    let mut raw = RawGraph {
        note_count: rels.len(),
        ..Default::default()
    };
    for rel in &rels {
        let title = rel
            .rsplit('/')
            .next()
            .unwrap_or(rel)
            .trim_end_matches(".md")
            .to_string();
        let folder = rel
            .split_once('/')
            .map(|(d, _)| d.to_string())
            .unwrap_or_default();
        raw.nodes
            .push((rel.clone(), Some(rel.clone()), title, folder));
    }
    let mut seen_edges: HashSet<(String, String)> = HashSet::new();
    let mut missing: HashMap<String, String> = HashMap::new(); // key -> title
    for rel in &rels {
        let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        let (wiki, md) = parse_link_targets(&text);
        let mut targets: Vec<String> = Vec::new();
        for target in wiki {
            match resolve_wiki_target(&target, &rels, rel) {
                Some(to) => targets.push(to),
                None => {
                    let key = format!("missing:{}", target.to_lowercase());
                    missing.entry(key.clone()).or_insert(target);
                    targets.push(key);
                }
            }
        }
        for dest in md {
            if let Some(to) = resolve_md_dest(&dest, rel, &note_set) {
                targets.push(to);
            }
        }
        for to in targets {
            if to == *rel {
                continue;
            }
            let edge = if rel < &to {
                (rel.clone(), to)
            } else {
                (to, rel.clone())
            };
            if seen_edges.insert(edge.clone()) {
                raw.edges.push(edge);
            }
        }
    }
    for (key, title) in missing {
        raw.nodes.push((key, None, title, String::new()));
    }
    raw
}

// ---------------------------------------------------------------------------
// Simulation (pure-ish, unit-tested)
// ---------------------------------------------------------------------------

/// One force step. Returns max speed after the step.
pub fn sim_step(
    nodes: &mut [GraphNode],
    edges: &[(usize, usize)],
    spacing: f32,
    link_strength: f32,
    alpha: f32,
    pinned: Option<usize>,
) -> f32 {
    let n = nodes.len();
    if n == 0 {
        return 0.0;
    }
    let mut force = vec![[0.0f32; 2]; n];
    // Repulsion via a spatial grid (visible range only):
    // O(n) buckets instead of O(n^2) at 2,000 notes.
    let cell = 110.0f32;
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        grid.entry((
            (node.pos[0] / cell).floor() as i32,
            (node.pos[1] / cell).floor() as i32,
        ))
        .or_default()
        .push(i);
    }
    let repel = 5600.0 * spacing * alpha;
    for i in 0..n {
        let (cx, cy) = (
            (nodes[i].pos[0] / cell).floor() as i32,
            (nodes[i].pos[1] / cell).floor() as i32,
        );
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = grid.get(&(cx + dx, cy + dy)) {
                    for &j in bucket {
                        if j <= i {
                            continue;
                        }
                        let ddx = nodes[i].pos[0] - nodes[j].pos[0];
                        let ddy = nodes[i].pos[1] - nodes[j].pos[1];
                        let d2 = (ddx * ddx + ddy * ddy).max(25.0);
                        if d2 > (cell * 1.6) * (cell * 1.6) {
                            continue;
                        }
                        let f = repel / d2;
                        let d = d2.sqrt();
                        let (ux, uy) = (ddx / d, ddy / d);
                        force[i][0] += ux * f;
                        force[i][1] += uy * f;
                        force[j][0] -= ux * f;
                        force[j][1] -= uy * f;
                    }
                }
            }
        }
    }
    // Springs.
    let rest = 125.0f32;
    for &(a, b) in edges {
        if a >= n || b >= n {
            continue;
        }
        let dx = nodes[b].pos[0] - nodes[a].pos[0];
        let dy = nodes[b].pos[1] - nodes[a].pos[1];
        let d = (dx * dx + dy * dy).sqrt().max(1.0);
        let f = (d - rest) * 0.012 * link_strength * alpha;
        let (ux, uy) = (dx / d, dy / d);
        force[a][0] += ux * f;
        force[a][1] += uy * f;
        force[b][0] -= ux * f;
        force[b][1] -= uy * f;
    }
    // Weak centre gravity keeps the cloud together.
    for i in 0..n {
        force[i][0] += -nodes[i].pos[0] * 0.0011 * alpha;
        force[i][1] += -nodes[i].pos[1] * 0.0011 * alpha;
    }
    let mut max_speed = 0.0f32;
    for i in 0..n {
        if Some(i) == pinned {
            nodes[i].vel = [0.0, 0.0];
            continue;
        }
        nodes[i].vel[0] = (nodes[i].vel[0] + force[i][0]) * 0.82;
        nodes[i].vel[1] = (nodes[i].vel[1] + force[i][1]) * 0.82;
        // Cap speed so a fresh layout never explodes.
        let speed = (nodes[i].vel[0].powi(2) + nodes[i].vel[1].powi(2)).sqrt();
        if speed > 14.0 {
            nodes[i].vel[0] *= 14.0 / speed;
            nodes[i].vel[1] *= 14.0 / speed;
        }
        nodes[i].pos[0] += nodes[i].vel[0];
        nodes[i].pos[1] += nodes[i].vel[1];
        max_speed = max_speed.max(speed.min(14.0));
    }
    max_speed
}

fn hash01(s: &str) -> f32 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    (h % 10000) as f32 / 10000.0
}

fn folder_color(pal: &Palette, folder: &str) -> egui::Color32 {
    if folder.is_empty() {
        return pal.accent;
    }
    let palette = [
        pal.aqua, pal.mint, pal.peach, pal.yellow, pal.pink, pal.sky, pal.accent,
    ];
    palette[(hash01(folder) * palette.len() as f32) as usize % palette.len()]
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

impl SutraApp {
    /// Open the graph in local mode around one note.
    pub fn open_local_graph(&mut self, rel: &str) {
        self.graph.local = true;
        self.graph.local_root = Some(rel.to_string());
        self.graph.save_due = Some(Instant::now());
        self.open_view(TabView::Graph);
    }

    fn graph_prefs_path(&self) -> Option<PathBuf> {
        self.vault
            .as_ref()
            .map(|v| v.root.join(".lifeos").join("graph.json"))
    }

    fn graph_load_prefs(&mut self) {
        let Some(vault) = &self.vault else { return };
        let root = vault.root.display().to_string();
        if self.graph.prefs_loaded_root == root {
            return;
        }
        self.graph.prefs_loaded_root = root;
        let Some(path) = self.graph_prefs_path() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let g = &mut self.graph;
        if let Some(z) = v["zoom"].as_f64() {
            g.zoom = (z as f32).clamp(0.08, 6.0);
        }
        if let Some(p) = v["pan"].as_array() {
            if p.len() == 2 {
                g.pan = [
                    p[0].as_f64().unwrap_or(0.0) as f32,
                    p[1].as_f64().unwrap_or(0.0) as f32,
                ];
            }
        }
        g.controls_open = v["controls_open"].as_bool().unwrap_or(true);
        g.search = v["search"].as_str().unwrap_or("").to_string();
        g.folder_filter = v["folder_filter"].as_str().map(|s| s.to_string());
        g.show_unlinked = v["show_unlinked"].as_bool().unwrap_or(true);
        g.spacing = v["spacing"].as_f64().unwrap_or(1.0) as f32;
        g.link_strength = v["link_strength"].as_f64().unwrap_or(1.0) as f32;
        g.dot_size = v["dot_size"].as_f64().unwrap_or(1.0) as f32;
        g.local = v["local"].as_bool().unwrap_or(false);
        g.local_root = v["local_root"].as_str().map(|s| s.to_string());
        g.depth = v["depth"].as_u64().unwrap_or(2).clamp(1, 3) as usize;
        if let Some(positions) = v["positions"].as_object() {
            for node in g.nodes.iter_mut() {
                if let Some(p) = positions.get(&node.key).and_then(|p| p.as_array()) {
                    if p.len() == 2 {
                        node.pos = [
                            p[0].as_f64().unwrap_or(0.0) as f32,
                            p[1].as_f64().unwrap_or(0.0) as f32,
                        ];
                    }
                }
            }
        }
    }

    fn graph_save_prefs(&mut self) {
        let Some(path) = self.graph_prefs_path() else {
            return;
        };
        let g = &self.graph;
        let mut positions = serde_json::Map::new();
        for node in &g.nodes {
            positions.insert(
                node.key.clone(),
                serde_json::json!([node.pos[0], node.pos[1]]),
            );
        }
        let v = serde_json::json!({
            "zoom": g.zoom,
            "pan": g.pan,
            "controls_open": g.controls_open,
            "search": g.search,
            "folder_filter": g.folder_filter,
            "show_unlinked": g.show_unlinked,
            "spacing": g.spacing,
            "link_strength": g.link_strength,
            "dot_size": g.dot_size,
            "local": g.local,
            "local_root": g.local_root,
            "depth": g.depth,
            "positions": positions,
        });
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, v.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    fn graph_start_scan(&mut self) {
        let Some(vault) = &self.vault else { return };
        let root = vault.root.clone();
        self.graph.loaded_root = root.display().to_string();
        self.graph.loading = true;
        let (tx, rx) = channel();
        self.graph.rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(scan_vault(root));
        });
    }

    fn graph_merge(&mut self, raw: RawGraph, ctx: &egui::Context) {
        let g = &mut self.graph;
        g.note_count = raw.note_count;
        let old_pos: HashMap<String, [f32; 2]> =
            g.nodes.iter().map(|n| (n.key.clone(), n.pos)).collect();
        let had_positions = !old_pos.is_empty();
        let mut nodes: Vec<GraphNode> = Vec::with_capacity(raw.nodes.len());
        let mut index: HashMap<String, usize> = HashMap::new();
        let total = raw.nodes.len().max(1) as f32;
        for (i, (key, rel, title, folder)) in raw.nodes.iter().enumerate() {
            index.insert(key.clone(), i);
            let pos = match old_pos.get(key) {
                Some(p) => *p,
                None => {
                    // Deterministic ring for a fresh layout;
                    // new notes in an existing layout spawn
                    // near the centre and drift to neighbours.
                    let angle = i as f32 / total * std::f32::consts::TAU;
                    let radius = if had_positions {
                        60.0 + hash01(key) * 120.0
                    } else {
                        60.0 + (total.sqrt() * 42.0) * (0.35 + 0.65 * hash01(key))
                    };
                    [angle.cos() * radius, angle.sin() * radius]
                }
            };
            nodes.push(GraphNode {
                key: key.clone(),
                rel: rel.clone(),
                title: title.clone(),
                folder: folder.clone(),
                degree: 0,
                pos,
                vel: [0.0, 0.0],
            });
        }
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for (a, b) in &raw.edges {
            if let (Some(&ia), Some(&ib)) = (index.get(a), index.get(b)) {
                edges.push((ia, ib));
                nodes[ia].degree += 1;
                nodes[ib].degree += 1;
            }
        }
        // Saved positions from disk for nodes we have not
        // seen this session (first load after restart).
        g.nodes = nodes;
        g.edges = edges;
        g.index = index;
        g.hover = None;
        g.drag_node = None;
        // Re-apply saved positions once per vault.
        let root = g.loaded_root.clone();
        if g.prefs_loaded_root != root {
            g.prefs_loaded_root = String::new();
            self.graph_load_prefs();
        }
        // First load with no saved view: fit large graphs.
        let has_saved = self
            .graph_prefs_path()
            .is_some_and(|p| p.exists());
        if !has_saved && self.graph.nodes.len() > 80 {
            self.graph.zoom =
                (16.0 / (self.graph.nodes.len() as f32).sqrt()).clamp(0.12, 1.0);
            self.graph.pan = [0.0, 0.0];
        }
        self.graph.save_due = Some(Instant::now() + Duration::from_secs(2));
        self.graph_reheat(ctx, 0.9);
    }

    fn graph_reheat(&mut self, ctx: &egui::Context, alpha: f32) {
        self.graph.alpha = alpha;
        self.graph.settled = false;
        if !crate::motion::movement(ctx) {
            // Animations Off/Subtle: settle now, no frames.
            self.graph_settle_sync();
        } else {
            ctx.request_repaint();
        }
    }

    fn graph_settle_sync(&mut self) {
        let mut alpha = self.graph.alpha.max(0.6);
        for _ in 0..400 {
            let speed = sim_step(
                &mut self.graph.nodes,
                &self.graph.edges,
                self.graph.spacing,
                self.graph.link_strength,
                alpha,
                self.graph.drag_node,
            );
            alpha *= 0.985;
            if speed < 0.02 && alpha < 0.05 {
                break;
            }
        }
        self.graph.alpha = 0.0;
        self.graph.settled = true;
        self.graph.save_due = Some(Instant::now() + Duration::from_millis(400));
    }

    fn graph_visible(&self) -> HashSet<usize> {
        let g = &self.graph;
        let mut visible: HashSet<usize> = HashSet::new();
        if g.local {
            if let Some(root_rel) = &g.local_root {
                if let Some(&root) = g.index.get(root_rel) {
                    let mut frontier = vec![root];
                    visible.insert(root);
                    for _ in 0..g.depth {
                        let mut next = Vec::new();
                        for &(a, b) in &g.edges {
                            if frontier.contains(&a) && !visible.contains(&b) {
                                visible.insert(b);
                                next.push(b);
                            }
                            if frontier.contains(&b) && !visible.contains(&a) {
                                visible.insert(a);
                                next.push(a);
                            }
                        }
                        frontier = next;
                    }
                }
            }
        } else {
            visible = (0..g.nodes.len()).collect();
        }
        visible.retain(|&i| {
            let node = &g.nodes[i];
            if !g.show_unlinked && node.degree == 0 && node.rel.is_some() {
                // The local root stays even when unlinked.
                if !(g.local && g.local_root.as_deref() == node.rel.as_deref()) {
                    return false;
                }
            }
            if let Some(folder) = &g.folder_filter {
                if &node.folder != folder {
                    return false;
                }
            }
            true
        });
        visible
    }

    pub fn graph_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let ctx = ui.ctx().clone();
        self.graph_load_prefs();
        // Scan on entry / vault change (off-thread), merging
        // positions so the layout never reshuffles.
        let root = self
            .vault
            .as_ref()
            .map(|v| v.root.display().to_string())
            .unwrap_or_default();
        if !self.graph.was_active || self.graph.loaded_root != root {
            if self.vault.is_some() && !self.graph.loading {
                self.graph_start_scan();
            }
        }
        self.graph.was_active = true;
        if let Some(rx) = &self.graph.rx {
            if let Ok(raw) = rx.try_recv() {
                self.graph.rx = None;
                self.graph.loading = false;
                self.graph_merge(raw, &ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }
        // Debounced prefs/positions save.
        if let Some(due) = self.graph.save_due {
            if Instant::now() >= due {
                self.graph.save_due = None;
                self.graph_save_prefs();
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        // ---- header (fixed height, reserved controls) ----
        let mut toggle_controls = false;
        let mut reset_view = false;
        let mut toggle_local: Option<bool> = None;
        let mut set_depth: Option<usize> = None;
        ui.add_space(tokens::PAGE_TOP);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            ui.label(
                egui::RichText::new(if self.graph.local {
                    "Local graph"
                } else {
                    "Graph"
                })
                .size(tokens::TYPE_TITLE.size)
                .family(egui::FontFamily::Name("Inter-Bold".into()))
                .color(pal.text),
            );
            let count = if self.graph.loading {
                "Loading…".to_string()
            } else {
                format!(
                    "{} notes · {} links",
                    self.graph.note_count,
                    self.graph.edges.len()
                )
            };
            ui.label(
                egui::RichText::new(count)
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                if crate::components::icon_button_active(
                    ui,
                    &pal,
                    Icon::Sliders,
                    "Graph controls",
                    self.graph.controls_open,
                )
                .clicked()
                {
                    toggle_controls = true;
                }
                if crate::components::ghost_button(ui, &pal, "Reset view").clicked() {
                    reset_view = true;
                }
                // Local / Global segmented (fixed width).
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(168.0, tokens::CONTROL_H),
                    Sense::hover(),
                );
                ui.painter().rect_filled(rect, tokens::RADIUS_CONTROL, pal.surface);
                for (i, label) in ["Global", "Local"].iter().enumerate() {
                    let seg = Rect::from_min_size(
                        egui::pos2(rect.left() + 2.0 + i as f32 * 82.0, rect.top() + 2.0),
                        egui::vec2(82.0, tokens::CONTROL_H - 4.0),
                    );
                    let active = self.graph.local == (i == 1);
                    if active {
                        ui.painter()
                            .rect_filled(seg, tokens::RADIUS_CONTROL - 2.0, pal.elevated);
                    }
                    let resp = ui.interact(
                        seg,
                        egui::Id::new(("graph_mode", i)),
                        Sense::click(),
                    );
                    ui.painter().text(
                        seg.center(),
                        egui::Align2::CENTER_CENTER,
                        *label,
                        tokens::TYPE_C_CONTROL.font_id(),
                        if active { pal.text } else { pal.secondary },
                    );
                    if resp.clicked() {
                        toggle_local = Some(i == 1);
                    }
                }
                if self.graph.local {
                    // Depth 1-3 steps (fixed width, reserved).
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(104.0, tokens::CONTROL_H),
                        Sense::hover(),
                    );
                    ui.painter()
                        .rect_filled(rect, tokens::RADIUS_CONTROL, pal.surface);
                    for d in 1..=3usize {
                        let seg = Rect::from_min_size(
                            egui::pos2(
                                rect.left() + 2.0 + (d - 1) as f32 * 33.0,
                                rect.top() + 2.0,
                            ),
                            egui::vec2(33.0, tokens::CONTROL_H - 4.0),
                        );
                        let active = self.graph.depth == d;
                        if active {
                            ui.painter().rect_filled(
                                seg,
                                tokens::RADIUS_CONTROL - 2.0,
                                pal.elevated,
                            );
                        }
                        let resp = ui.interact(
                            seg,
                            egui::Id::new(("graph_depth", d)),
                            Sense::click(),
                        );
                        ui.painter().text(
                            seg.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("{d}"),
                            tokens::TYPE_UI.font_id(),
                            if active { pal.text } else { pal.secondary },
                        );
                        if resp.clicked() {
                            set_depth = Some(d);
                        }
                    }
                }
            });
        });
        ui.add_space(tokens::S2);
        if toggle_controls {
            self.graph.controls_open = !self.graph.controls_open;
            self.graph.save_due = Some(Instant::now());
        }
        if reset_view {
            self.graph.zoom = 1.0;
            self.graph.pan = [0.0, 0.0];
            self.graph.save_due = Some(Instant::now());
        }
        if let Some(local) = toggle_local {
            self.graph.local = local;
            if local && self.graph.local_root.is_none() {
                self.graph.local_root = self
                    .open_note
                    .clone()
                    .or_else(|| {
                        self.recents.iter().find_map(|r| {
                            r.strip_prefix("note:").map(|s| s.to_string())
                        })
                    });
            }
            self.graph.save_due = Some(Instant::now());
        }
        if let Some(d) = set_depth {
            self.graph.depth = d;
            self.graph.save_due = Some(Instant::now());
        }

        if self.vault.is_none() {
            ui.label(
                egui::RichText::new(
                    "Open a vault to see its graph. Notes and their links appear here as dots and lines.",
                )
                .size(tokens::TYPE_UI.size)
                .color(pal.secondary),
            );
            return;
        }
        if !self.graph.loading && self.graph.nodes.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No notes yet. Create a note and link it with [[another note]] to grow the graph.",
                )
                .size(tokens::TYPE_UI.size)
                .color(pal.secondary),
            );
            return;
        }
        if self.graph.local && self.graph.local_root.is_none() {
            ui.label(
                egui::RichText::new(
                    "Open a note first, then switch to Local to see its neighbourhood.",
                )
                .size(tokens::TYPE_UI.size)
                .color(pal.secondary),
            );
        }

        // ---- canvas ----
        let avail = ui.available_size();
        let (canvas, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        let centre = canvas.center();
        let to_screen = |g: &GraphState, pos: [f32; 2]| {
            egui::pos2(
                centre.x + g.pan[0] + pos[0] * g.zoom,
                centre.y + g.pan[1] + pos[1] * g.zoom,
            )
        };
        let visible = self.graph_visible();
        let pointer = ctx.pointer_latest_pos().filter(|p| canvas.contains(*p));

        // Hover: nearest visible dot.
        let mut hover: Option<usize> = None;
        if let Some(pos) = pointer {
            let mut best = f32::MAX;
            for &i in &visible {
                let node = &self.graph.nodes[i];
                let sp = to_screen(&self.graph, node.pos);
                let r = node_radius(&self.graph, node) + 6.0;
                let d = sp.distance(pos);
                if d < r && d < best {
                    best = d;
                    hover = Some(i);
                }
            }
        }
        self.graph.hover = hover;
        let neighbours: HashSet<usize> = match hover {
            Some(h) => {
                let mut set: HashSet<usize> = HashSet::from([h]);
                for &(a, b) in &self.graph.edges {
                    if a == h {
                        set.insert(b);
                    }
                    if b == h {
                        set.insert(a);
                    }
                }
                set
            }
            None => HashSet::new(),
        };
        let search_q = self.graph.search.trim().to_lowercase();
        let search_match = |node: &GraphNode| {
            search_q.is_empty() || node.title.to_lowercase().contains(&search_q)
        };

        // Interaction: drag dot / pan / zoom / click open.
        let mut open_rel: Option<String> = None;
        if resp.drag_started() {
            self.graph.press_pos = pointer;
            if let Some(h) = hover {
                self.graph.drag_node = Some(h);
                self.graph.drag_pan = false;
            } else {
                self.graph.drag_pan = true;
                self.graph.drag_node = None;
            }
        }
        if resp.dragged() {
            let delta = resp.drag_delta();
            if let Some(i) = self.graph.drag_node {
                let zoom = self.graph.zoom;
                self.graph.nodes[i].pos[0] += delta.x / zoom;
                self.graph.nodes[i].pos[1] += delta.y / zoom;
                self.graph.nodes[i].vel = [0.0, 0.0];
                if crate::motion::movement(&ctx) {
                    self.graph.alpha = self.graph.alpha.max(0.35);
                    self.graph.settled = false;
                }
            } else if self.graph.drag_pan {
                self.graph.pan[0] += delta.x;
                self.graph.pan[1] += delta.y;
            }
            ctx.request_repaint();
        }
        if resp.drag_stopped() {
            let was_node = self.graph.drag_node.take();
            self.graph.drag_pan = false;
            if was_node.is_some() && !crate::motion::movement(&ctx) {
                self.graph_settle_sync();
            }
            self.graph.save_due = Some(Instant::now() + Duration::from_millis(300));
        }
        if resp.clicked() {
            if let Some(h) = hover {
                let node = self.graph.nodes[h].clone();
                match node.rel {
                    Some(rel) => open_rel = Some(rel),
                    None => {
                        self.graph.create_offer = Some((
                            node.title.clone(),
                            pointer.unwrap_or(centre),
                            None,
                        ));
                    }
                }
            }
        }
        // Wheel zoom at the pointer; pinch too.
        if pointer.is_some() {
            let (scroll, zoom_delta) = ctx.input(|i| {
                (
                    i.smooth_scroll_delta.y + i.raw_scroll_delta.y,
                    i.zoom_delta(),
                )
            });
            let factor = if zoom_delta != 1.0 {
                zoom_delta
            } else if scroll.abs() > 0.5 {
                (1.0 + scroll * 0.0016).clamp(0.8, 1.25)
            } else {
                1.0
            };
            if factor != 1.0 {
                if let Some(pos) = pointer {
                    let g = &mut self.graph;
                    let old = g.zoom;
                    g.zoom = (g.zoom * factor).clamp(0.08, 6.0);
                    // Keep the world point under the pointer fixed.
                    let k = g.zoom / old;
                    g.pan[0] = pos.x - centre.x - (pos.x - centre.x - g.pan[0]) * k;
                    g.pan[1] = pos.y - centre.y - (pos.y - centre.y - g.pan[1]) * k;
                    g.save_due = Some(Instant::now() + Duration::from_millis(500));
                    ctx.request_repaint();
                }
            }
        }
        // Keyboard: arrows pan, +/- zoom, 0 reset. Only when
        // no text field (search) owns the keyboard.
        if !ctx.wants_keyboard_input() {
            let (left, right, up, down, plus, minus, zero) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals),
                    i.key_pressed(egui::Key::Minus),
                    i.key_pressed(egui::Key::Num0),
                )
            });
            let step = 48.0;
            if left {
                self.graph.pan[0] += step;
            }
            if right {
                self.graph.pan[0] -= step;
            }
            if up {
                self.graph.pan[1] += step;
            }
            if down {
                self.graph.pan[1] -= step;
            }
            if plus {
                self.graph.zoom = (self.graph.zoom * 1.2).clamp(0.08, 6.0);
            }
            if minus {
                self.graph.zoom = (self.graph.zoom / 1.2).clamp(0.08, 6.0);
            }
            if zero {
                self.graph.zoom = 1.0;
                self.graph.pan = [0.0, 0.0];
            }
            if left || right || up || down || plus || minus || zero {
                self.graph.save_due =
                    Some(Instant::now() + Duration::from_millis(500));
                ctx.request_repaint();
            }
        }

        // Simulation step (animated mode only; settled = idle).
        if !self.graph.settled && crate::motion::movement(&ctx) {
            let speed = sim_step(
                &mut self.graph.nodes,
                &self.graph.edges,
                self.graph.spacing,
                self.graph.link_strength,
                self.graph.alpha,
                self.graph.drag_node,
            );
            self.graph.alpha *= 0.97;
            if speed < 0.05 && self.graph.alpha < 0.08 && self.graph.drag_node.is_none() {
                self.graph.settled = true;
                self.graph.alpha = 0.0;
                self.graph.save_due =
                    Some(Instant::now() + Duration::from_millis(400));
            } else {
                ctx.request_repaint();
            }
        }

        // ---- paint (visible only) ----
        let painter = ui.painter().with_clip_rect(canvas);
        let fade = |base: egui::Color32, i: usize| -> egui::Color32 {
            let node = &self.graph.nodes[i];
            let mut a = 1.0f32;
            if hover.is_some() && !neighbours.contains(&i) {
                a *= 0.13;
            }
            if !search_match(node) {
                a *= 0.13;
            }
            if node.rel.is_none() {
                a *= 0.55;
            }
            base.gamma_multiply(a)
        };
        for &(a, b) in &self.graph.edges {
            if !visible.contains(&a) || !visible.contains(&b) {
                continue;
            }
            let pa = to_screen(&self.graph, self.graph.nodes[a].pos);
            let pb = to_screen(&self.graph, self.graph.nodes[b].pos);
            if !canvas.expand(80.0).contains(pa) && !canvas.expand(80.0).contains(pb) {
                continue;
            }
            let hot = hover.is_some_and(|h| h == a || h == b);
            let alpha = if hot {
                0.85
            } else if hover.is_some() {
                0.05
            } else if visible.len() > 400 {
                0.07
            } else {
                0.28
            };
            painter.line_segment(
                [pa, pb],
                Stroke::new(if hot { 1.6 } else { 1.0 }, pal.secondary.gamma_multiply(alpha)),
            );
        }
        let show_labels = (self.graph.zoom >= 0.85 && visible.len() <= 350)
            || self.graph.zoom >= 2.2;
        for &i in &visible {
            let node = &self.graph.nodes[i];
            let sp = to_screen(&self.graph, node.pos);
            if !canvas.expand(60.0).contains(sp) {
                continue;
            }
            let r = node_radius(&self.graph, node);
            let color = fade(folder_color(&pal, &node.folder), i);
            let is_root = self.graph.local
                && self.graph.local_root.as_deref() == node.rel.as_deref();
            if is_root || hover == Some(i) {
                // Hover/root halo: layered accent discs
                // behind the node, never a ring stroke.
                for (extra, alpha) in [(7.0, 36u8), (4.0, 72)] {
                    painter.circle_filled(
                        sp,
                        r + extra,
                        egui::Color32::from_rgba_unmultiplied(
                            pal.accent.r(),
                            pal.accent.g(),
                            pal.accent.b(),
                            alpha,
                        ),
                    );
                }
            }
            if node.rel.is_none() {
                // Unlinked/missing target: filled diamond
                // (shape, not a hollow ring).
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(sp.x, sp.y - r),
                        egui::pos2(sp.x + r, sp.y),
                        egui::pos2(sp.x, sp.y + r),
                        egui::pos2(sp.x - r, sp.y),
                    ],
                    color,
                    Stroke::NONE,
                ));
            } else {
                painter.circle_filled(sp, r, color);
            }
            let label = show_labels
                || hover == Some(i)
                || neighbours.contains(&i)
                || is_root
                || (!search_q.is_empty() && search_match(node));
            if label {
                painter.text(
                    egui::pos2(sp.x, sp.y + r + 3.0),
                    egui::Align2::CENTER_TOP,
                    &node.title,
                    tokens::TYPE_CAPTION.font_id(),
                    fade(pal.text, i),
                );
            }
        }
        if hover.is_some() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if let Some(rel) = open_rel {
            if self.dirty {
                self.save_current();
            }
            self.open_view(TabView::Note(rel));
            return;
        }

        // ---- controls panel (hideable overlay, reserved) ----
        if self.graph.controls_open {
            self.graph_controls(ui, &pal, canvas);
        }

        // Missing-note create offer.
        if let Some((title, pos, _)) = self.graph.create_offer.clone() {
            let mut create = false;
            let mut cancel = false;
            let rect = egui::Area::new(egui::Id::new("lifeos_graph_create"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(&ctx, |ui| {
                    crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S4), |ui, pal| {
                            ui.set_width(240.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "\"{title}\" does not exist yet"
                                ))
                                .size(tokens::TYPE_UI.size)
                                .color(pal.text),
                            );
                            ui.add_space(tokens::S2);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S2;
                                if crate::components::primary_button(
                                    ui,
                                    &pal,
                                    "Create note",
                                )
                                .clicked()
                                {
                                    create = true;
                                }
                                if crate::components::secondary_button(
                                    ui,
                                    &pal,
                                    "Cancel",
                                )
                                .clicked()
                                {
                                    cancel = true;
                                }
                            });
                        });
                })
                .response
                .rect;
            if let Some(offer) = &mut self.graph.create_offer {
                offer.2 = Some(rect);
            }
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let outside = ctx.input(|i| {
                i.pointer.button_clicked(egui::PointerButton::Primary)
            }) && pointer.is_some_and(|p| !rect.contains(p));
            if create {
                self.graph.create_offer = None;
                if let Some(rel) = self.create_wiki_note(&title) {
                    self.rescan_vault();
                    self.graph_start_scan();
                    self.open_view(TabView::Note(rel));
                }
            } else if cancel || esc || outside {
                self.graph.create_offer = None;
            }
        }
        let _ = &self.graph.status;
    }

    fn graph_controls(&mut self, ui: &mut egui::Ui, pal: &Palette, canvas: Rect) {
        let ctx = ui.ctx().clone();
        let width = 248.0f32;
        let pos = egui::pos2(canvas.right() - width - tokens::S3, canvas.top() + tokens::S3);
        let mut changed = false;
        let mut reset_layout = false;
        let mut refresh = false;
        egui::Area::new(egui::Id::new("lifeos_graph_controls"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(&ctx, |ui| {
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S4), |ui, pal| {
                        ui.set_width(width - 2.0 * tokens::S4);
                        ui.label(
                            egui::RichText::new("Graph controls")
                                .size(tokens::TYPE_UI.size)
                                .family(egui::FontFamily::Name(
                                    "Inter-Bold".into(),
                                ))
                                .color(pal.text),
                        );
                        ui.add_space(tokens::S2);
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.graph.search)
                                .hint_text("Search notes")
                                .desired_width(f32::INFINITY),
                        );
                        if resp.changed() {
                            changed = true;
                        }
                        ui.add_space(tokens::S3);
                        // Folder filter chips (top-level folders).
                        let mut folders: Vec<String> = self
                            .graph
                            .nodes
                            .iter()
                            .map(|n| n.folder.clone())
                            .collect::<HashSet<_>>()
                            .into_iter()
                            .collect();
                        folders.sort();
                        ui.label(
                            egui::RichText::new("Folder")
                                .size(tokens::TYPE_CAPTION.size)
                                .color(pal.muted),
                        );
                        ui.add_space(tokens::S1);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing =
                                egui::vec2(tokens::S1, tokens::S1);
                            if crate::components::chip_button(
                                ui,
                                pal,
                                "All",
                                self.graph.folder_filter.is_none(),
                                None,
                            )
                            .clicked()
                            {
                                self.graph.folder_filter = None;
                                changed = true;
                            }
                            for folder in &folders {
                                let label = if folder.is_empty() {
                                    "Vault root"
                                } else {
                                    folder.as_str()
                                };
                                if crate::components::chip_button(
                                    ui,
                                    pal,
                                    label,
                                    self.graph.folder_filter.as_deref()
                                        == Some(folder.as_str()),
                                    None,
                                )
                                .clicked()
                                {
                                    self.graph.folder_filter =
                                        Some(folder.clone());
                                    changed = true;
                                }
                            }
                        });
                        ui.add_space(tokens::S3);
                        let mut unlinked = self.graph.show_unlinked;
                        if crate::components::checkbox(
                            ui,
                            pal,
                            unlinked,
                            "Show unlinked notes",
                        ) {
                            unlinked = !unlinked;
                            self.graph.show_unlinked = unlinked;
                            changed = true;
                        }
                        ui.add_space(tokens::S3);
                        for (label, value, range) in [
                            ("Spacing", &mut self.graph.spacing, 0.3..=2.5),
                            (
                                "Link strength",
                                &mut self.graph.link_strength,
                                0.2..=2.5,
                            ),
                            ("Dot size", &mut self.graph.dot_size, 0.5..=2.0),
                        ] {
                            ui.label(
                                egui::RichText::new(label)
                                    .size(tokens::TYPE_CAPTION.size)
                                    .color(pal.muted),
                            );
                            // Themed slider: fixed-height track,
                            // colour-only hover, no layout shift.
                            let (track, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 24.0),
                                Sense::click_and_drag(),
                            );
                            let t = ((*value - *range.start())
                                / (*range.end() - *range.start()))
                            .clamp(0.0, 1.0);
                            let y = track.center().y;
                            let x0 = track.left() + 8.0;
                            let x1 = track.right() - 8.0;
                            let knob_x = x0 + t * (x1 - x0);
                            // Slider track/fill are filled bars.
                            crate::components::paint_bar(
                                ui.painter(),
                                egui::Rect::from_min_size(
                                    egui::pos2(x0, y - 1.5),
                                    egui::vec2(x1 - x0, 3.0),
                                ),
                                pal.accent_bg,
                            );
                            crate::components::paint_bar(
                                ui.painter(),
                                egui::Rect::from_min_size(
                                    egui::pos2(x0, y - 1.5),
                                    egui::vec2(knob_x - x0, 3.0),
                                ),
                                pal.accent,
                            );
                            ui.painter().circle_filled(
                                egui::pos2(knob_x, y),
                                7.0,
                                if resp.hovered() || resp.dragged() {
                                    pal.accent
                                } else {
                                    pal.text
                                },
                            );
                            if resp.dragged() || resp.clicked() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let nt = ((pos.x - x0) / (x1 - x0))
                                        .clamp(0.0, 1.0);
                                    *value = *range.start()
                                        + nt * (*range.end() - *range.start());
                                    changed = true;
                                }
                            }
                            ui.add_space(tokens::S1);
                        }
                        ui.add_space(tokens::S2);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S2;
                            if crate::components::secondary_button(
                                ui,
                                pal,
                                "Reset layout",
                            )
                            .clicked()
                            {
                                reset_layout = true;
                            }
                            if crate::components::ghost_button(ui, pal, "Refresh")
                                .clicked()
                            {
                                refresh = true;
                            }
                        });
                        ui.add_space(tokens::S2);
                        ui.label(
                            egui::RichText::new(
                                "Drag dots · drag background to pan · scroll to zoom · arrows/+/- /0",
                            )
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                        );
                    });
            });
        if reset_layout {
            let total = self.graph.nodes.len().max(1) as f32;
            for (i, node) in self.graph.nodes.iter_mut().enumerate() {
                let angle = i as f32 / total * std::f32::consts::TAU;
                let radius =
                    60.0 + (total.sqrt() * 42.0) * (0.35 + 0.65 * hash01(&node.key));
                node.pos = [angle.cos() * radius, angle.sin() * radius];
                node.vel = [0.0, 0.0];
            }
            self.graph.zoom = 1.0;
            self.graph.pan = [0.0, 0.0];
            self.graph_reheat(&ctx, 0.9);
            changed = true;
        }
        if refresh {
            self.graph_start_scan();
        }
        if changed {
            // Sliders reheat gently; filters just persist.
            if crate::motion::movement(&ctx) {
                self.graph.alpha = self.graph.alpha.max(0.35);
                self.graph.settled = false;
                ctx.request_repaint();
            } else {
                self.graph_settle_sync();
            }
            self.graph.save_due = Some(Instant::now() + Duration::from_millis(500));
        }
    }
}

fn node_radius(g: &GraphState, node: &GraphNode) -> f32 {
    (3.0 + (node.degree as f32).sqrt() * 1.7) * g.dot_size * g.zoom.sqrt().clamp(0.6, 1.8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_wiki_and_md_links() {
        let text = "See [[Alpha]] and [[Folder/Beta|the beta]] and [[Gamma#Part]]\n\
                    [label](sub/Delta.md) [web](https://x.example/a.md) ![img](pic.md)\n\
                    `[[In Code]]` and ![[embed.png]]\n\
                    ```\n[[Fenced]]\n```\n\
                    [spaced](My%20Note.md) [anchored](Epsilon.md#top)";
        let (wiki, md) = parse_link_targets(text);
        assert_eq!(wiki, ["Alpha", "Folder/Beta", "Gamma"]);
        assert_eq!(md, ["sub/Delta.md", "My Note.md", "Epsilon.md"]);
    }

    #[test]
    fn resolve_targets() {
        let notes = vec![
            "Alpha.md".to_string(),
            "Folder/Beta.md".to_string(),
            "Other/Beta.md".to_string(),
        ];
        assert_eq!(
            resolve_wiki_target("beta", &notes, "Other/X.md").unwrap(),
            "Other/Beta.md"
        );
        assert_eq!(
            resolve_wiki_target("Folder/Beta", &notes, "Alpha.md").unwrap(),
            "Folder/Beta.md"
        );
        assert!(resolve_wiki_target("Missing", &notes, "Alpha.md").is_none());
        let set: HashSet<String> = notes.iter().cloned().collect();
        assert_eq!(
            resolve_md_dest("../Alpha.md", "Folder/Beta.md", &set).unwrap(),
            "Alpha.md"
        );
        assert_eq!(
            resolve_md_dest("beta.md", "Folder/X.md", &set).unwrap(),
            "Folder/Beta.md"
        );
    }

    #[test]
    fn sim_settles_and_stays_finite() {
        let mut nodes: Vec<GraphNode> = (0..50)
            .map(|i| GraphNode {
                key: format!("n{i}"),
                rel: Some(format!("n{i}.md")),
                title: format!("n{i}"),
                folder: String::new(),
                degree: 0,
                pos: [(i as f32 * 37.0) % 300.0 - 150.0, (i as f32 * 53.0) % 300.0 - 150.0],
                vel: [0.0, 0.0],
            })
            .collect();
        let edges: Vec<(usize, usize)> =
            (0..49).map(|i| (i, i + 1)).collect();
        let mut alpha = 0.9;
        let mut speed = f32::MAX;
        for _ in 0..400 {
            speed = sim_step(&mut nodes, &edges, 1.0, 1.0, alpha, None);
            alpha *= 0.985;
            if speed < 0.02 && alpha < 0.05 {
                break;
            }
        }
        assert!(speed < 0.5, "speed {speed}");
        assert!(nodes.iter().all(|n| n.pos[0].is_finite() && n.pos[1].is_finite()));
    }

    #[test]
    fn sim_2000_nodes_bounded() {
        let mut nodes: Vec<GraphNode> = (0..2000)
            .map(|i| GraphNode {
                key: format!("n{i}"),
                rel: Some(format!("n{i}.md")),
                title: format!("n{i}"),
                folder: String::new(),
                degree: 0,
                pos: [(i as f32 * 37.0) % 1600.0 - 800.0, (i as f32 * 91.0) % 1600.0 - 800.0],
                vel: [0.0, 0.0],
            })
            .collect();
        let edges: Vec<(usize, usize)> =
            (0..1999).map(|i| (i, i + 1)).collect();
        let t0 = Instant::now();
        for _ in 0..10 {
            sim_step(&mut nodes, &edges, 1.0, 1.0, 0.8, None);
        }
        assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    }
}
