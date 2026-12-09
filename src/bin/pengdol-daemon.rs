use evdev::{
    AttributeSet, Device, EventType, InputEvent, Key, RelativeAxisType,
    uinput::{VirtualDevice, VirtualDeviceBuilder},
};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

struct WatchedMouse {
    name: String,
    device: Device,
    virtual_dev: Option<VirtualDevice>,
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

fn open_mice(passive: bool) -> Result<Vec<WatchedMouse>, String> {
    let mut mice = Vec::new();
    let mut saw_any_device = false;

    for (_path, mut dev) in evdev::enumerate() {
        saw_any_device = true;
        if !is_physical_mouse(&dev) {
            continue;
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
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }

        mice.push(WatchedMouse {
            name,
            device: dev,
            virtual_dev,
        });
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
    let mut mice = open_mice(passive)?;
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

    // Pre-allocate pollfds once: slot 0 = signalfd, slots 1.. = physical mice.
    // Zero heap allocations in the input hot loop, and timeout = -1 => 0 wakeups/sec in idle!
    let mut pollfds: Vec<libc::pollfd> = Vec::with_capacity(mice.len() + 1);
    pollfds.push(libc::pollfd {
        fd: sfd,
        events: libc::POLLIN,
        revents: 0,
    });
    for m in &mice {
        pollfds.push(libc::pollfd {
            fd: m.device.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
    }

    let mut active_child: Option<Child> = None;
    let mut last_trigger = Instant::now() - Duration::from_secs(1);
    let mut forward_buf: Vec<InputEvent> = Vec::with_capacity(32);
    let mut stop = false;

    while !stop {
        for pfd in &mut pollfds {
            pfd.revents = 0;
        }

        // Sleep infinitely in kernel until a mouse event or signal (SIGINT/SIGTERM/SIGCHLD) arrives.
        let rc = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, -1) };
        if rc <= 0 {
            continue;
        }

        // Drain signalfd if ready
        if (pollfds[0].revents & libc::POLLIN) != 0 {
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

        if stop {
            break;
        }

        for (idx, pfd) in pollfds[1..].iter().enumerate() {
            if (pfd.revents & libc::POLLIN) == 0 {
                continue;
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
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => {
                    eprintln!("pengdol-daemon: aviso leyendo '{}': {e}", mouse.name);
                }
            }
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
        libc::close(sfd);
    }
    eprintln!("🐧 pengdol-daemon detenido limpiamente.");
    Ok(())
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
