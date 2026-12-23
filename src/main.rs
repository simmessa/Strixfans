mod app;
mod autostart;
mod backend;
mod bench;
mod curve;
mod profile;
mod theme;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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

/// Validate + perform one sysfs write. Shared by the one-shot elevated
/// write and the resident writer daemon.
fn handle_write(root: &Path, rel: &str, content: &str) -> Result<(), String> {
    if !valid_rel(rel) {
        return Err(format!("refusing unlisted path '{}'", rel));
    }
    std::fs::write(root.join(rel), content).map_err(|e| e.to_string())
}

/// `--elevated-write <rel> <content>`: root-only branch, no display needed.
fn elevated_write(rel: &str, content: &str) -> i32 {
    let root = std::env::var("STRIXFANS_SYSFS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/sys/class/ec_su_axb35"));
    match handle_write(&root, rel, content) {
        Ok(()) => 0,
        Err(e) => {
            log_error(format!("write {} failed: {}", rel, e));
            1
        }
    }
}

// ---------------------------------------------------------------- writer
//
// The GUI authenticates once through pkexec and spawns `--writer`: a root
// daemon holding a 0600 socket in the user's runtime dir. Every later
// sysfs write travels over that socket, so polkit prompts once per app
// launch instead of once per setting change. The daemon exits when the GUI
// process dies.

pub(crate) fn writer_socket() -> PathBuf {
    let uid = unsafe { libc::getuid() };
    runtime_dir().join(format!("strix-fans-writer-{}.sock", uid))
}

pub(crate) fn writer_connect() -> Option<std::os::unix::net::UnixStream> {
    std::os::unix::net::UnixStream::connect(writer_socket()).ok()
}

/// Spawn the root writer via pkexec, at most once per 15 s so a cancelled
/// prompt does not turn into a prompt storm.
static LAST_SPAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn writer_spawn(exe: &Path) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let last = LAST_SPAWN.load(std::sync::atomic::Ordering::Relaxed);
    if now.saturating_sub(last) < 15 {
        return;
    }
    LAST_SPAWN.store(now, std::sync::atomic::Ordering::Relaxed);
    let uid = unsafe { libc::getuid() };
    let _ = Command::new("pkexec")
        .arg(exe)
        .arg("--writer")
        .arg(writer_socket())
        .arg(std::process::id().to_string())
        .arg(uid.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Send one `W\t<rel>\t<content>` command and read the `OK`/`ERR` reply.
pub(crate) fn writer_send(
    s: &mut std::os::unix::net::UnixStream,
    rel: &str,
    content: &str,
) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Write};
    writeln!(s, "W\t{}\t{}", rel, content)?;
    s.flush()?;
    let mut line = String::new();
    BufReader::new(s.try_clone()?).read_line(&mut line)?;
    if line.starts_with("OK") {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            line.trim().to_string(),
        ))
    }
}

fn peer_uid(s: &std::os::unix::net::UnixStream) -> Option<u32> {
    use std::os::unix::io::AsRawFd;
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            s.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut libc::ucred as *mut _,
            &mut len,
        )
    };
    if rc == 0 {
        Some(cred.uid)
    } else {
        None
    }
}

/// Root daemon body: serve writes until the GUI process exits.
fn run_writer(sock: &str, gui_pid: i32, uid: u32) -> i32 {
    use std::io::{BufRead, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    let path = Path::new(sock);
    let _ = std::fs::remove_file(path);
    let listener = match UnixListener::bind(path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("strix-fans: writer bind {}: {}", sock, e);
            return 1;
        }
    };
    let _ = std::os::unix::fs::chown(path, Some(uid), None);
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    let _ = listener.set_nonblocking(true);
    let sysfs = std::env::var("STRIXFANS_SYSFS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/sys/class/ec_su_axb35"));
    loop {
        if unsafe { libc::kill(gui_pid, 0) } != 0 {
            break;
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                if peer_uid(&stream) != Some(uid) {
                    continue;
                }
                let mut line = String::new();
                match std::io::BufReader::new(stream.try_clone().unwrap()).read_line(&mut line) {
                    Ok(0) | Err(_) => continue,
                    Ok(_) => {}
                }
                let parts: Vec<&str> = line.trim_end().split('\t').collect();
                let reply = if parts.len() == 3 && parts[0] == "W" {
                    match handle_write(&sysfs, parts[1], parts[2]) {
                        Ok(()) => "OK\n",
                        Err(e) => {
                            log_error(format!("writer {}: {}", parts[1], e));
                            "ERR\n"
                        }
                    }
                } else {
                    "ERR\n"
                };
                let _ = stream.write_all(reply.as_bytes());
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(_) => break,
        }
    }
    let _ = std::fs::remove_file(path);
    0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--elevated-write") {
        let rel = args.get(2).cloned().unwrap_or_default();
        let content = args.get(3).cloned().unwrap_or_default();
        std::process::exit(elevated_write(&rel, &content));
    }
    if args.get(1).map(|s| s.as_str()) == Some("--writer") {
        let sock = args.get(2).cloned().unwrap_or_default();
        let pid = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
        let uid = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
        std::process::exit(run_writer(&sock, pid, uid));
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

    let exit = Arc::new(AtomicBool::new(false));
    let show_req = Arc::new(AtomicBool::new(false));
    let tray_active = Arc::new(AtomicBool::new(false));
    let ctx_slot: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    app::spawn_tray(
        tray_active.clone(),
        show_req.clone(),
        exit.clone(),
        ctx_slot.clone(),
    );

    // The GUI runs on its own thread. On Wayland the compositor's close
    // button destroys the surface without a cancellable event, so the
    // event loop simply ends; the process then stays resident in the tray
    // (while a tray host is available) and the tray recreates the window
    // on "Show window". Only the tray menu "Exit" ends the process.
    loop {
        let (slot, ta, sr) = (ctx_slot.clone(), tray_active.clone(), show_req.clone());
        let handle = std::thread::spawn(move || run_gui(slot, ta, sr));
        let ok = match handle.join() {
            Ok(b) => b,
            Err(_) => {
                log_line("Strix Fans: GUI thread panicked");
                false
            }
        };
        if !ok {
            break;
        }
        if exit.load(Ordering::Relaxed) {
            break;
        }
        if !tray_active.load(Ordering::Relaxed) {
            break;
        }
        log_line("Strix Fans: window gone, staying resident in the tray");
        while !exit.load(Ordering::Relaxed) {
            if show_req.swap(false, Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if exit.load(Ordering::Relaxed) {
            break;
        }
    }
}

fn run_gui(
    ctx_slot: Arc<Mutex<Option<egui::Context>>>,
    tray_active: Arc<AtomicBool>,
    show_req: Arc<AtomicBool>,
) -> bool {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 740.0])
            .with_title("Strix Fans"),
        ..Default::default()
    };
    // the GUI may run on a worker thread (respawn model), so allow a
    // non-main event loop on the unix backends
    options.event_loop_builder = Some(Box::new(|builder| {
        #[cfg(all(
            unix,
            not(target_os = "macos"),
            not(target_os = "ios"),
            not(target_os = "android")
        ))]
        {
            winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(builder, true);
            winit::platform::wayland::EventLoopBuilderExtWayland::with_any_thread(
                builder, true,
            );
        }
    }));
    match eframe::run_native(
        "Strix Fans",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(app::MyApp::new(
                ctx_slot.clone(),
                tray_active.clone(),
                show_req.clone(),
            )))
        }),
    ) {
        Ok(()) => true,
        Err(e) => {
            log_line(&format!("Strix Fans failed to start: {}", e));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_accepts_only_fan_and_power_files() {
        assert!(valid_rel("fan1/mode"));
        assert!(valid_rel("fan3/level"));
        assert!(valid_rel("fan2/rampup_curve"));
        assert!(valid_rel("fan2/rampdown_curve"));
        assert!(valid_rel("apu/power_mode"));
        assert!(!valid_rel("fan4/mode"));
        assert!(!valid_rel("fan1/rpm"));
        assert!(!valid_rel("apu/power"));
        assert!(!valid_rel("../etc/passwd"));
        assert!(!valid_rel(""));
    }

    #[test]
    fn handle_write_writes_and_rejects() {
        let dir = std::env::temp_dir().join(format!("sf-writer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fan1")).unwrap();
        assert!(handle_write(&dir, "fan1/mode", "fixed").is_ok());
        assert_eq!(std::fs::read_to_string(dir.join("fan1/mode")).unwrap(), "fixed");
        assert!(handle_write(&dir, "fan1/rpm", "1").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}