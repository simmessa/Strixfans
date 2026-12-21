# Strix Fans

A modern, minimal Qt 6 (C++ Widgets) application for the
[ec_su_axb35](https://github.com/cmetz/ec-su_axb35-linux) embedded-controller
driver on Sixunited AXB35-02 boards (GMKtec EVO-X2, Bosgame M5, Corsair AI
Workstation 300, …), i.e. Strix Halo mini PCs.

View and manage:

- **Fan speeds** — live RPM for the two CPU fans and the system fan
- **Fan modes** — `auto` / `fixed` / `curve` per fan
- **Fan curves** — draggable ramp-up / ramp-down temperature thresholds
  (the EC's 5-point hysteresis curves), written back with debounce
- **APU power modes** — quiet / balanced / performance
- **Profiles** — save/load all settings as JSON
- **Light & dark themes** — persisted across restarts
- **Launch at login** — one toggle in the settings (⚙) menu

The UI design was approved first as HTML mockups — see [`mockups/`](mockups/).

## Requirements

- Linux with the `ec_su_axb35` kernel module loaded
  (`/sys/class/ec_su_axb35/…`)
- C++17 compiler, CMake ≥ 3.19, Qt 6 base dev packages
  (e.g. `sudo dnf install qt6-qtbase-devel cmake gcc-c++`)
- root privileges to *write* the sysfs knobs (reads work unprivileged)

## Build & run

**Preferred:** if your distribution provides Qt 6 dev packages, build against
them directly:

```sh
cmake -S . -B build
cmake --build build -j
./build/strix-fans          # or ./bin/strix-fans from a checkout
```

**No root / no Qt6 packages?** `./dev/fetch-qt6.sh` downloads Qt 6 (plus the
`libicu`/`libb2` deps) into `~/qt6`. Build with the rpath flags it prints —
they matter: `--disable-new-dtags` forces `DT_RPATH` so transitive Qt libs
(e.g. `libQt6DBus`) resolve inside the prefix instead of mixing with a
system Qt of a different version, which would abort at startup with
`version 'Qt_6.x' not found` errors.

```sh
QL=$HOME/qt6/usr/lib64
LDFLAGS="-Wl,-rpath-link,$QL -Wl,-rpath,$QL -Wl,--disable-new-dtags" \
  cmake -S . -B build -DCMAKE_PREFIX_PATH=$QL/cmake -DCMAKE_LIBRARY_PATH=$QL
cmake --build build -j
LD_LIBRARY_PATH=$QL QT_PLUGIN_PATH=$QL/qt6/plugins ./build/strix-fans
```

The app needs root to write to the EC. If started as a normal user it relaunches
itself through `pkexec` (graphical sudo prompt); if `pkexec` is unavailable, run it
directly with `sudo strix-fans`.

Optional system-wide launcher (also what the autostart entry prefers):

```sh
sudo install -m 755 build/strix-fans /usr/local/bin/strix-fans
```

### Launch at login / boot

Gear menu (⚙) → **Launch at login** writes
`~/.config/autostart/strix-fans.desktop`. On machines that log in automatically at
boot this gives startup-on-boot; the session entry runs unprivileged and the app
elevates via pkexec as above.

## AppImage

`./build-appimage.sh` produces a self-contained `dist/Strix-Fans-x86_64.AppImage`
(~12 MB: bundles the Qt libraries and platform plugins; appimagetool and
squashfs-tools are fetched/cached automatically, no root needed). Pass
`QT_PREFIX=<cmake prefix>` if Qt lives in a non-standard location.

```sh
./build-appimage.sh
chmod +x dist/Strix-Fans-x86_64.AppImage && ./dist/Strix-Fans-x86_64.AppImage
```

Running it as a normal user triggers the same pkexec elevation, and the in-app
**Launch at login** toggle then points the autostart entry at the AppImage itself.
On systems without FUSE, extract once with `--appimage-extract` and run
`squashfs-root/AppRun`.

**If nothing opens:** run it from a terminal to see the error. Common causes:

- the polkit prompt was cancelled or never appeared — approve the
  authentication dialog, or run `sudo strix-fans` from a terminal
- no FUSE support — use `--appimage-extract` as above
- a stale `~/qt6` prefix leaking into `LD_LIBRARY_PATH` — `unset LD_LIBRARY_PATH`
  before launching, since the AppImage ships its own Qt

## Development

```sh
cd build && ctest --output-on-failure      # backend unit tests
./build/strix-fans --screenshot out.png    # offscreen render (no display needed)
```

`--screenshot` forces `QT_QPA_PLATFORM=offscreen`, polls once and saves the window
to a PNG. Point `STRIXFANS_SYSFS` at a fake sysfs tree to try it without hardware:

```sh
mkdir -p /tmp/sys/temp1 /tmp/sys/apu /tmp/sys/fan1
echo 62 > /tmp/sys/temp1/temp; echo 38 > /tmp/sys/temp1/min; echo 84 > /tmp/sys/temp1/max
echo balanced > /tmp/sys/apu/power_mode
echo curve > /tmp/sys/fan1/mode; echo 1 > /tmp/sys/fan1/level; echo 2450 > /tmp/sys/fan1/rpm
echo 60,70,83,95,97 > /tmp/sys/fan1/rampup_curve; echo 40,50,80,94,96 > /tmp/sys/fan1/rampdown_curve
STRIXFANS_SYSFS=/tmp/sys ./build/strix-fans --screenshot /tmp/shot.png
```

## Layout of the UI

| area    | contents |
|---------|----------|
| header  | identity, driver status pill, theme toggle, settings menu (autostart) |
| sidebar | CPU temperature + sparkline, APU power mode, fan list with RPM/mode badges |
| main    | selected fan: mode switch + curve editor / fixed-duty slider / auto info |
| footer  | poll interval, reset to defaults, load/save profile |

## Source layout

```
src/main.cpp        entry point, pkexec relaunch, --screenshot
src/backend.*       sysfs read/write, debounced curve writes
src/curvewidget.*   draggable ramp-up/ramp-down curve editor
src/mainwindow.*    window layout (sidebar / views / footer)
src/theme.*         light/dark palettes + QSS
src/autostart.*     launch-at-login .desktop entry
src/profile.*       JSON profile save/load
tests/              ctest unit tests (backend)
mockups/            approved HTML mockups + renders
```

## Notes on the EC interface

- `fanN/mode` ∈ `auto|fixed|curve`; `fanN/level` 0–5 (20% steps)
- `fanN/rampup_curve`, `fanN/rampdown_curve`: 5 °C thresholds for levels 1–5,
  e.g. `60,70,83,95,97`; the editor enforces strictly increasing values in 30–100 °C
  (reset-to-defaults writes the driver's factory curves, which may start below 30)
- `apu/power_mode` ∈ `quiet|balanced|performance`
- Curve edits are coalesced (0.4 s) and flushed on drag release, mirroring the
  upstream Python GUI's debounce behavior