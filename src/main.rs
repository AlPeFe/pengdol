mod actions;
mod config;
mod ui;

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn print_help() {
    println!(
        r#"🐧 펭돌 (pengdol) — Menú radial nativo y ultraligero para KDE Plasma Wayland

USO:
  pengdol [show] [--center] [--config <RUTA>]
      Abre el menú radial bajo el cursor (o centrado con --center), ejecuta la acción y sale.

  pengdol daemon [--passive] [--config <RUTA>]
      Escucha el click de la rueda central (BTN_MIDDLE) en segundo plano (~2 MB RAM, 0% CPU).
      Por defecto intercepta el click central vía uinput (desactiva la nota de KDE).
      Con --passive solo lee evdev sin interceptar.

  pengdol config [--config <RUTA>]
      Abre el panel visual minimalista de configuración (también accesible haciendo click en el centro de la rueda).

  pengdol init-config [--config <RUTA>]
      Crea un archivo de configuración inicial si todavía no existe.

CONFIGURACIÓN:
  {}
"#,
        config::default_config_path().display()
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut subcommand = "show";
    let mut config_path: Option<PathBuf> = None;
    let mut force_center = false;
    let mut passive = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" | "help" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "show" => subcommand = "show",
            "daemon" => subcommand = "daemon",
            "config" => subcommand = "config",
            "init-config" => subcommand = "init-config",
            "--center" => force_center = true,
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
                eprintln!("Argumento desconocido: {other}\nUsa `pengdol --help` para ver opciones.");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    let result = match subcommand {
        "init-config" => {
            let path = config_path.unwrap_or_else(config::default_config_path);
            config::ensure_default_config(&path).map(|created| {
                if created {
                    println!("🐧 Configuración creada en {}", path.display());
                } else {
                    println!("🐧 Ya existe configuración en {}", path.display());
                }
            })
        }
        "daemon" => exec_daemon(passive, config_path.as_deref()),
        "config" => {
            let path = config_path.unwrap_or_else(config::default_config_path);
            config::ensure_default_config(&path)
                .and_then(|_| actions::open_config_panel(Some(&path)))
        }
        "show" => {
            let custom_cfg = config_path.clone();
            config::load_config(config_path.as_deref()).and_then(|cfg| {
                if let Some(action) = ui::run_menu(cfg, force_center)? {
                    match action {
                        config::Action::OpenConfig => {
                            actions::open_config_panel(custom_cfg.as_deref())?;
                        }
                        other => actions::execute_action(&other)?,
                    }
                }
                Ok(())
            })
        }
        _ => unreachable!(),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("pengdol: {err}");
            ExitCode::FAILURE
        }
    }
}

fn exec_daemon(passive: bool, config_path: Option<&std::path::Path>) -> Result<(), String> {
    let daemon_bin = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("pengdol-daemon")))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("pengdol-daemon"));

    let mut cmd = Command::new(&daemon_bin);
    if passive {
        cmd.arg("--passive");
    }
    if let Some(cfg) = config_path {
        cmd.arg("--config").arg(cfg);
    }

    // Replace current process image so Cairo/Pango/Wayland shared libs are completely unmapped.
    let err = cmd.exec();
    Err(format!(
        "No se pudo ejecutar `{}`: {err}",
        daemon_bin.display()
    ))
}
