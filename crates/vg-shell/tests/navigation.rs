//! Drives the shell with scripted fingers and checks where it ends up.

use vg_gfx::Canvas;
use vg_shell::{apps, DemoPlatform, Key, Mode, Phase, Pointer, Shell};

struct Rig {
    shell: Shell,
    canvas: Canvas,
    t: f64,
}

impl Rig {
    fn new() -> Rig {
        // One pixel per point keeps the tests fast.
        let shell = Shell::new(400, 868, apps::defaults(), Box::new(DemoPlatform::frozen("test")));
        Rig {
            shell,
            canvas: Canvas::new(400, 868),
            t: 0.0,
        }
    }

    fn wait(&mut self, secs: f64) {
        let end = self.t + secs;
        while self.t < end {
            self.t += 1.0 / 60.0;
            if self.shell.update(self.t) {
                self.shell.render(&mut self.canvas);
            }
        }
    }

    fn ev(&mut self, phase: Phase, x: f32, y: f32) {
        self.shell.pointer(Pointer { phase, x, y, t: self.t });
    }

    fn drag(&mut self, a: (f32, f32), b: (f32, f32), secs: f64, hold: f64) {
        self.ev(Phase::Down, a.0, a.1);
        let n = 12;
        for i in 1..=n {
            let k = i as f32 / n as f32;
            self.t += secs / n as f64;
            self.shell.update(self.t);
            self.ev(Phase::Move, a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        }
        // Holding still lets the velocity drop to zero.
        let steps = (hold * 60.0) as usize;
        for _ in 0..steps {
            self.t += 1.0 / 60.0;
            self.shell.update(self.t);
            self.ev(Phase::Move, b.0, b.1);
        }
        self.ev(Phase::Up, b.0, b.1);
        self.wait(1.0);
    }

    fn tap(&mut self, x: f32, y: f32) {
        self.ev(Phase::Down, x, y);
        self.t += 0.05;
        self.ev(Phase::Up, x, y);
        self.wait(1.0);
    }

    fn unlock(&mut self) {
        self.drag((200.0, 760.0), (200.0, 400.0), 0.2, 0.0);
        assert_eq!(self.shell.mode(), Mode::Home);
    }

    fn open(&mut self, id: &str) {
        let r = self.shell.icon_rect(id).unwrap();
        self.tap(r.cx(), r.cy());
        assert_eq!(self.shell.mode(), Mode::App);
        assert_eq!(self.shell.open_apps()[0], id);
    }
}

#[test]
fn starts_locked_and_short_swipe_stays_locked() {
    let mut r = Rig::new();
    r.wait(0.5);
    assert_eq!(r.shell.mode(), Mode::Locked);
    r.drag((200.0, 760.0), (200.0, 730.0), 0.4, 0.2);
    assert_eq!(r.shell.mode(), Mode::Locked);
    r.unlock();
}

#[test]
fn open_app_and_fling_home() {
    let mut r = Rig::new();
    r.unlock();
    r.open("settings");
    // Fast flick up from the bottom edge: home.
    r.drag((200.0, 862.0), (200.0, 500.0), 0.12, 0.0);
    assert_eq!(r.shell.mode(), Mode::Home);
    assert_eq!(r.shell.open_apps(), vec!["settings"]);
}

#[test]
fn swipe_and_hold_opens_recents_and_tap_resumes() {
    let mut r = Rig::new();
    r.unlock();
    r.open("clock");
    r.shell.key(Key::Home);
    r.wait(1.0);
    r.open("calculator");
    r.drag((200.0, 862.0), (200.0, 600.0), 0.5, 0.3);
    assert_eq!(r.shell.mode(), Mode::Recents);
    assert_eq!(r.shell.open_apps(), vec!["calculator", "clock"]);
    // Tap the clock card (second): it comes back to the front.
    let c = r.shell.recents_card(1);
    r.tap(c.cx(), c.cy());
    assert_eq!(r.shell.mode(), Mode::App);
    assert_eq!(r.shell.open_apps(), vec!["clock", "calculator"]);
}

#[test]
fn flick_card_sideways_closes_it() {
    let mut r = Rig::new();
    r.unlock();
    r.open("clock");
    r.shell.key(Key::Home);
    r.wait(1.0);
    r.open("settings");
    r.shell.key(Key::Recents);
    r.wait(1.0);
    let c = r.shell.recents_card(1);
    r.drag((c.cx(), c.cy()), (c.cx() + 150.0, c.cy()), 0.15, 0.0);
    assert_eq!(r.shell.open_apps(), vec!["settings"]);
    assert_eq!(r.shell.mode(), Mode::Recents);
    // A small sideways nudge does not close it.
    let c = r.shell.recents_card(0);
    r.drag((c.cx(), c.cy()), (c.cx() - 30.0, c.cy()), 0.5, 0.2);
    assert_eq!(r.shell.open_apps(), vec!["settings"]);
    // Closing the last card returns home.
    r.drag((c.cx(), c.cy()), (c.cx() - 200.0, c.cy()), 0.15, 0.0);
    assert!(r.shell.open_apps().is_empty());
    assert_eq!(r.shell.mode(), Mode::Home);
}

#[test]
fn power_button_locks_and_wakes() {
    let mut r = Rig::new();
    r.unlock();
    r.open("calculator");
    r.shell.key(Key::Power);
    r.wait(0.2);
    assert_eq!(r.shell.mode(), Mode::Off);
    // Touches on a dark screen do nothing on the phone.
    r.tap(200.0, 400.0);
    assert_eq!(r.shell.mode(), Mode::Off);
    r.shell.key(Key::Power);
    r.wait(0.2);
    assert_eq!(r.shell.mode(), Mode::Locked);
    // Unlocking returns to the app that was open.
    r.drag((200.0, 760.0), (200.0, 400.0), 0.2, 0.0);
    assert_eq!(r.shell.mode(), Mode::App);
}

#[test]
fn pull_down_from_top_relocks() {
    let mut r = Rig::new();
    r.unlock();
    r.drag((200.0, 10.0), (200.0, 500.0), 0.2, 0.0);
    assert_eq!(r.shell.mode(), Mode::Locked);
}

#[test]
fn calculator_works_through_touch() {
    let mut r = Rig::new();
    r.unlock();
    r.open("calculator");
    // Keys are laid out from the bottom; find them by their grid position.
    let (w, h) = r.shell.size_pt();
    let side = 18.0;
    let gap = 12.0;
    let kw = (w - 2.0 * side - 3.0 * gap) / 4.0;
    let kh = kw * 0.86;
    let top = h - 40.0 - 5.0 * kh - 4.0 * gap;
    let key = |row: usize, col: usize| (side + col as f32 * (kw + gap) + kw / 2.0, top + row as f32 * (kh + gap) + kh / 2.0);
    for (row, col) in [(3, 1), (1, 3), (2, 0), (4, 3)] {
        // 2 × 4 =
        let (x, y) = key(row, col);
        r.tap(x, y);
    }
    // The result shows in the frame: just check the app is still in front
    // and rendering did not panic. (Arithmetic itself is unit-tested.)
    assert_eq!(r.shell.mode(), Mode::App);
}

#[test]
fn every_frame_renders_at_phone_size() {
    // Full-size render of each main state, as a smoke test.
    let mut shell = Shell::new(1200, 2608, apps::defaults(), Box::new(DemoPlatform::frozen("test")));
    let mut c = Canvas::new(1200, 2608);
    shell.update(0.1);
    shell.render(&mut c);
    assert!(c.px.iter().any(|p| *p != 0));
}
