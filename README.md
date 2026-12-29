# Strix Fans

## Required prerequisite: EC driver

**The `ec_su_axb35` driver must be installed and loaded before using Strix
Fans. This is required, not optional.**

Install the driver from **https://github.com/cmetz/ec-su_axb35-linux** before
launching the app. Without this driver, Strix Fans cannot access the EC sysfs
interface: fan control, power modes, temperature monitoring, and benchmarking
will not work. The driver is not bundled with Strix Fans.

<img src="assets/Screenshot_20261229_092717.png" alt="Strix Fans fan curve controls" width="50%">

Fan, curve and power-mode control for the **ec_su_axb35** embedded controller
(Strix Halo boards: GMKtec EVO-X2, Bosgame M5, FEVM FA-EX9, Peladn YO1, NIMO AI
MiniPC, Corsair AI Workstation 300).

Built with **Rust + egui/eframe** — a native windowed app (X11/Wayland) with no
Qt, no bundled runtimes and no plugin paths: one binary, standard desktop
libraries only. The UI mirrors the approved mockups in [`mockups/`](mockups)
(light/dark themes, sidebar with square CPU/GPU temperature and system-load
graphs in a resizable sidebar plus power-mode control,
draggable ramp-up/ramp-down curve editor,
fixed/auto views).

## Features

- **Fan views** — all three fans are shown together in driver order
  (CPU fan 1, CPU fan 2, System fan), each with Auto (EC-controlled),
  Fixed (0–100% duty steps) and Curve (draggable 5-point ramp-up/ramp-down
  thresholds with hysteresis bands), so no sidebar switching is needed
- **Power modes** — Quiet / Balanced / Performance (`apu/power_mode`)
- **Profiles** — save/load all curves + power mode as JSON
  (`~/.config/strix-fans/<name>.json`)
- **Launch at login** — toggle writes `~/.config/autostart/strix-fans.desktop`
- **Themes** — light/dark matching the mockup design tokens, adopted at
  startup from the desktop's color scheme (XDG portal / GNOME gsettings);
  `STRIXFANS_DARK`/`STRIXFANS_LIGHT` env vars override, and the top-bar
  button still toggles manually
- **Root, minimally** — the GUI runs entirely in your user session. The
  first setting change authenticates once via `pkexec` and spawns a small
  root writer daemon holding a 0600 socket in your runtime dir; every later
  write travels over that socket, so you are prompted **once per app
  launch**, not once per setting. The daemon only writes whitelisted files
  (`fanN/{mode,level,rampup_curve,rampdown_curve}`, `apu/power_mode`) and
  exits when the GUI exits. Curve writes are debounced ~0.4 s like the
  upstream GUI

## Build

```sh
cargo build --release          # needs rustc/cargo; system X11/Wayland/GL libs
./target/release/strix-fans    # pkexec prompt on first run
```

Tests (backend, curves, profiles, autostart — no GUI needed):

```sh
cargo test
```

## AppImage

```sh
./build-appimage.sh            # → dist/Strix-Fans-v<version>-x86_64.AppImage (~5 MB)
./install.sh [folder]          # → <folder>/<versioned>.AppImage + KDE desktop entry (default ~/Apps)
```

Nothing is bundled except the binary itself; appimagetool/mksquashfs are
fetched and cached automatically, no root needed. On systems without FUSE run
it with `--appimage-extract` and use `squashfs-root/AppRun`. The in-app
**at login** toggle points the autostart entry at the AppImage when run from
one.

## Benchmark

<img src="assets/Screenshot_20261229_092601.png" alt="Strix Fans benchmark view" width="50%">

The **Benchmark** tab runs CPU and GPU heat-soak tests. The CPU test uses one
deterministic worker per logical core (fixed integer/float kernel, so runs are
reproducible) to keep the CPU at 100% load for 30/60/120 s while a sampler records CPU and GPU
temperature, all three fan RPMs and the 1-minute system load at 1 Hz.
The view shows the live graph with every series labelled: CPU/GPU
temperature on the left °C axis, the three fan RPM lines (CPU fan 1, CPU
fan 2, System fan) dashed on the right axis and load on the far-right axis
— plus Current/Max/Average/Load/Elapsed stats. **Save image** opens a file dialog and writes the graph as
a 1920×1080 PNG (built-in dependency-free encoder, rendered at 2× to match
the live layout). Default filenames include the power mode and local date:
`strix-fans-benchmark-<power>-yyyy-mm-dd_hh:mm.png` (and `.html` for the
interactive export). Hovering near a line in the live
view shows the actual sampled value. **Save HTML** writes a self-contained
SVG/JavaScript version with the same hover tooltip. The live view and both
exports carry a “Benchmark made with Strix Fans version vX.Y.Z” heading.
The load only reads sysfs, so no elevation is involved.

### GPU benchmark

Select **GPU** in the Benchmark view for a second heat-soak mode. A deterministic
WGSL compute kernel runs through `wgpu` for 30/60/120 s while the app records
GPU temperature, all three fan RPMs and, when available, `amdgpu`
`gpu_busy_percent` utilization at 1 Hz. The busy sensor is read from either the
hwmon directory or its AMD PCI device. The live graph and both exports show
GPU temperature/utilization and dashed CPU fan 1, CPU fan 2 and System fan RPM
curves with hover values, stats, and the same versioned PNG/HTML export behavior. GPU export
filenames use the `strix-fans-gpu-benchmark-` prefix.

GPU benchmarking requires a working GPU compute adapter and an `amdgpu`
`temp1_input` sensor; utilization is optional. It runs in the user session and
does not require elevation. If compute initialization fails, the app reports the
error instead of starting a run.

## Releases

Every release bumps `version` in `Cargo.toml` and creates a git tag
`v<version>`; the running version is shown in the app's top bar:

    ./dev/release.sh 0.3.0

The script refuses a dirty tree, runs the tests, rebuilds the release
binary and the AppImage, then commits and tags. The icon is regenerated
with `python3 dev/make-icon.py` (stylized fan with a halo, transparent
background).

To publish AppImages whose GitHub releases do not already exist, create the
missing releases:

    ./dev/publish-appimages.sh
    ./dev/publish-appimages.sh --force-push  # also update existing releases
    ./dev/publish-appimages.sh --dry-run     # list candidates without publishing

By default, an existing GitHub release is skipped so its notes and assets are
not overwritten. `--force-push` updates the notes and replaces the AppImage
asset on existing releases. The publisher uses the GitHub CLI (`gh`,
authenticated with `gh auth login`) and the repository's `origin` remote. It
expects a local `v<version>` tag for each AppImage and validates all files and
tags before publishing anything. Release notes are generated from `feat:`
commits since the previous tag, with `fix:` commits listed in a separate
section. `--dry-run` does not contact GitHub, so it lists candidate files and
notes without performing remote existence checks.

## System tray

The app stays in the system tray (StatusNotifierItem / KSNI, pure Rust —
no GTK or appindicator library needed). The GUI runs as a child process
of the tray-resident parent, which is why closing the window (on Wayland
the compositor destroys the surface without a cancellable close event,
so no in-window interception is possible) simply ends the GUI child
while the icon stays in the tray. **Show window** launches a fresh GUI
process; **Exit** is the only real quit and ends parent and GUI
together. The tray fan icon mirrors the active power state - green in
Quiet, yellow in Balanced, red in Performance - and recolors as soon as
the mode changes. Double-clicking the icon shows the window, the same
as **Show window** in the menu. When no tray host is available the
window close button exits normally, since staying resident would strand
the app; the missing tray is logged.
On desktops without a tray host the app runs window-only and the failure
is logged.

## Logging

Every error — sysfs reads/writes, pkexec failures, profile/autostart IO,
curve parse problems — is appended to `~/.cache/strix-fans.log` (override
the location with `STRIXFANS_LOG=/path/to/file` for isolated diagnostics).

```sh
tail -f ~/.cache/strix-fans.log
```

## EC interface

`/sys/class/ec_su_axb35/`:

| path | notes |
| --- | --- |
| `fanN/rpm` | read-only tachometer |
| `fanN/mode` | `auto` \| `fixed` \| `curve` |
| `fanN/level` | 0–5 duty steps (0%, 20% … 100%) |
| `fanN/rampup_curve`, `rampdown_curve` | 5 comma-separated °C thresholds |
| `temp1/temp`, `temp1/min`, `temp1/max` | CPU package temperature |
| `hwmon*/name=amdgpu`, `temp1_input` | GPU temperature (millidegrees → °C) |
| `apu/power_mode` | `quiet` \| `balanced` \| `performance` |

Set `STRIXFANS_SYSFS=/path/to/fake/tree` to run against a fake sysfs (test
mode; skips the root relaunch).

## Layout

```
src/main.rs       entry point, pkexec relaunch, env pass-through
src/app.rs        egui UI: sidebar, views, curve editor
src/backend.rs    sysfs access + debounced curve writes
src/curve.rs      curve parse/format/constrain
src/profile.rs    JSON profiles
src/theme.rs      light/dark palettes from the mockups
src/autostart.rs  XDG autostart entry
mockups/          approved HTML/PNG design reference
```