# Strix Fans

A modern, minimal Qt application for the [ec_su_axb35](https://github.com/cmetz/ec-su_axb35-linux)
embedded-controller driver on Sixunited AXB35-02 boards (GMKtec EVO-X2, Bosgame M5,
Corsair AI Workstation 300, …), i.e. Strix Halo mini PCs.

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
- Python 3.10+ and [PySide6](https://pypi.org/project/PySide6/) (Qt 6)
- root privileges to *write* the sysfs knobs (reads work unprivileged)

## AppImage

A self-contained AppImage (bundled CPython + PySide6, ~105 MB) can be built with
`./build-appimage.sh` (no root needed; downloads tools into /tmp cache) and lands in
`dist/Strix-Fans-x86_64.AppImage`.

```sh
./build-appimage.sh
chmod +x dist/Strix-Fans-x86_64.AppImage
./dist/Strix-Fans-x86_64.AppImage
```

Running it as a normal user triggers the same pkexec elevation as the venv run, and
the in-app **Launch at login** toggle then points the autostart entry at the AppImage
itself. On systems without FUSE, extract once with `--appimage-extract` and run
`squashfs-root/AppRun`.

## Run

```sh
python3 -m venv .venv
.venv/bin/pip install PySide6
.venv/bin/python -m strixfans        # or ./bin/strix-fans
```

The app needs root to write to the EC. If started as a normal user it relaunches
itself through `pkexec` (graphical sudo prompt); if `pkexec` is unavailable, run it
directly with `sudo strix-fans`.

Optional system-wide launcher (also what the autostart entry prefers):

```sh
sudo install -m 755 bin/strix-fans /usr/local/bin/strix-fans
```

### Launch at login / boot

Gear menu (⚙) → **Launch at login** writes
`~/.config/autostart/strix-fans.desktop`. On machines that log in automatically at
boot this gives startup-on-boot; the session entry runs unprivileged and the app
elevates via pkexec as above.

## Development

```sh
.venv/bin/python -m pytest tests/ -q      # unit + offscreen UI smoke tests
.venv/bin/python dev/screenshot.py dark curve   # render UI offscreen to dev/shots/
```

`dev/screenshot.py` runs the real Qt UI against a fake sysfs tree
(`tests/fakesysfs.py`) with `QT_QPA_PLATFORM=offscreen`, so the layout can be
checked without hardware or a display.

## Layout of the UI

| area    | contents |
|---------|----------|
| header  | identity, driver status pill, theme toggle, settings menu (autostart) |
| sidebar | CPU temperature + sparkline, APU power mode, fan list with RPM/mode badges |
| main    | selected fan: mode switch + curve editor / fixed-duty slider / auto info |
| footer  | poll interval, reset to defaults, load/save profile |

## Notes on the EC interface

- `fanN/mode` ∈ `auto|fixed|curve`; `fanN/level` 0–5 (20% steps)
- `fanN/rampup_curve`, `fanN/rampdown_curve`: 5 °C thresholds for levels 1–5,
  e.g. `60,70,83,95,97`; the editor enforces strictly increasing values in 30–100 °C
  (reset-to-defaults writes the driver's factory curves, which may start below 30)
- `apu/power_mode` ∈ `quiet|balanced|performance`
- Curve edits are coalesced (0.4 s) and flushed on drag release, mirroring the
  upstream Python GUI's debounce behavior