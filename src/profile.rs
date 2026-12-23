//! JSON profiles: per-fan ramp curves plus the power mode.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::curve::SysfsError;

fn logged_error(message: String) -> SysfsError {
    crate::log_error(&message);
    SysfsError(message)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FanProfile {
    pub rampup: Vec<i32>,
    pub rampdown: Vec<i32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Profile {
    pub power: String,
    pub fans: Vec<FanProfile>,
}

pub fn save(path: &Path, p: &Profile) -> Result<(), SysfsError> {
    let s = serde_json::to_string_pretty(p)
        .map_err(|e| logged_error(e.to_string()))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            logged_error(format!("creating {}: {}", parent.display(), e))
        })?;
    }
    fs::write(path, s)
        .map_err(|e| logged_error(format!("writing {}: {}", path.display(), e)))
}

pub fn load(path: &Path) -> Result<Profile, SysfsError> {
    let s = fs::read_to_string(path).map_err(|e| {
        logged_error(format!("reading {}: {}", path.display(), e))
    })?;
    serde_json::from_str(&s).map_err(|e| logged_error(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let p = Profile {
            power: "performance".into(),
            fans: vec![
                FanProfile { rampup: vec![60, 70, 83, 95, 97], rampdown: vec![40, 50, 80, 94, 96] },
                FanProfile { rampup: vec![20, 60, 83, 95, 97], rampdown: vec![0, 50, 80, 94, 96] },
                FanProfile { rampup: vec![60, 70, 83, 95, 97], rampdown: vec![40, 50, 80, 94, 96] },
            ],
        };
        let dir = std::env::temp_dir().join(format!("sf-profile-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.json");
        save(&f, &p).unwrap();
        assert_eq!(load(&f).unwrap(), p);
    }
}