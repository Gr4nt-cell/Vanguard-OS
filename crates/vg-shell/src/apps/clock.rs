//! Clock: an analogue face with a sweeping amber seconds hand, and the
//! digital time and date below it.

use super::common;
use super::{AppCtx, AppView};
use crate::theme::*;
use crate::ui::{Fill, Painter};
use chrono::Timelike;
use std::f32::consts::{FRAC_PI_2, TAU};
use vg_gfx::Face;

pub struct Clock;

impl AppView for Clock {
    fn draw(&mut self, p: &mut Painter, cx: &AppCtx) {
        let (w, h) = (cx.w, cx.h);
        common::background(p, w, h);
        common::title(p, "Clock", 104.0);
        let (ccx, ccy, r) = (w / 2.0, 150.0 + 150.0, 140.0);
        p.circle(ccx, ccy, r, Fill::Solid(CARD), 1.0);
        p.ring(ccx, ccy, r - 1.0, 1.5, SEPARATOR, 1.0);
        for i in 0..60 {
            let a = i as f32 / 60.0 * TAU - FRAC_PI_2;
            let (r0, width, alpha) = if i % 5 == 0 { (r - 22.0, 3.0, 1.0) } else { (r - 14.0, 1.2, 0.5) };
            p.line(
                (ccx + a.cos() * r0, ccy + a.sin() * r0),
                (ccx + a.cos() * (r - 8.0), ccy + a.sin() * (r - 8.0)),
                width,
                WHITE,
                alpha,
            );
        }
        for n in 1..=12 {
            let a = n as f32 / 12.0 * TAU - FRAC_PI_2;
            let rr = r - 42.0;
            p.text_centered(
                Face::Medium,
                17.0,
                ccx + a.cos() * rr,
                ccy + a.sin() * rr + 6.0,
                &n.to_string(),
                WHITE,
                0.9,
            );
        }
        let t = cx.now;
        let sec = t.second() as f32;
        let min = t.minute() as f32 + sec / 60.0;
        let hour = (t.hour() % 12) as f32 + min / 60.0;
        let hand = |p: &mut Painter, frac: f32, len: f32, width: f32, c, back: f32| {
            let a = frac * TAU - FRAC_PI_2;
            p.line(
                (ccx - a.cos() * back, ccy - a.sin() * back),
                (ccx + a.cos() * len, ccy + a.sin() * len),
                width,
                c,
                1.0,
            );
        };
        hand(p, hour / 12.0, r * 0.5, 7.0, WHITE, 0.0);
        hand(p, min / 60.0, r * 0.78, 5.0, WHITE, 0.0);
        hand(p, sec / 60.0, r * 0.88, 2.0, AMBER, 22.0);
        p.circle(ccx, ccy, 7.0, Fill::Solid(AMBER), 1.0);
        p.circle(ccx, ccy, 2.5, Fill::Solid(CARD), 1.0);

        let digital = t.format("%H:%M:%S").to_string();
        p.text_centered(Face::DisplayLight, 60.0, w / 2.0, ccy + r + 92.0, &digital, WHITE, 1.0);
        p.text_centered(
            Face::Medium,
            17.0,
            w / 2.0,
            ccy + r + 124.0,
            &crate::lock::date_line(&t),
            TEXT_DIM,
            1.0,
        );
        p.text_centered(
            Face::Regular,
            14.0,
            w / 2.0,
            ccy + r + 148.0,
            &t.format("UTC%:z").to_string(),
            TEXT_DIM,
            0.7,
        );
        let _ = h;
    }

    fn ticks(&self) -> bool {
        true
    }
}
