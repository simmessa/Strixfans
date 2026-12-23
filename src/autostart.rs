//! Launch-at-login via an XDG autostart .desktop entry.

use std::fs;
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    if let Ok(h) = std::env::var("STRIXFANS_USER_HOME") {
        return PathBuf::from(h);
    }
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h);
    }
    PathBuf::from("/")
}

pub fn launcher_command() -> String {
    if let Ok(a) = std::env::var("APPIMAGE") {
        return format!("\"{}\"", a);
    }
    if Path::new("/usr/local/bin/strix-fans").exists() {
        return "/usr/local/bin/strix-fans".to_string();
    }
    match std::env::current_exe() {
        Ok(p) => format!("\"{}\"", p.display()),
        Err(e) => {
            crate::log_error(format!("locating launcher executable: {}", e));
            "strix-fans".to_string()
        }
    }
}

pub fn desktop_path(home: &Path) -> PathBuf {
    home.join(".config/autostart/strix-fans.desktop")
}

pub fn install(home: &Path) -> std::io::Result<()> {
    let path = desktop_path(home);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| {
            crate::log_error(format!(
                "creating autostart directory {}: {}",
                dir.display(),
                e
            ));
            e
        })?;
    }
    fs::write(
        &path,
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Strix Fans\n\
             Comment=Fan, curve and power-mode control for ec_su_axb35\n\
             Exec={}\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n",
            launcher_command()
        ),
    )
    .map_err(|e| {
        crate::log_error(format!("writing autostart entry {}: {}", path.display(), e));
        e
    })
}

pub fn remove(home: &Path) -> std::io::Result<()> {
    let path = desktop_path(home);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => {
            crate::log_error(format!("removing autostart entry {}: {}", path.display(), e));
            Err(e)
        }
    }
}

pub fn is_installed(home: &Path) -> bool {
    let path = desktop_path(home);
    match fs::metadata(&path) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            crate::log_error(format!("checking autostart entry {}: {}", path.display(), e));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_remove_roundtrip() {
        let dir = std::env::temp_dir().join(format!("sf-autostart-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(!is_installed(&dir));
        install(&dir).unwrap();
        assert!(is_installed(&dir));
        let s = fs::read_to_string(desktop_path(&dir)).unwrap();
        assert!(s.contains("Exec="));
        remove(&dir).unwrap();
        assert!(!is_installed(&dir));
        remove(&dir).unwrap(); // idempotent
    }
}