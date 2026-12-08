//! Settings: a read-only overview for now (connections and phone details).

use super::common::{self, Scroller};
use super::{AppCtx, AppView};
use crate::gesture::Pointer;
use crate::platform::Link;
use crate::theme::*;
use crate::ui::{Fill, Painter};
use vg_gfx::{Face, Rect};

#[derive(Default)]
pub struct Settings {
    scroll: Scroller,
}

fn link(l: Link, detail: &str) -> (String, Option<vg_gfx::Rgb>) {
    match l {
        Link::Connected => (detail.to_string(), Some(GOOD)),
        Link::Searching => (
            if detail.is_empty() {
                "Searching".into()
            } else {
                detail.to_string()
            },
            Some(WARN),
        ),
        Link::Off => ("Off".into(), Some(IDLE)),
    }
}

impl AppView for Settings {
    fn draw(&mut self, p: &mut Painter, cx: &AppCtx) {
        let (w, h) = (cx.w, cx.h);
        common::background(p, w, h);
        let mut q = p.shifted(0.0, -self.scroll.offset, 1.0);
        common::title(&mut q, "Settings", 104.0);

        // Header: the system itself.
        let card = Rect::new(16.0, 126.0, w - 32.0, 84.0);
        q.rrect(card, 20.0, Fill::Solid(CARD), 1.0);
        let icon = Rect::new(card.x + 16.0, card.y + 16.0, 52.0, 52.0);
        crate::icons::draw(&mut q, "vanguard", (ACCENT, vg_gfx::Rgb::hex(0x167f93)), icon, 1.0);
        q.text(Face::Semibold, 19.0, icon.right() + 14.0, card.y + 38.0, "Vanguard OS", WHITE, 1.0);
        q.text(
            Face::Regular,
            14.0,
            icon.right() + 14.0,
            card.y + 59.0,
            &format!("Version {} · shell preview", env!("CARGO_PKG_VERSION")),
            TEXT_DIM,
            1.0,
        );

        let (wifi, wdot) = link(cx.status.wifi, &cx.status.wifi_detail);
        let (cell, cdot) = link(cx.status.cell, &cx.status.cell_detail);
        let battery = match cx.status.battery {
            Some(b) if cx.status.charging => format!("{b}%, charging"),
            Some(b) => format!("{b}%"),
            None => "Unknown".into(),
        };
        let mut y = common::group(
            &mut q,
            w,
            card.bottom() + 22.0,
            "Connections",
            &[("Wi-Fi".into(), wifi, wdot), ("Mobile network".into(), cell, cdot)],
        );
        y = common::group(&mut q, w, y, "Power", &[("Battery".into(), battery, None)]);
        let about: Vec<_> = cx.info.iter().map(|(k, v)| (k.clone(), v.clone(), None)).collect();
        y = common::group(&mut q, w, y, "About this phone", &about);
        self.scroll.content_h = y + self.scroll.offset + 40.0 - 0.0;
        let _ = h;
    }

    fn pointer(&mut self, e: &Pointer, cx: &AppCtx) -> bool {
        self.scroll.pointer(e, cx.h)
    }
}
