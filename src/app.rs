//! egui frontend mirroring the approved mockups: sidebar with temperature
//! sparkline, power-mode control and fan list; main pane with the auto /
//! fixed / curve views of the selected fan.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, Id, Rect, Sense, Stroke, Ui, Vec2};

use crate::autostart;
use crate::backend::{Backend, Snapshot, FAN_NAMES, LEVEL_PCT, MODES, POWER_MODES};
use crate::bench::{self, BenchRun, GpuBenchRun, DURATIONS};
use crate::profile::{self, FanProfile, Profile};
use crate::theme::{self, Palette};

const TEMP_LO: i32 = 20;
const TEMP_HI: i32 = 100;
const POLL: Duration = Duration::from_millis(1000);

const POWER_DESC: [&str; 4] = [
    "",
    "Balances noise and thermals for everyday use",
    "Higher sustained clocks, medium fan noise",
    "Maximum cooling headroom, louder fans",
];

/// Strix Halo sustained power targets per mode (approximate, board-dependent).
const POWER_WATTS: [&str; 3] = ["55W", "85W", "120W"];
const POWER_BOOST: [&str; 3] = [
    "Quiet: sustained ≈55W, fast boost ≈100W",
    "Balanced: sustained ≈85W, boost ≈120W",
    "Performance: sustained ≈120W, peak ≈140W",
];

pub struct MyApp {
    backend: Backend,
    dark: bool,
    sel: usize,
    snap: Option<Snapshot>,
    hist: VecDeque<i32>,
    gpu_hist: VecDeque<i32>,
    load_hist: VecDeque<f32>,
    last_poll: Instant,
    status: String,
    status_err: bool,
    profile_name: String,
    autostart_on: bool,
    /// locally edited curves for the selected fan, synced from sysfs when
    /// no debounced write is pending
    ups: [Vec<i32>; 3],
    downs: [Vec<i32>; 3],
    curves_loaded: [bool; 3],
    show_bench: bool,
    bench_dur_idx: usize,
    bench_gpu: bool,
    bench: Option<BenchRun>,
    gpu_bench: Option<GpuBenchRun>,
    /// last power mode pushed to the tray icon
    last_tray_mode: String,
}

/// Sparkline colour: green while cool, amber in the middle, red at 100 °C.
fn temp_line_color(t: f32) -> Color32 {
    let lerp = |a: Color32, b: Color32, k: f32| Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * k) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * k) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * k) as u8,
    );
    let green = Color32::from_rgb(76, 175, 80);
    let amber = Color32::from_rgb(245, 158, 11);
    let red = Color32::from_rgb(220, 38, 38);
    let f = ((t - 40.0) / 60.0).clamp(0.0, 1.0);
    if f < 0.5 {
        lerp(green, amber, f * 2.0)
    } else {
        lerp(amber, red, (f - 0.5) * 2.0)
    }
}

/// A sidebar graph card whose plot area is exactly square. The header
/// shows the label and current value; the plot gets a grid and a
/// per-segment coloured line.
fn square_graph_card<F>(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    value: String,
    values: &[f32],
    y_min: f32,
    y_max: f32,
    color: F,
) where
    F: Fn(f32) -> Color32,
{
    let width = ui.available_width();
    let side = (width - 28.0).max(40.0);
    let height = 44.0 + side + 14.0;
    let (card_rect, _) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter()
        .rect_filled(card_rect, egui::Rounding::same(10), p.panel2);
    ui.painter().text(
        egui::pos2(card_rect.left() + 14.0, card_rect.top() + 12.0),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::proportional(11.0),
        p.faint,
    );
    ui.painter().text(
        egui::pos2(card_rect.right() - 14.0, card_rect.top() + 8.0),
        egui::Align2::RIGHT_TOP,
        value,
        egui::FontId::proportional(20.0),
        p.text,
    );

    let plot = Rect::from_min_size(
        egui::pos2(card_rect.left() + 14.0, card_rect.top() + 44.0),
        Vec2::new(side, side),
    );
    for i in 0..=4 {
        let y = plot.top() + plot.height() * i as f32 / 4.0;
        ui.painter().line(
            vec![egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            Stroke::new(1.0, p.border),
        );
        let v = y_max - (y_max - y_min) * i as f32 / 4.0;
        ui.painter().text(
            egui::pos2(plot.left() + 4.0, y + 2.0),
            egui::Align2::LEFT_TOP,
            format!("{:.0}", v),
            egui::FontId::proportional(9.0),
            p.faint,
        );
    }
    if values.len() < 2 {
        ui.painter().text(
            plot.center(),
            egui::Align2::CENTER_CENTER,
            "waiting for samples…",
            egui::FontId::proportional(11.0),
            p.faint,
        );
        return;
    }
    let span = (y_max - y_min).max(0.001);
    let n = values.len();
    let pts: Vec<egui::Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = plot.left() + plot.width() * i as f32 / (n - 1) as f32;
            let k = ((v - y_min) / span).clamp(0.0, 1.0);
            egui::pos2(x, plot.bottom() - plot.height() * k)
        })
        .collect();
    for (i, seg) in pts.windows(2).enumerate() {
        let avg = (values[i] + values[i + 1]) / 2.0;
        ui.painter().add(egui::Shape::line_segment(
            [seg[0], seg[1]],
            egui::Stroke::new(1.8, color(avg)),
        ));
    }
    if let Some(last) = pts.last() {
        ui.painter()
            .circle_filled(*last, 3.0, color(values[values.len() - 1]));
    }
}

fn rgb32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn point_segment_distance(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-6 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn mode_color(p: &Palette, mode: &str) -> (Color32, Color32) {
    match mode {
        "curve" => (p.accent, p.accent_soft),
        "fixed" => (p.amber, p.amber.linear_multiply(0.18)),
        _ => (p.green, p.green.linear_multiply(0.18)),
    }
}

fn cap(s: &str) -> String {
    let mut it = s.chars();
    match it.next() {
        Some(f) => f.to_uppercase().collect::<String>() + it.as_str(),
        None => String::new(),
    }
}

impl MyApp {
    pub fn new() -> Self {
        let home = autostart::home();
        // env vars win, else follow the desktop's color scheme
        let dark = if std::env::var_os("STRIXFANS_DARK").is_some() {
            true
        } else if std::env::var_os("STRIXFANS_LIGHT").is_some() {
            false
        } else {
            theme::system_dark().unwrap_or(false)
        };
        MyApp {
            backend: Backend::new(),
            dark,
            sel: 0,
            snap: None,
            hist: VecDeque::new(),
            gpu_hist: VecDeque::new(),
            load_hist: VecDeque::new(),
            last_poll: Instant::now() - POLL,
            status: String::new(),
            status_err: false,
            profile_name: "profile".into(),
            autostart_on: autostart::is_installed(&home),
            ups: [
                vec![60, 70, 83, 95, 97],
                vec![60, 70, 83, 95, 97],
                vec![20, 60, 83, 95, 97],
            ],
            downs: [
                vec![40, 50, 80, 94, 96],
                vec![40, 50, 80, 94, 96],
                vec![0, 50, 80, 94, 96],
            ],
            curves_loaded: [false; 3],
            show_bench: false,
            bench_dur_idx: 1,
            bench_gpu: false,
            bench: None,
            gpu_bench: None,
            last_tray_mode: String::new(),
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, err: bool) {
        self.status = msg.into();
        self.status_err = err;
    }

    fn stop_active_benchmarks(&self) {
        if let Some(run) = &self.bench {
            run.stop();
        }
        if let Some(run) = &self.gpu_bench {
            run.stop();
        }
    }

    fn bench_mode_selector(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            for (label, gpu) in [("CPU", false), ("GPU", true)] {
                let selected = self.bench_gpu == gpu;
                let button = egui::Button::new(
                    egui::RichText::new(label)
                        .size(11.0)
                        .strong()
                        .color(if selected { p.on_accent } else { p.text }),
                )
                .fill(if selected { p.accent } else { p.panel2 })
                .corner_radius(egui::Rounding::same(8))
                .small();
                if ui.add(button).clicked() && self.bench_gpu != gpu {
                    self.stop_active_benchmarks();
                    self.bench_gpu = gpu;
                }
            }
        });
    }

    fn poll(&mut self) {
        match self.backend.snapshot() {
            Ok(s) => {
                self.hist.push_back(s.temp);
                if self.hist.len() > 60 {
                    self.hist.pop_front();
                }
                self.snap = Some(s);
                self.set_status("", false);
            }
            Err(e) => {
                self.snap = None;
                self.set_status(format!("{}", e), true);
            }
        }
        if let Some(load) = bench::system_load() {
            self.load_hist.push_back(load);
            if self.load_hist.len() > 60 {
                self.load_hist.pop_front();
            }
        }
        if let Some(gpu) = crate::backend::read_gpu_temp() {
            self.gpu_hist.push_back(gpu);
            if self.gpu_hist.len() > 60 {
                self.gpu_hist.pop_front();
            }
        }
        for f in 0..3 {
            if !self.curves_loaded[f] && !self.backend.has_pending(f) {
                self.load_curves_for(f);
            }
        }
    }

    fn load_curves_for(&mut self, f: usize) {
        self.ups[f] = self
            .backend
            .read_curve(f, "rampup")
            .unwrap_or_else(|_| self.ups[f].clone());
        self.downs[f] = self
            .backend
            .read_curve(f, "rampdown")
            .unwrap_or_else(|_| self.downs[f].clone());
        self.curves_loaded[f] = true;
    }

    /// Default benchmark filename stem: power mode plus local date/time in
    /// yyyy-mm-dd_hh:mm format (colons are valid in Linux filenames).
    fn benchmark_file_stem(&self) -> String {
        self.benchmark_file_stem_for(false)
    }

    fn gpu_benchmark_file_stem(&self) -> String {
        self.benchmark_file_stem_for(true)
    }

    fn benchmark_file_stem_for(&self, gpu: bool) -> String {
        let power = self
            .snap
            .as_ref()
            .map(|s| s.power.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".into());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as libc::time_t)
            .unwrap_or(0);
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe {
            libc::localtime_r(&now, &mut tm);
        }
        let prefix = if gpu {
            "strix-fans-gpu-benchmark"
        } else {
            "strix-fans-benchmark"
        };
        format!(
            "{}-{}-{:04}-{:02}-{:02}_{:02}:{:02}",
            prefix,
            power,
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min
        )
    }

    fn profile_path(&self) -> PathBuf {
        autostart::home()
            .join(".config/strix-fans")
            .join(format!("{}.json", self.profile_name.trim()))
    }

    fn save_profile(&mut self) {
        let mut fans = Vec::new();
        for f in 0..3 {
            let up = self
                .backend
                .read_curve(f, "rampup")
                .unwrap_or_else(|_| self.ups[f].clone());
            let down = self
                .backend
                .read_curve(f, "rampdown")
                .unwrap_or_else(|_| self.downs[f].clone());
            fans.push(FanProfile { rampup: up, rampdown: down });
        }
        let power = self.snap.as_ref().map(|s| s.power.clone()).unwrap_or_default();
        let p = Profile { power, fans };
        match profile::save(&self.profile_path(), &p) {
            Ok(()) => self.set_status(format!("saved {}", self.profile_path().display()), false),
            Err(e) => self.set_status(format!("{}", e), true),
        }
    }

    fn load_profile(&mut self) {
        let path = self.profile_path();
        let p = match profile::load(&path) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(format!("{}", e), true);
                return;
            }
        };
        for (f, fp) in p.fans.iter().enumerate().take(3) {
            let lo = if f == 2 { 0 } else { 30 };
            let _ = self.backend.set_curve(f, "rampup", &fp.rampup, lo);
            let _ = self.backend.set_curve(f, "rampdown", &fp.rampdown, lo);
        }
        if !p.power.is_empty() {
            let _ = self.backend.set_power_mode(&p.power);
        }
        self.curves_loaded = [false; 3];
        self.poll();
        self.set_status(format!("loaded {}", path.display()), false);
    }

    fn reset_defaults(&mut self) {
        let up = [[60i32, 70, 83, 95, 97], [60, 70, 83, 95, 97], [20, 60, 83, 95, 97]];
        let down = [[40i32, 50, 80, 94, 96], [40, 50, 80, 94, 96], [0, 50, 80, 94, 96]];
        for f in 0..3 {
            let _ = self.backend.set_curve(f, "rampup", &up[f], 0);
            let _ = self.backend.set_curve(f, "rampdown", &down[f], 0);
        }
        self.curves_loaded = [false; 3];
        self.poll();
        self.set_status("restored driver default curves", false);
    }

    // ---------------------------------------------------------------- UI

}

impl eframe::App for MyApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.set_visuals(theme::visuals(self.dark));
        let p = theme::palette(self.dark);

        if self.last_poll.elapsed() >= POLL {
            self.last_poll = Instant::now();
            self.poll();
        }
        // keep the tray fan icon in sync with the active power mode
        if let Some(mode) = self.snap.as_ref().map(|s| s.power.clone()) {
            if mode != self.last_tray_mode {
                self.last_tray_mode = mode.clone();
                crate::set_tray_mode(&mode);
            }
        }
        if let Some(r) = &mut self.bench {
            if r.finished() {
                r.join();
            }
        }
        if let Some(r) = &mut self.gpu_bench {
            if r.finished() {
                r.join();
            }
        }
        let errs = self.backend.flush_due();
        if !errs.is_empty() {
            self.set_status(format!("{}", errs[0]), true);
        }
        ctx.request_repaint_after(Duration::from_millis(200));

        self.top_bar(ctx, &p);
        egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(292.0)
            .show(ctx, |ui| self.sidebar(ui, &p));
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.show_bench {
                self.bench_view(ui, &p);
            } else {
                self.center(ui, &p);
            }
        });
    }
}

impl MyApp {
    fn top_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::new().fill(p.panel).inner_margin(8.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
                    ui.painter().rect_filled(rect, egui::Rounding::same(6), p.accent);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "F",
                        egui::FontId::proportional(13.0),
                        p.on_accent,
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Strix Fans")
                            .size(15.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.add_space(12.0);
                    let tab = |ui: &mut Ui, label: &str, on: bool, p: &Palette| {
                        ui.add(
                            egui::Button::new(
                                    egui::RichText::new(label)
                                        .size(12.0)
                                        .strong()
                                        .color(if on { p.on_accent } else { p.text }),
                                )
                                .fill(if on { p.accent } else { p.panel2 })
                                .corner_radius(egui::Rounding::same(8))
                                .small(),
                        )
                    };
                    if tab(ui, "Benchmark", self.show_bench, p).clicked() {
                        self.show_bench = true;
                    }
                    if tab(ui, "Fans", !self.show_bench, p).clicked() {
                        self.show_bench = false;
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(10.0)
                            .color(p.faint),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.status.is_empty() {
                            ui.label(
                                egui::RichText::new(&self.status)
                                    .size(12.0)
                                    .color(if self.status_err { p.amber } else { p.faint }),
                            );
                        }
                        if ui
                            .add(
                                egui::Button::new(if self.dark { "Light theme" } else { "Dark theme" })
                                    .small(),
                            )
                            .clicked()
                        {
                            self.dark = !self.dark;
                        }
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("profile").size(12.0).color(p.faint));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.profile_name)
                                .desired_width(90.0)
                                .hint_text("name"),
                        );
                        if ui.add(egui::Button::new("Save").small()).clicked() {
                            self.save_profile();
                        }
                        if ui.add(egui::Button::new("Load").small()).clicked() {
                            self.load_profile();
                        }
                        if ui
                            .add(egui::Button::new("Defaults").small())
                            .on_hover_text("restore driver default curves")
                            .clicked()
                        {
                            self.reset_defaults();
                        }
                        let home = autostart::home();
                        let r = ui.checkbox(&mut self.autostart_on, "at login");
                        if r.changed() {
                            let res = if self.autostart_on {
                                autostart::install(&home)
                            } else {
                                autostart::remove(&home)
                            };
                            match res {
                                Ok(()) => self.set_status("autostart updated", false),
                                Err(e) => self.set_status(format!("{}", e), true),
                            }
                        }
                    });
                });
            });
    }

    fn sidebar(&mut self, ui: &mut Ui, p: &Palette) {
        // the square graphs are tall; keep power mode and fans reachable
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.sidebar_contents(ui, p));
    }

    fn sidebar_contents(&mut self, ui: &mut Ui, p: &Palette) {
        ui.add_space(6.0);
        let temp_values: Vec<f32> = self.hist.iter().map(|v| *v as f32).collect();
        let gpu_values: Vec<f32> = self.gpu_hist.iter().map(|v| *v as f32).collect();
        let load_values: Vec<f32> = self.load_hist.iter().copied().collect();
        let temp_value = self
            .snap
            .as_ref()
            .map(|s| format!("{}°C", s.temp))
            .unwrap_or_else(|| "—".into());
        let gpu_value = gpu_values
            .last()
            .map(|v| format!("{}°C", *v as i32))
            .unwrap_or_else(|| "—".into());
        let load_value = load_values
            .last()
            .map(|v| format!("{:.1}", v))
            .unwrap_or_else(|| "—".into());
        square_graph_card(
            ui,
            p,
            "CPU temperature",
            temp_value,
            &temp_values,
            TEMP_LO as f32,
            TEMP_HI as f32,
            temp_line_color,
        );
        ui.add_space(10.0);
        square_graph_card(
            ui,
            p,
            "GPU temperature",
            gpu_value,
            &gpu_values,
            TEMP_LO as f32,
            TEMP_HI as f32,
            temp_line_color,
        );
        ui.add_space(10.0);
        let lmax = load_values
            .iter()
            .copied()
            .fold(4.0f32, |m, v| m.max(v * 1.25))
            .max(4.0);
        square_graph_card(
            ui,
            p,
            "System load",
            load_value,
            &load_values,
            0.0,
            lmax,
            |_| p.green,
        );

        ui.add_space(14.0);
        ui.label(egui::RichText::new("Power mode").size(12.0).color(p.faint));
        ui.add_space(4.0);
        let cur_power = self.snap.as_ref().map(|s| s.power.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            for (i, m) in POWER_MODES.iter().enumerate() {
                let sel = cur_power == *m;
                ui.vertical(|ui| {
                    let btn = egui::Button::new(
                            egui::RichText::new(cap(m))
                                .size(12.0)
                                .color(if sel { p.on_accent } else { p.text }),
                        )
                        .fill(if sel { p.accent } else { p.panel2 })
                        .corner_radius(egui::Rounding::same(6));
                    if ui
                        .add(btn)
                        .on_hover_text(POWER_BOOST[i])
                        .clicked()
                    {
                        if let Err(e) = self.backend.set_power_mode(m) {
                            self.set_status(format!("{}", e), true);
                        }
                        self.poll();
                    }
                    // sustained target wattage under each mode
                    ui.label(
                        egui::RichText::new(POWER_WATTS[i])
                            .size(10.0)
                            .color(if sel { p.accent } else { p.faint }),
                    );
                });
                if i < 2 {
                    ui.add_space(8.0);
                }
            }
        });
        let idx = POWER_MODES.iter().position(|m| *m == cur_power).unwrap_or(0);
        ui.label(
            egui::RichText::new(POWER_DESC[idx])
                .size(11.0)
                .color(p.faint),
        );

        ui.add_space(14.0);
        ui.label(egui::RichText::new("Fans").size(12.0).color(p.faint));
        ui.add_space(4.0);
        let rows: [(i32, String); 3] = match &self.snap {
            Some(s) => [
                (s.fans[0].rpm, s.fans[0].mode.clone()),
                (s.fans[1].rpm, s.fans[1].mode.clone()),
                (s.fans[2].rpm, s.fans[2].mode.clone()),
            ],
            None => [(0, String::new()), (0, String::new()), (0, String::new())],
        };
        for (i, (rpm, mode)) in rows.into_iter().enumerate() {
            self.fan_row(ui, i, rpm, &mode, p);
        }
    }

    fn fan_row(&mut self, ui: &mut Ui, i: usize, rpm: i32, mode: &str, p: &Palette) {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 50.0), Sense::click());
        let selected = self.sel == i;
        let bg = if selected { p.accent_soft } else { p.panel };
        ui.painter()
            .rect_filled(rect, egui::Rounding::same(10), bg);
        ui.painter().rect_stroke(
            rect,
            egui::Rounding::same(10),
            Stroke::new(1.0, if selected { p.accent } else { p.border }),
            egui::StrokeKind::Middle,
        );
        let name = FAN_NAMES[i];
        let mode = if mode.is_empty() { "?" } else { mode };
        ui.painter().text(
            egui::pos2(rect.left() + 12.0, rect.top() + 10.0),
            egui::Align2::LEFT_TOP,
            name,
            egui::FontId::proportional(13.0),
            p.text,
        );
        ui.painter().text(
            egui::pos2(rect.right() - 12.0, rect.top() + 10.0),
            egui::Align2::RIGHT_TOP,
            format!("{} RPM", rpm),
            egui::FontId::proportional(13.0),
            p.faint,
        );
        let (fg, bg2) = mode_color(p, mode);
        let badge = Rect::from_min_size(
            egui::pos2(rect.left() + 12.0, rect.top() + 30.0),
            Vec2::new(52.0, 16.0),
        );
        ui.painter()
            .rect_filled(badge, egui::Rounding::same(8), bg2);
        ui.painter().text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            cap(mode),
            egui::FontId::proportional(10.0),
            fg,
        );
        if resp.clicked() {
            self.sel = i;
            self.poll();
        }
    }

    fn center(&mut self, ui: &mut Ui, p: &Palette) {
        // all fans are configurable here, in driver order, without
        // switching the sidebar selection
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for fan in 0..3 {
                    let mode = self
                        .snap
                        .as_ref()
                        .map(|s| s.fans[fan].mode.clone())
                        .unwrap_or_default();
                    let frame = egui::Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(egui::Rounding::same(14))
                        .inner_margin(12.0);
                    frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(FAN_NAMES[fan])
                                    .size(18.0)
                                    .strong()
                                    .color(p.text),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    for m in MODES.iter().rev() {
                                        let selected = mode == *m;
                                        let btn = egui::Button::new(
                                            egui::RichText::new(cap(m))
                                                .size(12.0)
                                                .color(if selected { p.on_accent } else { p.text }),
                                        )
                                        .fill(if selected { p.accent } else { p.panel2 })
                                        .corner_radius(egui::Rounding::same(6));
                                        if ui.add(btn).clicked() {
                                            if let Err(e) = self.backend.set_mode(fan, m) {
                                                self.set_status(format!("{}", e), true);
                                            }
                                            self.poll();
                                        }
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);
                        match mode.as_str() {
                            "curve" => self.curve_view(ui, p, fan),
                            "fixed" => self.fixed_view(ui, p, fan),
                            _ => self.auto_view(ui, p, fan),
                        }
                    });
                    ui.add_space(10.0);
                }
            });
    }

    /// Heat-soak benchmark view: duration + start/stop, live temperature
    /// graph, stats and PNG export.
    fn bench_view(&mut self, ui: &mut Ui, p: &Palette) {
        if self.bench_gpu {
            self.gpu_bench_view(ui, p);
        } else {
            self.cpu_bench_view(ui, p);
        }
    }

    fn cpu_bench_view(&mut self, ui: &mut Ui, p: &Palette) {
        let running = self
            .bench
            .as_ref()
            .map(|r| !r.finished())
            .unwrap_or(false);
        let samples = self
            .bench
            .as_ref()
            .map(|r| r.samples())
            .unwrap_or_default();

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Benchmark")
                        .size(18.0)
                        .strong()
                        .color(p.text),
                );
                let sub = if running {
                    "Running — loading all cores…"
                } else if samples.is_empty() {
                    "Heat-soak test: load every core, record CPU temperature."
                } else {
                    "Last run — export the graph or start a new one."
                };
                ui.label(egui::RichText::new(sub).size(12.0).color(p.faint));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if running {
                    if ui
                        .add(
                            egui::Button::new(
                                    egui::RichText::new("Stop").size(12.0).strong().color(p.amber),
                                )
                                .fill(p.panel2)
                                .corner_radius(egui::Rounding::same(8))
                                .small(),
                        )
                        .clicked()
                    {
                        if let Some(r) = &mut self.bench {
                            r.stop();
                        }
                    }
                } else if ui
                    .add(
                        egui::Button::new(
                                egui::RichText::new("Start benchmark")
                                    .size(12.0)
                                    .strong()
                                    .color(p.on_accent),
                            )
                            .fill(p.accent)
                            .corner_radius(egui::Rounding::same(8))
                            .small(),
                    )
                    .clicked()
                {
                    self.stop_active_benchmarks();
                    self.bench = Some(BenchRun::start(
                        Duration::from_secs(DURATIONS[self.bench_dur_idx]),
                        None,
                    ));
                }
                ui.add_space(10.0);
                let mut clicked = None;
                ui.horizontal(|ui| {
                    for (i, d) in DURATIONS.iter().enumerate() {
                        let sel = i == self.bench_dur_idx;
                        let btn = egui::Button::new(
                                egui::RichText::new(format!("{}s", d))
                                    .size(12.0)
                                    .color(if sel { p.text } else { p.faint }),
                            )
                            .fill(if sel { p.panel } else { p.panel2 })
                            .corner_radius(egui::Rounding::same(8))
                            .small();
                        let btn = if running { btn.sense(Sense::hover()) } else { btn };
                        if ui.add(btn).clicked() {
                            clicked = Some(i);
                        }
                    }
                });
                if let Some(i) = clicked {
                    self.bench_dur_idx = i;
                }
                ui.add_space(10.0);
                self.bench_mode_selector(ui, p);
            });
        });
        ui.add_space(10.0);

        // graph card
        let frame = egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(egui::Rounding::same(14))
            .inner_margin(12.0);
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Benchmark made with Strix Fans version v{}",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(11.0)
                    .color(p.faint),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(16.0, 10.0), Sense::hover());
                        ui.painter()
                            .circle_filled(rect.center(), 4.0, p.amber);
                        ui.label(egui::RichText::new("recording").size(11.0).color(p.amber));
                        ui.add_space(8.0);
                    }
                    let mut btn = egui::Button::new(
                            egui::RichText::new("Save image").size(11.0).color(p.text),
                        )
                        .fill(p.panel2)
                        .corner_radius(egui::Rounding::same(8))
                        .small();
                    if samples.is_empty() {
                        btn = btn.sense(Sense::hover());
                    }
                    if ui.add(btn).clicked() && !samples.is_empty() {
                        let name = format!("{}.png", self.benchmark_file_stem());
                        match rfd::FileDialog::new()
                            .set_file_name(name)
                            .add_filter("PNG image", &["png"])
                            .save_file()
                        {
                            Some(path) => match bench::save_png_to(
                                &samples,
                                DURATIONS[self.bench_dur_idx],
                                p,
                                &path,
                            ) {
                                Ok(()) => {
                                    self.set_status(format!("saved {}", path.display()), false)
                                }
                                Err(e) => self.set_status(e, true),
                            },
                            None => self.set_status("save cancelled".to_string(), false),
                        }
                    }
                    ui.add_space(8.0);
                    let mut html_btn = egui::Button::new(
                            egui::RichText::new("Save HTML").size(11.0).color(p.text),
                        )
                        .fill(p.panel2)
                        .corner_radius(egui::Rounding::same(8))
                        .small();
                    if samples.is_empty() {
                        html_btn = html_btn.sense(Sense::hover());
                    }
                    if ui.add(html_btn).clicked() && !samples.is_empty() {
                        let name = format!("{}.html", self.benchmark_file_stem());
                        match rfd::FileDialog::new()
                            .set_file_name(name)
                            .add_filter("HTML", &["html"])
                            .save_file()
                        {
                            Some(path) => match bench::save_html_to(
                                &samples,
                                DURATIONS[self.bench_dur_idx],
                                p,
                                &path,
                            ) {
                                Ok(()) => {
                                    self.set_status(format!("saved {}", path.display()), false)
                                }
                                Err(e) => self.set_status(e, true),
                            },
                            None => self.set_status("save cancelled".to_string(), false),
                        }
                    }
                });
            });
            ui.add_space(4.0);
            // every line is labelled with its series and unit
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    p.accent,
                    egui::RichText::new("CPU temp °C").size(10.0),
                );
                ui.colored_label(
                    rgb32(bench::GPU_RGB),
                    egui::RichText::new("GPU temp °C").size(10.0),
                );
                for i in 0..3 {
                    ui.colored_label(
                        rgb32(bench::FAN_RGB[i]),
                        egui::RichText::new(format!("{} RPM", FAN_NAMES[i])).size(10.0),
                    );
                }
                ui.colored_label(p.green, egui::RichText::new("Load").size(10.0));
            });
            ui.add_space(6.0);

            let h = ui.available_height().max(160.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
            let left = rect.left() + 44.0;
            let right = rect.right() - 110.0;
            let load_axis = right + 56.0;
            let top = rect.top() + 10.0;
            let bottom = rect.bottom() - 24.0;
            let dur = DURATIONS[self.bench_dur_idx].max(1) as f32;
            if samples.len() < 2 {
                ui.painter().text(
                    egui::pos2(rect.center().x, rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    if running { "waiting for samples…" } else { "No run yet." },
                    egui::FontId::proportional(12.0),
                    p.faint,
                );
            } else {
                let mut temps: Vec<i32> = samples.iter().map(|s| s.cpu_temp).collect();
                temps.extend(samples.iter().filter_map(|s| s.gpu_temp));
                let tmin = *temps.iter().min().unwrap_or(&0);
                let tmax = *temps.iter().max().unwrap_or(&100);
                let y_lo = (tmin - 5).max(0);
                let y_hi = (tmax + 5).max(y_lo + 10);
                let lmax = bench::load_scale(&samples);
                let rpm_max = samples
                    .iter()
                    .flat_map(|s| s.fan_rpm.iter().copied())
                    .fold(0i32, |a, v| a.max(v));
                let rpm_max = ((rpm_max as f32 * 1.1).ceil() as i32).max(1000);
                let x_of = |s: u64| left + (right - left) * (s as f32 / dur).min(1.0);
                let y_temp = |t: i32| {
                    bottom - (bottom - top) * ((t - y_lo) as f32 / (y_hi - y_lo) as f32)
                };
                let y_fan = |rpm: i32| bottom - (bottom - top) * rpm as f32 / rpm_max as f32;
                let y_load = |l: f32| {
                    bottom - (bottom - top) * (l / lmax).clamp(0.0, 1.0)
                };
                for i in 0..=4 {
                    let y = top + (bottom - top) * i as f32 / 4.0;
                    ui.painter().line(
                        vec![egui::pos2(left, y), egui::pos2(right, y)],
                        Stroke::new(1.0, p.border),
                    );
                    let t = y_hi - (y_hi - y_lo) * i / 4;
                    ui.painter().text(
                        egui::pos2(left - 6.0, y),
                        egui::Align2::RIGHT_CENTER,
                        format!("{}°", t),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                    let rpm = rpm_max * (4 - i) / 4;
                    ui.painter().text(
                        egui::pos2(right + 6.0, y),
                        egui::Align2::LEFT_CENTER,
                        format!("{}", rpm),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                    let load = lmax * (4 - i) as f32 / 4.0;
                    ui.painter().text(
                        egui::pos2(load_axis, y),
                        egui::Align2::LEFT_CENTER,
                        format!("{:.0}", load),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                }
                for i in 0..=4 {
                    let s = dur * i as f32 / 4.0;
                    let x = left + (right - left) * i as f32 / 4.0;
                    ui.painter().line(
                        vec![egui::pos2(x, top), egui::pos2(x, bottom)],
                        Stroke::new(1.0, p.border),
                    );
                    ui.painter().text(
                        egui::pos2(x, bottom + 10.0),
                        egui::Align2::CENTER_TOP,
                        format!("{}s", s.round() as i32),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                }
                // three fan RPM lines, dashed to distinguish them from
                // the solid temperature and load curves
                for fan in 0..3 {
                    let colour = rgb32(bench::FAN_RGB[fan]);
                    for pair in samples.windows(2) {
                        dashed(
                            ui,
                            egui::pos2(x_of(pair[0].elapsed), y_fan(pair[0].fan_rpm[fan])),
                            egui::pos2(x_of(pair[1].elapsed), y_fan(pair[1].fan_rpm[fan])),
                            colour,
                        );
                    }
                }
                // system load
                for pair in samples.windows(2) {
                    ui.painter().line(
                        vec![
                            egui::pos2(x_of(pair[0].elapsed), y_load(pair[0].load)),
                            egui::pos2(x_of(pair[1].elapsed), y_load(pair[1].load)),
                        ],
                        Stroke::new(2.0, p.green),
                    );
                }
                // GPU temperature, skipping sensor gaps
                let gpu_colour = rgb32(bench::GPU_RGB);
                for pair in samples.windows(2) {
                    if let (Some(a), Some(b)) = (pair[0].gpu_temp, pair[1].gpu_temp) {
                        ui.painter().line(
                            vec![
                                egui::pos2(x_of(pair[0].elapsed), y_temp(a)),
                                egui::pos2(x_of(pair[1].elapsed), y_temp(b)),
                            ],
                            Stroke::new(2.0, gpu_colour),
                        );
                    }
                }
                // CPU temperature on top
                for pair in samples.windows(2) {
                    ui.painter().line(
                        vec![
                            egui::pos2(x_of(pair[0].elapsed), y_temp(pair[0].cpu_temp)),
                            egui::pos2(x_of(pair[1].elapsed), y_temp(pair[1].cpu_temp)),
                        ],
                        Stroke::new(2.0, p.accent),
                    );
                }
                if let Some(last) = samples.last() {
                    ui.painter().circle_filled(
                        egui::pos2(x_of(last.elapsed), y_temp(last.cpu_temp)),
                        4.0,
                        p.accent,
                    );
                    if let Some(gpu) = last.gpu_temp {
                        ui.painter().circle_filled(
                            egui::pos2(x_of(last.elapsed), y_temp(gpu)),
                            4.0,
                            gpu_colour,
                        );
                    }
                }

                // Hover near a line to see the actual sampled value.
                if let Some(m) = ui.input(|i| i.pointer.hover_pos()) {
                    if rect.contains(m) {
                        struct HP {
                            pos: egui::Pos2,
                            value: f32,
                            elapsed: u64,
                        }
                        let mut series: Vec<(String, String, Vec<HP>)> = Vec::new();
                        series.push((
                            "CPU temperature".into(),
                            "°C".into(),
                            samples
                                .iter()
                                .map(|s| HP {
                                    pos: egui::pos2(x_of(s.elapsed), y_temp(s.cpu_temp)),
                                    value: s.cpu_temp as f32,
                                    elapsed: s.elapsed,
                                })
                                .collect(),
                        ));
                        series.push((
                            "GPU temperature".into(),
                            "°C".into(),
                            samples
                                .iter()
                                .filter_map(|s| {
                                    s.gpu_temp.map(|g| HP {
                                        pos: egui::pos2(x_of(s.elapsed), y_temp(g)),
                                        value: g as f32,
                                        elapsed: s.elapsed,
                                    })
                                })
                                .collect(),
                        ));
                        for fan in 0..3 {
                            series.push((
                                FAN_NAMES[fan].to_string(),
                                "RPM".into(),
                                samples
                                    .iter()
                                    .map(|s| HP {
                                        pos: egui::pos2(
                                            x_of(s.elapsed),
                                            y_fan(s.fan_rpm[fan]),
                                        ),
                                        value: s.fan_rpm[fan] as f32,
                                        elapsed: s.elapsed,
                                    })
                                    .collect(),
                            ));
                        }
                        series.push((
                            "System load".into(),
                            String::new(),
                            samples
                                .iter()
                                .map(|s| HP {
                                    pos: egui::pos2(x_of(s.elapsed), y_load(s.load)),
                                    value: s.load,
                                    elapsed: s.elapsed,
                                })
                                .collect(),
                        ));
                        let mut best: Option<(f32, usize, usize)> = None;
                        for (si, (_, _, pts)) in series.iter().enumerate() {
                            for (pi, pair) in pts.windows(2).enumerate() {
                                // do not connect across a GPU sensor gap
                                if si == 1 && pair[1].elapsed != pair[0].elapsed + 1 {
                                    continue;
                                }
                                let d = point_segment_distance(m, pair[0].pos, pair[1].pos);
                                if d <= 8.0
                                    && best.map(|(bd, _, _)| d < bd).unwrap_or(true)
                                {
                                    let nearest =
                                        if (m.x - pair[0].pos.x).abs() <= (m.x - pair[1].pos.x).abs()
                                        {
                                            pi
                                        } else {
                                            pi + 1
                                        };
                                    best = Some((d, si, nearest));
                                }
                            }
                        }
                        if let Some((_, si, pi)) = best {
                            let (name, unit, pts) = &series[si];
                            let pt = &pts[pi];
                            let value = if unit == "°C" || unit == "RPM" {
                                format!("{:.0}", pt.value)
                            } else {
                                format!("{:.1}", pt.value)
                            };
                            let text = format!(
                                "{} · {}s\n{} {}",
                                name, pt.elapsed, value, unit
                            );
                            egui::Area::new(egui::Id::new("bench-hover"))
                                .order(egui::Order::Tooltip)
                                .fixed_pos(m + egui::vec2(14.0, 14.0))
                                .show(ui.ctx(), |ui| {
                                    ui.label(
                                        egui::RichText::new(text).size(12.0).color(p.text),
                                    );
                                });
                        }
                    }
                }
            }
        });
        ui.add_space(10.0);

        // stats row
        let fmt = |s: u64| format!("{}:{:02}", s / 60, s % 60);
        let (current, max, avg, load) = if samples.is_empty() {
            (
                "—".to_string(),
                "—".to_string(),
                "—".to_string(),
                "—".to_string(),
            )
        } else {
            let temps: Vec<i32> = samples.iter().map(|s| s.cpu_temp).collect();
            (
                format!("{} °C", temps[temps.len() - 1]),
                format!("{} °C", temps.iter().max().unwrap()),
                format!("{} °C", temps.iter().sum::<i32>() / temps.len() as i32),
                format!("{:.1}", samples[samples.len() - 1].load),
            )
        };
        let elapsed = self
            .bench
            .as_ref()
            .map(|r| fmt(r.elapsed().min(r.duration).as_secs()))
            .unwrap_or_else(|| format!("0:00 / {}", fmt(DURATIONS[self.bench_dur_idx])));
        let stats = [
            ("CURRENT", current),
            ("MAX", max),
            ("AVERAGE", avg),
            ("LOAD", load),
            ("ELAPSED", elapsed),
        ];
        ui.horizontal(|ui| {
            for (k, v) in stats {
                let f = egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(egui::Rounding::same(12))
                    .inner_margin(egui::Margin::same(10));
                f.show(ui, |ui| {
                    ui.label(egui::RichText::new(k).size(10.0).color(p.faint));
                    ui.label(egui::RichText::new(v).size(17.0).strong().color(p.text));
                });
                ui.add_space(10.0);
            }
        });
    }

    /// GPU heat-soak benchmark view with temperature and utilization series.
    fn gpu_bench_view(&mut self, ui: &mut Ui, p: &Palette) {
        let running = self
            .gpu_bench
            .as_ref()
            .map(|r| !r.finished())
            .unwrap_or(false);
        let samples = self
            .gpu_bench
            .as_ref()
            .map(|r| r.samples())
            .unwrap_or_default();

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("GPU benchmark")
                        .size(18.0)
                        .strong()
                        .color(p.text),
                );
                let sub = if running {
                    "Running — loading the GPU…"
                } else if samples.is_empty() {
                    "Heat-soak test: load the GPU, record GPU and fan sensors."
                } else {
                    "Last run — export the graph or start a new one."
                };
                ui.label(egui::RichText::new(sub).size(12.0).color(p.faint));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if running {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Stop")
                                    .size(12.0)
                                    .strong()
                                    .color(p.amber),
                            )
                            .fill(p.panel2)
                            .corner_radius(egui::Rounding::same(8))
                            .small(),
                        )
                        .clicked()
                    {
                        if let Some(run) = &self.gpu_bench {
                            run.stop();
                        }
                    }
                } else if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Start GPU benchmark")
                                .size(12.0)
                                .strong()
                                .color(p.on_accent),
                        )
                        .fill(p.accent)
                        .corner_radius(egui::Rounding::same(8))
                        .small(),
                    )
                    .clicked()
                {
                    self.stop_active_benchmarks();
                    self.set_status("starting GPU benchmark…", false);
                    match GpuBenchRun::start(Duration::from_secs(DURATIONS[self.bench_dur_idx])) {
                        Ok(run) => self.gpu_bench = Some(run),
                        Err(e) => {
                            crate::log_error(&e);
                            self.set_status(e, true);
                        }
                    }
                }
                ui.add_space(10.0);
                let mut clicked = None;
                ui.horizontal(|ui| {
                    for (i, d) in DURATIONS.iter().enumerate() {
                        let selected = i == self.bench_dur_idx;
                        let button = egui::Button::new(
                            egui::RichText::new(format!("{}s", d))
                                .size(12.0)
                                .color(if selected { p.text } else { p.faint }),
                        )
                        .fill(if selected { p.panel } else { p.panel2 })
                        .corner_radius(egui::Rounding::same(8))
                        .small();
                        let button = if running { button.sense(Sense::hover()) } else { button };
                        if ui.add(button).clicked() {
                            clicked = Some(i);
                        }
                    }
                });
                if let Some(i) = clicked {
                    self.bench_dur_idx = i;
                }
                ui.add_space(10.0);
                self.bench_mode_selector(ui, p);
            });
        });
        ui.add_space(10.0);

        let frame = egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(egui::Rounding::same(14))
            .inner_margin(12.0);
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "GPU benchmark made with Strix Fans version v{}",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(11.0)
                    .color(p.faint),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(16.0, 10.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 4.0, p.amber);
                        ui.label(egui::RichText::new("recording").size(11.0).color(p.amber));
                        ui.add_space(8.0);
                    }
                    let mut image_button = egui::Button::new(
                        egui::RichText::new("Save image").size(11.0).color(p.text),
                    )
                    .fill(p.panel2)
                    .corner_radius(egui::Rounding::same(8))
                    .small();
                    if samples.is_empty() {
                        image_button = image_button.sense(Sense::hover());
                    }
                    if ui.add(image_button).clicked() && !samples.is_empty() {
                        let name = format!("{}.png", self.gpu_benchmark_file_stem());
                        match rfd::FileDialog::new()
                            .set_file_name(name)
                            .add_filter("PNG image", &["png"])
                            .save_file()
                        {
                            Some(path) => match bench::save_gpu_png_to(
                                &samples,
                                DURATIONS[self.bench_dur_idx],
                                p,
                                &path,
                            ) {
                                Ok(()) => self.set_status(format!("saved {}", path.display()), false),
                                Err(e) => self.set_status(e, true),
                            },
                            None => self.set_status("save cancelled".to_string(), false),
                        }
                    }
                    ui.add_space(8.0);
                    let mut html_button = egui::Button::new(
                        egui::RichText::new("Save HTML").size(11.0).color(p.text),
                    )
                    .fill(p.panel2)
                    .corner_radius(egui::Rounding::same(8))
                    .small();
                    if samples.is_empty() {
                        html_button = html_button.sense(Sense::hover());
                    }
                    if ui.add(html_button).clicked() && !samples.is_empty() {
                        let name = format!("{}.html", self.gpu_benchmark_file_stem());
                        match rfd::FileDialog::new()
                            .set_file_name(name)
                            .add_filter("HTML", &["html"])
                            .save_file()
                        {
                            Some(path) => match bench::save_gpu_html_to(
                                &samples,
                                DURATIONS[self.bench_dur_idx],
                                p,
                                &path,
                            ) {
                                Ok(()) => self.set_status(format!("saved {}", path.display()), false),
                                Err(e) => self.set_status(e, true),
                            },
                            None => self.set_status("save cancelled".to_string(), false),
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    p.accent,
                    egui::RichText::new("GPU temp °C").size(10.0),
                );
                ui.colored_label(
                    p.green,
                    egui::RichText::new("GPU busy %").size(10.0),
                );
                for fan in 0..3 {
                    ui.colored_label(
                        rgb32(bench::FAN_RGB[fan]),
                        egui::RichText::new(format!("{} RPM", FAN_NAMES[fan])).size(10.0),
                    );
                }
            });
            ui.add_space(6.0);

            let height = ui.available_height().max(160.0);
            let (rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), height),
                Sense::hover(),
            );
            let left = rect.left() + 44.0;
            let right = rect.right() - 150.0;
            let fan_axis = right + 82.0;
            let top = rect.top() + 10.0;
            let bottom = rect.bottom() - 24.0;
            let duration = DURATIONS[self.bench_dur_idx].max(1) as f32;
            if samples.len() < 2 {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if running { "waiting for samples…" } else { "No run yet." },
                    egui::FontId::proportional(12.0),
                    p.faint,
                );
            } else {
                if samples.iter().all(|sample| sample.gpu_busy.is_none()) {
                    ui.painter().text(
                        egui::pos2((left + right) * 0.5, top + 18.0),
                        egui::Align2::CENTER_CENTER,
                        "GPU utilization sensor unavailable",
                        egui::FontId::proportional(11.0),
                        p.amber,
                    );
                }
                let temps: Vec<i32> = samples.iter().filter_map(|s| s.gpu_temp).collect();
                let (tmin, tmax) = temps
                    .iter()
                    .min()
                    .zip(temps.iter().max())
                    .map(|(a, b)| (*a, *b))
                    .unwrap_or((40, 100));
                let y_lo = (tmin - 5).max(0);
                let y_hi = (tmax + 5).max(y_lo + 10);
                let x_of = |elapsed: u64| {
                    left + (right - left) * (elapsed as f32 / duration).min(1.0)
                };
                let y_temp = |temp: i32| {
                    bottom
                        - (bottom - top)
                            * ((temp - y_lo) as f32 / (y_hi - y_lo) as f32)
                };
                let y_busy = |busy: f32| {
                    bottom - (bottom - top) * (busy / 100.0).clamp(0.0, 1.0)
                };
                let rpm_max = samples
                    .iter()
                    .filter_map(|sample| sample.fan_rpm)
                    .flat_map(|rpm| rpm.into_iter())
                    .fold(0i32, |a, value| a.max(value));
                let rpm_max = ((rpm_max as f32 * 1.1).ceil() as i32).max(1000);
                let y_fan = |rpm: i32| {
                    bottom - (bottom - top) * rpm as f32 / rpm_max as f32
                };
                for i in 0..=4 {
                    let y = top + (bottom - top) * i as f32 / 4.0;
                    ui.painter().line(
                        vec![egui::pos2(left, y), egui::pos2(right, y)],
                        Stroke::new(1.0, p.border),
                    );
                    let temp = y_hi - (y_hi - y_lo) * i / 4;
                    ui.painter().text(
                        egui::pos2(left - 6.0, y),
                        egui::Align2::RIGHT_CENTER,
                        format!("{}°", temp),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                    let busy = 100.0 * (4 - i) as f32 / 4.0;
                    ui.painter().text(
                        egui::pos2(right + 6.0, y),
                        egui::Align2::LEFT_CENTER,
                        format!("{:.0}%", busy),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                    let rpm = rpm_max * (4 - i) / 4;
                    ui.painter().text(
                        egui::pos2(fan_axis, y),
                        egui::Align2::LEFT_CENTER,
                        format!("{}", rpm),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                }
                for i in 0..=4 {
                    let elapsed = duration * i as f32 / 4.0;
                    let x = left + (right - left) * i as f32 / 4.0;
                    ui.painter().line(
                        vec![egui::pos2(x, top), egui::pos2(x, bottom)],
                        Stroke::new(1.0, p.border),
                    );
                    ui.painter().text(
                        egui::pos2(x, bottom + 10.0),
                        egui::Align2::CENTER_TOP,
                        format!("{}s", elapsed.round() as i32),
                        egui::FontId::proportional(10.0),
                        p.faint,
                    );
                }
                for fan in 0..3 {
                    let colour = rgb32(bench::FAN_RGB[fan]);
                    for pair in samples.windows(2) {
                        if let (Some(a), Some(b)) = (pair[0].fan_rpm, pair[1].fan_rpm) {
                            dashed(
                                ui,
                                egui::pos2(x_of(pair[0].elapsed), y_fan(a[fan])),
                                egui::pos2(x_of(pair[1].elapsed), y_fan(b[fan])),
                                colour,
                            );
                        }
                    }
                }
                for pair in samples.windows(2) {
                    if let (Some(a), Some(b)) = (pair[0].gpu_busy, pair[1].gpu_busy) {
                        ui.painter().line(
                            vec![
                                egui::pos2(x_of(pair[0].elapsed), y_busy(a)),
                                egui::pos2(x_of(pair[1].elapsed), y_busy(b)),
                            ],
                            Stroke::new(2.0, p.green),
                        );
                    }
                    if let (Some(a), Some(b)) = (pair[0].gpu_temp, pair[1].gpu_temp) {
                        ui.painter().line(
                            vec![
                                egui::pos2(x_of(pair[0].elapsed), y_temp(a)),
                                egui::pos2(x_of(pair[1].elapsed), y_temp(b)),
                            ],
                            Stroke::new(2.0, p.accent),
                        );
                    }
                }
                if let Some(last) = samples.last() {
                    if let Some(temp) = last.gpu_temp {
                        ui.painter().circle_filled(
                            egui::pos2(x_of(last.elapsed), y_temp(temp)),
                            4.0,
                            p.accent,
                        );
                    }
                    if let Some(busy) = last.gpu_busy {
                        ui.painter().circle_filled(
                            egui::pos2(x_of(last.elapsed), y_busy(busy)),
                            4.0,
                            p.green,
                        );
                    }
                }

                if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                    if rect.contains(pointer) {
                        struct HP {
                            pos: egui::Pos2,
                            value: f32,
                            elapsed: u64,
                        }
                        let mut series: Vec<(String, String, Vec<HP>)> = Vec::new();
                        series.push((
                            "GPU temperature".into(),
                            "°C".into(),
                            samples
                                .iter()
                                .filter_map(|s| {
                                    s.gpu_temp.map(|temp| HP {
                                        pos: egui::pos2(x_of(s.elapsed), y_temp(temp)),
                                        value: temp as f32,
                                        elapsed: s.elapsed,
                                    })
                                })
                                .collect(),
                        ));
                        series.push((
                            "GPU utilization".into(),
                            "%".into(),
                            samples
                                .iter()
                                .filter_map(|s| {
                                    s.gpu_busy.map(|busy| HP {
                                        pos: egui::pos2(x_of(s.elapsed), y_busy(busy)),
                                        value: busy,
                                        elapsed: s.elapsed,
                                    })
                                })
                                .collect(),
                        ));
                        for fan in 0..3 {
                            series.push((
                                FAN_NAMES[fan].to_string(),
                                "RPM".into(),
                                samples
                                    .iter()
                                    .filter_map(|s| {
                                        s.fan_rpm.map(|rpm| HP {
                                            pos: egui::pos2(
                                                x_of(s.elapsed),
                                                y_fan(rpm[fan]),
                                            ),
                                            value: rpm[fan] as f32,
                                            elapsed: s.elapsed,
                                        })
                                    })
                                    .collect(),
                            ));
                        }
                        let mut best: Option<(f32, usize, usize)> = None;
                        for (series_index, (_, _, points)) in series.iter().enumerate() {
                            for (point_index, pair) in points.windows(2).enumerate() {
                                if pair[1].elapsed != pair[0].elapsed + 1 {
                                    continue;
                                }
                                let distance =
                                    point_segment_distance(pointer, pair[0].pos, pair[1].pos);
                                if distance <= 8.0
                                    && best.map(|(best_distance, _, _)| distance < best_distance).unwrap_or(true)
                                {
                                    let nearest = if (pointer.x - pair[0].pos.x).abs()
                                        <= (pointer.x - pair[1].pos.x).abs()
                                    {
                                        point_index
                                    } else {
                                        point_index + 1
                                    };
                                    best = Some((distance, series_index, nearest));
                                }
                            }
                        }
                        if let Some((_, series_index, point_index)) = best {
                            let (name, unit, points) = &series[series_index];
                            let point = &points[point_index];
                            let value = if unit == "°C" || unit == "RPM" {
                                format!("{:.0}", point.value)
                            } else {
                                format!("{:.1}", point.value)
                            };
                            let text = format!(
                                "{} · {}s\n{} {}",
                                name, point.elapsed, value, unit
                            );
                            egui::Area::new(egui::Id::new("gpu-bench-hover"))
                                .order(egui::Order::Tooltip)
                                .fixed_pos(pointer + egui::vec2(14.0, 14.0))
                                .show(ui.ctx(), |ui| {
                                    ui.label(
                                        egui::RichText::new(text).size(12.0).color(p.text),
                                    );
                                });
                        }
                    }
                }
            }
        });
        ui.add_space(10.0);

        let fmt = |seconds: u64| format!("{}:{:02}", seconds / 60, seconds % 60);
        let temps: Vec<i32> = samples.iter().filter_map(|s| s.gpu_temp).collect();
        let (current, max, average) = if temps.is_empty() {
            ("—".to_string(), "—".to_string(), "—".to_string())
        } else {
            (
                format!("{} °C", temps[temps.len() - 1]),
                format!("{} °C", temps.iter().max().unwrap()),
                format!("{} °C", temps.iter().sum::<i32>() / temps.len() as i32),
            )
        };
        let busy = samples
            .iter()
            .rev()
            .find_map(|sample| sample.gpu_busy)
            .map(|value| format!("{:.0} %", value))
            .unwrap_or_else(|| "—".to_string());
        let elapsed = self
            .gpu_bench
            .as_ref()
            .map(|run| fmt(run.elapsed().min(run.duration).as_secs()))
            .unwrap_or_else(|| format!("0:00 / {}", fmt(DURATIONS[self.bench_dur_idx])));
        let stats = [
            ("GPU CURRENT", current),
            ("GPU MAX", max),
            ("GPU AVERAGE", average),
            ("GPU BUSY", busy),
            ("ELAPSED", elapsed),
        ];
        ui.horizontal(|ui| {
            for (key, value) in stats {
                let stats_frame = egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(egui::Rounding::same(12))
                    .inner_margin(egui::Margin::same(10));
                stats_frame.show(ui, |ui| {
                    ui.label(egui::RichText::new(key).size(10.0).color(p.faint));
                    ui.label(egui::RichText::new(value).size(17.0).strong().color(p.text));
                });
                ui.add_space(10.0);
            }
        });
    }

    fn auto_view(&mut self, ui: &mut Ui, p: &Palette, fan: usize) {
        ui.label(
            egui::RichText::new(format!(
                "The EC firmware controls {} automatically.\n\
                 Switch to Fixed or Curve to take manual control.",
                FAN_NAMES[fan]
            ))
            .size(13.0)
            .color(p.faint),
        );
    }

    fn fixed_view(&mut self, ui: &mut Ui, p: &Palette, fan: usize) {
        ui.label(
            egui::RichText::new("Manual duty cycle")
                .size(13.0)
                .color(p.faint),
        );
        ui.add_space(18.0);
        let level = self.snap.as_ref().map(|s| s.fans[fan].level).unwrap_or(0);
        ui.horizontal(|ui| {
            for i in 0..6 {
                let sel = level == i as i32;
                let btn = egui::Button::new(
                    egui::RichText::new(format!("{}%", LEVEL_PCT[i]))
                        .size(12.0)
                        .color(if sel { p.on_accent } else { p.text }),
                )
                .fill(if sel { p.accent } else { p.panel2 })
                .corner_radius(egui::Rounding::same(6));
                if ui.add(btn).clicked() {
                    if let Err(e) = self.backend.set_level(fan, i as i32) {
                        self.set_status(format!("{}", e), true);
                    }
                    self.poll();
                }
                if i < 5 {
                    ui.add_space(6.0);
                }
            }
        });
    }

    /// Draggable ramp-up / ramp-down curve editor for one fan.
    fn curve_view(&mut self, ui: &mut Ui, p: &Palette, fan: usize) {
        ui.horizontal(|ui| {
            let faint = |t: &str| egui::RichText::new(t).size(11.0).color(p.faint);
            ui.colored_label(p.accent, "—");
            ui.label(faint("ramp up"));
            ui.colored_label(p.faint, "- -");
            ui.label(faint("ramp down"));
            ui.colored_label(p.accent.linear_multiply(0.6), "▒");
            ui.label(faint("hysteresis band"));
            ui.colored_label(p.amber, "|");
            ui.label(faint("current temp"));
        });
        let up = self.ups[fan].clone();
        let down = self.downs[fan].clone();
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 360.0), Sense::hover());
        let pad = 34.0;
        let plot = Rect::from_min_size(
            rect.min + Vec2::new(pad, 8.0),
            Vec2::new(rect.width() - 2.0 * pad, rect.height() - 2.0 * 8.0 - 18.0),
        );
        let x_of = |t: i32| {
            plot.left() + (t - TEMP_LO) as f32 / (TEMP_HI - TEMP_LO) as f32 * plot.width()
        };
        let y_of = |d: u32| plot.bottom() - d as f32 / 100.0 * plot.height();
        let t_of = |x: f32| {
            ((x - plot.left()) / plot.width() * (TEMP_HI - TEMP_LO) as f32 + TEMP_LO as f32)
                .round() as i32
        };

        // grid
        for d in [20u32, 40, 60, 80, 100] {
            let y = y_of(d);
            ui.painter().line(
                vec![egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                Stroke::new(1.0, p.border),
            );
            ui.painter().text(
                egui::pos2(plot.left() - 6.0, y),
                egui::Align2::RIGHT_CENTER,
                format!("{}%", d),
                egui::FontId::proportional(10.0),
                p.faint,
            );
        }
        for t in [40i32, 60, 80, 100] {
            let x = x_of(t);
            ui.painter().line(
                vec![egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
                Stroke::new(1.0, p.border),
            );
            ui.painter().text(
                egui::pos2(x, plot.bottom() + 10.0),
                egui::Align2::CENTER_TOP,
                format!("{}°", t),
                egui::FontId::proportional(10.0),
                p.faint,
            );
        }

        // hysteresis bands
        for i in 0..5 {
            let x0 = x_of(down[i].min(up[i]));
            let x1 = x_of(up[i].max(down[i]));
            let y0 = y_of(LEVEL_PCT[i + 1]);
            let y1 = if i == 0 { y_of(0) } else { y_of(LEVEL_PCT[i]) };
            let r = Rect::from_two_pos(egui::pos2(x0, y0), egui::pos2(x1, y1));
            ui.painter()
                .rect_filled(r, egui::Rounding::ZERO, p.accent.linear_multiply(0.14));
        }

        // ramp-down (dashed)
        let mut prev = egui::pos2(x_of(TEMP_LO), y_of(0));
        for i in 0..5 {
            let pt = egui::pos2(x_of(down[i]), y_of(LEVEL_PCT[i + 1]));
            dashed(ui, prev, pt, p.faint);
            prev = pt;
        }
        // ramp-up (solid)
        prev = egui::pos2(x_of(TEMP_LO), y_of(0));
        for i in 0..5 {
            let pt = egui::pos2(x_of(up[i]), y_of(LEVEL_PCT[i + 1]));
            ui.painter().line(vec![prev, pt], Stroke::new(2.0, p.accent));
            prev = pt;
        }

        // current CPU temperature marker
        if let Some(s) = &self.snap {
            let t = s.temp.clamp(TEMP_LO, TEMP_HI);
            let x = x_of(t);
            ui.painter().line(
                vec![egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
                Stroke::new(1.0, p.amber),
            );
        }

        // draggable points
        let mut edited_up = false;
        let mut edited_down = false;
        for i in 0..5 {
            let pu = egui::pos2(x_of(up[i]), y_of(LEVEL_PCT[i + 1]));
            let ru = ui.interact(
                Rect::from_center_size(pu, egui::vec2(16.0, 16.0)),
                Id::new(("up", fan, i)),
                Sense::drag(),
            );
            if ru.dragged() {
                if let Some(ptr) = ui.input(|i| i.pointer.interact_pos()) {
                    self.ups[fan][i] = t_of(ptr.x);
                    edited_up = true;
                }
            }
            let pd = egui::pos2(x_of(down[i]), y_of(LEVEL_PCT[i + 1]));
            let rd = ui.interact(
                Rect::from_center_size(pd, egui::vec2(14.0, 14.0)),
                Id::new(("down", fan, i)),
                Sense::drag(),
            );
            if rd.dragged() {
                if let Some(ptr) = ui.input(|i| i.pointer.interact_pos()) {
                    self.downs[fan][i] = t_of(ptr.x);
                    edited_down = true;
                }
            }
            ui.painter().circle_filled(pu, 4.5, p.accent);
            ui.painter().circle_filled(pd, 3.5, p.faint);
        }
        if edited_up {
            self.backend.schedule_curve(fan, "rampup", &self.ups[fan]);
        }
        if edited_down {
            self.backend.schedule_curve(fan, "rampdown", &self.downs[fan]);
        }

        ui.label(
            egui::RichText::new("Drag the points to set the temperature thresholds for each duty step.")
                .size(11.0)
                .color(p.faint),
        );
    }
}

fn dashed(ui: &Ui, a: egui::Pos2, b: egui::Pos2, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    let len = (b - a).length();
    let n = (len / 8.0).ceil() as usize;
    if n == 0 {
        return;
    }
    for k in (0..n).step_by(2) {
        let t0 = k as f32 / n as f32;
        let t1 = ((k + 1) as f32).min(n as f32) / n as f32;
        ui.painter().line(
            vec![a + (b - a) * t0, a + (b - a) * t1],
            stroke,
        );
    }
}
/// Resident system-tray icon over StatusNotifierItem (KSNI). Closing the
/// window keeps the app resident; only the menu's Exit quits. Fails softly
/// when no tray host is present.
pub fn spawn_tray(
    tray_active: Arc<AtomicBool>,
    show_req: Arc<AtomicBool>,
    exit: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem};
        use tray_icon::{Icon, TrayIconBuilder};
        // one fan icon per power state: green / yellow / red
        let quiet: &[u8] = include_bytes!("../assets/tray-quiet.rgba");
        let balanced: &[u8] = include_bytes!("../assets/tray-balanced.rgba");
        let performance: &[u8] = include_bytes!("../assets/tray-performance.rgba");
        let icon_for = |mode: &str| -> Option<Icon> {
            let rgba = match mode {
                "quiet" => quiet,
                "performance" => performance,
                _ => balanced,
            };
            Icon::from_rgba(rgba.to_vec(), 64, 64).ok()
        };
        let menu = Menu::new();
        let show = MenuItem::with_id("show", "Show window", true, None);
        let close = MenuItem::with_id("close", "Exit", true, None);
        if menu.append(&show).is_err() || menu.append(&close).is_err() {
            crate::log_error("tray: could not build menu");
            return;
        }
        let initial = match icon_for(&crate::read_tray_mode()) {
            Some(i) => i,
            None => {
                crate::log_error("tray: bad icon");
                return;
            }
        };
        let mut tray = match TrayIconBuilder::new()
            .with_tooltip("Strix Fans")
            .with_icon(initial)
            .with_menu(Box::new(menu))
            .build()
        {
            Ok(t) => {
                tray_active.store(true, Ordering::Relaxed);
                t
            }
            Err(e) => {
                crate::log_error(&format!(
                    "tray unavailable (no StatusNotifierItem host?): {}",
                    e
                ));
                return;
            }
        };
        let mut shown_mode = crate::read_tray_mode();
        loop {
            if let Ok(ev) = MenuEvent::receiver().try_recv() {
                let id = ev.id.0.clone();
                if id == "close" {
                    tray_active.store(false, Ordering::Relaxed);
                    exit.store(true, Ordering::Relaxed);
                    break;
                } else if id == "show" {
                    show_req.store(true, Ordering::Relaxed);
                }
            }
            // the fan icon follows the active power mode
            let mode = crate::read_tray_mode();
            if mode != shown_mode {
                shown_mode = mode.clone();
                if let Some(ic) = icon_for(&mode) {
                    let _ = tray.set_icon(Some(ic));
                }
            }
            // a host activation gesture (double click) shows the window
            if let Ok(ev) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if matches!(ev, tray_icon::TrayIconEvent::Click { .. }) {
                    show_req.store(true, Ordering::Relaxed);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}
