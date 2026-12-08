# The Vanguard shell (step 3)

`vanguard-shell` is what you see after boot: the lock screen, the home
screen and the app switcher. It is written in Rust (`crates/vg-shell`),
draws every pixel itself (`crates/vg-gfx`), and runs straight on the
phone's display with DRM/KMS and the touchscreen through evdev
(`crates/vg-panel`). No X11, Wayland or Android is involved.

| Lock | Home | App | Recents |
|---|---|---|---|
| <img src="shell/lock.png" width="200"> | <img src="shell/home.png" width="200"> | <img src="shell/settings.png" width="200"> | <img src="shell/recents.png" width="200"> |

| Recents, mid-fling | Clock | Calculator | In QEMU (real DRM/KMS path) |
|---|---|---|---|
| <img src="shell/recents-scrolling.png" width="200"> | <img src="shell/clock.png" width="200"> | <img src="shell/calculator.png" width="200"> | <img src="shell/qemu-lock.png" width="200"> |

## Design language

Inspired by iOS's calm, glassy feel, but with its own look:

- **Wallpaper:** a generated "aurora horizon" (soft colour glows with a lit
  horizon line), drawn for the exact screen size. Glass surfaces show a
  blurred copy of it.
- **Lock screen:** date on top, then the time stacked as hours over minutes,
  left aligned, with the minutes tinted in Vanguard's accent ("signal
  teal", `#3ddcc4`). A glass card below summarises Wi-Fi and the modem.
- **Icons:** soft squares (28% corner radius, not a squircle) with a
  diagonal two-tone fill, a thin lit top edge, and a white glyph drawn from
  shapes, so they stay sharp at any size.
- **Dock:** a floating glass shelf with up to four apps, no labels.
- **Recents:** the Favorites carousel from the Vanguard dialer
  (`ios-dialer`, Calls screen), applied to apps. One row of five cards: the
  centred card full size, one slot out 84%, two slots out 66%, with the two
  outer cards ending flush with the row's edges. It flings like a list and
  settles with a card in the middle, and wraps around once five or more
  apps are open. Cards are rounded posters (22 pt corners) with a thin glass
  edge and a dark shade at the bottom carrying the app's name and when it
  was last used ("Now", "4 min ago"); a pressed card shrinks slightly.
  Two deliberate differences from the dialer: app cards are big enough to
  show the app, so neighbours tuck behind the centred card, and the
  dialer's fade (85% and 55% opacity) is drawn as dimming so overlapping
  cards stay solid. The dialer's haptic tick as cards pass the middle comes
  once Vanguard drives the phone's vibration motor.
- **Type:** Inter (SIL Open Font License), with Inter Display Light for big
  numerals.

All colours and sizes are in `crates/vg-shell/src/theme.rs`. The screen is
always 400 points wide; on the phone's 1200-pixel-wide panel a point is
3 pixels.

## Gestures

| Where | Gesture | Does |
|---|---|---|
| Lock screen | Swipe up | Unlock (back to where you were) |
| Home | Tap an icon | Open the app (it zooms out of its icon) |
| Home | Swipe left / right | Change page (once there are more than 20 apps) |
| Home | Pull down from the top edge | Back to the lock screen |
| Home | Swipe up from the bottom edge | Recents |
| App | Flick up from the bottom edge | Home (the app shrinks back into its icon) |
| App | Swipe up from the bottom edge and pause | Recents |
| Recents | Drag or fling sideways | Move along the row; it settles on a card |
| Recents | Tap a card | Return to that app |
| Recents | Flick a card up | Close the app |
| Recents | Tap empty space, or swipe up from the bottom | Home |
| Any | Power button | Screen off (locks) / on |

Every movement follows the finger and settles on a spring, so a gesture can
be reversed halfway.

## Apps

Apps are listed by small TOML files in `/etc/vanguard/apps/` (the defaults
are in [`config/etc/vanguard/apps`](../config/etc/vanguard/apps) and are also
compiled into the shell):

```toml
id = "browser"
name = "Aura"
icon = "browser"                  # built-in glyph: phone, browser, settings, clock, calculator, system
colors = ["#62b4ff", "#4338f5"]   # icon gradient
exec = ["/usr/bin/aura-browser"]  # a separate program ...
# builtin = "settings"            # ... or an app drawn by the shell
dock = true
order = 20
```

Today:

- **Settings, Clock, Calculator, System** are built into the shell and work.
- **Phone** and **Aura** (the dialer from `ios-dialer` and the browser from
  `Aura-Browser`) point at the programs
  step 4 will build. Tapping them starts the program if it is installed;
  until then they open a card saying they arrive in step 4.

What step 4 adds: separate programs need a way to put their own windows on
screen. The plan is for the shell to become a Wayland compositor (with the
`smithay` crate) so the ported dialer and Aura run as normal Wayland
clients. Their windows then take the place of today's placeholder in the
same zoom, card and switcher animations (`AppView` in
`crates/vg-shell/src/apps/mod.rs` is the seam).

## Try it without the phone

**In a window** (Linux, Windows or macOS):

```
cargo run -p vg-shell-desktop --release
```

The mouse is your finger. Keys: **P** power, **H** or **Esc** home,
**R** recents.

**Screenshots, no window needed:**

```
cargo run -p vg-shell-desktop --release -- --snapshot shots/
```

**In QEMU**, on the same DRM/KMS and evdev code paths as the phone (needs a
Linux machine, see `image/qemu-test.sh`): build the root filesystem with
`image/build.sh`, then

```
image/qemu-test.sh --kernel Image --modules virtio-modules/
```

and use the mouse in the QEMU window as a finger. With an Ubuntu arm64
kernel, `--modules` needs `virtio_dma_buf.ko`, `virtio-gpu.ko` and
`virtio_input.ko` (plus a `modules.load` listing them in that order).

**Speed:** `cargo run -p vg-shell-desktop --release -- --bench` times frames
at the phone's 1200x2608. On a 4-core cloud machine the heaviest animation
(opening Recents) takes about 17 ms per frame and everything else under 10 ms;
the phone has 8 faster cores. Drawing is on the CPU for now; moving it to the
GPU (Mesa turnip) comes later and does not change the shell's code.

## Code map

| Crate | What |
|---|---|
| `vg-gfx` | Software renderer: anti-aliased shapes, gradients, frosted glass, scaled images, text. Large shapes are split across CPU cores. |
| `vg-panel` | Screen output (DRM/KMS, fbdev fallback), touch and button input. Shared with the step-2 boot screen. |
| `vg-shell` | The shell: `shell.rs` (state, gestures, frame), `lock.rs`, `home.rs`, `switcher.rs`, `statusbar.rs`, `icons.rs`, `wallpaper.rs`, `apps/` (registry and built-in apps), `device.rs` (the phone front end). |
| `vg-shell-desktop` | Desktop window, `--snapshot` and `--bench`. |
