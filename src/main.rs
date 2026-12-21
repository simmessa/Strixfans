mod app;
mod autostart;
mod backend;
mod curve;
mod profile;
mod theme;

use std::process::Command;

/// Environment forwarded to the elevated child so it keeps the display
/// session and the bundled-library/plugin paths.
const PASS_THROUGH: [&str; 14] = [
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "STRIXFANS_SYSFS",
    "STRIXFANS_USER_HOME",
    "QT_QPA_PLATFORM",
    "QT_QPA_PLATFORMTHEME",
    "LD_LIBRARY_PATH",
    "APPIMAGE",
    "LANG",
    "LC_ALL",
];

fn relaunch_root() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    // fake-sysfs test mode needs no root (real sysfs writes would just
    // fail with EACCES without one, so this cannot grant access)
    if std::env::var_os("STRIXFANS_SYSFS").is_some() {
        return;
    }
    if std::env::var_os("STRIXFANS_NO_PKEXEC").is_some() {
        eprintln!("Strix Fans needs root to write the EC sysfs; run: sudo strix-fans");
        std::process::exit(1);
    }
    let exe = match std::fs::read_link("/proc/self/exe") {
        Ok(p) => p,
        Err(_) => {
            eprintln!("cannot resolve own executable; run: sudo strix-fans");
            std::process::exit(1);
        }
    };
    let mut cmd = Command::new("pkexec");
    cmd.arg(&exe);
    for var in PASS_THROUGH {
        if let Ok(val) = std::env::var(var) {
            cmd.env(var, val);
        }
    }
    cmd.env("STRIXFANS_NO_PKEXEC", "1");
    if let Ok(h) = std::env::var("HOME") {
        cmd.env("STRIXFANS_USER_HOME", h);
    }
    match cmd.status() {
        Ok(st) => std::process::exit(st.code().unwrap_or(1)),
        Err(_) => {
            eprintln!("pkexec not found; run Strix Fans with: sudo strix-fans");
            std::process::exit(1);
        }
    }
}

fn main() {
    if std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
        && std::env::var_os("WAYLAND_SOCKET").is_none()
    {
        eprintln!("Strix Fans: no display environment (DISPLAY/WAYLAND_DISPLAY unset).");
        eprintln!("Launch from your desktop session - no sudo needed, the app");
        eprintln!("elevates itself via pkexec and forwards the session env.");
        std::process::exit(1);
    }
    relaunch_root();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 740.0])
            .with_title("Strix Fans"),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "Strix Fans",
        options,
        Box::new(|_cc| Ok(Box::new(app::MyApp::new()))),
    ) {
        eprintln!("Strix Fans failed to start: {}", e);
        std::process::exit(1);
    }
}