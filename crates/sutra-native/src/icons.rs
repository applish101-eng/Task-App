//! Cohesive line icons, painted with egui's Painter — no emoji, no icon font,
//! no extra dependencies. One stroke weight, one visual size (16 px box).

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq)]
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
    ChevronLeft,
    ChevronRight,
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
    Detach,
    Dock,
}

fn stroke(color: Color32) -> Stroke {
    Stroke::new(1.4, color)
}

fn line(p: &Painter, a: Pos2, b: Pos2, color: Color32) {
    p.line_segment([a, b], stroke(color));
}

/// Paint `icon` centered in `rect` (drawn in a 16×16 design box).
pub fn paint(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 16.0;
    let pt = |dx: f32, dy: f32| Pos2::new(c.x + dx * s, c.y + dy * s);
    match icon {
        Icon::Home => {
            line(p, pt(-6.0, 1.0), pt(0.0, -6.0), color);
            line(p, pt(0.0, -6.0), pt(6.0, 1.0), color);
            line(p, pt(-4.5, -0.5), pt(-4.5, 6.0), color);
            line(p, pt(4.5, -0.5), pt(4.5, 6.0), color);
            line(p, pt(-4.5, 6.0), pt(4.5, 6.0), color);
            line(p, pt(-1.5, 6.0), pt(-1.5, 2.0), color);
            line(p, pt(1.5, 6.0), pt(1.5, 2.0), color);
            line(p, pt(-1.5, 2.0), pt(1.5, 2.0), color);
        }
        Icon::Search => {
            p.circle_stroke(pt(-1.0, -1.0), 4.6 * s, stroke(color));
            line(p, pt(2.4, 2.4), pt(6.0, 6.0), color);
        }
        Icon::Calendar => {
            let r = Rect::from_center_size(c, egui::vec2(13.0 * s, 12.0 * s));
            p.rect_stroke(r, 2.0, stroke(color));
            line(p, Pos2::new(r.left(), r.top() + 3.6 * s), Pos2::new(r.right(), r.top() + 3.6 * s), color);
            line(p, pt(-3.5, -7.0), pt(-3.5, -4.0), color);
            line(p, pt(3.5, -7.0), pt(3.5, -4.0), color);
        }
        Icon::Tasks => {
            let r = Rect::from_center_size(c, egui::vec2(12.5 * s, 12.5 * s));
            p.rect_stroke(r, 2.5, stroke(color));
            line(p, pt(-3.4, 0.0), pt(-0.8, 2.8), color);
            line(p, pt(-0.8, 2.8), pt(3.8, -3.0), color);
        }
        Icon::Sync => {
            // Two circular arrows chasing each other.
            let arc = |p: &Painter, from: f32, to: f32| {
                let mut pts = Vec::new();
                let steps = 14;
                for i in 0..=steps {
                    let a = from + (to - from) * (i as f32 / steps as f32);
                    pts.push(pt(5.4 * a.cos(), 5.4 * a.sin()));
                }
                p.add(egui::Shape::line(pts, stroke(color)));
            };
            use std::f32::consts::PI;
            // Top arc: from left, over the top, to the right; arrowhead at end.
            arc(p, PI * 0.95, PI * 0.08);
            let tip = pt(5.4, 0.0);
            line(p, tip, pt(2.6, -0.6), color);
            line(p, tip, pt(5.0, -3.0), color);
            // Bottom arc mirrored.
            arc(p, PI * 1.95, PI * 1.08);
            let tip2 = pt(-5.4, 0.0);
            line(p, tip2, pt(-2.6, 0.6), color);
            line(p, tip2, pt(-5.0, 3.0), color);
        }
        Icon::Board => {
            // Three columns of different heights — a Kanban board.
            let cols = [(-6.2, -6.0, 5.5), (-2.1, -6.0, 8.5), (2.0, -6.0, 3.8)];
            for (dx, top, h) in cols {
                let r = Rect::from_min_size(pt(dx, top), egui::vec2(3.4 * s, h * s));
                p.rect_stroke(r, 1.0, stroke(color));
            }
            let r = Rect::from_min_size(pt(2.0, 3.2), egui::vec2(3.4 * s, 2.8 * s));
            p.rect_stroke(r, 1.0, stroke(color));
        }
        Icon::Page => {
            let r = Rect::from_center_size(c, egui::vec2(10.5 * s, 13.0 * s));
            p.rect_stroke(r, 1.5, stroke(color));
            line(p, pt(-2.8, -2.2), pt(2.8, -2.2), color);
            line(p, pt(-2.8, 0.6), pt(2.8, 0.6), color);
            line(p, pt(-2.8, 3.4), pt(1.2, 3.4), color);
        }
        Icon::Plus => {
            line(p, pt(-5.0, 0.0), pt(5.0, 0.0), color);
            line(p, pt(0.0, -5.0), pt(0.0, 5.0), color);
        }
        Icon::Clock => {
            p.circle_stroke(c, 6.4 * s, stroke(color));
            line(p, c, pt(0.0, -4.0), color);
            line(p, c, pt(3.0, 1.2), color);
        }
        Icon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let rad = if i % 2 == 0 { 6.4 } else { 2.6 };
                pts.push(pt(rad * ang.cos(), rad * ang.sin()));
            }
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Sun => {
            p.circle_stroke(c, 3.2 * s, stroke(color));
            for i in 0..8 {
                let ang = i as f32 * std::f32::consts::PI / 4.0;
                line(
                    p,
                    pt(4.8 * ang.cos(), 4.8 * ang.sin()),
                    pt(6.4 * ang.cos(), 6.4 * ang.sin()),
                    color,
                );
            }
        }
        Icon::Glass => {
            // A rounded glass tile with a diagonal shine.
            let r = Rect::from_center_size(c, egui::vec2(12.5 * s, 12.5 * s));
            p.rect_stroke(r, 2.5, stroke(color));
            line(p, pt(-3.4, 3.8), pt(2.2, -3.8), color);
            line(p, pt(0.6, 3.8), pt(4.4, -1.2), color);
        }
        Icon::Moon => {
            // Filled crescent: outer arc + inner arc as one closed path.
            let mut pts: Vec<Pos2> = Vec::new();
            let n = 16;
            for i in 0..=n {
                let a = 1.85 + (i as f32 / n as f32) * 4.35; // outer bulge (left side)
                pts.push(pt(6.2 * a.cos(), 6.2 * a.sin()));
            }
            for i in (0..=n).rev() {
                let a = 1.85 + (i as f32 / n as f32) * 4.35;
                pts.push(Pos2::new(
                    c.x + (2.9 + 4.7 * a.cos()) * s,
                    c.y + (4.7 * a.sin()) * s,
                ));
            }
            p.add(Shape::closed_line(pts, Stroke::new(1.3, color)));
        }
        Icon::ChevronLeft => {
            line(p, pt(2.5, -5.0), pt(-2.5, 0.0), color);
            line(p, pt(-2.5, 0.0), pt(2.5, 5.0), color);
        }
        Icon::ChevronRight => {
            line(p, pt(-2.5, -5.0), pt(2.5, 0.0), color);
            line(p, pt(2.5, 0.0), pt(-2.5, 5.0), color);
        }
        Icon::PanelLeft => {
            let r = Rect::from_center_size(c, egui::vec2(13.0 * s, 12.0 * s));
            p.rect_stroke(r, 2.0, stroke(color));
            line(p, Pos2::new(r.left() + 4.4 * s, r.top()), Pos2::new(r.left() + 4.4 * s, r.bottom()), color);
        }
        Icon::X => {
            line(p, pt(-4.0, -4.0), pt(4.0, 4.0), color);
            line(p, pt(4.0, -4.0), pt(-4.0, 4.0), color);
        }
        Icon::Code => {
            // </> — source view.
            line(p, pt(-2.6, -4.6), pt(-6.2, 0.0), color);
            line(p, pt(-6.2, 0.0), pt(-2.6, 4.6), color);
            line(p, pt(2.6, -4.6), pt(6.2, 0.0), color);
            line(p, pt(6.2, 0.0), pt(2.6, 4.6), color);
            line(p, pt(1.4, -5.6), pt(-1.4, 5.6), color);
        }
        Icon::Split => {
            // Two panes side by side — split view.
            let r = Rect::from_center_size(c, egui::vec2(13.0 * s, 12.0 * s));
            p.rect_stroke(r, 2.0, stroke(color));
            line(p, Pos2::new(c.x, r.top()), Pos2::new(c.x, r.bottom()), color);
            line(p, pt(-4.6, -2.6), pt(-1.8, -2.6), color);
            line(p, pt(-4.6, 0.4), pt(-1.8, 0.4), color);
            line(p, pt(1.8, -2.6), pt(4.6, -2.6), color);
            line(p, pt(1.8, 0.4), pt(4.6, 0.4), color);
        }
        Icon::Eye => {
            // Rendered / reading view.
            let mut pts = Vec::new();
            let n = 18;
            for i in 0..=n {
                let t = i as f32 / n as f32;
                let x = -6.6 + 13.2 * t;
                let y = -4.4 * (std::f32::consts::PI * t).sin();
                pts.push(pt(x, y));
            }
            for i in (0..=n).rev() {
                let t = i as f32 / n as f32;
                let x = -6.6 + 13.2 * t;
                let y = 4.4 * (std::f32::consts::PI * t).sin();
                pts.push(pt(x, y));
            }
            p.add(Shape::closed_line(pts, stroke(color)));
            p.circle_stroke(c, 2.5 * s, stroke(color));
        }
        Icon::Gear => {
            // Settings cog: ring + eight short teeth.
            p.circle_stroke(c, 2.6 * s, stroke(color));
            for i in 0..8 {
                let ang = i as f32 * std::f32::consts::PI / 4.0;
                line(
                    p,
                    pt(4.2 * ang.cos(), 4.2 * ang.sin()),
                    pt(6.2 * ang.cos(), 6.2 * ang.sin()),
                    color,
                );
            }
            // Ring connecting the teeth bases.
            let mut pts = Vec::new();
            let n = 24;
            for i in 0..=n {
                let ang = i as f32 / n as f32 * std::f32::consts::TAU;
                pts.push(pt(4.2 * ang.cos(), 4.2 * ang.sin()));
            }
            p.add(Shape::line(pts, stroke(color)));
        }
        Icon::FolderPlus => {
            // Folder outline with a small plus inside.
            line(p, pt(-6.4, 5.6), pt(-6.4, -4.4), color);
            line(p, pt(-6.4, -4.4), pt(-2.4, -4.4), color);
            line(p, pt(-2.4, -4.4), pt(-0.8, -2.4), color);
            line(p, pt(-0.8, -2.4), pt(6.4, -2.4), color);
            line(p, pt(6.4, -2.4), pt(6.4, 5.6), color);
            line(p, pt(6.4, 5.6), pt(-6.4, 5.6), color);
            line(p, pt(0.0, 0.2), pt(0.0, 4.2), color);
            line(p, pt(-2.0, 2.2), pt(2.0, 2.2), color);
        }
        Icon::Import => {
            // Arrow down into a tray.
            line(p, pt(0.0, -6.4), pt(0.0, 2.4), color);
            line(p, pt(-3.2, -0.8), pt(0.0, 2.4), color);
            line(p, pt(3.2, -0.8), pt(0.0, 2.4), color);
            line(p, pt(-6.0, 2.8), pt(-6.0, 6.2), color);
            line(p, pt(-6.0, 6.2), pt(6.0, 6.2), color);
            line(p, pt(6.0, 6.2), pt(6.0, 2.8), color);
        }
        Icon::Help => {
            // Question mark in a circle.
            p.circle_stroke(c, 6.2 * s, stroke(color));
            let mut pts = Vec::new();
            let n = 10;
            for i in 0..=n {
                let a = std::f32::consts::PI * (0.95 - 1.15 * (i as f32 / n as f32));
                pts.push(pt(2.3 * a.cos(), -2.2 + 2.3 * a.sin() * -1.0));
            }
            p.add(Shape::line(pts, stroke(color)));
            line(p, pt(0.0, -0.2), pt(0.0, 1.6), color);
            p.circle_filled(pt(0.0, 3.8), 0.9 * s, color);
        }
        Icon::Switch => {
            // <> vault switcher chevrons.
            line(p, pt(-1.6, -4.6), pt(-6.2, 0.0), color);
            line(p, pt(-6.2, 0.0), pt(-1.6, 4.6), color);
            line(p, pt(1.6, -4.6), pt(6.2, 0.0), color);
            line(p, pt(6.2, 0.0), pt(1.6, 4.6), color);
        }
        Icon::Timer => {
            // Stopwatch: ring, crown button, single hand.
            p.circle_stroke(pt(0.0, 1.2), 5.4 * s, stroke(color));
            line(p, pt(-2.2, -6.4), pt(2.2, -6.4), color);
            line(p, pt(0.0, -6.4), pt(0.0, -4.2), color);
            line(p, pt(0.0, 1.2), pt(0.0, -2.4), color);
            line(p, pt(0.0, 1.2), pt(2.6, 2.8), color);
        }
        Icon::Detach => {
            // Pop out: box with an arrow leaving the top-right corner.
            line(p, pt(-6.0, -2.0), pt(-6.0, 6.0), color);
            line(p, pt(-6.0, 6.0), pt(2.0, 6.0), color);
            line(p, pt(2.0, 6.0), pt(2.0, -2.0), color);
            line(p, pt(-6.0, -2.0), pt(-2.0, -2.0), color);
            line(p, pt(-1.0, 3.0), pt(5.4, -3.4), color);
            line(p, pt(1.8, -5.6), pt(6.2, -5.6), color);
            line(p, pt(6.2, -5.6), pt(6.2, -1.2), color);
        }
        Icon::Dock => {
            // Dock back: panel outline with a filled right column.
            let r = Rect::from_center_size(c, egui::vec2(13.0 * s, 12.0 * s));
            p.rect_stroke(r, 2.0, stroke(color));
            let col = Rect::from_min_max(
                egui::pos2(r.right() - 4.4 * s, r.top()),
                r.max,
            );
            p.rect_filled(col, 2.0, color);
        }
    }
}

pub fn chevron(p: &Painter, rect: Rect, color: Color32, down: bool) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 16.0;
    let pt = |dx: f32, dy: f32| Pos2::new(c.x + dx * s, c.y + dy * s);
    if down {
        line(p, pt(-4.0, -2.4), pt(0.0, 2.4), color);
        line(p, pt(0.0, 2.4), pt(4.0, -2.4), color);
    } else {
        line(p, pt(-2.4, -4.0), pt(2.4, 0.0), color);
        line(p, pt(2.4, 0.0), pt(-2.4, 4.0), color);
    }
}

pub fn chevron_left(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 16.0;
    let pt = |dx: f32, dy: f32| Pos2::new(c.x + dx * s, c.y + dy * s);
    line(p, pt(2.4, -4.0), pt(-2.4, 0.0), color);
    line(p, pt(-2.4, 0.0), pt(2.4, 4.0), color);
}
