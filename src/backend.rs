//! sysfs access for the ec_su_axb35 EC, with debounced curve writes.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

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

pub struct Backend {
    root: PathBuf,
    pending: Pending,
}

impl Backend {
    pub fn new() -> Self {
        let root = std::env::var("STRIXFANS_SYSFS")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/sys/class/ec_su_axb35"));
        Backend {
            root,
            pending: Pending::default(),
        }
    }

    pub fn with_root(root: PathBuf) -> Self {
        Backend {
            root,
            pending: Pending::default(),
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
        fs::read_to_string(self.path(parts)).map(|s| s.trim().to_string()).map_err(|e| {
            SysfsError(format!("reading {}: {}", self.path(parts).display(), e))
        })
    }

    fn write(&self, content: &str, parts: &[&str]) -> Result<(), SysfsError> {
        let p = self.path(parts);
        fs::write(&p, content)
            .map_err(|e| SysfsError(format!("writing {}: {}", p.display(), e)))
    }

    pub fn snapshot(&self) -> Result<Snapshot, SysfsError> {
        let mut fans: [FanState; 3] = [
            FanState { rpm: 0, mode: String::new(), level: 0 },
            FanState { rpm: 0, mode: String::new(), level: 0 },
            FanState { rpm: 0, mode: String::new(), level: 0 },
        ];
        for (i, st) in fans.iter_mut().enumerate() {
            let fan = format!("fan{}", i + 1);
            st.rpm = self.read(&[&fan, "rpm"])?.parse().unwrap_or(0);
            st.mode = self.read(&[&fan, "mode"])?;
            st.level = self.read(&[&fan, "level"])?.parse().unwrap_or(0);
        }
        Ok(Snapshot {
            fans,
            temp: self.read(&["temp1", "temp"])?.parse().unwrap_or(0),
            temp_min: self.read(&["temp1", "min"])?.parse().unwrap_or(0),
            temp_max: self.read(&["temp1", "max"])?.parse().unwrap_or(0),
            power: self.read(&["apu", "power_mode"])?,
        })
    }

    pub fn read_curve(&self, fan: usize, which: &str) -> Result<Vec<i32>, SysfsError> {
        let fan = format!("fan{}", fan + 1);
        parse_curve(&self.read(&[&fan, &format!("{}_curve", which)])?)
    }

    pub fn set_mode(&self, fan: usize, mode: &str) -> Result<(), SysfsError> {
        if !MODES.contains(&mode) {
            return Err(SysfsError(format!("bad fan mode '{}'", mode)));
        }
        let fan = format!("fan{}", fan + 1);
        self.write(mode, &[&fan, "mode"])
    }

    pub fn set_level(&self, fan: usize, level: i32) -> Result<(), SysfsError> {
        if !(0..=5).contains(&level) {
            return Err(SysfsError(format!("bad level {}", level)));
        }
        let fan = format!("fan{}", fan + 1);
        self.write(&level.to_string(), &[&fan, "level"])
    }

    pub fn set_power_mode(&self, mode: &str) -> Result<(), SysfsError> {
        if !POWER_MODES.contains(&mode) {
            return Err(SysfsError(format!("bad power mode '{}'", mode)));
        }
        self.write(mode, &["apu", "power_mode"])
    }

    /// Write a curve immediately (reset-to-defaults, profile load).
    pub fn set_curve(
        &self,
        fan: usize,
        which: &str,
        vals: &[i32],
        lo: i32,
    ) -> Result<(), SysfsError> {
        let fan = format!("fan{}", fan + 1);
        let c = constrain_curve(vals, lo, 100);
        self.write(&format_curve(&c), &[&fan, &format!("{}_curve", which)])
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