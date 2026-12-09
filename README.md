<p align="center">
  <img src="assets/pengdol.png" alt="Pengdol logo" width="180" />
</p>

<h1 align="center">펭돌 (Pengdol)</h1>

<p align="center">
  Menú radial minimalista, nativo y ultraligero en <strong>Rust</strong> para <strong>KDE Plasma Wayland</strong><br/>
  <em>Sin Electron · Sin WebView · Sin plugins de KWin · 0.41 MiB PSS en reposo</em>
</p>

---

## ¿Qué es Pengdol?

**펭돌 (*Pengdol*)** = 펭귄 (*pingüino*) + 돌다 (*girar*).

Nace como una alternativa nativa, rápida y mínima a menús radiales basados en Electron (como Kando):

- **Disparo global con la rueda central (`BTN_MIDDLE`):** intercepta el click central vía `evdev` + `uinput` (eliminando la nota pegada por defecto de Plasma) desde un daemon dedicado sin dependencias gráficas.
- **Cero ventanas en reposo:** mientras está cerrado **no existe ninguna capa ni ventana encima de tu pantalla**. Al pulsar la rueda central aparece bajo el cursor (`wlr-layer-shell` + `wl_subsurface` + `wp_viewporter` + `wp_fractional_scale_v1`), ejecuta tu acción y se destruye al instante.
- **Diseño editorial en arcos curvos:** gajos redondeados (`capsule`, `arc` o `donut`) con lectura limpia en el círculo central, submenús anidados y soporte nativo para pantallas HiDPI con escalado fraccional.
- **Configuración flexible:** edita `~/.config/pengdol/config.toml` a mano (recarga instantánea en cada apertura) o haz click en el centro (`⚙`) para abrir el panel visual `pengdol-config` (solo existe mientras lo usas).
- **Aislamiento limpio de procesos:** las apps lanzadas desde Pengdol se ejecutan en su propio scope de usuario (`systemd-run --user --slice=app.slice`), así que reiniciar el daemon nunca cierra tus aplicaciones.

---

## Consumo real medido y optimizaciones

Medido en **CachyOS Linux** (`Linux 7.3.6`), **KDE Plasma 6.8.3 / KWin Wayland**, monitor principal **2560×1440 lógico @ 1.5× HiDPI** (`HDMI-A-2`) con 2 ratones físicos conectados (`Logitech USB Receiver Mouse` + `RDR Rainy 75 Mouse`), usando `/proc/<pid>/status` y `/proc/<pid>/smaps_rollup`.

### Consumo actual en producción

| Proceso / Estado | PSS *(RAM real proporcional)* | Private Dirty *(heap/stack propio)* | VmRSS | Framebuffer SHM (`RssShmem`) | CPU | Wakeups/s (idle) | Librerías `.so` (`ldd`) | Tamaño binario |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Idle — `pengdol-daemon`** *(siempre activo)* | **423 KiB (0.41 MiB)** | **136 KiB** | 2.48 MiB | 0 KiB | **0.0%** | **0 / s** | **3** | **353 KiB** |
| **Activo — `pengdol show`** *(solo ~1s abierto)* | **7.22 MiB** | 4.49 MiB | 22.4 MiB | **1.18 MiB** | ~1.6% pico | — | 41 | **841 KiB** |
| **Panel — `pengdol-config`** *(opcional, bajo demanda)* | ~113 MiB | ~58.6 MiB | ~215 MiB | ~18.2 MiB | — | — | GTK4/Py | 49 KiB |

> **En reposo (99.9% del tiempo)** solo corre `pengdol-daemon`: **0.41 MiB de PSS**, **136 KiB de memoria privada**, **0.0% de CPU** y **0 despertadores por segundo**. Cuando cierras el menú radial o el panel de configuración, su memoria vuelve a **0 MiB**.

### Impacto de las optimizaciones aplicadas (Antes vs. Después)

| Métrica | Versión inicial | Versión optimizada | Mejora |
| :--- | ---: | ---: | ---: |
| **Daemon en idle — PSS** | 1,664 KiB (1.62 MiB) | **423 KiB (0.41 MiB)** | **−74.6%** *(3.9× menos)* |
| **Daemon en idle — Private Dirty** | 816 KiB | **136 KiB** | **−83.3%** *(6.0× menos)* |
| **Daemon en idle — VmRSS** | 8,576 KiB (8.38 MiB) | **2,536 KiB (2.48 MiB)** | **−70.4%** *(3.4× menos)* |
| **Daemon en idle — VmSize** | 24,080 KiB (23.5 MiB) | **3,712 KiB (3.62 MiB)** | **−84.6%** *(6.5× menos)* |
| **Daemon en idle — Librerías cargadas** | 41 `.so` (Cairo/Pango/X11…) | **3 `.so`** (`libc`, `libgcc_s`, `ld-linux`) | **−92.7%** |
| **Daemon en idle — Timer wakeups** | 2 / seg (`poll(..., 500)`) | **0 / seg** (`signalfd` + `poll(-1)`) | **−100%** |
| **Menú activo (4K @ 1.5×) — SHM Framebuffer** | 54,804 KiB (53.5 MiB) | **1,208 KiB (1.18 MiB)** | **−97.8%** *(45.4× menos)* |
| **Menú activo (4K @ 1.5×) — PSS** | 34,016 KiB (33.2 MiB) | **7,391 KiB (7.22 MiB)** | **−78.3%** *(4.6× menos)* |
| **Menú activo (4K @ 1.5×) — VmRSS** | 76,588 KiB (74.8 MiB) | **22,988 KiB (22.4 MiB)** | **−70.0%** *(3.3× menos)* |

### Cómo se consigue este rendimiento

1. **Separación de binarios (`pengdol-daemon` sin pila gráfica):** el daemon de `evdev`/`uinput` se compila como binario independiente de 353 KiB enlazado solo a `libc` y `libgcc_s` (sin mapear Cairo, Pango, HarfBuzz, Freetype, Fontconfig, GLib ni Wayland). Ejecutar `pengdol daemon` hace `exec()` directo a `pengdol-daemon` para liberar la imagen gráfica.
2. **Bucle de eventos sin polling y sin asignaciones en caliente:** `pengdol-daemon` integra `SIGINT`, `SIGTERM` y `SIGCHLD` vía Linux `signalfd` junto con los descriptores `evdev` en un vector `pollfd` preasignado una sola vez y duerme con `poll(..., -1)`. Resultado: **0 wakeups/s** en reposo, cero `Vec` alocados por evento de ratón y recolección instantánea de hijos sin zombis.
3. **Renderizado Wayland compacto (`wl_subsurface` + `wp_viewporter` + `wp_fractional_scale_v1`):**
   - La capa padre `Layer::Overlay` a pantalla completa (necesaria en Wayland para leer la `(x, y)` del cursor al instante y capturar clicks fuera) usa un **buffer SHM de 1×1 píxel (4 bytes)** escalado por GPU vía `wp_viewport` para el oscurecimiento opcional del fondo (`dim_screen`).
   - El menú radial se dibuja en una **subsuperficie compacta** (`wl_subsurface`, ~400×400 px lógicos) con región de entrada vacía (el puntero sigue unificado en la capa padre) y escala fraccional nativa 1:1 (`wp_fractional_scale_v1`), reduciendo el framebuffer SHM de **53.5 MiB a 1.18 MiB** en pantallas 4K/HiDPI y acelerando los redibujados de hover a sub-milisegundos.
   - Si el compositor no expone `wp_viewporter` o `wl_subcompositor`, hace fallback automático al modo fullscreen tradicional.
   - Las descripciones de fuente Pango (`FontDescription`) se cachean al arrancar en lugar de parsearse en cada frame.
4. **Aislamiento de cgroup en systemd:** las aplicaciones lanzadas por Pengdol se inician con `systemd-run --user --quiet --collect --slice=app.slice` (con fallback a `setsid()`), y el servicio usa `KillMode=process`.
5. **Perfil de compilación optimizado:** `lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, `panic = "abort"`, `strip = true`, y `smithay-client-toolkit` sin `calloop` innecesario.

---

## Arquitectura

```text
[Ratón físico /dev/input/event*]
        │
        ▼  (evdev + signalfd + poll(-1) · 0.41 MiB PSS · 0% CPU)
┌────────────────────────┐
│     pengdol-daemon     │──► Reenvía resto de eventos vía /dev/uinput
└───────────┬────────────┘
            │  BTN_MIDDLE (interceptado)
            ▼  spawn bajo demanda
┌────────────────────────┐
│      pengdol show      │──► Capa padre Layer::Overlay (1×1 px SHM · 4 B)
│  (Wayland + Cairo/Pango│    └─ wl_subsurface compacta (~400×400 px · ~1.2 MiB)
└───────────┬────────────┘
            │  Acción elegida → destruye ventana y sale (0 MiB)
            ▼
  systemd-run --user --slice=app.slice  (o Klipper / pengdol-config)
```

---

## Requisitos

- **Compositor Wayland** con soporte `zwlr_layer_shell_v1` (probado en **KDE Plasma 6 / KWin Wayland**; compatible también con wlroots/Hyprland/Sway).
- **Para compilar:** `cargo`/`rustc`, `cairo`, `pango`, `libxkbcommon`, `pkg-config`.
- **Para el panel gráfico opcional (`pengdol-config`):** `python3` + PyGObject (`GTK 4`). Si prefieres editar `config.toml` en tu editor de texto, no necesitas Python ni GTK4.

---

## Instalación

```bash
git clone https://github.com/AlPeFe/pengdol.git
cd pengdol
./install.sh
```

O de forma manual:

```bash
cargo build --release
install -Dm755 target/release/pengdol ~/.local/bin/pengdol
install -Dm755 target/release/pengdol-daemon ~/.local/bin/pengdol-daemon
install -Dm755 ui/pengdol-config.py ~/.local/bin/pengdol-config
install -Dm644 assets/pengdol.png ~/.local/share/pengdol/pengdol.png
install -Dm644 packaging/pengdol.service ~/.config/systemd/user/pengdol.service
pengdol init-config
```

### Activar el click central del ratón (`pengdol.service`)

Para leer `/dev/input/event*` e interceptar `BTN_MIDDLE` sin permisos de `root`, da permisos al grupo `input` y `/dev/uinput` una sola vez:

```bash
sudo usermod -aG input "$USER"
sudo cp packaging/99-pengdol-uinput.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger /dev/uinput
```

Opcionalmente, desactiva la acción por defecto del botón central en el escritorio de KDE Plasma (pegar nota):

```bash
kwriteconfig6 --file plasma-org.kde.plasma.desktop-appletsrc \
  --group ActionPlugins --group 0 --key 'MiddleButton;NoModifier' --delete
```

Cierra e inicia sesión una vez (para aplicar el grupo `input`) y activa el servicio de usuario:

```bash
systemctl --user daemon-reload
systemctl --user enable --now pengdol.service
```

*(Si quieres probarlo al instante sin cerrar sesión: `sg input -c "~/.local/bin/pengdol-daemon"`.)*

---

## Uso y controles

```bash
pengdol show            # Abre el menú radial bajo el cursor
pengdol show --center   # Abre el menú centrado en la pantalla
pengdol config          # Abre el panel visual de configuración
pengdol daemon          # Lanza pengdol-daemon (intercepta BTN_MIDDLE)
pengdol daemon --passive # Solo escucha evdev sin interceptar el click central
```

- **Click izquierdo en un gajo:** ejecuta la acción o entra en el submenú.
- **Click izquierdo en el centro (`⚙`):** abre `pengdol-config` (dentro de un submenú, vuelve atrás `←`).
- **Click derecho / `Backspace`:** vuelve al nivel anterior o cierra.
- **Click fuera / rueda central / `Esc` / `q`:** cierra sin ejecutar nada.
- **Teclas `1`–`9`:** disparan directamente la opción 1–9.

---

## Configuración (`~/.config/pengdol/config.toml`)

El archivo se recarga automáticamente cada vez que abres el menú:

```toml
[appearance]
scale = 1.0
radius = 92.0
inner_radius = 48.0
shape = "capsule" # "capsule" | "arc" | "donut"
palette = ["#f7dc6f", "#9ab16c", "#f7b7d2", "#b9cef2", "#f6b88e", "#8fd3c8", "#c5b3f6", "#e8958f"]
background_color = "#16181fed"
border_color = "#ffffff28"
text_color = "#f4f2ec"
font = "Sans Bold 10.5"
icon_font = "Sans 13"
dim_screen = 0.22
show_orbit_ring = false

[[items]]
label = "Terminal"
icon = "⌘"
action = { exec = "kitty" }

[[items]]
label = "Sistema"
icon = "◈"

  [[items.submenu]]
  label = "Bloquear"
  icon = "⊘"
  action = { exec = "loginctl lock-session" }

  [[items.submenu]]
  label = "GitHub"
  icon = "↗"
  action = { url = "https://github.com" }

  [[items.submenu]]
  label = "Saludo"
  icon = "◦"
  action = { copy = "Hola desde Pengdol" }
```

Acciones soportadas:
- `action = { exec = "comando ..." }` — lanza cualquier app o comando shell en su propio scope systemd.
- `action = { url = "https://..." }` — abre con `xdg-open`.
- `action = { copy = "texto" }` — copia al portapapeles vía Klipper nativo de KDE (`qdbus6`), con fallback a `wl-copy`.
- `[[items.submenu]]` — submenús anidados con profundidad arbitraria.

---

## Licencia

[MIT](LICENSE)
