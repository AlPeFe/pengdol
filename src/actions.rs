use crate::config::Action;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

fn spawn_detached(cmd: &mut Command) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    // SAFETY: setsid() is async-signal-safe and detaches the child so exiting pengdol
    // never terminates the launched application.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }

    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("No se pudo lanzar el proceso: {e}"))
}

/// Launches an application cleanly inside its own transient systemd user unit (`app.slice`)
/// so it never lives inside `pengdol.service`'s cgroup (restarting pengdol won't kill launched apps,
/// and `systemctl --user status pengdol` reflects only Pengdol's true footprint).
/// Falls back to direct `setsid()` spawn when systemd user session is unavailable.
fn spawn_in_user_slice(program: &str, args: &[&str]) -> Result<(), String> {
    if std::env::var_os("XDG_RUNTIME_DIR").is_some()
        && let Ok(status) = Command::new("systemd-run")
            .args([
                "--user",
                "--quiet",
                "--collect",
                "--slice=app.slice",
                "--",
                program,
            ])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        && status.success()
    {
        return Ok(());
    }

    let mut cmd = Command::new(program);
    cmd.args(args);
    spawn_detached(&mut cmd)
}

pub fn execute_action(action: &Action) -> Result<(), String> {
    match action {
        Action::Exec(cmdline) => {
            if cmdline.trim().is_empty() {
                return Ok(());
            }
            spawn_in_user_slice("sh", &["-c", cmdline])
        }
        Action::Url(url) => {
            if url.trim().is_empty() {
                return Ok(());
            }
            spawn_in_user_slice("xdg-open", &[url])
        }
        Action::Copy(text) => copy_to_clipboard(text),
        Action::OpenConfig => open_config_panel(None),
    }
}

pub fn open_config_panel(config_path: Option<&std::path::Path>) -> Result<(), String> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("pengdol-config"));
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = std::path::PathBuf::from(&home);
        candidates.push(h.join(".local/bin/pengdol-config"));
        candidates.push(h.join(".local/share/pengdol/pengdol-config.py"));
    }
    candidates.push(std::path::PathBuf::from("/usr/local/bin/pengdol-config"));
    candidates.push(std::path::PathBuf::from("/usr/bin/pengdol-config"));

    let script = candidates
        .into_iter()
        .find(|p| p.exists())
        .ok_or_else(|| {
            "No se encontró `pengdol-config` (instálalo en ~/.local/bin/pengdol-config)".to_string()
        })?;

    let script_str = script.to_string_lossy().into_owned();
    if let Some(cfg) = config_path {
        let cfg_str = cfg.to_string_lossy().into_owned();
        spawn_in_user_slice("python3", &[&script_str, "--config", &cfg_str])
    } else {
        spawn_in_user_slice("python3", &[&script_str])
    }
}

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    // 1) Native KDE Plasma 6 clipboard via Klipper (no external tools required)
    if let Ok(status) = Command::new("qdbus6")
        .args([
            "org.kde.klipper",
            "/klipper",
            "setClipboardContents",
            text,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        && status.success()
    {
        notify_copied(text);
        return Ok(());
    }

    // 2) Fallback to wl-copy if installed
    if let Ok(mut child) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
        notify_copied(text);
        return Ok(());
    }

    Err("No se encontró qdbus6 (Klipper) ni wl-copy para copiar al portapapeles".to_string())
}

fn notify_copied(text: &str) {
    let preview: String = text.chars().take(48).collect();
    let mut cmd = Command::new("notify-send");
    cmd.args(["-a", "Pengdol", "-i", "pengdol", "-t", "1400", "Copiado", &preview]);
    let _ = spawn_detached(&mut cmd);
}
