//! The shell's state machine: what is on screen, how gestures move it, and
//! how each frame is put together.

use crate::anim::Spring;
use crate::apps::{self, AppCtx, AppEntry, AppView};
use crate::gesture::{Phase, Pointer, Tracker};
use crate::home::{self, Layout};
use crate::platform::{Launch, Platform, SystemStatus};
use crate::switcher;
use crate::theme::*;
use crate::ui::{Fill, Painter};
use crate::{lock, statusbar, wallpaper};
use chrono::{DateTime, FixedOffset, Timelike};
use vg_gfx::{Canvas, Face, Filter, Fonts, Rect, Rgb};

/// What the user sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Screen off.
    Off,
    Locked,
    Home,
    /// An app fills the screen.
    App,
    /// The app switcher.
    Recents,
}

/// Buttons. The phone has Power; the desktop runner maps keys to all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Power,
    Home,
    Recents,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Card {
    r: Rect,
    radius: f32,
    alpha: f32,
}

/// A card moving from one place to another on a spring.
struct CardAnim {
    from: Card,
    to: Card,
    p: Spring,
}

impl CardAnim {
    fn new(c: Card) -> Self {
        CardAnim {
            from: c,
            to: c,
            p: Spring::new(1.0, 0.42, 0.08),
        }
    }

    fn current(&self) -> Card {
        let t = self.p.value;
        let a = if self.to.alpha >= self.from.alpha {
            // Appearing: become solid early.
            (t.clamp(0.0, 1.0) * 3.0).min(1.0)
        } else {
            // Disappearing into an icon: stay solid until nearly there.
            t.clamp(0.0, 1.0).powi(4)
        };
        Card {
            r: self.from.r.lerp(&self.to.r, t),
            radius: self.from.radius + (self.to.radius - self.from.radius) * t.clamp(0.0, 1.0),
            alpha: self.from.alpha + (self.to.alpha - self.from.alpha) * a,
        }
    }

    fn retarget(&mut self, to: Card) {
        self.from = self.current();
        self.to = to;
        self.p.set(0.0);
        self.p.to(1.0);
    }

    fn jump(&mut self, c: Card) {
        self.from = c;
        self.to = c;
        self.p.set(1.0);
    }

    fn moving(&self) -> bool {
        !self.p.settled()
    }
}

struct OpenApp {
    app: usize,
    view: Box<dyn AppView>,
    /// The app's last frame, full size, and a half-size copy for cards.
    surface: Canvas,
    half: Canvas,
    valid: bool,
    drawn_second: i64,
    card: CardAnim,
    /// Upward offset while being flicked away in Recents.
    swipe: Spring,
    closing: bool,
    /// Its slot in the Recents row (fractional while cards close up a gap).
    slot: Spring,
    /// When it was last in front (shell time), for "4 min ago".
    used_at: f64,
    /// Drawn above the other cards and at full opacity while it animates
    /// between full screen and the home screen or Recents.
    solo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    None,
    Unlock,
    Relock,
    Icon(usize),
    Page {
        start: f32,
    },
    HomeEdge,
    AppEdge,
    InApp,
    /// A touch in Recents, on card `i` or on empty space. `axis` is decided
    /// once the finger has moved: true = along the row, false = up/down.
    Card {
        i: Option<usize>,
        axis: Option<bool>,
        start_pos: f32,
    },
    RecentsEdge,
    Clear,
    Ignore,
}

pub struct Shell {
    w_px: usize,
    h_px: usize,
    scale: f32,
    w: f32,
    h: f32,
    fonts: Fonts,
    wall: Canvas,
    glass: Canvas,
    /// The glass darkened for Recents, made once.
    dim_glass: Canvas,
    apps: Vec<AppEntry>,
    layout: Layout,
    open: Vec<OpenApp>,
    mode: Mode,
    screen_on: bool,
    locked: bool,
    platform: Box<dyn Platform>,
    status: SystemStatus,
    info: Vec<(String, String)>,
    t: f64,
    last_poll: f64,
    lock_since: f64,
    unlock: Spring,
    page: Spring,
    recents: Spring,
    /// Position of the Recents row, in slots (0 = newest app centred).
    row: Spring,
    pressed_card: Option<usize>,
    drag: Drag,
    tracker: Option<Tracker>,
    finger: Option<usize>,
    pressed: Option<usize>,
    needs_frame: bool,
    /// A tap on a dark screen wakes it (the desktop has no power button).
    pub tap_to_wake: bool,
}

fn full_card(w: f32, h: f32) -> Card {
    Card {
        r: Rect::new(0.0, 0.0, w, h),
        radius: SCREEN_ROUND,
        alpha: 1.0,
    }
}

impl Shell {
    /// A shell for a `w_px` x `h_px` screen. The screen is always 400 points
    /// wide, so the scale follows from the width.
    pub fn new(w_px: usize, h_px: usize, apps: Vec<AppEntry>, mut platform: Box<dyn Platform>) -> Self {
        let scale = w_px as f32 / WIDTH_PT;
        let wall = wallpaper::generate(w_px, h_px);
        let glass = wallpaper::glass(&wall);
        let mut dim_glass = Canvas::new(w_px, h_px);
        dim_glass.copy_from(&glass);
        for p in dim_glass.px.iter_mut() {
            *p = Rgb::unpack(*p).lerp(INK, 0.35).pack();
        }
        let layout = home::layout(&apps);
        let status = platform.status();
        let info = platform.device_info();
        Shell {
            w_px,
            h_px,
            scale,
            w: WIDTH_PT,
            h: h_px as f32 / scale,
            fonts: Fonts::new(),
            wall,
            glass,
            dim_glass,
            apps,
            layout,
            open: Vec::new(),
            mode: Mode::Home,
            screen_on: true,
            locked: true,
            platform,
            status,
            info,
            t: 0.0,
            last_poll: 0.0,
            lock_since: 0.0,
            unlock: Spring::new(0.0, 0.45, 0.0),
            page: Spring::new(0.0, 0.4, 0.05),
            recents: Spring::new(0.0, 0.4, 0.0),
            row: Spring::new(0.0, 0.5, 0.0),
            pressed_card: None,
            drag: Drag::None,
            tracker: None,
            finger: None,
            pressed: None,
            needs_frame: true,
            tap_to_wake: false,
        }
    }

    pub fn size_px(&self) -> (usize, usize) {
        (self.w_px, self.h_px)
    }

    /// Screen size in points.
    pub fn size_pt(&self) -> (f32, f32) {
        (self.w, self.h)
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn mode(&self) -> Mode {
        if !self.screen_on {
            Mode::Off
        } else if self.locked {
            Mode::Locked
        } else {
            self.mode
        }
    }

    pub fn apps(&self) -> &[AppEntry] {
        &self.apps
    }

    /// Ids of open apps, most recent first.
    pub fn open_apps(&self) -> Vec<&str> {
        self.open.iter().map(|o| self.apps[o.app].id.as_str()).collect()
    }

    /// Where an app's icon is on the home screen, in points.
    pub fn icon_rect(&self, id: &str) -> Option<Rect> {
        let i = self.apps.iter().position(|a| a.id == id)?;
        home::icon_rect(&self.layout, i, self.page.value, self.w, self.h)
    }

    /// Where card `i` of Recents rests, in points.
    pub fn recents_card(&self, i: usize) -> Rect {
        self.recents_place(i).0
    }

    fn recents_place(&self, i: usize) -> (Rect, f32) {
        let o = &self.open[i];
        let rel = switcher::rel(o.slot.value, self.row.value, self.open.len());
        switcher::place(rel, self.w, self.h)
    }

    /// Indices of Recents cards, front-most (nearest the centre) first.
    fn recents_order(&self) -> Vec<usize> {
        let n = self.open.len();
        let mut v: Vec<usize> = (0..n).collect();
        let d = |i: usize| switcher::rel(self.open[i].slot.value, self.row.value, n).abs();
        v.sort_by(|a, b| d(*a).total_cmp(&d(*b)));
        v
    }

    // ---- input ----------------------------------------------------------

    /// One multi-touch frame: (finger id, x, y) in pixels. The shell follows
    /// the first finger down and ignores the others.
    pub fn touches(&mut self, touches: &[(usize, f32, f32)], t: f64) {
        let to_pt = |x: f32, y: f32, s: f32| (x / s, y / s);
        match self.finger {
            None => {
                if let Some(&(id, x, y)) = touches.first() {
                    self.finger = Some(id);
                    let (x, y) = to_pt(x, y, self.scale);
                    self.pointer(Pointer {
                        phase: Phase::Down,
                        x,
                        y,
                        t,
                    });
                }
            }
            Some(id) => match touches.iter().find(|f| f.0 == id) {
                Some(&(_, x, y)) => {
                    let (x, y) = to_pt(x, y, self.scale);
                    self.pointer(Pointer {
                        phase: Phase::Move,
                        x,
                        y,
                        t,
                    });
                }
                None => {
                    self.finger = None;
                    let (x, y) = self.tracker.as_ref().map(|tr| tr.last).unwrap_or((0.0, 0.0));
                    self.pointer(Pointer { phase: Phase::Up, x, y, t });
                }
            },
        }
    }

    /// One pointer event, in points.
    pub fn pointer(&mut self, e: Pointer) {
        self.needs_frame = true;
        match e.phase {
            Phase::Down => {
                self.tracker = Some(Tracker::new(&e));
                self.drag = self.begin(&e);
            }
            Phase::Move => {
                let Some(tr) = self.tracker.as_mut() else { return };
                tr.add(&e);
                let tr = tr.clone();
                self.moved(&e, &tr);
            }
            Phase::Up => {
                let Some(mut tr) = self.tracker.take() else { return };
                tr.add(&e);
                self.released(&e, &tr);
                self.drag = Drag::None;
                self.pressed = None;
            }
        }
    }

    pub fn key(&mut self, k: Key) {
        self.needs_frame = true;
        match k {
            Key::Power => {
                if self.screen_on {
                    self.screen_on = false;
                    self.locked = true;
                    self.unlock.set(0.0);
                    if self.mode == Mode::Recents {
                        self.settle_home();
                    }
                } else {
                    self.wake();
                }
            }
            Key::Home if !self.locked && self.screen_on => self.go_home(),
            Key::Recents if !self.locked && self.screen_on => self.go_recents(),
            _ => {}
        }
    }

    fn wake(&mut self) {
        self.screen_on = true;
        self.locked = true;
        self.unlock.set(0.0);
        self.lock_since = self.t;
    }

    fn ctx_card_full(&self) -> Card {
        full_card(self.w, self.h)
    }

    fn begin(&mut self, e: &Pointer) -> Drag {
        if !self.screen_on {
            if self.tap_to_wake {
                self.wake();
            }
            return Drag::Ignore;
        }
        if self.locked {
            return Drag::Unlock;
        }
        let bottom = e.y > self.h - EDGE_ZONE;
        match self.mode {
            Mode::Home | Mode::Off | Mode::Locked => {
                if bottom {
                    Drag::HomeEdge
                } else if e.y < STATUS_BAR_H {
                    Drag::Relock
                } else if let Some(a) = home::hit(&self.layout, self.page.value, e.x, e.y, self.w, self.h) {
                    self.pressed = Some(a);
                    Drag::Icon(a)
                } else {
                    Drag::Page { start: self.page.value }
                }
            }
            Mode::App => {
                if bottom {
                    Drag::AppEdge
                } else {
                    self.app_pointer(e);
                    Drag::InApp
                }
            }
            Mode::Recents => {
                if bottom {
                    return Drag::RecentsEdge;
                }
                if !self.open.is_empty() && switcher::clear_button(self.w, self.h).contains(e.x, e.y) {
                    return Drag::Clear;
                }
                let hit = self.recents_order().into_iter().find(|&i| {
                    let (r, a) = self.recents_place(i);
                    !self.open[i].closing && a > 0.05 && r.contains(e.x, e.y)
                });
                self.pressed_card = hit;
                Drag::Card {
                    i: hit,
                    axis: None,
                    start_pos: self.row.value,
                }
            }
        }
    }

    fn moved(&mut self, e: &Pointer, tr: &Tracker) {
        let (w, h) = (self.w, self.h);
        match self.drag {
            Drag::Unlock => {
                self.unlock.set((-tr.dy() / (h * 0.45)).clamp(0.0, 1.0));
            }
            Drag::Relock => {
                self.locked = true;
                self.unlock.set((1.0 - tr.dy() / (h * 0.45)).clamp(0.0, 1.0));
            }
            Drag::Icon(_) if !tr.is_tap() => {
                self.pressed = None;
                self.drag = Drag::Page { start: self.page.value };
                self.moved(e, tr);
            }
            Drag::Page { start } => {
                let max = (self.layout.pages.len() - 1) as f32;
                let mut v = start - tr.dx() / w;
                // Rubber band past the first and last page.
                if v < 0.0 {
                    v *= 0.3;
                } else if v > max {
                    v = max + (v - max) * 0.3;
                }
                self.page.set(v);
            }
            Drag::AppEdge => {
                if self.open.is_empty() {
                    return;
                }
                let q = (-tr.dy() / h).clamp(0.0, 1.0);
                let s = 1.0 - 0.62 * (q * 1.5).min(1.0);
                let mut r = Rect::new(0.0, 0.0, w, h).scale_about(s, w / 2.0, h);
                r.x += tr.dx() * 0.7;
                r.y -= (-tr.dy() - h * (1.0 - s) * 0.0).max(0.0) * 0.55;
                let c = Card {
                    r,
                    radius: CARD_ROUND * (q * 5.0).min(1.0),
                    alpha: 1.0,
                };
                self.open[0].card.jump(c);
                self.open[0].solo = true;
            }
            Drag::InApp => self.app_pointer(e),
            Drag::Card { i, axis, start_pos } => {
                let axis = axis.or_else(|| (tr.travel > 8.0).then(|| tr.dx().abs() > tr.dy().abs()));
                if axis.is_some() {
                    self.pressed_card = None;
                }
                self.drag = Drag::Card { i, axis, start_pos };
                match (axis, i) {
                    (Some(true), _) => {
                        let n = self.open.len();
                        let mut v = start_pos - tr.dx() / switcher::slot_width(w, h);
                        if n < switcher::WRAP_FROM {
                            // Rubber band past the first and last card.
                            let max = n.saturating_sub(1) as f32;
                            if v < 0.0 {
                                v *= 0.3;
                            } else if v > max {
                                v = max + (v - max) * 0.3;
                            }
                        }
                        self.row.set(v);
                    }
                    (Some(false), Some(i)) => self.open[i].swipe.set(tr.dy().min(0.0) + tr.dy().max(0.0) * 0.2),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn released(&mut self, e: &Pointer, tr: &Tracker) {
        let (vx, vy) = tr.velocity();
        match self.drag {
            Drag::Unlock => {
                if vy < -350.0 || self.unlock.value > 0.3 {
                    self.unlock.to(1.0);
                    self.locked = false;
                } else {
                    self.unlock.to(0.0);
                    self.lock_since = self.t;
                }
            }
            Drag::Relock => {
                if vy > 500.0 || self.unlock.value < 0.6 {
                    self.unlock.to(0.0);
                    self.locked = true;
                    self.lock_since = self.t;
                } else {
                    self.unlock.to(1.0);
                    self.locked = false;
                }
            }
            Drag::Icon(a) => {
                if tr.is_tap() {
                    self.launch(a);
                }
            }
            Drag::Page { .. } => {
                let max = (self.layout.pages.len() - 1) as f32;
                let v = self.page.value;
                let target = if vx < -400.0 {
                    v.floor() + 1.0
                } else if vx > 400.0 {
                    v.ceil() - 1.0
                } else {
                    v.round()
                };
                self.page.to(target.clamp(0.0, max));
            }
            Drag::HomeEdge => {
                if tr.dy() < -40.0 {
                    self.go_recents();
                }
            }
            Drag::AppEdge => {
                let dist = -tr.dy();
                if self.open.is_empty() {
                } else if dist < 24.0 {
                    let full = self.ctx_card_full();
                    self.open[0].card.retarget(full);
                } else if vy < -700.0 {
                    self.go_home();
                } else if vy.abs() < 300.0 || dist < self.h * 0.35 {
                    self.go_recents();
                } else {
                    self.go_home();
                }
            }
            Drag::InApp => self.app_pointer(e),
            Drag::Card { i, axis, .. } => match (axis, i) {
                (None, Some(i)) if tr.is_tap() => self.resume(i),
                (None, None) if tr.is_tap() => self.go_home(),
                (Some(true), _) => {
                    let v = -vx / switcher::slot_width(self.w, self.h);
                    self.row.to(switcher::settle(self.row.value, v, self.open.len()));
                }
                (Some(false), Some(i)) => {
                    if tr.dy() < -self.h * 0.18 || vy < -700.0 {
                        self.open[i].swipe.to(-self.h);
                        self.open[i].closing = true;
                    } else {
                        self.open[i].swipe.to(0.0);
                    }
                }
                _ => {}
            },
            Drag::RecentsEdge => {
                if tr.dy() < -40.0 || tr.is_tap() {
                    self.go_home();
                }
            }
            Drag::Clear if tr.is_tap() => {
                self.open.clear();
                self.go_home();
            }
            _ => {}
        }
    }

    fn app_pointer(&mut self, e: &Pointer) {
        let now = self.platform.now();
        let Some(o) = self.open.first_mut() else { return };
        let cx = AppCtx {
            now,
            status: &self.status,
            info: &self.info,
            w: self.w,
            h: self.h,
        };
        if o.view.pointer(e, &cx) {
            o.valid = false;
        }
    }

    // ---- navigation -----------------------------------------------------

    /// Opens an app (or returns to it if already open), zooming from its icon.
    pub fn launch(&mut self, app: usize) {
        let (w, h) = (self.w, self.h);
        let from = match home::icon_rect(&self.layout, app, self.page.value, w, h) {
            Some(r) => Card {
                // Same shape as the screen, centred on the icon.
                r: Rect::centered(r.cx(), r.cy(), r.w, r.w * h / w),
                radius: r.w * ICON_ROUND,
                alpha: 0.0,
            },
            None => Card {
                r: Rect::new(0.0, 0.0, w, h).scale_about(0.5, w / 2.0, h / 2.0),
                radius: CARD_ROUND,
                alpha: 0.0,
            },
        };
        let o = match self.open.iter().position(|o| o.app == app) {
            Some(i) => self.open.remove(i),
            None => {
                let entry = &self.apps[app];
                let launch = (entry.builtin.is_none() && !entry.exec.is_empty()).then(|| self.platform.launch(entry));
                if let Some(l) = &launch {
                    match l {
                        Launch::Started(_) => {}
                        Launch::Missing(m) | Launch::Failed(m) => eprintln!("vanguard-shell: {}: {m}", entry.id),
                    }
                }
                OpenApp {
                    app,
                    view: apps::make_view(entry, launch),
                    surface: Canvas::new(self.w_px, self.h_px),
                    half: Canvas::new((self.w_px / 2).max(1), (self.h_px / 2).max(1)),
                    valid: false,
                    drawn_second: -1,
                    card: CardAnim::new(from),
                    swipe: Spring::new(0.0, 0.35, 0.0),
                    closing: false,
                    slot: Spring::new(0.0, 0.4, 0.0),
                    used_at: self.t,
                    solo: true,
                }
            }
        };
        self.open.insert(0, o);
        self.open[0].card.jump(from);
        self.open[0].card.retarget(full_card(w, h));
        self.open[0].solo = true;
        self.mode = Mode::App;
        self.recents.to(0.0);
    }

    /// Back to the app at Recents card `i`.
    fn resume(&mut self, i: usize) {
        let (r, alpha) = self.recents_place(i);
        let mut o = self.open.remove(i);
        o.solo = true;
        o.swipe.set(0.0);
        o.card.jump(Card {
            r,
            radius: switcher::RADIUS,
            alpha,
        });
        o.card.retarget(full_card(self.w, self.h));
        self.open.insert(0, o);
        self.mode = Mode::App;
        self.recents.to(0.0);
    }

    pub fn go_home(&mut self) {
        match self.mode {
            Mode::App => {
                if let Some(o) = self.open.first_mut() {
                    o.used_at = self.t;
                    let (w, h) = (self.w, self.h);
                    let to = match home::icon_rect(&self.layout, o.app, self.page.value, w, h) {
                        Some(r) => Card {
                            r: Rect::centered(r.cx(), r.cy(), r.w, r.w * h / w),
                            radius: r.w * ICON_ROUND,
                            alpha: 0.0,
                        },
                        None => Card {
                            r: Rect::new(0.0, 0.0, w, h).scale_about(0.3, w / 2.0, h / 2.0),
                            radius: CARD_ROUND,
                            alpha: 0.0,
                        },
                    };
                    o.card.retarget(to);
                    o.solo = true;
                }
            }
            Mode::Recents => {
                for o in &mut self.open {
                    o.solo = false;
                }
            }
            _ => {}
        }
        self.mode = Mode::Home;
        self.recents.to(0.0);
    }

    fn settle_home(&mut self) {
        self.mode = Mode::Home;
        self.recents.set(0.0);
        for o in &mut self.open {
            o.solo = false;
        }
    }

    pub fn go_recents(&mut self) {
        let from_app = self.mode == Mode::App;
        if from_app {
            if let Some(o) = self.open.first_mut() {
                o.used_at = self.t;
            }
        }
        self.mode = Mode::Recents;
        self.recents.to(1.0);
        // The newest app sits in the middle, older ones to its right.
        self.row.set(0.0);
        self.pressed_card = None;
        for (i, o) in self.open.iter_mut().enumerate() {
            o.swipe.set(0.0);
            o.closing = false;
            o.slot.set(i as f32);
            o.solo = from_app && i == 0;
        }
        if from_app && !self.open.is_empty() {
            let (r, alpha) = self.recents_place(0);
            self.open[0].card.retarget(Card {
                r,
                radius: switcher::RADIUS,
                alpha,
            });
        }
    }

    // ---- time -----------------------------------------------------------

    /// Advances animations to time `t` (seconds, any epoch). Returns true if
    /// a new frame should be drawn.
    pub fn update(&mut self, t: f64) -> bool {
        let dt = (t - self.t).clamp(0.0, 0.1) as f32;
        self.t = t;
        if t - self.last_poll >= 1.0 || t < self.last_poll {
            self.last_poll = t;
            let s = self.platform.status();
            if s != self.status {
                self.status = s;
                self.needs_frame = true;
                for o in &mut self.open {
                    o.valid = false;
                }
            }
        }
        let mut moving = false;
        moving |= self.unlock.step(dt);
        moving |= self.page.step(dt);
        moving |= self.recents.step(dt);
        moving |= self.row.step(dt);
        for o in &mut self.open {
            moving |= o.card.p.step(dt);
            moving |= o.swipe.step(dt);
            moving |= o.slot.step(dt);
        }
        // Cards flicked off the top are closed for good; the others slide
        // over to close the gap.
        let before = self.open.len();
        let h = self.h;
        self.open.retain(|o| !(o.closing && o.swipe.value <= -h * 0.9));
        if self.open.len() != before {
            let n = self.open.len();
            for (i, o) in self.open.iter_mut().enumerate() {
                o.slot.to(i as f32);
            }
            if n < switcher::WRAP_FROM {
                let max = n.saturating_sub(1) as f32;
                self.row.to(self.row.target.round().clamp(0.0, max));
            } else {
                self.row.to(self.row.target.round().rem_euclid(n as f32));
                self.row.value = self.row.value.rem_euclid(n as f32);
            }
            if n == 0 && self.mode == Mode::Recents {
                self.go_home();
            }
            moving = true;
        }
        // A card that reached home disappears into its icon.
        if self.mode != Mode::App {
            for o in &mut self.open {
                if o.solo && !o.card.moving() && (self.mode == Mode::Home || o.card.to.radius == switcher::RADIUS) {
                    o.solo = false;
                }
            }
        }
        if self.locked && self.screen_on && t - self.lock_since < 3.2 {
            moving = true;
        }
        // Ticking apps redraw once a second.
        let second = self.platform.now().timestamp();
        for (i, o) in self.open.iter_mut().enumerate() {
            let visible = (self.mode == Mode::App && i == 0) || self.mode == Mode::Recents;
            if visible && o.view.ticks() && o.drawn_second != second {
                o.valid = false;
                self.needs_frame = true;
            }
        }
        self.needs_frame |= moving;
        self.needs_frame
    }

    /// Seconds until the shell next needs `update` without new input.
    pub fn next_wake(&self) -> f64 {
        if self.needs_frame {
            return 1.0 / 60.0;
        }
        let now = self.platform.now();
        let frac = now.timestamp_subsec_millis() as f64 / 1000.0;
        (1.0 - frac).clamp(0.01, 1.0)
    }

    pub fn animating(&self) -> bool {
        self.needs_frame
    }

    // ---- drawing --------------------------------------------------------

    fn render_app(&mut self, i: usize, now: DateTime<FixedOffset>) {
        let o = &mut self.open[i];
        if o.valid {
            return;
        }
        let cx = AppCtx {
            now,
            status: &self.status,
            info: &self.info,
            w: self.w,
            h: self.h,
        };
        {
            let mut p = Painter::new(&mut o.surface, &mut self.fonts, &self.glass, self.scale);
            o.view.draw(&mut p, &cx);
        }
        o.half = o.surface.downsample2();
        o.valid = true;
        o.drawn_second = now.timestamp();
    }

    /// Draws the current frame. `canvas` must be `size_px()`.
    pub fn render(&mut self, canvas: &mut Canvas) {
        self.needs_frame = false;
        if !self.screen_on {
            canvas.fill(Rgb(0, 0, 0));
            return;
        }
        let now = self.platform.now();
        let (w, h) = (self.w, self.h);
        let u = self.unlock.value.clamp(0.0, 1.0);
        let ov = self.recents.value.clamp(0.0, 1.0);

        // Bring app frames up to date before borrowing the canvas.
        for i in 0..self.open.len() {
            let visible = (i == 0 && (self.mode == Mode::App || self.open[0].solo)) || ov > 0.01;
            if visible {
                self.render_app(i, now);
            }
        }

        let still = self.drag == Drag::None && self.recents.settled() && self.recents.value > 0.5;
        let fg_full = self.mode == Mode::App
            && self
                .open
                .first()
                .is_some_and(|o| !o.card.moving() && o.card.current() == full_card(w, h));
        // Recents row, outer cards first so the centred one is drawn on top.
        let row: Vec<(usize, Rect, f32)> = self
            .recents_order()
            .into_iter()
            .rev()
            .map(|i| {
                let (r, a) = self.recents_place(i);
                (i, r, a)
            })
            .collect();
        canvas.copy_from(&self.wall);
        let mut root = Painter::new(canvas, &mut self.fonts, &self.glass, self.scale);

        if u > 0.002 {
            // Everything under the lock screen zooms in as it is revealed.
            let z = 1.0 + 0.08 * (1.0 - u);
            let mut p = root.zoomed(w / 2.0, h / 2.0, z, u);
            // Hidden under the app, or under Recents' opaque backdrop.
            if !fg_full && ov < 0.995 {
                let hidden = self
                    .open
                    .first()
                    .filter(|o| o.solo && self.mode == Mode::Home && o.card.moving())
                    .map(|o| o.app);
                let recede = 1.0 - 0.06 * ov;
                let mut hp = p.zoomed(w / 2.0, h / 2.0, recede, 1.0);
                home::draw(&mut hp, &self.apps, &self.layout, self.page.value, w, h, self.pressed, hidden);
            }
            if ov > 0.002 {
                draw_recents_backdrop(&mut p, &self.dim_glass, w, h, ov, self.open.is_empty());
            }
            // Recents row: outer cards first so the centred one is on top,
            // then the card moving solo (to or from full screen) above all.
            if ov > 0.002 {
                for &(i, r, a) in &row {
                    let o = &self.open[i];
                    if o.solo {
                        continue;
                    }
                    let card = Card {
                        r,
                        radius: switcher::RADIUS,
                        alpha: a,
                    };
                    let age = switcher::age(self.t - o.used_at);
                    let pressed = self.pressed_card == Some(i);
                    draw_card(&mut p, o, &self.apps[o.app], card, ov, Some(&age), still, pressed);
                }
            }
            if let Some(o) = self.open.first() {
                if o.solo || self.mode == Mode::App {
                    if fg_full {
                        p.image(&o.surface, Rect::new(0.0, 0.0, w, h), 0.0, 1.0, Filter::Nearest);
                    } else {
                        let recents = self.mode == Mode::Recents;
                        let age = switcher::age(self.t - o.used_at);
                        let label = recents.then_some(age.as_str());
                        let a = if recents { ov } else { 1.0 };
                        draw_card(&mut p, o, &self.apps[o.app], o.card.current(), a, label, still, false);
                    }
                }
            }
            if ov > 0.002 && !self.open.is_empty() {
                draw_close_all(&mut p, w, h, ov);
            }
            if self.mode == Mode::App {
                statusbar::home_bar(&mut p, w, h, 1.0);
            }
        }

        if u < 0.998 {
            let mut lp = root.shifted(0.0, -u * h * 0.5, (1.0 - u * 2.2).max(0.0));
            lock::draw(&mut lp, w, h, &now, &self.status, (self.t - self.lock_since) as f32);
            statusbar::home_bar(&mut lp, w, h, 1.0);
        }

        let left = if u < 0.5 {
            "Vanguard".to_string()
        } else {
            format!("{}:{:02}", now.hour(), now.minute())
        };
        statusbar::draw(&mut root, w, &self.status, &left, 1.0);
    }
}

fn draw_recents_backdrop(p: &mut Painter, glass: &Canvas, w: f32, h: f32, ov: f32, empty: bool) {
    p.image(glass, Rect::new(0.0, 0.0, w, h), 0.0, ov, Filter::Nearest);
    let mut q = p.shifted(0.0, (1.0 - ov) * 30.0, ov);
    q.text(Face::Semibold, 30.0, 24.0, 98.0, "Recents", WHITE, 1.0);
    if empty {
        q.text_centered(Face::Medium, 16.0, w / 2.0, h / 2.0, "No open apps", TEXT_DIM, 1.0);
    }
}

/// The "Close all" button, drawn over the cards.
fn draw_close_all(p: &mut Painter, w: f32, h: f32, ov: f32) {
    let mut q = p.shifted(0.0, (1.0 - ov) * 40.0, ov);
    let b = switcher::clear_button(w, h);
    q.rrect(
        Rect::new(b.x - 2.0, b.y + 3.0, b.w + 4.0, b.h + 2.0),
        b.h / 2.0 + 2.0,
        Fill::Solid(Rgb(0, 0, 0)),
        0.25,
    );
    q.rrect(b, b.h / 2.0, Fill::Glass(WHITE, 0.30), 1.0);
    q.rrect_stroke(b, b.h / 2.0, 0.8, Fill::Solid(WHITE), 0.3);
    q.text_centered(Face::Semibold, 15.0, b.cx(), b.cy() + 5.0, "Close all", WHITE, 1.0);
}

/// One app card. In Recents it is drawn like the dialer's favourite cards:
/// a rounded poster with a thin glass edge, a dark shade at the bottom and
/// the name with a small second line over it (`overlay`).
#[allow(clippy::too_many_arguments)]
fn draw_card(p: &mut Painter, o: &OpenApp, app: &AppEntry, c: Card, alpha: f32, overlay: Option<&str>, still: bool, pressed: bool) {
    let mut r = c.r;
    r.y += o.swipe.value;
    if pressed {
        r = r.scale_about(0.95, r.cx(), r.cy());
    }
    let fade = 1.0 - (-o.swipe.value / (r.h * 1.2)).clamp(0.0, 1.0);
    // In Recents the dialer's opacity ramp becomes dimming: cards overlap
    // here, and see-through cards on top of each other would smear.
    let (a, dim) = if overlay.is_some() {
        (alpha * fade * (c.alpha / 0.55).min(1.0), 1.0 - c.alpha.min(1.0))
    } else {
        (c.alpha * alpha * fade, 0.0)
    };
    if a <= 0.002 {
        return;
    }
    let src = if r.w < WIDTH_PT * 0.6 { &o.half } else { &o.surface };
    // Smooth filtering only for a frame that will stay on screen.
    let filter = if still && !o.card.moving() && o.swipe.value == 0.0 && o.slot.settled() {
        Filter::Bilinear
    } else {
        Filter::Nearest
    };
    p.image(src, r, c.radius, a, filter);
    let Some(second) = overlay else { return };
    if dim > 0.0 {
        p.rrect(r, c.radius, Fill::Solid(INK), a * dim);
    }
    // Size of the overlay relative to a centred card.
    let k = r.w / switcher::card_size(WIDTH_PT, WIDTH_PT).0;
    // Shade: transparent to 65% black over the bottom of the card.
    let shade_h = 72.0 * k;
    let bands = 12;
    for b in 0..bands {
        let y0 = r.bottom() - shade_h + shade_h * b as f32 / bands as f32;
        p.clip(Rect::new(r.x, y0, r.w, shade_h / bands as f32 + 0.5));
        let t = (b as f32 + 0.5) / bands as f32;
        p.rrect(r, c.radius, Fill::Solid(Rgb(0, 0, 0)), a * 0.65 * t);
    }
    p.unclip();
    // The glass edge.
    p.rrect_stroke(r, c.radius, 1.0, Fill::Solid(WHITE), a * 0.22);
    // The name shows on the centred card; it fades as the card moves aside.
    let a = a * (1.0 - dim * 12.0).clamp(0.0, 1.0);
    if a <= 0.002 {
        return;
    }
    let name = p.fit(Face::Semibold, 17.0 * k, &app.name, r.w - 22.0 * k);
    p.text(Face::Semibold, 17.0 * k, r.x + 12.0 * k, r.bottom() - 30.0 * k, &name, WHITE, a);
    p.text(
        Face::Regular,
        13.0 * k,
        r.x + 12.0 * k,
        r.bottom() - 12.0 * k,
        second,
        WHITE,
        a * 0.8,
    );
}
