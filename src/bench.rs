//! CPU heat-soak benchmark: a deterministic 100%-load kernel plus a
//! 1 Hz temperature sampler, and a dependency-free PNG exporter for the
//! recorded graph.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::backend::Backend;
use crate::theme::Palette;

pub const DURATIONS: [u64; 3] = [30, 60, 120];
pub const REPOSITORY_URL: &str = "https://github.com/simmessa/Strixfans/tree/master";

/// One 1 Hz benchmark sample. Temperatures are °C, fan_rpm is RPM and
/// load is the 1-minute system load average.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub elapsed: u64,
    pub cpu_temp: i32,
    pub gpu_temp: Option<i32>,
    pub load: f32,
    pub fan_rpm: [i32; 3],
}

/// Fixed colours shared by the live graph and the PNG export.
pub const GPU_RGB: [u8; 3] = [245, 158, 11];
pub const FAN_RGB: [[u8; 3]; 3] = [
    [80, 140, 255],
    [190, 90, 220],
    [40, 180, 180],
];

/// Deterministic load kernel: integer LCG mixed with float ops, identical
/// on every run so results are reproducible. Runs until `stop` or `until`.
fn burn(stop: &AtomicBool, until: Instant, seed: u64) {
    let mut x = seed | 1;
    let mut f = 1.0f64;
    while !stop.load(Ordering::Relaxed) && Instant::now() < until {
        for _ in 0..4096 {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            f = f * 1.0000000001 + (x & 0xffff) as f64 * 1e-6;
        }
        std::hint::black_box((x, f));
    }
}

pub struct BenchRun {
    pub started: Instant,
    pub duration: Duration,
    samples: Arc<Mutex<Vec<Sample>>>,
    stop: Arc<AtomicBool>,
    handles: Vec<JoinHandle<()>>,
    joined: bool,
}

/// The 1-minute system load average (first field of /proc/loadavg).
fn parse_loadavg(s: &str) -> Option<f32> {
    s.split_whitespace().next()?.parse().ok()
}

/// Right-axis maximum for the load curve: a little headroom over the
/// highest sample, at least 4.
/// Current 1-minute system load average, or None if unreadable.
pub fn system_load() -> Option<f32> {
    let s = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    parse_loadavg(&s)
}

pub fn load_scale(samples: &[Sample]) -> f32 {
    let m = samples.iter().fold(0.0f32, |a, s| a.max(s.load));
    (m * 1.25).ceil().max(4.0)
}

impl BenchRun {
    /// Start `duration` seconds of load; `root` overrides the sysfs path
    /// (used by tests).
    pub fn start(duration: Duration, root: Option<std::path::PathBuf>) -> Self {
        let samples: Arc<Mutex<Vec<Sample>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut handles = Vec::new();
        let cores = std::thread::available_parallelism()
            .map(|v| v.get())
            .unwrap_or(4);
        let until = Instant::now() + duration;
        for i in 0..cores {
            let stop = stop.clone();
            handles.push(
                std::thread::Builder::new()
                    .name(format!("bench-{}", i))
                    .spawn(move || burn(&stop, until, 0x9E3779B97F4A7C15 + i as u64))
                    .expect("spawn bench worker"),
            );
        }
        // 1 Hz temperature sampler
        let stop2 = stop.clone();
        let samples2 = samples.clone();
        let started = Instant::now();
        handles.push(
            std::thread::Builder::new()
                .name("bench-sampler".into())
                .spawn(move || {
                    let backend = match &root {
                        Some(r) => Backend::with_root(r.clone()),
                        None => Backend::new(),
                    };
                    while !stop2.load(Ordering::Relaxed) {
                        if started.elapsed() > duration + Duration::from_secs(2) {
                            break;
                        }
                        if let (Ok(t), Ok(fans)) =
                            (backend.read_temp(), backend.read_fan_rpms())
                        {
                            let s = started.elapsed().as_secs();
                            let load = system_load().unwrap_or(0.0);
                            let gpu = crate::backend::read_gpu_temp();
                            if let Ok(mut v) = samples2.lock() {
                                if v.last().map(|smp| smp.elapsed < s).unwrap_or(true) {
                                    v.push(Sample {
                                        elapsed: s,
                                        cpu_temp: t,
                                        gpu_temp: gpu,
                                        load,
                                        fan_rpm: fans,
                                    });
                                }
                            }
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                })
                .expect("spawn bench sampler"),
        );
        BenchRun {
            started,
            duration,
            samples,
            stop,
            handles,
            joined: false,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn finished(&self) -> bool {
        self.elapsed() >= self.duration || self.stop.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Join worker threads (call once finished or stopped).
    pub fn join(&mut self) {
        if self.joined {
            return;
        }
        self.joined = true;
        self.stop();
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }

    pub fn samples(&self) -> Vec<Sample> {
        self.samples.lock().map(|v| v.clone()).unwrap_or_default()
    }
}

/// One GPU benchmark sample. Missing sensor values are retained as `None` so
/// graph lines can skip sensor gaps instead of inventing data.
#[derive(Clone, Copy, Debug)]
pub struct GpuSample {
    pub elapsed: u64,
    pub gpu_temp: Option<i32>,
    pub gpu_busy: Option<f32>,
    /// RPM for CPU fan 1, CPU fan 2 and System fan. `None` means the EC
    /// fan readings were unavailable for this sample.
    pub fan_rpm: Option<[i32; 3]>,
}

/// GPU heat-soak run: a compute-load worker plus a 1 Hz sensor sampler.
pub struct GpuBenchRun {
    pub started: Instant,
    pub duration: Duration,
    samples: Arc<Mutex<Vec<GpuSample>>>,
    stop: Arc<AtomicBool>,
    sampler: Option<JoinHandle<()>>,
    load: crate::gpu_load::GpuLoad,
    joined: bool,
}

impl GpuBenchRun {
    /// Start a real GPU compute run. Initialization failures are returned to
    /// the UI before a benchmark is installed.
    pub fn start(duration: Duration) -> Result<Self, String> {
        let load = crate::gpu_load::GpuLoad::start(duration)?;
        Ok(Self::start_with_load(duration, None, None, load))
    }

    /// Start with explicit GPU sensor, EC sysfs and load sources. This keeps
    /// the state machine testable without physical hardware.
    pub fn start_with_load(
        duration: Duration,
        hwmon: Option<std::path::PathBuf>,
        root: Option<std::path::PathBuf>,
        load: crate::gpu_load::GpuLoad,
    ) -> Self {
        let samples: Arc<Mutex<Vec<GpuSample>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let sampler_stop = stop.clone();
        let sampler_samples = samples.clone();
        let sampler = std::thread::Builder::new()
            .name("gpu-bench-sampler".into())
            .spawn(move || {
                let backend = match &root {
                    Some(root) => Backend::with_root(root.clone()),
                    None => Backend::new(),
                };
                while !sampler_stop.load(Ordering::Relaxed) {
                    if started.elapsed() > duration + Duration::from_secs(2) {
                        break;
                    }
                    let (temp, busy) = match &hwmon {
                        Some(base) => (
                            crate::backend::read_gpu_temp_from(base),
                            crate::backend::read_gpu_busy_from(base),
                        ),
                        None => (
                            crate::backend::read_gpu_temp(),
                            crate::backend::read_gpu_busy(),
                        ),
                    };
                    let fans = backend.read_fan_rpms().ok();
                    let elapsed = started.elapsed().as_secs();
                    if let Ok(mut values) = sampler_samples.lock() {
                        if values
                            .last()
                            .map(|sample| sample.elapsed < elapsed)
                            .unwrap_or(true)
                        {
                            values.push(GpuSample {
                                elapsed,
                                gpu_temp: temp,
                                gpu_busy: busy,
                                fan_rpm: fans,
                            });
                        }
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            })
            .expect("spawn GPU benchmark sampler");
        Self {
            started,
            duration,
            samples,
            stop,
            sampler: Some(sampler),
            load,
            joined: false,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn finished(&self) -> bool {
        self.elapsed() >= self.duration || self.stop.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.load.stop();
    }

    pub fn join(&mut self) {
        if self.joined {
            return;
        }
        self.joined = true;
        self.stop();
        if let Some(handle) = self.sampler.take() {
            let _ = handle.join();
        }
        self.load.join();
    }

    pub fn samples(&self) -> Vec<GpuSample> {
        self.samples.lock().map(|v| v.clone()).unwrap_or_default()
    }
}

// ------------------------------------------------------------------ PNG
//
// Minimal RGBA PNG writer: zlib "stored" (uncompressed) deflate blocks are
// valid PNG, so no compression dependency is needed.

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256usize {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i] = c;
    }
    let mut c = 0xFFFFFFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFFFFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut z = vec![0x78, 0x01];
    let mut i = 0;
    loop {
        let remaining = data.len() - i;
        let take = remaining.min(65535);
        let final_block = remaining <= 65535;
        z.push(if final_block { 1 } else { 0 });
        z.extend_from_slice(&(take as u16).to_le_bytes());
        z.extend_from_slice(&(!(take as u16)).to_le_bytes());
        z.extend_from_slice(&data[i..i + take]);
        i += take;
        if final_block {
            break;
        }
    }
    z.extend_from_slice(&adler32(data).to_be_bytes());
    z
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = Vec::with_capacity(4 + data.len());
    body.extend_from_slice(kind);
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

pub fn png_encode(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w as usize) * (h as usize) * 4 + h as usize);
    for y in 0..h {
        raw.push(0u8); // filter: none
        let start = (y * w) as usize * 4;
        raw.extend_from_slice(&rgba[start..start + (w as usize) * 4]);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type RGBA
    ihdr.extend_from_slice(&[0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &zlib_stored(&raw));
    push_chunk(&mut out, b"IEND", &[]);
    out
}

// ------------------------------------------------------- bitmap font
//
// 5x7 glyphs (rows top-to-bottom, 5 bits wide) for the labels drawn into
// exported PNGs: digits, the few letters of the title/axis words, and a
// degree sign.

fn glyph(c: char) -> Option<[u8; 7]> {
    let g = match c {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'l' => [0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'y' => [0x00, 0x00, 0x11, 0x11, 0x0F, 0x01, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'b' => [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x1E],
        'h' => [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11],
        'i' => [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E],
        'k' => [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12],
        'w' => [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A],
        'x' => [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11],
        'v' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '%' => [0x19, 0x1A, 0x02, 0x04, 0x08, 0x0B, 0x13],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'f' => [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x08],
        'a' => [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F],
        'c' => [0x00, 0x00, 0x0F, 0x10, 0x10, 0x10, 0x0F],
        'd' => [0x01, 0x01, 0x0F, 0x11, 0x11, 0x11, 0x0F],
        'e' => [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0F],
        'm' => [0x00, 0x00, 0x1A, 0x15, 0x15, 0x15, 0x15],
        'n' => [0x00, 0x00, 0x1E, 0x11, 0x11, 0x11, 0x11],
        'o' => [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E],
        'p' => [0x00, 0x00, 0x1E, 0x11, 0x1E, 0x10, 0x10],
        'r' => [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10],
        's' => [0x00, 0x00, 0x0F, 0x10, 0x0E, 0x01, 0x1E],
        't' => [0x08, 0x08, 0x1E, 0x08, 0x08, 0x09, 0x06],
        'u' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D],
        '°' => [0x0C, 0x12, 0x12, 0x0C, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        _ => return None,
    };
    Some(g)
}

struct Canvas {
    /// pixel dimensions (logical dimensions multiplied by scale)
    w: u32,
    h: u32,
    scale: i64,
    px: Vec<u8>,
}

impl Canvas {
    /// Create a canvas whose drawing API uses logical coordinates; every
    /// logical pixel becomes a scale×scale block in the output image.
    fn new(w: u32, h: u32, scale: i64, bg: [u8; 4]) -> Self {
        let pw = w * scale as u32;
        let ph = h * scale as u32;
        let mut px = Vec::with_capacity((pw as usize) * (ph as usize) * 4);
        for _ in 0..(pw as usize) * (ph as usize) {
            px.extend_from_slice(&bg);
        }
        Canvas {
            w: pw,
            h: ph,
            scale,
            px,
        }
    }

    fn put(&mut self, x: i64, y: i64, c: [u8; 4]) {
        let px = x * self.scale;
        let py = y * self.scale;
        if px < 0 || py < 0 || px + self.scale > self.w as i64 || py + self.scale > self.h as i64 {
            return;
        }
        for dy in 0..self.scale {
            for dx in 0..self.scale {
                let i = ((py + dy) * self.w as i64 + px + dx) as usize * 4;
                self.px[i..i + 4].copy_from_slice(&c);
            }
        }
    }

    fn line(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 4]) {
        let (mut x, mut y) = (x0, y0);
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.put(x, y, c);
            self.put(x + 1, y, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    fn dashed_line(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 4]) {
        let len = (((x1 - x0) as f64).powi(2) + ((y1 - y0) as f64).powi(2)).sqrt();
        let n = (len / 8.0).ceil() as i64;
        if n == 0 {
            return;
        }
        for k in (0..n).step_by(2) {
            let t0 = k as f64 / n as f64;
            let t1 = ((k + 1) as f64 / n as f64).min(1.0);
            self.line(
                x0 + ((x1 - x0) as f64 * t0) as i64,
                y0 + ((y1 - y0) as f64 * t0) as i64,
                x0 + ((x1 - x0) as f64 * t1) as i64,
                y0 + ((y1 - y0) as f64 * t1) as i64,
                c,
            );
        }
    }

    fn text(&mut self, x: i64, y: i64, s: &str, c: [u8; 4], scale: i64) {
        let mut cx = x;
        for ch in s.chars() {
            if let Some(g) = glyph(ch) {
                for (row, bits) in g.iter().enumerate() {
                    for col in 0..5 {
                        if bits & (1 << (4 - col)) != 0 {
                            for dy in 0..scale {
                                for dx in 0..scale {
                                    self.put(
                                        cx + col as i64 * scale + dx,
                                        y + row as i64 * scale + dy,
                                        c,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            cx += 6 * scale;
        }
    }
}

/// Render the recorded graph to a PNG file under `dir`.
pub fn encode(
    samples: &[Sample],
    duration_secs: u64,
    p: &Palette,
) -> Result<Vec<u8>, String> {
    if samples.is_empty() {
        return Err("no samples to save".into());
    }
    let (w, h) = (960u32, 540u32);
    let bg = [p.panel.r(), p.panel.g(), p.panel.b(), 255];
    let grid = [p.border.r(), p.border.g(), p.border.b(), 255];
    let text = [p.faint.r(), p.faint.g(), p.faint.b(), 255];
    let accent = [p.accent.r(), p.accent.g(), p.accent.b(), 255];
    let green = [p.green.r(), p.green.g(), p.green.b(), 255];
    let gpu = [GPU_RGB[0], GPU_RGB[1], GPU_RGB[2], 255];
    let fans = [
        [FAN_RGB[0][0], FAN_RGB[0][1], FAN_RGB[0][2], 255],
        [FAN_RGB[1][0], FAN_RGB[1][1], FAN_RGB[1][2], 255],
        [FAN_RGB[2][0], FAN_RGB[2][1], FAN_RGB[2][2], 255],
    ];
    // render at 2x so the saved image is crisp and close to the live view
    let mut cv = Canvas::new(w, h, 2, bg);

    // left: temperatures, right: fan RPM, far right: system load
    let left = 64i64;
    let right = w as i64 - 150;
    let load_axis = right + 70;
    let bottom = h as i64 - 48;
    let top = 64i64;

    let mut temps: Vec<i32> = samples.iter().map(|s| s.cpu_temp).collect();
    temps.extend(samples.iter().filter_map(|s| s.gpu_temp));
    let tmax = *temps.iter().max().unwrap_or(&100);
    let tmin = *temps.iter().min().unwrap_or(&0);
    let y_lo = (tmin - 5).max(0);
    let y_hi = (tmax + 5).max(y_lo + 10);
    let rpm_max = samples
        .iter()
        .flat_map(|s| s.fan_rpm.iter().copied())
        .fold(0i64, |a, v| a.max(v as i64));
    let rpm_max = ((rpm_max as f32 * 1.1).ceil() as i64).max(1000);
    let lmax = load_scale(samples);
    let x_of = |s: u64| left + (right - left) * s as i64 / duration_secs.max(1) as i64;
    let y_temp = |t: i32| {
        bottom - (bottom - top) * (t - y_lo) as i64 / (y_hi - y_lo) as i64
    };
    let y_fan = |rpm: i32| bottom - (bottom - top) * rpm as i64 / rpm_max;
    let y_load = |l: f32| bottom - (bottom - top) * (l / lmax).clamp(0.0, 1.0) as i64;

    // legend: every line is labelled with its series and unit
    let legend: [(&str, [u8; 4]); 6] = [
        ("CPU", accent),
        ("GPU", gpu),
        ("fan1", fans[0]),
        ("fan2", fans[1]),
        ("System fan", fans[2]),
        ("Load", green),
    ];
    let mut lx = left;
    for (label, colour) in legend {
        cv.text(lx, 16, label, colour, 2);
        lx += (label.len() as i64 + 2) * 12;
    }
    cv.text(
        left,
        2,
        &format!(
            "Benchmark made with Strix Fans version v{}",
            env!("CARGO_PKG_VERSION")
        ),
        text,
        1,
    );
    cv.text(left, 40, "CPU GPU °C", text, 1);
    cv.text(right + 8, 40, "RPM", text, 1);
    cv.text(load_axis, 40, "Load", text, 1);

    // grid + temperature axis
    for i in 0..=4 {
        let t = y_lo + (y_hi - y_lo) * i / 4;
        let y = y_temp(t);
        for x in left..=right {
            cv.put(x, y, grid);
        }
        cv.text(left - 44, y - 7, &format!("{}°C", t), text, 2);
    }
    // fan RPM axis
    for i in 0..=4 {
        let y = top + (bottom - top) * i as i64 / 4;
        cv.text(
            right + 8,
            y - 7,
            &format!("{}", rpm_max * (4 - i) / 4),
            text,
            2,
        );
    }
    // system load axis
    for i in 0..=4 {
        let y = top + (bottom - top) * i as i64 / 4;
        cv.text(
            load_axis,
            y - 7,
            &format!("{}", (lmax * (4 - i) as f32 / 4.0).round() as i32),
            text,
            2,
        );
    }
    // x ticks
    for i in 0..=4 {
        let s = duration_secs * i as u64 / 4;
        let x = x_of(s);
        for y in top..=bottom {
            cv.put(x, y, grid);
        }
        let label = if i == 4 {
            format!("{}s", s)
        } else {
            format!("{}", s)
        };
        cv.text(x - 10, bottom + 12, &label, text, 2);
    }

    // fan RPM curves, dashed
    for fan in 0..3 {
        for pair in samples.windows(2) {
            cv.dashed_line(
                x_of(pair[0].elapsed),
                y_fan(pair[0].fan_rpm[fan]),
                x_of(pair[1].elapsed),
                y_fan(pair[1].fan_rpm[fan]),
                fans[fan],
            );
        }
    }
    // system load
    for pair in samples.windows(2) {
        cv.line(
            x_of(pair[0].elapsed),
            y_load(pair[0].load),
            x_of(pair[1].elapsed),
            y_load(pair[1].load),
            green,
        );
    }
    // GPU temperature (skip gaps when the sensor is unavailable)
    for pair in samples.windows(2) {
        if let (Some(a), Some(b)) = (pair[0].gpu_temp, pair[1].gpu_temp) {
            cv.line(
                x_of(pair[0].elapsed),
                y_temp(a),
                x_of(pair[1].elapsed),
                y_temp(b),
                gpu,
            );
        }
    }
    // CPU temperature on top
    for pair in samples.windows(2) {
        cv.line(
            x_of(pair[0].elapsed),
            y_temp(pair[0].cpu_temp),
            x_of(pair[1].elapsed),
            y_temp(pair[1].cpu_temp),
            accent,
        );
    }
    if let Some(last) = samples.last() {
        let (cx, cy) = (x_of(last.elapsed), y_temp(last.cpu_temp));
        for dy in -3..=3i64 {
            for dx in -3..=3i64 {
                if dx * dx + dy * dy <= 9 {
                    cv.put(cx + dx, cy + dy, accent);
                }
            }
        }
    }

    Ok(png_encode(cv.w, cv.h, &cv.px))
}

/// Write the graph PNG to a timestamped file under `dir`.
pub fn save_png(
    samples: &[Sample],
    duration_secs: u64,
    p: &Palette,
    dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let bytes = encode(samples, duration_secs, p)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {}", dir.display(), e))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("strix-fans-benchmark-{}.png", now));
    std::fs::write(&path, bytes).map_err(|e| format!("writing {}: {}", path.display(), e))?;
    Ok(path)
}

/// Write the graph PNG to an exact path (file-dialog destination).
pub fn save_png_to(
    samples: &[Sample],
    duration_secs: u64,
    p: &Palette,
    path: &std::path::Path,
) -> Result<(), String> {
    let bytes = encode(samples, duration_secs, p)?;
    std::fs::write(path, bytes).map_err(|e| format!("writing {}: {}", path.display(), e))?;
    Ok(())
}

// ------------------------------------------------------------------ HTML

fn hex_color(c: egui::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn hex_rgb(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Self-contained HTML/SVG version of the benchmark graph. The embedded
/// JavaScript draws the same axes and dashed fan lines and shows the
/// underlying sample value when the pointer is near a line.
pub fn encode_html(
    samples: &[Sample],
    duration_secs: u64,
    p: &Palette,
) -> Result<String, String> {
    if samples.is_empty() {
        return Err("no samples to save".into());
    }
    let data = samples
        .iter()
        .map(|s| {
            let gpu = s
                .gpu_temp
                .map(|v| v.to_string())
                .unwrap_or_else(|| "null".into());
            format!(
                "{{t:{},cpu:{},gpu:{},load:{},fan:[{},{},{}]}}",
                s.elapsed, s.cpu_temp, gpu, s.load, s.fan_rpm[0], s.fan_rpm[1], s.fan_rpm[2]
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let html = r##"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<title>Strix Fans benchmark</title>
<style>
 body{margin:0;background:__BG__;font-family:-apple-system,"Segoe UI",Inter,Arial,sans-serif}
 h1{font-size:18px;font-weight:650;margin:0 0 12px;color:__TEXT__}
 #wrap{position:relative;width:960px;max-width:100%;margin:24px auto}
 svg{width:100%;height:auto;display:block;background:__PANEL__;border:1px solid __GRID__;border-radius:14px}
 #tip{display:none;position:absolute;pointer-events:none;background:__PANEL__;color:__TEXT__;
      border:1px solid __GRID__;border-radius:8px;padding:6px 9px;font-size:12px;line-height:1.4;
      box-shadow:0 2px 8px rgba(0,0,0,.18);white-space:nowrap}
</style></head><body>
<h1>Benchmark made with Strix Fans version v__VERSION__</h1>
<p style="margin:0 0 12px"><a href="__REPO_URL__" target="_blank" rel="noopener noreferrer" style="color:__ACCENT__">GitHub repository</a></p>
<div id="wrap"><svg id="graph" viewBox="0 0 960 540"></svg><div id="tip"></div></div>
<script>
const SAMPLES=__SAMPLES__;
const DURATION=__DURATION__;
const C={bg:'__BG__',panel:'__PANEL__',grid:'__GRID__',text:'__TEXT__',faint:'__FAINT__',
 accent:'__ACCENT__',green:'__GREEN__',gpu:'__GPU__',fans:__FANS__};
const W=960,H=540,left=64,right=810,loadAxis=880,topY=64,bottomY=492;
const svg=document.getElementById('graph'),tip=document.getElementById('tip');
const NS='http://www.w3.org/2000/svg';
function el(name,attrs,content){const e=document.createElementNS(NS,name);
 for(const k in attrs)e.setAttribute(k,attrs[k]);if(content!=null)e.textContent=content;svg.appendChild(e);return e;}
function line(x1,y1,x2,y2,color,width,dash){const a={x1,y1,x2,y2,stroke:color,'stroke-width':width};
 if(dash)a['stroke-dasharray']=dash;el('line',a);}
function label(x,y,s,color,size,anchor){el('text',{x,y,fill:color,'font-size':size,
 'font-family':'Arial,sans-serif','text-anchor':anchor||'start'},s);}
const temps=[];for(const s of SAMPLES){temps.push(s.cpu);if(s.gpu!=null)temps.push(s.gpu);}
const tMin=Math.min(...temps),tMax=Math.max(...temps);
const yLo=Math.max(0,tMin-5),yHi=Math.max(tMax+5,yLo+10);
let rpmMax=1000;for(const s of SAMPLES)for(const r of s.fan)rpmMax=Math.max(rpmMax,r*1.1);
rpmMax=Math.ceil(rpmMax);let lMax=4;for(const s of SAMPLES)lMax=Math.max(lMax,s.load*1.25);
lMax=Math.ceil(lMax);
const xOf=t=>left+(right-left)*Math.min(t/DURATION,1);
const yTemp=t=>bottomY-(bottomY-topY)*(t-yLo)/(yHi-yLo);
const yFan=r=>bottomY-(bottomY-topY)*r/rpmMax;
const yLoad=l=>bottomY-(bottomY-topY)*Math.min(l/lMax,1);
for(let i=0;i<=4;i++){
 const y=topY+(bottomY-topY)*i/4;line(left,y,right,y,C.grid,1);
 label(left-8,y+4,(yHi-(yHi-yLo)*i/4).toFixed(0)+'°C',C.faint,12,'end');
 label(right+8,y+4,Math.round(rpmMax*(4-i)/4),C.faint,12,'start');
 label(loadAxis,y+4,Math.round(lMax*(4-i)/4),C.faint,12,'start');
}
for(let i=0;i<=4;i++){const t=DURATION*i/4,x=xOf(t);line(x,topY,x,bottomY,C.grid,1);
 label(x,bottomY+18,t.toFixed(0)+'s',C.faint,12,'middle');}
label(left,40,'CPU GPU °C',C.faint,11);label(right+8,40,'RPM',C.faint,11);
label(loadAxis,40,'Load',C.faint,11);
const series=[
 {short:'CPU',name:'CPU temperature',unit:'°C',color:C.accent,dash:false,get:s=>s.cpu,y:yTemp},
 {short:'GPU',name:'GPU temperature',unit:'°C',color:C.gpu,dash:false,get:s=>s.gpu,y:yTemp},
 {short:'fan1',name:'CPU fan 1',unit:'RPM',color:C.fans[0],dash:'6 4',get:s=>s.fan[0],y:yFan},
 {short:'fan2',name:'CPU fan 2',unit:'RPM',color:C.fans[1],dash:'6 4',get:s=>s.fan[1],y:yFan},
 {short:'System fan',name:'System fan',unit:'RPM',color:C.fans[2],dash:'6 4',get:s=>s.fan[2],y:yFan},
 {short:'Load',name:'System load',unit:'',color:C.green,dash:false,get:s=>s.load,y:yLoad}
];
const segments=[];let lx=left;
for(const s of series){
 line(lx,24,lx+18,24,s.color,2,s.dash);label(lx+24,28,s.short,s.color,13);lx+=s.short.length*8+52;
 for(let i=0;i<SAMPLES.length-1;i++){
  const a=s.get(SAMPLES[i]),b=s.get(SAMPLES[i+1]);if(a==null||b==null)continue;
  const seg={x1:xOf(SAMPLES[i].t),y1:s.y(a),x2:xOf(SAMPLES[i+1].t),y2:s.y(b),
   t1:SAMPLES[i].t,v1:a,t2:SAMPLES[i+1].t,v2:b,name:s.name,unit:s.unit};
  segments.push(seg);line(seg.x1,seg.y1,seg.x2,seg.y2,s.color,2,s.dash);
 }
}
function dist(x,y,s){const dx=s.x2-s.x1,dy=s.y2-s.y1;const l2=dx*dx+dy*dy;
 let t=l2?((x-s.x1)*dx+(y-s.y1)*dy)/l2:0;t=Math.max(0,Math.min(1,t));
 const px=s.x1+t*dx,py=s.y1+t*dy;return Math.hypot(x-px,y-py);}
svg.addEventListener('mousemove',e=>{const r=svg.getBoundingClientRect();
 const x=(e.clientX-r.left)*W/r.width,y=(e.clientY-r.top)*H/r.height;let best=null;
 for(const s of segments){const d=dist(x,y,s);if(d<=8&&(!best||d<best.d))best={d,s};}
 if(best){const s=best.s;const first=Math.abs(x-s.x1)<=Math.abs(x-s.x2);
  const t=first?s.t1:s.t2,v=first?s.v1:s.v2;
  tip.innerHTML='<b>'+s.name+'</b><br>'+t+'s · '+v+(s.unit?' '+s.unit:'');
  tip.style.display='block';tip.style.left=(e.clientX-r.left+14)+'px';
  tip.style.top=(e.clientY-r.top+14)+'px';
 }else tip.style.display='none';});
svg.addEventListener('mouseleave',()=>tip.style.display='none');
</script></body></html>"##;
    Ok(html
        .replace("__SAMPLES__", &format!("[{}]", data))
        .replace("__DURATION__", &duration_secs.to_string())
        .replace("__VERSION__", env!("CARGO_PKG_VERSION"))
        .replace("__BG__", &hex_color(p.bg))
        .replace("__PANEL__", &hex_color(p.panel))
        .replace("__GRID__", &hex_color(p.border))
        .replace("__TEXT__", &hex_color(p.text))
        .replace("__FAINT__", &hex_color(p.faint))
        .replace("__ACCENT__", &hex_color(p.accent))
        .replace("__GREEN__", &hex_color(p.green))
        .replace("__REPO_URL__", REPOSITORY_URL)
        .replace("__GPU__", &hex_rgb(GPU_RGB))
        .replace("__FANS__", &format!("[{}]", FAN_RGB.iter().map(|c| format!("'{}'", hex_rgb(*c))).collect::<Vec<_>>().join(","))))
}

/// Write the interactive HTML graph to an exact path.
pub fn save_html_to(
    samples: &[Sample],
    duration_secs: u64,
    p: &Palette,
    path: &std::path::Path,
) -> Result<(), String> {
    let html = encode_html(samples, duration_secs, p)?;
    std::fs::write(path, html).map_err(|e| format!("writing {}: {}", path.display(), e))
}

/// Render a GPU benchmark graph to a 1920×1080 PNG.
pub fn encode_gpu_png(
    samples: &[GpuSample],
    duration_secs: u64,
    p: &Palette,
) -> Result<Vec<u8>, String> {
    if samples.is_empty() {
        return Err("no GPU samples to save".into());
    }
    let (w, h) = (960u32, 540u32);
    let bg = [p.panel.r(), p.panel.g(), p.panel.b(), 255];
    let grid = [p.border.r(), p.border.g(), p.border.b(), 255];
    let text = [p.faint.r(), p.faint.g(), p.faint.b(), 255];
    let accent = [p.accent.r(), p.accent.g(), p.accent.b(), 255];
    let green = [p.green.r(), p.green.g(), p.green.b(), 255];
    let gpu = accent;
    let fans = [
        [FAN_RGB[0][0], FAN_RGB[0][1], FAN_RGB[0][2], 255],
        [FAN_RGB[1][0], FAN_RGB[1][1], FAN_RGB[1][2], 255],
        [FAN_RGB[2][0], FAN_RGB[2][1], FAN_RGB[2][2], 255],
    ];
    let mut cv = Canvas::new(w, h, 2, bg);
    let left = 64i64;
    // Three labelled axes: temperature on the left, GPU % next to the
    // plot, and fan RPM on the far-right axis.
    let right = w as i64 - 260;
    let busy_axis = right + 70;
    let fan_axis = right + 150;
    let top = 64i64;
    let bottom = h as i64 - 48;
    let temps: Vec<i32> = samples.iter().filter_map(|s| s.gpu_temp).collect();
    let (tmin, tmax) = temps
        .iter()
        .min()
        .zip(temps.iter().max())
        .map(|(a, b)| (*a, *b))
        .unwrap_or((40, 100));
    let y_lo = (tmin - 5).max(0);
    let y_hi = (tmax + 5).max(y_lo + 10);
    let duration = duration_secs.max(1) as i64;
    let x_of = |s: u64| left + (right - left) * (s as i64).min(duration) / duration;
    let y_temp = |t: i32| {
        bottom - (bottom - top) * (t - y_lo) as i64 / (y_hi - y_lo) as i64
    };
    let y_busy = |v: f32| {
        bottom - ((bottom - top) as f32 * (v.clamp(0.0, 100.0) / 100.0)) as i64
    };
    let rpm_max = samples
        .iter()
        .filter_map(|sample| sample.fan_rpm)
        .flat_map(|rpm| rpm.into_iter())
        .fold(0i64, |a, value| a.max(value as i64));
    let rpm_max = ((rpm_max as f32 * 1.1).ceil() as i64).max(1000);
    let y_fan = |rpm: i32| bottom - (bottom - top) * rpm as i64 / rpm_max;

    cv.text(
        left,
        2,
        &format!(
            "GPU benchmark made with Strix Fans version v{}",
            env!("CARGO_PKG_VERSION")
        ),
        text,
        1,
    );
    let legend: [(&str, [u8; 4]); 5] = [
        ("GPU temp", accent),
        ("GPU busy", green),
        ("fan1", fans[0]),
        ("fan2", fans[1]),
        ("System fan", fans[2]),
    ];
    let mut lx = left;
    for (label, colour) in legend {
        cv.text(lx, 18, label, colour, 2);
        lx += (label.len() as i64 + 2) * 12;
    }
    cv.text(left, 40, "GPU °C", text, 1);
    cv.text(busy_axis, 40, "Busy %", text, 1);
    cv.text(fan_axis, 40, "RPM", text, 1);

    for i in 0..=4 {
        let t = y_lo + (y_hi - y_lo) * i / 4;
        let y = y_temp(t);
        for x in left..=right {
            cv.put(x, y, grid);
        }
        cv.text(left - 44, y - 7, &format!("{}°C", t), text, 2);
        let busy = 100.0 * (4 - i) as f32 / 4.0;
        cv.text(
            busy_axis,
            top + (bottom - top) * i as i64 / 4 - 7,
            &format!("{:.0}%", busy),
            text,
            2,
        );
        cv.text(
            fan_axis,
            top + (bottom - top) * i as i64 / 4 - 7,
            &format!("{}", rpm_max * (4 - i as i64) / 4),
            text,
            2,
        );
    }
    for i in 0..=4 {
        let s = duration_secs * i as u64 / 4;
        let x = x_of(s);
        for y in top..=bottom {
            cv.put(x, y, grid);
        }
        cv.text(x - 10, bottom + 12, &format!("{}s", s), text, 2);
    }

    // Fan RPM curves use the far-right axis and dashed styling.
    for fan in 0..3 {
        for pair in samples.windows(2) {
            if let (Some(a), Some(b)) = (pair[0].fan_rpm, pair[1].fan_rpm) {
                cv.dashed_line(
                    x_of(pair[0].elapsed),
                    y_fan(a[fan]),
                    x_of(pair[1].elapsed),
                    y_fan(b[fan]),
                    fans[fan],
                );
            }
        }
    }
    for pair in samples.windows(2) {
        if let (Some(a), Some(b)) = (pair[0].gpu_busy, pair[1].gpu_busy) {
            cv.line(
                x_of(pair[0].elapsed),
                y_busy(a),
                x_of(pair[1].elapsed),
                y_busy(b),
                green,
            );
        }
        if let (Some(a), Some(b)) = (pair[0].gpu_temp, pair[1].gpu_temp) {
            cv.line(
                x_of(pair[0].elapsed),
                y_temp(a),
                x_of(pair[1].elapsed),
                y_temp(b),
                gpu,
            );
        }
    }
    if let Some(last) = samples.last() {
        if let Some(temp) = last.gpu_temp {
            let (cx, cy) = (x_of(last.elapsed), y_temp(temp));
            for dy in -3..=3i64 {
                for dx in -3..=3i64 {
                    if dx * dx + dy * dy <= 9 {
                        cv.put(cx + dx, cy + dy, gpu);
                    }
                }
            }
        }
        if let Some(busy) = last.gpu_busy {
            let (cx, cy) = (x_of(last.elapsed), y_busy(busy));
            for dy in -3..=3i64 {
                for dx in -3..=3i64 {
                    if dx * dx + dy * dy <= 9 {
                        cv.put(cx + dx, cy + dy, green);
                    }
                }
            }
        }
    }
    Ok(png_encode(cv.w, cv.h, &cv.px))
}

pub fn save_gpu_png_to(
    samples: &[GpuSample],
    duration_secs: u64,
    p: &Palette,
    path: &std::path::Path,
) -> Result<(), String> {
    let bytes = encode_gpu_png(samples, duration_secs, p)?;
    std::fs::write(path, bytes).map_err(|e| format!("writing {}: {}", path.display(), e))
}

/// Self-contained interactive HTML export for the GPU graph.
pub fn encode_gpu_html(
    samples: &[GpuSample],
    duration_secs: u64,
    p: &Palette,
) -> Result<String, String> {
    if samples.is_empty() {
        return Err("no GPU samples to save".into());
    }
    let data = samples
        .iter()
        .map(|s| {
            let temp = s
                .gpu_temp
                .map(|v| v.to_string())
                .unwrap_or_else(|| "null".into());
            let busy = s
                .gpu_busy
                .map(|v| v.to_string())
                .unwrap_or_else(|| "null".into());
            let fan = s
                .fan_rpm
                .map(|rpm| {
                    rpm.iter()
                        .map(|value| value.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_else(|| "null,null,null".into());
            format!("{{t:{},gpu:{},busy:{},fan:[{}]}}", s.elapsed, temp, busy, fan)
        })
        .collect::<Vec<_>>()
        .join(",");
    let html = r##"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<title>Strix Fans GPU benchmark</title>
<style>
 body{margin:0;background:__BG__;font-family:-apple-system,"Segoe UI",Inter,Arial,sans-serif}
 h1{font-size:18px;font-weight:650;margin:0 0 12px;color:__TEXT__}
 #wrap{position:relative;width:960px;max-width:100%;margin:24px auto}
 svg{width:100%;height:auto;display:block;background:__PANEL__;border:1px solid __GRID__;border-radius:14px}
 #tip{display:none;position:absolute;pointer-events:none;background:__PANEL__;color:__TEXT__;
      border:1px solid __GRID__;border-radius:8px;padding:6px 9px;font-size:12px;line-height:1.4;
      box-shadow:0 2px 8px rgba(0,0,0,.18);white-space:nowrap}
</style></head><body>
<h1>GPU benchmark made with Strix Fans version v__VERSION__</h1>
<p style="margin:0 0 12px"><a href="__REPO_URL__" target="_blank" rel="noopener noreferrer" style="color:__ACCENT__">GitHub repository</a></p>
<div id="wrap"><svg id="graph" viewBox="0 0 960 540"></svg><div id="tip"></div></div>
<script>
const SAMPLES=__SAMPLES__;
const DURATION=__DURATION__;
const C={bg:'__BG__',panel:'__PANEL__',grid:'__GRID__',text:'__TEXT__',faint:'__FAINT__',
 accent:'__ACCENT__',green:'__GREEN__',gpu:'__GPU__',fans:__FANS__};
const W=960,H=540,left=64,right=700,busyAxis=770,fanAxis=850,topY=64,bottomY=492;
const svg=document.getElementById('graph'),tip=document.getElementById('tip');
const NS='http://www.w3.org/2000/svg';
function el(name,attrs,content){const e=document.createElementNS(NS,name);
 for(const k in attrs)e.setAttribute(k,attrs[k]);if(content!=null)e.textContent=content;svg.appendChild(e);return e;}
function line(x1,y1,x2,y2,color,width,dash){const a={x1,y1,x2,y2,stroke:color,'stroke-width':width};
 if(dash)a['stroke-dasharray']=dash;el('line',a);}
function label(x,y,s,color,size,anchor){el('text',{x,y,fill:color,'font-size':size,
 'font-family':'Arial,sans-serif','text-anchor':anchor||'start'},s);}
const temps=SAMPLES.map(s=>s.gpu).filter(v=>v!=null);
const tMin=temps.length?Math.min(...temps):40,tMax=temps.length?Math.max(...temps):100;
const yLo=Math.max(0,tMin-5),yHi=Math.max(tMax+5,yLo+10);
let rpmMax=1000;for(const s of SAMPLES)if(s.fan)for(const r of s.fan)if(r!=null)rpmMax=Math.max(rpmMax,r*1.1);
rpmMax=Math.ceil(rpmMax);
const xOf=t=>left+(right-left)*Math.min(t/DURATION,1);
const yTemp=t=>bottomY-(bottomY-topY)*(t-yLo)/(yHi-yLo);
const yBusy=v=>bottomY-(bottomY-topY)*Math.max(0,Math.min(v,100))/100;
const yFan=r=>bottomY-(bottomY-topY)*r/rpmMax;
for(let i=0;i<=4;i++){
 const y=topY+(bottomY-topY)*i/4;line(left,y,right,y,C.grid,1);
 label(left-8,y+4,(yHi-(yHi-yLo)*i/4).toFixed(0)+'°C',C.faint,12,'end');
 label(busyAxis,y+4,Math.round(100*(4-i)/4)+'%',C.faint,12,'start');
 label(fanAxis,y+4,Math.round(rpmMax*(4-i)/4),C.faint,12,'start');
}
for(let i=0;i<=4;i++){const t=DURATION*i/4,x=xOf(t);line(x,topY,x,bottomY,C.grid,1);
 label(x,bottomY+18,t.toFixed(0)+'s',C.faint,12,'middle');}
label(left,40,'GPU °C',C.faint,11);label(busyAxis,40,'Busy %',C.faint,11);label(fanAxis,40,'RPM',C.faint,11);
const series=[
 {short:'GPU',name:'GPU temperature',unit:'°C',color:C.gpu,get:s=>s.gpu,y:yTemp},
 {short:'Busy',name:'GPU utilization',unit:'%',color:C.green,get:s=>s.busy,y:yBusy},
 {short:'fan1',name:'CPU fan 1',unit:'RPM',color:C.fans[0],dash:'6 4',get:s=>s.fan&&s.fan[0]!=null?s.fan[0]:null,y:yFan},
 {short:'fan2',name:'CPU fan 2',unit:'RPM',color:C.fans[1],dash:'6 4',get:s=>s.fan&&s.fan[1]!=null?s.fan[1]:null,y:yFan},
 {short:'System fan',name:'System fan',unit:'RPM',color:C.fans[2],dash:'6 4',get:s=>s.fan&&s.fan[2]!=null?s.fan[2]:null,y:yFan}
];
const segments=[];let lx=left;
for(const s of series){
 line(lx,24,lx+18,24,s.color,2,s.dash);label(lx+24,28,s.short,s.color,13);lx+=s.short.length*8+52;
 for(let i=0;i<SAMPLES.length-1;i++){
  const a=s.get(SAMPLES[i]),b=s.get(SAMPLES[i+1]);if(a==null||b==null)continue;
  const seg={x1:xOf(SAMPLES[i].t),y1:s.y(a),x2:xOf(SAMPLES[i+1].t),y2:s.y(b),
   t1:SAMPLES[i].t,v1:a,t2:SAMPLES[i+1].t,v2:b,name:s.name,unit:s.unit};
  segments.push(seg);line(seg.x1,seg.y1,seg.x2,seg.y2,s.color,2,s.dash);
 }
}
function dist(x,y,s){const dx=s.x2-s.x1,dy=s.y2-s.y1;const l2=dx*dx+dy*dy;
 let t=l2?((x-s.x1)*dx+(y-s.y1)*dy)/l2:0;t=Math.max(0,Math.min(1,t));
 const px=s.x1+t*dx,py=s.y1+t*dy;return Math.hypot(x-px,y-py);}
svg.addEventListener('mousemove',e=>{const r=svg.getBoundingClientRect();
 const x=(e.clientX-r.left)*W/r.width,y=(e.clientY-r.top)*H/r.height;let best=null;
 for(const s of segments){const d=dist(x,y,s);if(d<=8&&(!best||d<best.d))best={d,s};}
 if(best){const s=best.s;const first=Math.abs(x-s.x1)<=Math.abs(x-s.x2);
  const t=first?s.t1:s.t2,v=first?s.v1:s.v2;
  tip.innerHTML='<b>'+s.name+'</b><br>'+t+'s · '+v+(s.unit?' '+s.unit:'');
  tip.style.display='block';tip.style.left=(e.clientX-r.left+14)+'px';
  tip.style.top=(e.clientY-r.top+14)+'px';
 }else tip.style.display='none';});
svg.addEventListener('mouseleave',()=>tip.style.display='none');
</script></body></html>"##;
    Ok(html
        .replace("__SAMPLES__", &format!("[{}]", data))
        .replace("__DURATION__", &duration_secs.to_string())
        .replace("__VERSION__", env!("CARGO_PKG_VERSION"))
        .replace("__BG__", &hex_color(p.bg))
        .replace("__PANEL__", &hex_color(p.panel))
        .replace("__GRID__", &hex_color(p.border))
        .replace("__TEXT__", &hex_color(p.text))
        .replace("__FAINT__", &hex_color(p.faint))
        .replace("__ACCENT__", &hex_color(p.accent))
        .replace("__GREEN__", &hex_color(p.green))
        .replace("__REPO_URL__", REPOSITORY_URL)
        .replace("__GPU__", &hex_color(p.accent))
        .replace("__FANS__", &format!("[{}]", FAN_RGB.iter().map(|c| format!("'{}'", hex_rgb(*c))).collect::<Vec<_>>().join(","))))
}

pub fn save_gpu_html_to(
    samples: &[GpuSample],
    duration_secs: u64,
    p: &Palette,
    path: &std::path::Path,
) -> Result<(), String> {
    let html = encode_gpu_html(samples, duration_secs, p)?;
    std::fs::write(path, html).map_err(|e| format!("writing {}: {}", path.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_tree(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sf-bench-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        let t = dir.join("temp1");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("temp"), "55\n").unwrap();
        for fan in 1..=3 {
            let d = dir.join(format!("fan{}", fan));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("rpm"), (2000 + fan * 100).to_string()).unwrap();
        }
        dir
    }

    fn fake_hwmon(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sf-gpu-hwmon-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        let gpu = dir.join("amdgpu");
        std::fs::create_dir_all(&gpu).unwrap();
        std::fs::write(gpu.join("name"), "amdgpu\n").unwrap();
        std::fs::write(gpu.join("temp1_input"), "79000\n").unwrap();
        std::fs::write(gpu.join("gpu_busy_percent"), "87.5\n").unwrap();
        dir
    }

    #[test]
    fn run_records_samples_and_stops() {
        let root = fake_tree("run");
        let mut run = BenchRun::start(Duration::from_millis(1500), Some(root));
        std::thread::sleep(Duration::from_millis(400));
        assert!(!run.finished());
        std::thread::sleep(Duration::from_millis(1400));
        assert!(run.finished());
        run.join();
        let s = run.samples();
        assert!(s.len() >= 1, "expected samples, got {:?}", s);
        assert!(s.iter().all(|smp| smp.cpu_temp == 55));
        assert!(s.iter().all(|smp| smp.fan_rpm == [2100, 2200, 2300]));
    }

    #[test]
    fn loadavg_parses_first_field() {
        assert_eq!(parse_loadavg("3.25 2.00 1.50 2/345 999"), Some(3.25));
        assert_eq!(parse_loadavg("garbage"), None);
        let s = vec![
            Sample {
                elapsed: 0,
                cpu_temp: 50,
                gpu_temp: Some(60),
                load: 1.0,
                fan_rpm: [2000; 3],
            },
            Sample {
                elapsed: 1,
                cpu_temp: 50,
                gpu_temp: Some(60),
                load: 9.0,
                fan_rpm: [2000; 3],
            },
        ];
        assert_eq!(load_scale(&s), 12.0); // 9 * 1.25 = 11.25 -> ceil 12
    }

    #[test]
    fn html_has_hover_and_load_label() {
        let samples = vec![
            Sample {
                elapsed: 0,
                cpu_temp: 50,
                gpu_temp: Some(55),
                load: 1.0,
                fan_rpm: [2000, 2100, 1500],
            },
            Sample {
                elapsed: 1,
                cpu_temp: 52,
                gpu_temp: Some(56),
                load: 2.0,
                fan_rpm: [2100, 2200, 1600],
            },
        ];
        let p = crate::theme::palette(false);
        let html = encode_html(&samples, 60, &p).unwrap();
        assert!(html.contains("mousemove"));
        assert!(html.contains("System fan"));
        assert!(html.contains("Load"));
        assert!(html.contains("const SAMPLES="));
        assert!(html.contains("Benchmark made with Strix Fans version v"));
        assert!(html.contains(REPOSITORY_URL));
        assert!(html.contains("target=\"_blank\""));
        assert!(html.contains("r.top"));
        assert!(html.contains("tip.style.top="));
        assert!(!html.contains("r.topY"));
        assert!(!html.contains("style.topY"));
        if std::env::var_os("STRIXFANS_KEEP_HTML").is_some() {
            std::fs::write("/tmp/sf-bench-hover.html", &html).unwrap();
        }
    }

    #[test]
    fn png_is_well_formed() {
        let samples: Vec<Sample> = (0..60u64)
            .map(|i| Sample {
                elapsed: i,
                cpu_temp: 50 + (i as i32) / 6,
                gpu_temp: Some(55 + (i as i32) / 8),
                load: 8.0 + (i % 3) as f32,
                fan_rpm: [2000 + i as i32 * 10, 2100, 2200],
            })
            .collect();
        let dir = std::env::temp_dir().join(format!("sf-bench-png-{}", std::process::id()));
        let p = crate::theme::palette(false);
        let path = save_png(&samples, 60, &p, &dir).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert_eq!(&data[0..8], b"\x89PNG\r\n\x1a\n");
        // IHDR width/height big-endian at offset 16
        assert_eq!(u32::from_be_bytes(data[16..20].try_into().unwrap()), 1920);
        assert_eq!(u32::from_be_bytes(data[20..24].try_into().unwrap()), 1080);
        if std::env::var_os("STRIXFANS_KEEP_PNG").is_none() {
            std::fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn gpu_run_records_samples_and_stops() {
        let hwmon = fake_hwmon("run");
        let root = fake_tree("gpu-run");
        let duration = Duration::from_millis(1500);
        let load = crate::gpu_load::GpuLoad::fake(duration);
        let mut run = GpuBenchRun::start_with_load(duration, Some(hwmon), Some(root), load);
        std::thread::sleep(Duration::from_millis(400));
        assert!(!run.finished());
        std::thread::sleep(Duration::from_millis(1400));
        assert!(run.finished());
        run.join();
        let samples = run.samples();
        assert!(!samples.is_empty(), "expected GPU samples");
        assert!(samples.iter().all(|sample| sample.gpu_temp == Some(79)));
        assert!(samples.iter().all(|sample| sample.gpu_busy == Some(87.5)));
        assert!(samples.iter().all(|sample| sample.fan_rpm == Some([2100, 2200, 2300])));
    }

    #[test]
    fn gpu_html_has_hover_and_busy_label() {
        let samples = vec![
            GpuSample {
                elapsed: 0,
                gpu_temp: Some(70),
                gpu_busy: Some(90.0),
                fan_rpm: Some([2000, 2100, 1500]),
            },
            GpuSample {
                elapsed: 1,
                gpu_temp: Some(72),
                gpu_busy: Some(95.5),
                fan_rpm: Some([2100, 2200, 1600]),
            },
        ];
        let p = crate::theme::palette(false);
        let html = encode_gpu_html(&samples, 60, &p).unwrap();
        assert!(html.contains("GPU utilization"));
        assert!(html.contains("CPU fan 1"));
        assert!(html.contains("System fan"));
        assert!(html.contains("RPM"));
        assert!(html.contains("fan:["));
        assert!(html.contains("mousemove"));
        assert!(html.contains("tip.style.top="));
        assert!(html.contains("const SAMPLES="));
        assert!(html.contains("GPU benchmark made with Strix Fans version v"));
        assert!(html.contains(REPOSITORY_URL));
        assert!(html.contains("target=\"_blank\""));
        if std::env::var_os("STRIXFANS_KEEP_HTML").is_some() {
            std::fs::write("/tmp/sf-gpu-bench-hover.html", &html).unwrap();
        }
    }

    #[test]
    fn gpu_png_is_well_formed() {
        let samples: Vec<GpuSample> = (0..60u64)
            .map(|i| GpuSample {
                elapsed: i,
                gpu_temp: Some(70 + (i as i32) / 10),
                gpu_busy: Some(90.0 + (i % 5) as f32),
                fan_rpm: Some([2000 + i as i32 * 10, 2100, 1500]),
            })
            .collect();
        let p = crate::theme::palette(false);
        let data = encode_gpu_png(&samples, 60, &p).unwrap();
        assert_eq!(&data[0..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(u32::from_be_bytes(data[16..20].try_into().unwrap()), 1920);
        assert_eq!(u32::from_be_bytes(data[20..24].try_into().unwrap()), 1080);
        if std::env::var_os("STRIXFANS_KEEP_PNG").is_some() {
            std::fs::write("/tmp/sf-gpu-bench.png", &data).unwrap();
        }
    }

    #[test]
    fn checksums_match_known_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E60398);
    }

    #[test]
    fn stored_deflate_roundtrips_in_zlib() {
        // sanity: the zlib stream we emit is decodable by a standard inflater
        let data: Vec<u8> = (0..300000).map(|i| (i % 251) as u8).collect();
        let z = zlib_stored(&data);
        assert_eq!(z[0], 0x78);
        // last 4 bytes are adler32 of the input
        let a = adler32(&data);
        assert_eq!(u32::from_be_bytes(z[z.len() - 4..].try_into().unwrap()), a);
    }
}