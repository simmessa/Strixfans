//! sysfs access for the ec_su_axb35 EC, with debounced curve writes.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::autostart;
use crate::curve::{constrain_curve, format_curve, parse_curve, SysfsError};

pub const FAN_NAMES: [&str; 3] = ["CPU fan 1", "CPU fan 2", "System fan"];
pub const MODES: [&str; 3] = ["auto", "fixed", "curve"];
pub const POWER_MODES: [&str; 3] = ["quiet", "balanced", "performance"];
pub const LEVEL_PCT: [u32; 6] = [0, 20, 40, 60, 80, 100];

const DEBOUNCE: Duration = Duration::from_millis(400);

pub struct FanState {
    pub rpm: i32,
    pub mode: String,
    pub level: i32,
}

pub struct Snapshot {
    pub fans: [FanState; 3],
    pub temp: i32,
    pub temp_min: i32,
    pub temp_max: i32,
    pub power: String,
}

type Pending = HashMap<(usize, &'static str), (Vec<i32>, Instant)>;

fn logged_error(message: String) -> SysfsError {
    crate::log_error(&message);
    SysfsError(message)
}

/// Path of the binary pkexec should execute as root. An AppImage's FUSE
/// mount lives only in the user's mount namespace, so polkitd cannot see
/// (or execute) a binary inside it; copy it to a stable user-owned path
/// instead. pkexec accepts user-owned programs at stable paths.
fn helper_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if !exe.to_string_lossy().contains(".mount_") {
        return Some(exe);
    }
    let dest = autostart::home().join(".local/share/strix-fans/strix-fans");
    if let Some(dir) = dest.parent() {
        if let Err(e) = fs::create_dir_all(dir) {
            crate::log_error(format!("creating helper dir {}: {}", dir.display(), e));
        }
    }
    let src_t = fs::metadata(&exe).and_then(|m| m.modified()).ok();
    let dst_t = fs::metadata(&dest).and_then(|m| m.modified()).ok();
    if dst_t.map(|d| src_t <= Some(d)).unwrap_or(false) {
        return Some(dest); // existing copy is already fresh
    }
    match fs::copy(&exe, &dest) {
        Ok(_) => Some(dest),
        Err(e) => {
            crate::log_error(format!("copying helper to {}: {}", dest.display(), e));
            Some(exe)
        }
    }
}

/// Parse a sysfs integer, logging (instead of silently swallowing) any
/// parse failure and falling back to 0 so the UI keeps polling.
fn parse_int(value: &str, what: &str) -> i32 {
    match value.parse() {
        Ok(v) => v,
        Err(e) => {
            crate::log_error(format!("parsing {}: '{}' ({})", what, value, e));
            0
        }
    }
}

static GPU_TEMP_ERROR_LOGGED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Find the first amdgpu hwmon directory below `base`.
fn gpu_hwmon_dir(base: &std::path::Path) -> Option<PathBuf> {
    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let is_amdgpu = fs::read_to_string(dir.join("name"))
            .map(|s| s.trim() == "amdgpu")
            .unwrap_or(false);
        if is_amdgpu {
            return Some(dir);
        }
    }
    None
}

/// Read GPU temperature from an explicit hwmon directory (used by tests and
/// the GPU benchmark's injectable sensor source).
pub fn read_gpu_temp_from(base: &std::path::Path) -> Option<i32> {
    let dir = gpu_hwmon_dir(base)?;
    let raw = fs::read_to_string(dir.join("temp1_input")).ok()?;
    Some(raw.trim().parse::<i32>().ok()? / 1000)
}

/// GPU temperature in °C from the amdgpu hwmon sensor (temp1_input is in
/// millidegrees). Returns None when no amdgpu sensor is present; the
/// failure is logged only once so polling does not spam the log.
pub fn read_gpu_temp() -> Option<i32> {
    let base = std::env::var_os("STRIXFANS_HWMON")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/sys/class/hwmon"));
    let result = read_gpu_temp_from(&base);
    if result.is_some() {
        GPU_TEMP_ERROR_LOGGED.store(false, std::sync::atomic::Ordering::Relaxed);
    } else if !GPU_TEMP_ERROR_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        crate::log_error("GPU temperature unavailable");
    }
    result
}

/// Read amdgpu's busy percentage from an explicit hwmon directory.
///
/// Most kernels expose this file on the PCI device itself, one or two
/// directories above the hwmon entry, rather than inside `hwmon*`.
pub fn read_gpu_busy_from(base: &std::path::Path) -> Option<f32> {
    let dir = gpu_hwmon_dir(base)?;
    let mut candidates = vec![dir.join("gpu_busy_percent")];
    if let Ok(canonical) = fs::canonicalize(&dir) {
        candidates.extend(
            canonical
                .ancestors()
                .take(6)
                .map(|ancestor| ancestor.join("gpu_busy_percent")),
        );
    }
    for path in candidates {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(value) = raw.trim().parse::<f32>() {
                return Some(value.clamp(0.0, 100.0));
            }
        }
    }
    None
}

pub fn read_gpu_busy() -> Option<f32> {
    let base = std::env::var_os("STRIXFANS_HWMON")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/sys/class/hwmon"));
    read_gpu_busy_from(&base)
}

pub struct Backend {
    root: PathBuf,
    pending: Pending,
    /// When Some, sysfs writes go through `pkexec <exe> --elevated-write`
    /// so the GUI stays in the user session and only the write is root.
    helper: Option<PathBuf>,
}

impl Backend {
    pub fn new() -> Self {
        let fake = std::env::var_os("STRIXFANS_SYSFS").is_some();
        let root = std::env::var("STRIXFANS_SYSFS")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/sys/class/ec_su_axb35"));
        Backend {
            root,
            pending: Pending::default(),
            helper: if fake {
                None
            } else {
                helper_exe()
            },
        }
    }

    pub fn with_root(root: PathBuf) -> Self {
        Backend {
            root,
            pending: Pending::default(),
            helper: None,
        }
    }

    fn path(&self, parts: &[&str]) -> PathBuf {
        let mut p = self.root.clone();
        for part in parts {
            p.push(part);
        }
        p
    }

    fn read(&self, parts: &[&str]) -> Result<String, SysfsError> {
        let path = self.path(parts);
        fs::read_to_string(&path)
            .map(|s| s.trim().to_string())
            .map_err(|e| logged_error(format!("reading {}: {}", path.display(), e)))
    }

    /// Write one whitelisted sysfs file, directly or via the elevated
    /// helper. `rel` is like "fan1/mode" or "apu/power_mode".
    fn write_sys(&self, rel: &str, content: &str) -> Result<(), SysfsError> {
        match &self.helper {
            None => fs::write(self.root.join(rel), content)
                .map_err(|e| logged_error(format!("writing {}: {}", rel, e))),
            Some(exe) => {
                // Reuse the resident root writer when it is up; otherwise
                // authenticate once via pkexec and wait for the socket.
                let mut s = crate::writer_connect();
                if s.is_none() {
                    crate::writer_spawn(exe);
                    for _ in 0..300 {
                        std::thread::sleep(Duration::from_millis(100));
                        if let Some(c) = crate::writer_connect() {
                            s = Some(c);
                            break;
                        }
                    }
                }
                match s {
                    None => Err(logged_error(format!(
                        "write {}: root writer not running (elevation cancelled?)",
                        rel
                    ))),
                    Some(mut s) => crate::writer_send(&mut s, rel, content)
                        .map_err(|e| logged_error(format!("write {}: {}", rel, e))),
                }
            }
        }
    }

    pub fn snapshot(&self) -> Result<Snapshot, SysfsError> {
        let mut fans: [FanState; 3] = [
            FanState { rpm: 0, mode: String::new(), level: 0 },
            FanState { rpm: 0, mode: String::new(), level: 0 },
            FanState { rpm: 0, mode: String::new(), level: 0 },
        ];
        for (i, st) in fans.iter_mut().enumerate() {
            let fan = format!("fan{}", i + 1);
            let rpm = self.read(&[&fan, "rpm"])?;
            st.rpm = parse_int(&rpm, &format!("{}/rpm", fan));
            st.mode = self.read(&[&fan, "mode"])?;
            let level = self.read(&[&fan, "level"])?;
            st.level = parse_int(&level, &format!("{}/level", fan));
        }
        let temp = self.read(&["temp1", "temp"])?;
        let tmin = self.read(&["temp1", "min"])?;
        let tmax = self.read(&["temp1", "max"])?;
        Ok(Snapshot {
            fans,
            temp: parse_int(&temp, "temp1/temp"),
            temp_min: parse_int(&tmin, "temp1/min"),
            temp_max: parse_int(&tmax, "temp1/max"),
            power: self.read(&["apu", "power_mode"])?,
        })
    }

    /// Current CPU temperature in °C (used by the benchmark sampler).
    pub fn read_temp(&self) -> Result<i32, SysfsError> {
        let s = self.read(&["temp1", "temp"])?;
        Ok(parse_int(&s, "temp1/temp"))
    }

    /// Current RPM of all three fans (used by the benchmark sampler).
    pub fn read_fan_rpms(&self) -> Result<[i32; 3], SysfsError> {
        let mut rpms = [0; 3];
        for (i, rpm) in rpms.iter_mut().enumerate() {
            let fan = format!("fan{}", i + 1);
            let s = self.read(&[&fan, "rpm"])?;
            *rpm = parse_int(&s, &format!("{}/rpm", fan));
        }
        Ok(rpms)
    }

    pub fn read_curve(&self, fan: usize, which: &str) -> Result<Vec<i32>, SysfsError> {
        let fan = format!("fan{}", fan + 1);
        let what = format!("{}_curve", which);
        let text = self.read(&[&fan, &what])?;
        parse_curve(&text)
            .map_err(|e| logged_error(format!("parsing {}/{}: {}", fan, what, e)))
    }

    pub fn set_mode(&self, fan: usize, mode: &str) -> Result<(), SysfsError> {
        if !MODES.contains(&mode) {
            return Err(logged_error(format!("bad fan mode '{}'", mode)));
        }
        self.write_sys(&format!("fan{}/mode", fan + 1), mode)
    }

    pub fn set_level(&self, fan: usize, level: i32) -> Result<(), SysfsError> {
        if !(0..=5).contains(&level) {
            return Err(logged_error(format!("bad level {}", level)));
        }
        self.write_sys(&format!("fan{}/level", fan + 1), &level.to_string())
    }

    pub fn set_power_mode(&self, mode: &str) -> Result<(), SysfsError> {
        if !POWER_MODES.contains(&mode) {
            return Err(logged_error(format!("bad power mode '{}'", mode)));
        }
        self.write_sys("apu/power_mode", mode)
    }

    /// Write a curve immediately (reset-to-defaults, profile load).
    pub fn set_curve(
        &self,
        fan: usize,
        which: &str,
        vals: &[i32],
        lo: i32,
    ) -> Result<(), SysfsError> {
        let c = constrain_curve(vals, lo, 100);
        self.write_sys(&format!("fan{}/{}_curve", fan + 1, which), &format_curve(&c))
    }

    /// Queue a curve write; flushed after the debounce window unless
    /// superseded (matches the upstream GUI's ~0.4 s debounce).
    pub fn schedule_curve(&mut self, fan: usize, which: &'static str, vals: &[i32]) {
        self.pending
            .insert((fan, which), (vals.to_vec(), Instant::now() + DEBOUNCE));
    }

    pub fn has_pending(&self, fan: usize) -> bool {
        self.pending.keys().any(|(f, _)| *f == fan)
    }

    /// Write every queued curve whose deadline has passed. Returns errors
    /// rather than aborting the remaining writes.
    pub fn flush_due(&mut self) -> Vec<SysfsError> {
        let now = Instant::now();
        let due: Vec<((usize, &'static str), (Vec<i32>, Instant))> = self
            .pending
            .iter()
            .filter(|(_, (_, at))| *at <= now)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut errs = Vec::new();
        for ((fan, which), (vals, _)) in due {
            self.pending.remove(&(fan, which));
            let lo = if fan == 2 { 0 } else { 30 };
            if let Err(e) = self.set_curve(fan, which, &vals, lo) {
                errs.push(e);
            }
        }
        errs
    }

    pub fn flush_all(&mut self) -> Vec<SysfsError> {
        let keys: Vec<_> = self.pending.keys().cloned().collect();
        let mut errs = Vec::new();
        for k in keys {
            let (vals, _) = self.pending.remove(&k).unwrap();
            let lo = if k.0 == 2 { 0 } else { 30 };
            if let Err(e) = self.set_curve(k.0, k.1, &vals, lo) {
                errs.push(e);
            }
        }
        errs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_temp_reads_amdgpu_hwmon() {
        let dir = std::env::temp_dir().join(format!("sf-hwmon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("hwmon3")).unwrap();
        std::fs::write(dir.join("hwmon3/name"), "amdgpu\n").unwrap();
        std::fs::write(dir.join("hwmon3/temp1_input"), "79000\n").unwrap();
        std::fs::write(dir.join("hwmon3/gpu_busy_percent"), "87.5\n").unwrap();
        std::env::set_var("STRIXFANS_HWMON", &dir);
        let temp = read_gpu_temp();
        let busy = read_gpu_busy_from(&dir);
        std::env::remove_var("STRIXFANS_HWMON");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(temp, Some(79));
        assert_eq!(busy, Some(87.5));
    }

    #[test]
    fn gpu_busy_reads_pci_device_sensor() {
        let dir = std::env::temp_dir().join(format!("sf-hwmon-pci-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let hwmon = dir.join("pci/hwmon/hwmon3");
        std::fs::create_dir_all(&hwmon).unwrap();
        std::fs::write(hwmon.join("name"), "amdgpu\n").unwrap();
        std::os::unix::fs::symlink(&hwmon, dir.join("hwmon3")).unwrap();
        std::fs::write(dir.join("pci/gpu_busy_percent"), "98\n").unwrap();
        assert_eq!(read_gpu_busy_from(&dir), Some(98.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn fake_tree_named(tag: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "sf-backend-{}-{}-{}",
            std::process::id(),
            tag,
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        for fan in 1..=3 {
            let d = dir.join(format!("fan{}", fan));
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("rpm"), "1200\n").unwrap();
            fs::write(d.join("mode"), if fan == 3 { "auto\n" } else { "curve\n" }).unwrap();
            fs::write(d.join("level"), "2\n").unwrap();
            fs::write(d.join("rampup_curve"), "60,70,83,95,97\n").unwrap();
            fs::write(d.join("rampdown_curve"), "40,50,80,94,96\n").unwrap();
        }
        let t = dir.join("temp1");
        fs::create_dir_all(&t).unwrap();
        fs::write(t.join("temp"), "55\n").unwrap();
        fs::write(t.join("min"), "30\n").unwrap();
        fs::write(t.join("max"), "95\n").unwrap();
        let apu = dir.join("apu");
        fs::create_dir_all(&apu).unwrap();
        fs::write(apu.join("power_mode"), "balanced\n").unwrap();
        dir
    }

    #[test]
    fn snapshot_reads_fake_tree() {
        let b = Backend::with_root(fake_tree_named("snap"));
        let s = b.snapshot().unwrap();
        assert_eq!(s.temp, 55);
        assert_eq!(s.fans[0].rpm, 1200);
        assert_eq!(s.fans[0].mode, "curve");
        assert_eq!(s.fans[2].mode, "auto");
        assert_eq!(s.power, "balanced");
        assert_eq!(b.read_curve(0, "rampup").unwrap(), vec![60, 70, 83, 95, 97]);
    }

    #[test]
    fn setters_validate_and_write() {
        let root = fake_tree_named("set");
        let b = Backend::with_root(root.clone());
        assert!(b.set_power_mode("turbo").is_err());
        assert!(b.set_level(0, 9).is_err());
        b.set_mode(0, "fixed").unwrap();
        assert_eq!(fs::read_to_string(root.join("fan1/mode")).unwrap(), "fixed");
        b.set_level(0, 4).unwrap();
        assert_eq!(fs::read_to_string(root.join("fan1/level")).unwrap(), "4");
        b.set_curve(0, "rampup", &[0, 1, 2, 3, 200], 30).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("fan1/rampup_curve")).unwrap(),
            "30,31,32,33,100"
        );
    }

    #[test]
    fn debounce_writes_last_value() {
        let root = fake_tree_named("deb");
        let mut b = Backend::with_root(root.clone());
        b.schedule_curve(0, "rampup", &[61, 71, 84, 96, 98]);
        std::thread::sleep(Duration::from_millis(150));
        b.schedule_curve(0, "rampup", &[62, 72, 85, 96, 98]);
        assert!(fs::read_to_string(root.join("fan1/rampup_curve")).unwrap().starts_with("60"));
        std::thread::sleep(Duration::from_millis(400));
        b.flush_due();
        assert_eq!(
            fs::read_to_string(root.join("fan1/rampup_curve")).unwrap(),
            "62,72,85,96,98"
        );
    }
}