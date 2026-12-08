//! Try the Vanguard shell without the phone.
//!
//!   cargo run -p vg-shell-desktop --release
//!       opens a phone-shaped window. Drag with the mouse as a finger.
//!       Keys: P power (lock / wake), H or Esc home, R recents.
//!   cargo run -p vg-shell-desktop --release -- --snapshot DIR
//!       renders the main screens to PNG files in DIR, no window needed.
//!
//! Options: --size WIDTHxHEIGHT  window size in points (default 400x868,
//!          the phone's shape); --apps DIR  extra app files.

mod snapshot;

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use vg_gfx::Canvas;
use vg_shell::{apps, DemoPlatform, Key, Shell};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WKey, NamedKey};
use winit::window::{Window, WindowId};

struct Options {
    size: (f64, f64),
    apps: Option<PathBuf>,
    snapshot: Option<PathBuf>,
}

fn parse_args() -> Result<Options, String> {
    let mut o = Options {
        size: (400.0, 868.0),
        apps: None,
        snapshot: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--size" => {
                let v = args.next().ok_or("--size needs WIDTHxHEIGHT")?;
                let (w, h) = v.split_once('x').ok_or("--size needs WIDTHxHEIGHT")?;
                o.size = (w.parse().map_err(|_| "bad width")?, h.parse().map_err(|_| "bad height")?);
            }
            "--apps" => o.apps = Some(args.next().ok_or("--apps needs a folder")?.into()),
            "--snapshot" => o.snapshot = Some(args.next().ok_or("--snapshot needs a folder")?.into()),
            "--bench" => {
                snapshot::bench();
                std::process::exit(0);
            }
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(o)
}

pub fn load_apps(dir: &Option<PathBuf>) -> Vec<apps::AppEntry> {
    match dir {
        Some(d) => {
            let (list, errors) = apps::load(d);
            for e in errors {
                eprintln!("app file skipped: {e}");
            }
            list
        }
        None => apps::defaults(),
    }
}

struct Desktop {
    opts: Options,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    shell: Option<Shell>,
    canvas: Canvas,
    start: Instant,
    cursor: (f32, f32),
    down: bool,
}

impl Desktop {
    fn t(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn build_shell(&mut self) {
        let Some(win) = &self.window else { return };
        let size = win.inner_size();
        let (w, h) = (size.width.max(1) as usize, size.height.max(1) as usize);
        if self.shell.as_ref().is_some_and(|s| s.size_px() == (w, h)) {
            return;
        }
        let platform = DemoPlatform::new(&format!("{w}x{h} window"));
        let mut shell = Shell::new(w, h, load_apps(&self.opts.apps), Box::new(platform));
        shell.tap_to_wake = true;
        self.canvas = Canvas::new(w, h);
        self.shell = Some(shell);
    }
}

impl ApplicationHandler for Desktop {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Vanguard")
            .with_inner_size(LogicalSize::new(self.opts.size.0, self.opts.size.1))
            .with_resizable(false);
        let window = Rc::new(el.create_window(attrs).expect("create window"));
        let context = softbuffer::Context::new(window.clone()).expect("softbuffer context");
        self.surface = Some(softbuffer::Surface::new(&context, window.clone()).expect("softbuffer surface"));
        self.window = Some(window);
        self.build_shell();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let t = self.t();
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.build_shell(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32, position.y as f32);
                if self.down {
                    if let Some(s) = &mut self.shell {
                        s.touches(&[(0, self.cursor.0, self.cursor.1)], t);
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.down = state == ElementState::Pressed;
                if let Some(s) = &mut self.shell {
                    if self.down {
                        s.touches(&[(0, self.cursor.0, self.cursor.1)], t);
                    } else {
                        s.touches(&[], t);
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => {
                let key = match event.logical_key.as_ref() {
                    WKey::Named(NamedKey::Escape) => Some(Key::Home),
                    WKey::Character(c) => match c.to_ascii_lowercase().as_str() {
                        "p" => Some(Key::Power),
                        "h" => Some(Key::Home),
                        "r" => Some(Key::Recents),
                        _ => None,
                    },
                    _ => None,
                };
                if let (Some(k), Some(s)) = (key, &mut self.shell) {
                    s.key(k);
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(shell), Some(surface)) = (&mut self.shell, &mut self.surface) else {
                    return;
                };
                shell.update(t);
                shell.render(&mut self.canvas);
                let (w, h) = shell.size_px();
                let (Some(nw), Some(nh)) = (NonZeroU32::new(w as u32), NonZeroU32::new(h as u32)) else {
                    return;
                };
                if surface.resize(nw, nh).is_err() {
                    return;
                }
                if let Ok(mut buf) = surface.buffer_mut() {
                    if buf.len() == self.canvas.px.len() {
                        buf.copy_from_slice(&self.canvas.px);
                    }
                    let _ = buf.present();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let t = self.t();
        let (Some(shell), Some(win)) = (&mut self.shell, &self.window) else {
            return;
        };
        if shell.update(t) {
            win.request_redraw();
        }
        let wait = shell.next_wake();
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_secs_f64(wait)));
    }
}

fn main() {
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}");
            }
            eprintln!(
                "{}",
                include_str!("main.rs")
                    .lines()
                    .take(12)
                    .map(|l| l.trim_start_matches("//!"))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            std::process::exit(2);
        }
    };
    if let Some(dir) = &opts.snapshot {
        if let Err(e) = snapshot::run(dir, &opts) {
            eprintln!("snapshot failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("cannot open a window here ({e}). Try --snapshot DIR instead.");
            std::process::exit(1);
        }
    };
    let mut app = Desktop {
        opts,
        window: None,
        surface: None,
        shell: None,
        canvas: Canvas::new(1, 1),
        start: Instant::now(),
        cursor: (0.0, 0.0),
        down: false,
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("event loop: {e}");
    }
}
