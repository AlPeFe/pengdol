use evdev::{
    AttributeSet, Device, EventType, InputEvent, Key, RelativeAxisType,
    uinput::{VirtualDevice, VirtualDeviceBuilder},
};
use std::collections::HashSet;
use std::ffi::CStr;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

struct WatchedMouse {
    path: PathBuf,
    name: String,
    device: Device,
    virtual_dev: Option<VirtualDevice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PollAction {
    None,
    Read,
    Disconnect,
}

fn classify_fd_revents(revents: libc::c_short) -> PollAction {
    if (revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
        PollAction::Disconnect
    } else if (revents & libc::POLLIN) != 0 {
        PollAction::Read
    } else {
        PollAction::None
    }
}

fn is_fatal_io_error(err: &std::io::Error) -> bool {
    !matches!(
        err.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
    )
}

fn setup_inotify(dir: &CStr) -> Option<libc::c_int> {
    unsafe {
        let ifd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
        if ifd < 0 {
            return None;
        }
        let wd = libc::inotify_add_watch(ifd, dir.as_ptr(), libc::IN_CREATE | libc::IN_ATTRIB);
        if wd < 0 {
            libc::close(ifd);
            return None;
        }
        Some(ifd)
    }
}

#[repr(C, align(8))]
struct InotifyBuffer([u8; 4096]);

fn drain_inotify_event_names(ifd: libc::c_int) -> Result<Vec<String>, std::io::Error> {
    let mut buf = InotifyBuffer([0u8; 4096]);
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    let header_size = std::mem::size_of::<libc::inotify_event>();

    loop {
        let n = unsafe {
            libc::read(
                ifd,
                buf.0.as_mut_ptr().cast::<libc::c_void>(),
                buf.0.len(),
            )
        };
        if n < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::WouldBlock {
                break;
            }
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "inotify fd closed",
            ));
        }

        let total = n as usize;
        let mut offset = 0usize;
        while offset + header_size <= total {
            let ev = unsafe {
                std::ptr::read_unaligned(
                    buf.0.as_ptr().add(offset).cast::<libc::inotify_event>(),
                )
            };
            let name_len = ev.len as usize;
            let next_offset = offset.saturating_add(header_size).saturating_add(name_len);
            if next_offset > total {
                break;
            }

            if name_len > 0 {
                let name_bytes = &buf.0[offset + header_size..next_offset];
                let end = name_bytes
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(name_bytes.len());
                if let Ok(name) = std::str::from_utf8(&name_bytes[..end])
                    && name.starts_with("event")
                    && seen.insert(name.to_string())
                {
                    names.push(name.to_string());
                }
            }
            offset = next_offset;
        }
    }

    Ok(names)
}

fn print_help() {
    println!(
        r#"🐧 펭돌 (pengdol-daemon) — Listener ultraligero de BTN_MIDDLE sin dependencias gráficas

USO:
  pengdol-daemon [--passive] [--config <RUTA>]

OPCIONES:
  --passive          Solo lee evdev sin interceptar el click central vía uinput.
  -c, --config PATH  Ruta personalizada a config.toml para pasar a `pengdol show`.
  -h, --help         Muestra esta ayuda.
"#
    );
}

fn setup_signalfd() -> Result<libc::c_int, String> {
    unsafe {
        let mut mask: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut mask);
        libc::sigaddset(&mut mask, libc::SIGINT);
        libc::sigaddset(&mut mask, libc::SIGTERM);
        libc::sigaddset(&mut mask, libc::SIGCHLD);

        if libc::sigprocmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()) != 0 {
            return Err("No se pudo bloquear señales para signalfd".to_string());
        }

        let sfd = libc::signalfd(-1, &mask, libc::SFD_NONBLOCK | libc::SFD_CLOEXEC);
        if sfd < 0 {
            return Err("No se pudo crear signalfd".to_string());
        }
        Ok(sfd)
    }
}

fn is_physical_mouse(dev: &Device) -> bool {
    let name = dev.name().unwrap_or("");
    if name.starts_with("pengdol") {
        return false;
    }

    let has_rel = dev
        .supported_relative_axes()
        .is_some_and(|axes| axes.contains(RelativeAxisType::REL_X) && axes.contains(RelativeAxisType::REL_Y));
    let has_buttons = dev
        .supported_keys()
        .is_some_and(|keys| keys.contains(Key::BTN_LEFT) && keys.contains(Key::BTN_MIDDLE));

    has_rel && has_buttons
}

fn create_virtual_mirror(src: &Device) -> Result<VirtualDevice, String> {
    let mut keys = AttributeSet::<Key>::new();
    if let Some(supported) = src.supported_keys() {
        for k in supported.iter() {
            keys.insert(k);
        }
    } else {
        keys.insert(Key::BTN_LEFT);
        keys.insert(Key::BTN_RIGHT);
        keys.insert(Key::BTN_MIDDLE);
    }

    let mut rels = AttributeSet::<RelativeAxisType>::new();
    if let Some(supported) = src.supported_relative_axes() {
        for r in supported.iter() {
            rels.insert(r);
        }
    } else {
        rels.insert(RelativeAxisType::REL_X);
        rels.insert(RelativeAxisType::REL_Y);
        rels.insert(RelativeAxisType::REL_WHEEL);
    }

    let vname = format!("pengdol-mouse ({})", src.name().unwrap_or("mouse"));
    VirtualDeviceBuilder::new()
        .map_err(|e| format!("No se pudo abrir /dev/uinput: {e}"))?
        .name(&vname)
        .with_keys(&keys)
        .map_err(|e| format!("Error configurando teclas virtuales: {e}"))?
        .with_relative_axes(&rels)
        .map_err(|e| format!("Error configurando ejes relativos virtuales: {e}"))?
        .build()
        .map_err(|e| format!("Error creando ratón virtual uinput: {e}"))
}

fn attach_device(
    path: PathBuf,
    mut dev: Device,
    passive: bool,
) -> Result<Option<WatchedMouse>, String> {
    if !is_physical_mouse(&dev) {
        return Ok(None);
    }
    let name = dev.name().unwrap_or("Mouse").to_string();

    let virtual_dev = if passive {
        None
    } else {
        // Create virtual uinput mouse BEFORE grabbing the real one so input never locks.
        let vdev = create_virtual_mirror(&dev)?;
        dev.grab()
            .map_err(|e| format!("No se pudo capturar '{name}': {e}"))?;
        Some(vdev)
    };

    let fd = dev.as_raw_fd();
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags >= 0 {
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }

    Ok(Some(WatchedMouse {
        path,
        name,
        device: dev,
        virtual_dev,
    }))
}

fn open_mice(passive: bool) -> Result<Vec<WatchedMouse>, String> {
    let mut mice = Vec::new();
    let mut saw_any_device = false;

    for (path, dev) in evdev::enumerate() {
        saw_any_device = true;
        if let Some(mouse) = attach_device(path, dev, passive)? {
            mice.push(mouse);
        }
    }

    if mice.is_empty() {
        if !saw_any_device {
            return Err(
                "No tienes permisos para leer /dev/input/event*.\n\
                 Ejecuta:\n  sudo usermod -aG input $USER\n\
                 (y cierra/abre sesión, o añade packaging/99-pengdol-uinput.rules)"
                    .to_string(),
            );
        }
        return Err("No se encontró ningún ratón con botón central (BTN_MIDDLE).".to_string());
    }

    Ok(mice)
}

fn try_attach_mouse_path(path: PathBuf, passive: bool, mice: &mut Vec<WatchedMouse>) -> bool {
    if mice.iter().any(|m| m.path == path) {
        return false;
    }

    let dev = match Device::open(&path) {
        Ok(dev) => dev,
        Err(_) => return false,
    };

    match attach_device(path, dev, passive) {
        Ok(Some(mouse)) => {
            eprintln!("🐧 pengdol-daemon: ratón conectado: {}", mouse.name);
            mice.push(mouse);
            true
        }
        Ok(None) => false,
        Err(err) => {
            eprintln!("pengdol-daemon: no se pudo adjuntar ratón: {err}");
            false
        }
    }
}

fn rebuild_pollfds(
    sfd: libc::c_int,
    inotify_fd: Option<libc::c_int>,
    mice: &[WatchedMouse],
    pollfds: &mut Vec<libc::pollfd>,
) -> usize {
    pollfds.clear();
    pollfds.push(libc::pollfd {
        fd: sfd,
        events: libc::POLLIN,
        revents: 0,
    });
    if let Some(ifd) = inotify_fd {
        pollfds.push(libc::pollfd {
            fd: ifd,
            events: libc::POLLIN,
            revents: 0,
        });
    }
    let mouse_start = pollfds.len();
    for m in mice {
        pollfds.push(libc::pollfd {
            fd: m.device.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
    }
    mouse_start
}

fn locate_pengdol_ui() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("pengdol");
        if sibling.exists() {
            return sibling;
        }
    }
    PathBuf::from("pengdol")
}

fn reap_child(active_child: &mut Option<Child>) {
    if let Some(child) = active_child.as_mut()
        && let Ok(Some(_)) = child.try_wait()
    {
        *active_child = None;
    }
}

fn toggle_menu(ui_bin: &PathBuf, active_child: &mut Option<Child>, config_path: Option<&PathBuf>) {
    reap_child(active_child);

    // If menu is already open, close it cleanly (toggle behavior)
    if let Some(mut child) = active_child.take() {
        let _ = child.kill();
        let _ = child.wait();
        return;
    }

    let mut cmd = Command::new(ui_bin);
    cmd.arg("show");
    if let Some(cfg) = config_path {
        cmd.arg("--config").arg(cfg);
    }
    cmd.stdin(Stdio::null());

    match cmd.spawn() {
        Ok(child) => *active_child = Some(child),
        Err(e) => eprintln!("pengdol-daemon: error lanzando menú ({}): {e}", ui_bin.display()),
    }
}

fn run(passive: bool, config_path: Option<PathBuf>) -> Result<(), String> {
    let sfd = setup_signalfd()?;
    let mut mice = match open_mice(passive) {
        Ok(mice) => mice,
        Err(err) => {
            unsafe { libc::close(sfd) };
            return Err(err);
        }
    };
    let mut inotify_fd = setup_inotify(c"/dev/input");
    let ui_bin = locate_pengdol_ui();

    let mode = if passive {
        "pasivo (sin interceptar)"
    } else {
        "interceptando BTN_MIDDLE vía uinput"
    };
    eprintln!("🐧 pengdol-daemon activo ({mode}):");
    for m in &mice {
        eprintln!("   • {}", m.name);
    }

    // Pre-allocate pollfds: slot 0 = signalfd, optional slot 1 = inotify (/dev/input),
    // remaining slots = physical mice. timeout = -1 => 0 wakeups/sec in idle!
    let mut pollfds: Vec<libc::pollfd> = Vec::with_capacity(mice.len() + 2);
    let mut mouse_start = rebuild_pollfds(sfd, inotify_fd, &mice, &mut pollfds);
    let mut pollfds_dirty = false;

    let mut active_child: Option<Child> = None;
    let mut last_trigger = Instant::now() - Duration::from_secs(1);
    let mut forward_buf: Vec<InputEvent> = Vec::with_capacity(32);
    let mut disconnected_indices: Vec<usize> = Vec::new();
    let mut stop = false;
    let mut run_result: Result<(), String> = Ok(());

    while !stop {
        if pollfds_dirty {
            mouse_start = rebuild_pollfds(sfd, inotify_fd, &mice, &mut pollfds);
            pollfds_dirty = false;
        }

        for pfd in &mut pollfds {
            pfd.revents = 0;
        }

        // Sleep infinitely in kernel until a mouse event, hotplug event, or signal arrives.
        let rc = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, -1) };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            run_result = Err(format!("Error en poll(): {err}"));
            break;
        }
        if rc == 0 {
            continue;
        }

        // Drain signalfd if ready
        match classify_fd_revents(pollfds[0].revents) {
            PollAction::Disconnect => {
                run_result = Err("signalfd cerrado inesperadamente".to_string());
                break;
            }
            PollAction::Read => {
                let mut info: libc::signalfd_siginfo = unsafe { std::mem::zeroed() };
                let info_size = std::mem::size_of::<libc::signalfd_siginfo>();
                loop {
                    let n = unsafe {
                        libc::read(
                            sfd,
                            (&mut info as *mut libc::signalfd_siginfo).cast::<libc::c_void>(),
                            info_size,
                        )
                    };
                    if n != info_size as isize {
                        break;
                    }
                    match info.ssi_signo as libc::c_int {
                        libc::SIGINT | libc::SIGTERM => stop = true,
                        libc::SIGCHLD => reap_child(&mut active_child),
                        _ => {}
                    }
                }
            }
            PollAction::None => {}
        }

        if stop {
            break;
        }

        // Process mouse events and detect disconnected/errored devices (prevents POLLHUP/POLLERR busy-loop)
        disconnected_indices.clear();
        for (idx, pfd) in pollfds[mouse_start..].iter().enumerate() {
            match classify_fd_revents(pfd.revents) {
                PollAction::None => continue,
                PollAction::Disconnect => {
                    disconnected_indices.push(idx);
                    continue;
                }
                PollAction::Read => {}
            }

            let mouse = &mut mice[idx];
            forward_buf.clear();

            match mouse.device.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        let is_middle =
                            ev.event_type() == EventType::KEY && ev.code() == Key::BTN_MIDDLE.code();

                        if is_middle {
                            if ev.value() == 1
                                && last_trigger.elapsed() >= Duration::from_millis(120)
                            {
                                last_trigger = Instant::now();
                                toggle_menu(&ui_bin, &mut active_child, config_path.as_ref());
                            }
                            continue;
                        }

                        if mouse.virtual_dev.is_some() {
                            forward_buf.push(ev);
                        }
                    }

                    if let Some(vdev) = mouse.virtual_dev.as_mut()
                        && !forward_buf.is_empty()
                    {
                        let _ = vdev.emit(&forward_buf);
                    }
                }
                Err(e) if !is_fatal_io_error(&e) => {}
                Err(e) => {
                    eprintln!(
                        "pengdol-daemon: error leyendo '{}' ({e}); desconectando dispositivo.",
                        mouse.name
                    );
                    disconnected_indices.push(idx);
                }
            }
        }

        if !disconnected_indices.is_empty() {
            for idx in disconnected_indices.drain(..).rev() {
                let mut removed = mice.remove(idx);
                if removed.virtual_dev.is_some() {
                    let _ = removed.device.ungrab();
                }
                eprintln!("🐧 pengdol-daemon: ratón desconectado: {}", removed.name);
            }
            pollfds_dirty = true;
            if mice.is_empty() && inotify_fd.is_some() {
                eprintln!(
                    "pengdol-daemon: sin ratones activos; esperando reconexión en /dev/input..."
                );
            }
        }

        // Process /dev/input hotplug events after removing dead fds so reconnected devices re-attach cleanly
        if let Some(ifd) = inotify_fd {
            match classify_fd_revents(pollfds[1].revents) {
                PollAction::Disconnect => {
                    eprintln!("pengdol-daemon: aviso: watcher inotify cerrado.");
                    unsafe { libc::close(ifd) };
                    inotify_fd = None;
                    pollfds_dirty = true;
                }
                PollAction::Read => match drain_inotify_event_names(ifd) {
                    Ok(names) => {
                        for name in names {
                            let path = Path::new("/dev/input").join(name);
                            if try_attach_mouse_path(path, passive, &mut mice) {
                                pollfds_dirty = true;
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("pengdol-daemon: aviso leyendo inotify ({e}); desactivando watcher.");
                        unsafe { libc::close(ifd) };
                        inotify_fd = None;
                        pollfds_dirty = true;
                    }
                },
                PollAction::None => {}
            }
        }

        if mice.is_empty() && inotify_fd.is_none() {
            run_result = Err("Todos los ratones se desconectaron.".to_string());
            break;
        }
    }

    if let Some(mut child) = active_child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    for mouse in &mut mice {
        if mouse.virtual_dev.is_some() {
            let _ = mouse.device.ungrab();
        }
    }
    unsafe {
        if let Some(ifd) = inotify_fd {
            libc::close(ifd);
        }
        libc::close(sfd);
    }
    if run_result.is_ok() {
        eprintln!("🐧 pengdol-daemon detenido limpiamente.");
    }
    run_result
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut passive = false;
    let mut config_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" | "help" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "--passive" => passive = true,
            "--config" | "-c" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    config_path = Some(PathBuf::from(p));
                } else {
                    eprintln!("Error: --config requiere una ruta");
                    return ExitCode::FAILURE;
                }
            }
            other => {
                eprintln!("Argumento desconocido: {other}\nUsa `pengdol-daemon --help`.");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    match run(passive, config_path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("pengdol-daemon: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::fs::File;

    #[test]
    fn classify_revents_detects_disconnect_flags() {
        assert_eq!(classify_fd_revents(0), PollAction::None);
        assert_eq!(classify_fd_revents(libc::POLLIN), PollAction::Read);
        assert_eq!(classify_fd_revents(libc::POLLHUP), PollAction::Disconnect);
        assert_eq!(classify_fd_revents(libc::POLLERR), PollAction::Disconnect);
        assert_eq!(classify_fd_revents(libc::POLLNVAL), PollAction::Disconnect);
        assert_eq!(
            classify_fd_revents(libc::POLLIN | libc::POLLHUP),
            PollAction::Disconnect
        );
        assert_eq!(
            classify_fd_revents(libc::POLLHUP | libc::POLLERR),
            PollAction::Disconnect
        );
    }

    #[test]
    fn fatal_io_error_distinguishes_transient_and_disconnect() {
        let would_block = std::io::Error::from(std::io::ErrorKind::WouldBlock);
        let interrupted = std::io::Error::from(std::io::ErrorKind::Interrupted);
        let enodev = std::io::Error::from_raw_os_error(libc::ENODEV);
        let ebadf = std::io::Error::from_raw_os_error(libc::EBADF);

        assert!(!is_fatal_io_error(&would_block));
        assert!(!is_fatal_io_error(&interrupted));
        assert!(is_fatal_io_error(&enodev));
        assert!(is_fatal_io_error(&ebadf));
    }

    #[test]
    fn closed_pipe_triggers_disconnect_instead_of_busy_loop() {
        let mut fds = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let (read_fd, write_fd) = (fds[0], fds[1]);

        // Closing the write end makes the kernel report POLLHUP on read_fd,
        // matching what happens when a USB/HID evdev device disconnects.
        unsafe { libc::close(write_fd) };

        let mut pollfds = vec![libc::pollfd {
            fd: read_fd,
            events: libc::POLLIN,
            revents: 0,
        }];
        let rc = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 100) };
        assert_eq!(rc, 1);
        assert_eq!(
            classify_fd_revents(pollfds[0].revents),
            PollAction::Disconnect
        );

        // Removing the disconnected fd prevents subsequent poll() busy-loops.
        pollfds.remove(0);
        assert!(pollfds.is_empty());

        unsafe { libc::close(read_fd) };
    }

    #[test]
    fn inotify_drains_and_filters_only_event_nodes() {
        let unique = format!(
            "pengdol-inotify-test-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let c_dir = CString::new(dir.to_str().unwrap()).expect("cstring");
        let ifd = setup_inotify(&c_dir).expect("setup inotify");

        File::create(dir.join("event42")).expect("create event42");
        File::create(dir.join("mouse0")).expect("create mouse0");
        File::create(dir.join("event7")).expect("create event7");

        let mut pfd = libc::pollfd {
            fd: ifd,
            events: libc::POLLIN,
            revents: 0,
        };
        let rc = unsafe { libc::poll(&mut pfd, 1, 200) };
        assert_eq!(rc, 1);
        assert_eq!(classify_fd_revents(pfd.revents), PollAction::Read);

        let names = drain_inotify_event_names(ifd).expect("drain inotify");
        assert!(names.contains(&"event42".to_string()));
        assert!(names.contains(&"event7".to_string()));
        assert!(!names.contains(&"mouse0".to_string()));

        // After draining, poll must sleep (timeout 10ms -> rc == 0), confirming 0 busy-loop.
        pfd.revents = 0;
        let rc_after = unsafe { libc::poll(&mut pfd, 1, 10) };
        assert_eq!(rc_after, 0);

        unsafe { libc::close(ifd) };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
