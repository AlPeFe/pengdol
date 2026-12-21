<p align="center">
  <img src="assets/pengdol.png" alt="Pengdol logo" width="160" />
</p>

<h1 align="center">펭돌 (Pengdol)</h1>

<p align="center">
  Menú radial minimalista y nativo en <strong>Rust</strong> para <strong>KDE Plasma Wayland</strong>.<br/>
  Pulsa la rueda central del ratón, elige una acción y sigue trabajando.
</p>

<p align="center">
  <img src="assets/benchmarks.png" alt="Consumo real de Pengdol en reposo y trabajando" width="100%" />
</p>

## Qué hace

- **Click central global (`BTN_MIDDLE`):** abre la rueda bajo tu cursor desde cualquier ventana o escritorio.
- **Cero carga en reposo:** sin Electron, sin WebView y sin ventanas invisibles mientras está cerrado.
- **Totalmente configurable:** haz click en el centro (`⚙`) para abrir el panel visual o edita `~/.config/pengdol/config.toml` directamente.
- **Acciones:** lanzar aplicaciones o scripts, abrir URLs, copiar textos al portapapeles y organizar submenús anidados.

## Instalación

Requisitos: `cargo`/`rustc`, `cairo`, `pango`, `libxkbcommon`, `pkg-config` *(y `python3` + `GTK4` solo si quieres usar el panel gráfico de ajustes)*.

```bash
git clone https://github.com/AlPeFe/pengdol.git
cd pengdol
./install.sh
```

### Activar el click central automático

Configura los permisos de entrada una sola vez:

```bash
sudo usermod -aG input "$USER"
sudo cp packaging/99-pengdol-uinput.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger /dev/uinput
```

Opcional — desactivar la nota pegada por defecto de KDE Plasma al pulsar la rueda central:

```bash
kwriteconfig6 --file plasma-org.kde.plasma.desktop-appletsrc \
  --group ActionPlugins --group 0 --key 'MiddleButton;NoModifier' --delete
```

Cierra e inicia sesión una vez y activa el servicio:

```bash
systemctl --user enable --now pengdol.service
```

## Controles

- **Rueda central:** abre o cierra el menú.
- **Click izquierdo:** ejecuta una opción o abre un submenú.
- **Click en el centro (`⚙`):** abre el configurador *(en submenús, vuelve atrás)*.
- **Click derecho / `Backspace`:** volver atrás o cerrar.
- **Click fuera / `Esc` / `q`:** cerrar.
- **Teclas `1`–`9`:** acceso rápido a cada opción.

## Licencia

[MITNC-1.0](LICENSE)
