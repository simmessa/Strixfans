# Strix Fans — UI mockups

Static HTML mockups for the planned Qt application that manages fans,
curves and APU power modes exposed by the `ec_su_axb35` kernel driver
(`/sys/class/ec_su_axb35/*`).

## Viewing

Open `index.html` in a browser, or via query params:

- `?theme=light|dark`
- `?view=curve|fixed|auto` — the three per-fan control views

Rendered screenshots (1200×780):

| view    | light                          | dark                           |
|---------|--------------------------------|--------------------------------|
| curve   | `light-curve.png`              | `dark-curve.png`               |
| fixed   | `light-fixed.png`              | `dark-fixed.png`               |
| auto    | `light-auto.png`               | `dark-auto.png`                |

Re-render with:

```sh
chromium-browser --headless=new --no-sandbox --disable-gpu --hide-scrollbars \
  --window-size=1200,780 --screenshot=light-curve.png "file://$PWD/index.html?theme=light&view=curve"
```

## Layout

- **Header** — app identity, driver status pill, theme toggle, settings.
- **Sidebar**
  - CPU temperature (temp1) with min/max and a history sparkline.
  - APU power mode segmented control (quiet / balanced / performance) → `apu/power_mode`.
  - Fan list (fan1–fan3) with live RPM, mode badge, selection.
- **Main** — selected fan: mode segmented control (auto / fixed / curve) and
  one of three views:
  - *Curve*: temperature→duty chart with ramp-up (solid) and ramp-down
    (dashed) curves, draggable level points, live operating-point marker.
    Maps to `rampup_curve` / `rampdown_curve` (5 °C thresholds each).
  - *Fixed*: large duty slider, 0–100 % in 20 % steps → `level` (0–5).
  - *Auto*: read-only info about EC-controlled operation.
- **Footer** — poll interval, reset to defaults, load/save profile
  (JSON, compatible in spirit with `/etc/ec-fan-control.json`).

## Design tokens

Light: bg `#f3f4f6`, panel `#fff`, border `#e5e7eb`, accent `#5457d6`.
Dark: bg `#0d0f13`, panel `#15181e`, border `#262b35`, accent `#8b8ef8`.
Rounded 9–16 px radii, 1 px borders, subtle shadows, system UI font.
## Benchmark view (planned)

`benchmark.html` (`?theme=light|dark&state=idle|running`) — a CPU heat-soak
benchmark: load every core with a deterministic kernel for a chosen
duration (30/60/120 s) while recording CPU temperature at 1 Hz.

- Reachable via a **Benchmark** tab button in the top bar (next to Fans)
- Controls: duration segment + Start / Stop
- Live graph: temperature (°C) vs elapsed seconds, accent line with the
  current sample as a dot; "recording" indicator while running
- **Save image** button exports the graph as a PNG (disabled until a run
  has data)
- Stats row: Current / Max / Average / Elapsed
- Idle state shows an empty graph card with a hint; results stay in the
  session (no persistence planned yet)

Renders: `benchmark-idle-{light,dark}.png`, `benchmark-running-{light,dark}.png`.

## GPU benchmark view (planned)

`gpu-benchmark.html` (`?theme=light|dark&state=idle|running`) — a companion
GPU heat-soak benchmark with a CPU/GPU mode segment in the Benchmark header.

- Fixed 30/60/120 s runs with Start GPU benchmark / Stop controls
- Live graph with GPU temperature (°C) and GPU utilization (%) on separate
  axes, sampled at 1 Hz while a deterministic GPU compute workload runs
- Stats row: GPU Current / Max / Average / Busy / Elapsed
- Save image and Save HTML buttons, matching the CPU benchmark exports
- Idle state explains that results remain session-only
- The mockup does not prescribe the GPU load engine; that technical choice
  still needs approval before implementation

Renders: `gpu-benchmark-idle-{light,dark}.png`,
`gpu-benchmark-running-{light,dark}.png`.
