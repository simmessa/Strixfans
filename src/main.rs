mod app;
mod autostart;
mod backend;
mod curve;
mod profile;
mod theme;

use std::path::PathBuf;
use std::process::Command;

/// Append to a user-readable log; desktop launchers (transient systemd user
/// units) swallow stderr, so failures must survive in a file.
fn log_line(msg: &str) {
    eprintln!("{}", msg);
    let path = autostart::home().join(".cache/strix-fans.log");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{}] {}", now, msg);
    }
}

/// Desktop launchers sometimes start us without the session's display env.
/// Recover it best-effort: newest wayland-* socket in XDG_RUNTIME_DIR, else
/// the first live X socket with the user's Xauthority.
fn ensure_display_env() {
    if std::env::var_os("DISPLAY").is_some()
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var_os("WAYLAND_SOCKET").is_some()
    {
        return;
    }
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let wayland_first = session != "x11";
    if wayland_first && try_wayland() {
        return;
    }
    if try_x11() {
        return;
    }
    if !wayland_first && try_wayland() {
        return;
    }
}

/// Last-resort X cookie: the running Xwayland process carries its -auth
/// file on its cmdline; root can read that even when no .Xauthority exists.
fn find_xwayland_auth() -> Option<PathBuf> {
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let s = String::from_utf8_lossy(&cmdline);
        let args: Vec<&str> = s.split('\0').collect();
        if !args
            .first()
            .map(|a| a.to_lowercase().contains("xwayland"))
            .unwrap_or(false)
        {
            continue;
        }
        if let Some(i) = args.iter().position(|a| *a == "-auth") {
            if let Some(p) = args.get(i + 1) {
                let p = PathBuf::from(p);
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// The elevated child connects to X as root and needs the user's xauth
/// cookie; sessions keep it in different places depending on X11/Wayland.
fn ensure_xauth() {
    if std::env::var_os("XAUTHORITY").is_some() {
        return;
    }
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(h) = std::env::var("STRIXFANS_USER_HOME") {
        cands.push(PathBuf::from(h).join(".Xauthority"));
    }
    if let Ok(r) = std::env::var("XDG_RUNTIME_DIR") {
        cands.push(PathBuf::from(r).join(".Xauthority"));
    }
    if let Ok(h) = std::env::var("HOME") {
        cands.push(PathBuf::from(h).join(".Xauthority"));
    }
    for c in cands {
        if c.exists() {
            std::env::set_var("XAUTHORITY", c);
            return;
        }
    }
}

/// A socket file can exist after the compositor died; a real connect
/// distinguishes live from stale (also catches root-vs-user perms).
/// The session runtime dir of the *invoking* user: the elevated child runs
/// as root, so /run/user/<root> would be the wrong place to look for the
/// user's wayland socket; fall back to the owner of STRIXFANS_USER_HOME.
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

fn try_wayland() -> bool {
    let runtime = runtime_dir();
    let mut best: Option<(std::time::SystemTime, String)> = None;
    if let Ok(rd) = std::fs::read_dir(&runtime) {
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
            std::env::set_var("STRIXFANS_RECOVERED", "wayland");
            true
        }
        None => false,
    }
}

fn try_x11() -> bool {
    for (d, n) in [(":0", 0u8), (":1", 1)] {
        if std::path::Path::new(&format!("/tmp/.X11-unix/X{}", n)).exists() {
            std::env::set_var("DISPLAY", d);
            let xauth = autostart::home().join(".Xauthority");
            if xauth.exists() {
                std::env::set_var("XAUTHORITY", xauth);
            }
            std::env::set_var("STRIXFANS_RECOVERED", "x11");
            return true;
        }
    }
    false
}

/// Environment forwarded to the elevated child so it keeps the display
/// session and the bundled-library/plugin paths.
const PASS_THROUGH: [&str; 15] = [
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "STRIXFANS_SYSFS",
    "STRIXFANS_USER_HOME",
    "STRIXFANS_RECOVERED",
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
        log_line("Strix Fans needs root to write the EC sysfs; run: sudo strix-fans");
        std::process::exit(1);
    }
    let exe = match std::fs::read_link("/proc/self/exe") {
        Ok(p) => p,
        Err(_) => {
            log_line("cannot resolve own executable; run: sudo strix-fans");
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
    log_line(&format!("relaunching via pkexec: {}", exe.display()));
    // capture the child's stderr: desktop launchers swallow it, and early
    // failures (e.g. ld.so missing-library, exit 127) only report there
    match cmd.output() {
        Ok(out) => {
            let code = out.status.code().unwrap_or(1);
            if code != 0 {
                let err = String::from_utf8_lossy(&out.stderr);
                let tail = err.trim();
                log_line(&format!(
                    "elevated Strix Fans exited with code {}{}",
                    code,
                    if tail.is_empty() { String::new() } else { format!(" stderr: {}", tail) }
                ));
            }
            std::process::exit(code);
        }
        Err(_) => {
            log_line("pkexec not found; run Strix Fans with: sudo strix-fans");
            std::process::exit(1);
        }
    }
}

fn main() {
    ensure_display_env();
    ensure_xauth();
    if std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
        && std::env::var_os("WAYLAND_SOCKET").is_none()
    {
        log_line(
            "Strix Fans: no display environment (DISPLAY/WAYLAND_DISPLAY unset). \
             Launch from your desktop session - no sudo needed, the app elevates \
             itself via pkexec and forwards the session env.",
        );
        std::process::exit(1);
    }
    relaunch_root();
    // The elevated child may not be able to reach the user's wayland
    // socket (permissions). winit allows only one EventLoop per process, so
    // decide the backend here instead of retrying inside run_native.
    if unsafe { libc::geteuid() } == 0
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        && !wayland_reachable(&std::env::var("WAYLAND_DISPLAY").unwrap_or_default())
    {
        std::env::remove_var("STRIXFANS_RECOVERED");
        std::env::remove_var("WAYLAND_DISPLAY");
        try_x11();
        if std::env::var_os("XAUTHORITY").is_none() {
            if let Some(auth) = find_xwayland_auth() {
                std::env::set_var("XAUTHORITY", auth);
            }
        }
    }
    log_line(&format!(
        "child backend: wayland={:?} display={:?} xauth={:?} euid={}",
        std::env::var("WAYLAND_DISPLAY"),
        std::env::var("DISPLAY"),
        std::env::var("XAUTHORITY"),
        unsafe { libc::geteuid() }
    ));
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