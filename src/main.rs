mod app;
mod autostart;
mod backend;
mod curve;
mod profile;
mod theme;

use std::path::PathBuf;

/// Append to a user-readable log; desktop launchers (transient systemd user
/// units) swallow stderr, so failures must survive in a file.
pub(crate) fn log_line(msg: &str) {
    eprintln!("{}", msg);
    // The override is useful for isolated tests and diagnostics; normal
    // launches always use the invoking user's cache directory.
    let path = std::env::var_os("STRIXFANS_LOG")
        .map(PathBuf::from)
        .unwrap_or_else(|| autostart::home().join(".cache/strix-fans.log"));
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("strix-fans: cannot create log directory {}: {}", dir.display(), e);
            return;
        }
    }
    use std::io::Write;
    let mut f = match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("strix-fans: cannot open log {}: {}", path.display(), e);
            return;
        }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Err(e) = writeln!(f, "[{}] {}", now, msg) {
        eprintln!("strix-fans: cannot write log {}: {}", path.display(), e);
    }
}

pub(crate) fn log_error(error: impl std::fmt::Display) {
    log_line(&format!("ERROR: {}", error));
}

/// The session runtime dir of the *invoking* user, for wayland socket
/// discovery when a launcher didn't pass XDG_RUNTIME_DIR.
fn runtime_dir() -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    if let Some(r) = std::env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(r);
    }
    if let Ok(h) = std::env::var("STRIXFANS_USER_HOME") {
        if let Ok(m) = std::fs::metadata(&h) {
            return PathBuf::from(format!("/run/user/{}", m.uid()));
        }
    }
    PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() }))
}

fn wayland_reachable(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    std::os::unix::net::UnixStream::connect(runtime_dir().join(name)).is_ok()
}

/// Desktop launchers sometimes start us without the session's display env;
/// recover it best-effort (newest reachable wayland socket, else X socket).
fn ensure_display_env() {
    if std::env::var_os("DISPLAY").is_some()
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var_os("WAYLAND_SOCKET").is_some()
    {
        return;
    }
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    if session != "x11" && try_wayland() {
        return;
    }
    if try_x11() {
        return;
    }
    if session == "x11" && try_wayland() {
        return;
    }
}

fn try_wayland() -> bool {
    let mut best: Option<(std::time::SystemTime, String)> = None;
    if let Ok(rd) = std::fs::read_dir(runtime_dir()) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("wayland-") && wayland_reachable(&name) {
                if let Ok(m) = entry.metadata() {
                    if let Ok(t) = m.modified() {
                        if best.as_ref().map(|(bt, _)| t > *bt).unwrap_or(true) {
                            best = Some((t, name));
                        }
                    }
                }
            }
        }
    }
    match best {
        Some((_, name)) => {
            std::env::set_var("WAYLAND_DISPLAY", name);
            true
        }
        None => false,
    }
}

fn try_x11() -> bool {
    for (d, n) in [(":0", 0u8), (":1", 1)] {
        if std::path::Path::new(&format!("/tmp/.X11-unix/X{}", n)).exists() {
            std::env::set_var("DISPLAY", d);
            return true;
        }
    }
    false
}

/// The pkexec helper may only write these sysfs files - it runs as root, so
/// its argv must not be an arbitrary-write primitive.
fn valid_rel(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        [f, what]
            if matches!(*f, "fan1" | "fan2" | "fan3")
                && matches!(*what, "mode" | "level" | "rampup_curve" | "rampdown_curve") =>
        {
            true
        }
        ["apu", "power_mode"] => true,
        _ => false,
    }
}

/// `--elevated-write <rel> <content>`: root-only branch, no display needed.
fn elevated_write(rel: &str, content: &str) -> i32 {
    if !valid_rel(rel) {
        log_error(format!("refusing to write unlisted path '{}'", rel));
        return 2;
    }
    let root = std::env::var("STRIXFANS_SYSFS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/sys/class/ec_su_axb35"));
    match std::fs::write(root.join(rel), content) {
        Ok(()) => 0,
        Err(e) => {
            log_error(format!("write {} failed: {}", rel, e));
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--elevated-write") {
        let rel = args.get(2).cloned().unwrap_or_default();
        let content = args.get(3).cloned().unwrap_or_default();
        std::process::exit(elevated_write(&rel, &content));
    }

    ensure_display_env();
    if std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
        && std::env::var_os("WAYLAND_SOCKET").is_none()
    {
        log_line(
            "Strix Fans: no display environment (DISPLAY/WAYLAND_DISPLAY unset). \
             Launch from your desktop session.",
        );
        std::process::exit(1);
    }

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
        log_line(&format!("Strix Fans failed to start: {}", e));
        std::process::exit(1);
    }
}