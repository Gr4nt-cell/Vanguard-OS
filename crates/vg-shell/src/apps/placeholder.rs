//! Stand-in for an app that is its own program (Phone, Aura) until step 4
//! gives such programs windows on screen.

use super::common;
use super::{AppCtx, AppEntry, AppView};
use crate::platform::Launch;
use crate::theme::*;
use crate::ui::{Fill, Painter};
use vg_gfx::{Face, Rect};

pub struct Placeholder {
    app: AppEntry,
    launch: Option<Launch>,
}

impl Placeholder {
    pub fn new(app: AppEntry, launch: Option<Launch>) -> Self {
        Placeholder { app, launch }
    }
}

impl AppView for Placeholder {
    fn draw(&mut self, p: &mut Painter, cx: &AppCtx) {
        let (w, h) = (cx.w, cx.h);
        let (a, b) = self.app.tints();
        p.rrect(Rect::new(0.0, 0.0, w, h), 0.0, Fill::Vertical(a.lerp(INK, 0.72), INK), 1.0);
        let _ = common::background;
        let icon = Rect::centered(w / 2.0, h * 0.34, 112.0, 112.0);
        crate::icons::draw(p, &self.app.icon, (a, b), icon, 1.0);
        p.text_centered(Face::Semibold, 30.0, w / 2.0, icon.bottom() + 56.0, &self.app.name, WHITE, 1.0);
        let msg = match &self.launch {
            Some(Launch::Started(d)) => format!("Running ({d}). Its window appears here once Vanguard's window system arrives in step 4."),
            Some(Launch::Missing(_)) | None => format!(
                "{} arrives in step 4, when it is ported to Vanguard. It will open right here.",
                self.app.name
            ),
            Some(Launch::Failed(e)) => format!("Could not start: {e}"),
        };
        let lines = p.wrap(Face::Regular, 16.0, &msg, w - 80.0);
        for (i, l) in lines.iter().enumerate() {
            p.text_centered(
                Face::Regular,
                16.0,
                w / 2.0,
                icon.bottom() + 92.0 + i as f32 * 23.0,
                l,
                TEXT_DIM,
                1.0,
            );
        }
        if let Some(cmd) = self.app.exec.first() {
            let y = icon.bottom() + 110.0 + lines.len() as f32 * 23.0;
            let tw = p.measure(Face::Medium, 13.0, cmd) + 28.0;
            let pill = Rect::centered(w / 2.0, y, tw, 30.0);
            p.rrect(pill, 15.0, Fill::Solid(CARD), 1.0);
            p.text_centered(Face::Medium, 13.0, w / 2.0, y + 4.5, cmd, TEXT_DIM, 1.0);
        }
    }
}
