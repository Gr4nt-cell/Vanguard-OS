//! Headless rendering of the shell's main screens to PNG files, with a
//! scripted finger. Used for docs and to check changes without a window.

use crate::{load_apps, Options};
use std::path::Path;
use vg_gfx::Canvas;
use vg_shell::{DemoPlatform, Key, Phase, Pointer, Shell};

struct Script {
    shell: Shell,
    canvas: Canvas,
    t: f64,
}

impl Script {
    fn run(&mut self, secs: f64) {
        let end = self.t + secs;
        while self.t < end {
            self.t += 1.0 / 60.0;
            self.shell.update(self.t);
        }
    }

    fn pointer(&mut self, phase: Phase, x: f32, y: f32) {
        self.shell.pointer(Pointer { phase, x, y, t: self.t });
    }

    /// A drag from a to b over `secs`, optionally without lifting the finger.
    fn drag(&mut self, a: (f32, f32), b: (f32, f32), secs: f64, lift: bool) {
        self.pointer(Phase::Down, a.0, a.1);
        let n = (secs * 60.0).max(1.0) as usize;
        for i in 1..=n {
            let k = i as f32 / n as f32;
            self.t += secs / n as f64;
            self.shell.update(self.t);
            self.pointer(Phase::Move, a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        }
        if lift {
            self.pointer(Phase::Up, b.0, b.1);
        }
    }

    fn tap(&mut self, x: f32, y: f32) {
        self.pointer(Phase::Down, x, y);
        self.t += 0.05;
        self.pointer(Phase::Up, x, y);
    }

    fn tap_icon(&mut self, id: &str) {
        let r = self.shell.icon_rect(id).unwrap_or_else(|| panic!("no icon for {id}"));
        self.tap(r.cx(), r.cy());
    }

    fn shot(&mut self, dir: &Path, name: &str) -> Result<(), String> {
        self.shell.update(self.t);
        self.shell.render(&mut self.canvas);
        let path = dir.join(format!("{name}.png"));
        write_png(&self.canvas, &path)?;
        println!("{}", path.display());
        Ok(())
    }
}

pub fn write_png(c: &Canvas, path: &Path) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), c.w as u32, c.h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = c.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    w.write_image_data(&data).map_err(|e| e.to_string())
}

pub fn run(dir: &Path, opts: &Options) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Two pixels per point, like a desktop HiDPI screen.
    let (w, h) = ((opts.size.0 * 2.0) as usize, (opts.size.1 * 2.0) as usize);
    let platform = DemoPlatform::frozen(&format!("{w}x{h}"));
    let shell = Shell::new(w, h, load_apps(&opts.apps), Box::new(platform));
    let (wpt, hpt) = shell.size_pt();
    let mut s = Script {
        shell,
        canvas: Canvas::new(w, h),
        t: 0.0,
    };
    s.run(4.0);
    s.shot(dir, "1-lock")?;
    s.drag((wpt / 2.0, hpt - 120.0), (wpt / 2.0, hpt - 230.0), 0.3, false);
    s.shot(dir, "2-unlocking")?;
    s.drag((wpt / 2.0, hpt - 230.0), (wpt / 2.0, hpt - 420.0), 0.15, true);
    s.run(1.0);
    s.shot(dir, "3-home")?;

    s.tap_icon("settings");
    s.run(0.12);
    s.shot(dir, "4-opening")?;
    s.run(1.0);
    s.shot(dir, "5-settings")?;
    for id in ["system", "phone", "clock", "calculator", "browser"] {
        s.shell.key(Key::Home);
        s.run(1.0);
        s.tap_icon(id);
        s.run(1.0);
        if id == "clock" || id == "calculator" {
            s.shot(dir, &format!("6-{id}"))?;
        }
    }
    s.shot(dir, "7-browser")?;
    // Swipe up from the bottom edge and pause: Recents.
    s.drag((wpt / 2.0, hpt - 10.0), (wpt / 2.0, hpt - 300.0), 0.5, false);
    s.shot(dir, "8-swipe-up")?;
    s.run(0.3);
    s.pointer(Phase::Up, wpt / 2.0, hpt - 300.0);
    s.run(1.0);
    s.shot(dir, "9-recents")?;
    // Drag the row along, like the dialer's Favorites carousel.
    s.drag((wpt * 0.7, hpt * 0.47), (wpt * 0.45, hpt * 0.47), 0.4, false);
    s.shot(dir, "10-recents-scrolling")?;
    s.pointer(Phase::Up, wpt * 0.45, hpt * 0.47);
    s.run(1.0);
    // Flick the centred card up to close it.
    let c = s.shell.recents_card(0);
    let _ = c;
    s.drag((wpt / 2.0, hpt * 0.47), (wpt / 2.0, hpt * 0.30), 0.2, false);
    s.shot(dir, "11-closing")?;
    s.pointer(Phase::Up, wpt / 2.0, hpt * 0.30);
    s.run(1.0);
    s.shot(dir, "12-recents-after-close")?;
    Ok(())
}

/// Times frames at the phone's resolution (1200x2608) in the main states.
pub fn bench() {
    let (w, h) = (1200usize, 2608usize);
    let shell = Shell::new(w, h, vg_shell::apps::defaults(), Box::new(DemoPlatform::frozen("1200x2608")));
    let (wpt, hpt) = shell.size_pt();
    let mut s = Script {
        shell,
        canvas: Canvas::new(w, h),
        t: 0.0,
    };
    let time = |s: &mut Script, name: &str, frames: usize, step: &dyn Fn(&mut Script, usize)| {
        let start = std::time::Instant::now();
        for i in 0..frames {
            step(s, i);
            s.t += 1.0 / 60.0;
            s.shell.update(s.t);
            s.shell.render(&mut s.canvas);
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        println!("{name:<28} {ms:6.1} ms/frame");
    };
    s.run(4.0);
    time(&mut s, "lock screen", 30, &|_, _| {});
    s.drag((wpt / 2.0, hpt - 120.0), (wpt / 2.0, hpt - 500.0), 0.2, true);
    time(&mut s, "unlock animation", 30, &|_, _| {});
    time(&mut s, "home screen", 30, &|_, _| {});
    s.tap_icon("settings");
    time(&mut s, "app opening", 30, &|_, _| {});
    time(&mut s, "app (settings)", 30, &|s, _| {
        s.shell.pointer(Pointer {
            phase: Phase::Move,
            x: 1.0,
            y: 1.0,
            t: s.t,
        })
    });
    for id in ["clock", "calculator"] {
        s.shell.key(Key::Home);
        s.run(1.0);
        s.tap_icon(id);
        s.run(1.0);
    }
    s.pointer(Phase::Down, wpt / 2.0, hpt - 10.0);
    time(&mut s, "swipe up (card follows)", 30, &|s, i| {
        let y = hpt - 10.0 - i as f32 * 8.0;
        s.pointer(Phase::Move, wpt / 2.0, y)
    });
    s.pointer(Phase::Up, wpt / 2.0, hpt - 250.0);
    time(&mut s, "recents animation", 30, &|_, _| {});
}
