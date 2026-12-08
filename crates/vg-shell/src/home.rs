//! The home screen: pages of app icons in a 4-column grid, page dots, and
//! the glass dock.

use crate::apps::AppEntry;
use crate::theme::*;
use crate::ui::{Fill, Painter};
use vg_gfx::{Face, Rect, Rgb};

/// Which app goes where. Indices point into the shell's app list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub pages: Vec<Vec<usize>>,
    pub dock: Vec<usize>,
}

pub const DOCK_MAX: usize = 4;

pub fn layout(apps: &[AppEntry]) -> Layout {
    let mut dock = Vec::new();
    let mut rest = Vec::new();
    for (i, a) in apps.iter().enumerate() {
        if a.dock && dock.len() < DOCK_MAX {
            dock.push(i);
        } else {
            rest.push(i);
        }
    }
    let per_page = GRID_COLS * GRID_ROWS;
    let mut pages: Vec<Vec<usize>> = rest.chunks(per_page).map(|c| c.to_vec()).collect();
    if pages.is_empty() {
        pages.push(Vec::new());
    }
    Layout { pages, dock }
}

fn col_pitch(w: f32) -> f32 {
    (w - 2.0 * GRID_SIDE - ICON) / (GRID_COLS - 1) as f32
}

/// Icon square for grid slot `slot` on page `page`, with the pager at `pos`
/// (a fractional page number).
pub fn grid_rect(slot: usize, page: usize, pos: f32, w: f32) -> Rect {
    let (col, row) = (slot % GRID_COLS, slot / GRID_COLS);
    let x = GRID_SIDE + col as f32 * col_pitch(w) + (page as f32 - pos) * w;
    Rect::new(x, GRID_TOP + row as f32 * GRID_ROW_PITCH, ICON, ICON)
}

pub fn dock_rect(w: f32, h: f32) -> Rect {
    Rect::new(DOCK_SIDE, h - DOCK_BOTTOM - DOCK_H, w - 2.0 * DOCK_SIDE, DOCK_H)
}

pub fn dock_icon_rect(i: usize, n: usize, w: f32, h: f32) -> Rect {
    let d = dock_rect(w, h);
    let cx = w / 2.0 + (i as f32 - (n as f32 - 1.0) / 2.0) * col_pitch(w);
    Rect::centered(cx, d.cy(), ICON, ICON)
}

/// Where an app's icon is on screen right now, if it is showing.
pub fn icon_rect(l: &Layout, app: usize, pos: f32, w: f32, h: f32) -> Option<Rect> {
    if let Some(i) = l.dock.iter().position(|a| *a == app) {
        return Some(dock_icon_rect(i, l.dock.len(), w, h));
    }
    for (pi, page) in l.pages.iter().enumerate() {
        if let Some(slot) = page.iter().position(|a| *a == app) {
            let r = grid_rect(slot, pi, pos, w);
            return (r.right() > 0.0 && r.x < w).then_some(r);
        }
    }
    None
}

/// The app under (x, y), if any.
pub fn hit(l: &Layout, pos: f32, x: f32, y: f32, w: f32, h: f32) -> Option<usize> {
    let grow = |r: Rect| Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 28.0);
    for (i, a) in l.dock.iter().enumerate() {
        if grow(dock_icon_rect(i, l.dock.len(), w, h)).contains(x, y) {
            return Some(*a);
        }
    }
    let page = pos.round().max(0.0) as usize;
    let apps = l.pages.get(page)?;
    apps.iter()
        .enumerate()
        .find(|(slot, _)| grow(grid_rect(*slot, page, pos, w)).contains(x, y))
        .map(|(_, a)| *a)
}

fn icon(p: &mut Painter, app: &AppEntry, r: Rect, pressed: bool, label: bool, alpha: f32) {
    let r = if pressed { r.scale_about(0.92, r.cx(), r.cy()) } else { r };
    crate::icons::draw(p, &app.icon, app.tints(), r, alpha);
    if pressed {
        p.rrect(r, r.w * ICON_ROUND, Fill::Solid(Rgb(0, 0, 0)), alpha * 0.28);
    }
    if label {
        let name = p.fit(Face::Medium, 12.5, &app.name, ICON + 22.0);
        p.text_centered(Face::Medium, 12.5, r.cx(), r.bottom() + 19.0, &name, WHITE, alpha * 0.95);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, apps: &[AppEntry], l: &Layout, pos: f32, w: f32, h: f32, pressed: Option<usize>, hidden: Option<usize>) {
    for (pi, page) in l.pages.iter().enumerate() {
        if (pi as f32 - pos).abs() >= 1.0 {
            continue;
        }
        for (slot, &a) in page.iter().enumerate() {
            if Some(a) == hidden {
                continue;
            }
            icon(p, &apps[a], grid_rect(slot, pi, pos, w), pressed == Some(a), true, 1.0);
        }
    }
    let dock = dock_rect(w, h);
    if l.pages.len() > 1 {
        let n = l.pages.len();
        let y = dock.y - 18.0;
        for i in 0..n {
            let active = (1.0 - (i as f32 - pos).abs()).clamp(0.0, 1.0);
            let dw = 7.0 + 11.0 * active;
            let x = w / 2.0 + (i as f32 - (n as f32 - 1.0) / 2.0) * 22.0;
            p.rrect(Rect::centered(x, y, dw, 7.0), 3.5, Fill::Solid(WHITE), 0.35 + 0.6 * active);
        }
    }
    p.rrect(dock, DOCK_ROUND, Fill::Glass(WHITE, 0.14), 1.0);
    p.clip(Rect::new(dock.x - 1.0, dock.y - 1.0, dock.w + 2.0, dock.h * 0.5));
    p.rrect_stroke(dock, DOCK_ROUND, 0.8, Fill::Solid(WHITE), 0.28);
    p.unclip();
    for (i, &a) in l.dock.iter().enumerate() {
        if Some(a) == hidden {
            continue;
        }
        icon(p, &apps[a], dock_icon_rect(i, l.dock.len(), w, h), pressed == Some(a), false, 1.0);
    }
}
