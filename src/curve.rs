//! Curve encoding/decoding helpers shared by the backend and the UI.

use std::fmt;

#[derive(Debug)]
pub struct SysfsError(pub String);

impl fmt::Display for SysfsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for SysfsError {}

/// A sysfs curve file holds exactly 5 comma-separated temperature
/// thresholds (degrees C) for duty levels 1..5.
pub fn parse_curve(text: &str) -> Result<Vec<i32>, SysfsError> {
    let vals: Vec<i32> = text
        .split([' ', ','])
        .filter(|s| !s.is_empty())
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    if vals.len() != 5 {
        return Err(SysfsError(format!(
            "curve must have 5 values, got {}: '{}'",
            vals.len(),
            text
        )));
    }
    Ok(vals)
}

pub fn format_curve(vals: &[i32]) -> String {
    vals.iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// Clamp into `lo..=hi`, then enforce strictly increasing thresholds
/// (forward pass, then a backward pass so the top stays inside the range).
pub fn constrain_curve(vals: &[i32], lo: i32, hi: i32) -> Vec<i32> {
    let mut v: Vec<i32> = vals.iter().map(|&x| x.clamp(lo, hi)).collect();
    for i in 1..v.len() {
        v[i] = v[i].max(v[i - 1] + 1);
    }
    for i in (0..v.len().saturating_sub(1)).rev() {
        v[i] = v[i].min(v[i + 1] - 1);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_roundtrip() {
        let v = parse_curve("60, 70,83, 95,97").unwrap();
        assert_eq!(v, vec![60, 70, 83, 95, 97]);
        assert_eq!(format_curve(&v), "60,70,83,95,97");
    }

    #[test]
    fn parse_rejects_wrong_count() {
        assert!(parse_curve("1,2,3").is_err());
    }

    #[test]
    fn constrain_clamps_and_increases() {
        assert_eq!(
            constrain_curve(&[0, 1, 2, 3, 200], 30, 100),
            vec![30, 31, 32, 33, 100]
        );
        assert_eq!(
            constrain_curve(&[95, 10, 10, 10, 10], 30, 100),
            vec![95, 96, 97, 98, 99]
        );
    }

    #[test]
    fn constrain_respects_low_floor() {
        // fan3's driver defaults start below 30C
        assert_eq!(
            constrain_curve(&[0, 20, 60, 80, 90], 0, 100),
            vec![0, 20, 60, 80, 90]
        );
    }
}