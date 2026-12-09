#!/usr/bin/env python3
"""
Pengdol (펭돌) — Minimalist GTK4/Libadwaita configuration panel.
Runs only while open (0 MB when closed), edits ~/.config/pengdol/config.toml.
"""

import argparse
import os
import re
import shlex
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gio, GLib, Gtk

MINIMAL_SYMBOLS = ["⌘", "◎", "▤", "◫", "◈", "✦", "↗", "⊘", "✎", "◷", "♪", "▸"]

APPEARANCE_DEFAULTS = {
    "scale": 1.0,
    "radius": 92.0,
    "inner_radius": 48.0,
    "shape": "capsule",
    "palette": [
        "#f7dc6f",
        "#9ab16c",
        "#f7b7d2",
        "#b9cef2",
        "#f6b88e",
        "#8fd3c8",
        "#c5b3f6",
        "#e8958f",
    ],
    "background_color": "#16181fed",
    "hover_color": "#f4f2ecfa",
    "accent_color": "#14161c",
    "border_color": "#ffffff26",
    "glow_color": "#f7dc6f",
    "text_color": "#f4f2ec",
    "font": "Sans Bold 10.5",
    "icon_font": "Sans 13",
    "show_mascot": False,
    "dim_screen": 0.22,
    "show_orbit_ring": False,
}

PRESETS = [
    (
        "Pastel Cápsula",
        {
            "shape": "capsule",
            "palette": [
                "#f7dc6f",
                "#9ab16c",
                "#f7b7d2",
                "#b9cef2",
                "#f6b88e",
                "#8fd3c8",
                "#c5b3f6",
                "#e8958f",
            ],
            "background_color": "#16181fed",
            "border_color": "#ffffff28",
            "text_color": "#f4f2ec",
            "dim_screen": 0.22,
            "show_orbit_ring": False,
        },
    ),
    (
        "Pengdol Logo",
        {
            "shape": "capsule",
            "palette": [
                "#64b96a",
                "#3998d6",
                "#f06c3b",
                "#f6c844",
                "#3fb2a6",
                "#6a87a8",
                "#f28bb2",
                "#9b87f5",
            ],
            "background_color": "#14161cf0",
            "border_color": "#ffffff2c",
            "text_color": "#f4f2ec",
            "dim_screen": 0.22,
            "show_orbit_ring": False,
        },
    ),
    (
        "Anillo Fino",
        {
            "shape": "arc",
            "palette": [
                "#3b82f6",
                "#6366f1",
                "#10b981",
                "#f59e0b",
                "#f43f5e",
                "#14b8a6",
                "#a855f7",
                "#94a3b8",
            ],
            "background_color": "#15171ef0",
            "border_color": "#ffffff22",
            "text_color": "#f8fafc",
            "dim_screen": 0.24,
            "show_orbit_ring": False,
        },
    ),
    (
        "Editorial Rosa",
        {
            "shape": "donut",
            "palette": [
                "#ff2166",
                "#eceef2",
                "#b2b6c2",
                "#181a20",
                "#ff6b98",
                "#d5d8e0",
            ],
            "background_color": "#181a20f2",
            "border_color": "#ffffff26",
            "text_color": "#f8fafc",
            "dim_screen": 0.22,
            "show_orbit_ring": False,
        },
    ),
]

CSS = b"""
window, .background {
    background-color: #111216;
    color: #f4f2ec;
}
headerbar {
    background-color: #111216;
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
    box-shadow: none;
    min-height: 50px;
}
.pengdol-sidebar {
    background-color: #14161b;
    border-right: 1px solid rgba(255, 255, 255, 0.08);
}
.pengdol-list {
    background-color: transparent;
}
.pengdol-list row {
    border-radius: 10px;
    margin: 2px 8px;
    padding: 8px 10px;
    transition: background-color 120ms ease;
}
.pengdol-list row:selected {
    background-color: #f4f2ec;
    color: #111216;
}
.pengdol-list row:selected .dim-label,
.pengdol-list row:selected .pengdol-badge {
    color: #111216;
    opacity: 0.72;
}
.pengdol-badge {
    font-size: 11px;
    opacity: 0.55;
}
.pengdol-card {
    background-color: #171920;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 12px;
    padding: 14px 16px;
}
.pengdol-section-title {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
    opacity: 0.52;
}
.pengdol-mono {
    font-family: monospace;
}
.pengdol-sym-btn {
    min-width: 30px;
    min-height: 28px;
    padding: 0 6px;
    border-radius: 8px;
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.08);
}
.pengdol-sym-btn:hover {
    background-color: rgba(244, 242, 236, 0.16);
}
.pengdol-mode-btn, .pengdol-tab-btn, .pengdol-preset-btn {
    border-radius: 8px;
    padding: 6px 12px;
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.08);
}
.pengdol-mode-btn:checked, .pengdol-tab-btn:checked {
    background-color: #f4f2ec;
    color: #111216;
    border-color: #f4f2ec;
    font-weight: 600;
}
.pengdol-preset-btn:hover {
    background-color: rgba(244, 242, 236, 0.14);
}
.pengdol-save-btn {
    background-color: #78c57e;
    color: #111216;
    font-weight: 700;
    border-radius: 8px;
    padding: 4px 14px;
}
.pengdol-save-btn:hover {
    background-color: #8ad38f;
}
.pengdol-app-list {
    background-color: #121419;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 10px;
}
.pengdol-app-list row {
    padding: 6px 10px;
    border-radius: 6px;
    margin: 2px 4px;
}
.pengdol-app-list row:selected {
    background-color: rgba(120, 197, 126, 0.22);
}
.pengdol-val-lbl {
    font-family: monospace;
    font-size: 12px;
    opacity: 0.78;
    min-width: 52px;
}
"""


def default_config_path() -> Path:
    xdg = os.environ.get("XDG_CONFIG_HOME", "").strip()
    if xdg:
        return Path(xdg) / "pengdol" / "config.toml"
    return Path.home() / ".config" / "pengdol" / "config.toml"


def find_logo_path() -> Path | None:
    candidates = [
        Path(__file__).resolve().parent.parent / "assets" / "pengdol.png",
        Path.home() / ".local" / "share" / "pengdol" / "pengdol.png",
        Path("/usr/local/share/pengdol/pengdol.png"),
        Path("/usr/share/pengdol/pengdol.png"),
    ]
    for p in candidates:
        if p.exists():
            return p
    return None


def find_pengdol_bin() -> str:
    candidates = [
        Path.home() / ".local" / "bin" / "pengdol",
        Path(__file__).resolve().parent.parent / "target" / "release" / "pengdol",
    ]
    for p in candidates:
        if p.exists():
            return str(p)
    return shutil.which("pengdol") or "pengdol"


def clean_desktop_exec(raw: str) -> str:
    return re.sub(r"\s+%[a-zA-Z]", "", raw).strip()


def scan_installed_apps() -> list[tuple[str, str]]:
    app_dirs = [
        Path("/usr/share/applications"),
        Path("/usr/local/share/applications"),
        Path.home() / ".local" / "share" / "applications",
        Path("/var/lib/flatpak/exports/share/applications"),
        Path.home() / ".local" / "share" / "flatpak" / "exports" / "share" / "applications",
    ]
    seen: dict[str, str] = {}

    for directory in app_dirs:
        if not directory.is_dir():
            continue
        for desktop_file in directory.glob("*.desktop"):
            try:
                text = desktop_file.read_text(encoding="utf-8", errors="ignore")
            except OSError:
                continue

            in_main = False
            name = None
            exec_cmd = None
            hidden = False
            entry_type = None

            for line in text.splitlines():
                s = line.strip()
                if not s or s.startswith("#"):
                    continue
                if s.startswith("["):
                    in_main = s == "[Desktop Entry]"
                    continue
                if not in_main or "=" not in s:
                    continue
                k, v = s.split("=", 1)
                k = k.strip()
                v = v.strip()
                if k == "Type":
                    entry_type = v
                elif k in ("NoDisplay", "Hidden") and v.lower() == "true":
                    hidden = True
                elif k == "Name" and name is None:
                    name = v
                elif k == "Exec" and exec_cmd is None:
                    exec_cmd = clean_desktop_exec(v)

            if hidden or entry_type != "Application" or not name or not exec_cmd:
                continue
            seen.setdefault(name, exec_cmd)

    return sorted(seen.items(), key=lambda pair: pair[0].lower())


def toml_escape(s: str) -> str:
    return (
        '"'
        + s.replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("\n", "\\n")
        .replace("\r", "\\r")
        .replace("\t", "\\t")
        + '"'
    )


def format_value(val) -> str:
    if isinstance(val, bool):
        return "true" if val else "false"
    if isinstance(val, list):
        return "[" + ", ".join(format_value(v) for v in val) + "]"
    if isinstance(val, float):
        return f"{val:.2f}".rstrip("0").rstrip(".") if "." in f"{val:.2f}" else str(val)
    if isinstance(val, int):
        return str(val)
    return toml_escape(str(val))


def serialize_action(action: dict) -> str | None:
    if not isinstance(action, dict):
        return None
    for key in ("exec", "url", "copy"):
        if key in action and isinstance(action[key], str):
            return f"{{ {key} = {toml_escape(action[key])} }}"
    return None


def serialize_item(item: dict, header: str, indent: str = "") -> list[str]:
    lines = [f"{indent}{header}"]
    lines.append(f"{indent}label = {toml_escape(str(item.get('label', 'Opción')))}")
    icon = item.get("icon")
    if icon:
        lines.append(f"{indent}icon = {toml_escape(str(icon))}")
    color = item.get("color")
    if color:
        lines.append(f"{indent}color = {toml_escape(str(color))}")

    submenu = item.get("submenu") or []
    if submenu:
        for sub in submenu:
            lines.append("")
            lines.extend(
                serialize_item(sub, f"[[{header.strip('[]')}.submenu]]", indent + "  ")
            )
    else:
        act_str = serialize_action(item.get("action") or {})
        if act_str:
            lines.append(f"{indent}action = {act_str}")
    return lines


def dump_config_toml(data: dict) -> str:
    lines = [
        "# 펭돌 (Pengdol) - Menú radial ligero para KDE Plasma Wayland",
        "# Editado con el panel de configuración de Pengdol.",
        "",
    ]

    appearance = data.get("appearance") or {}
    if appearance:
        lines.append("[appearance]")
        for k, v in appearance.items():
            if v is not None:
                lines.append(f"{k} = {format_value(v)}")
        lines.append("")

    for item in data.get("items") or []:
        lines.extend(serialize_item(item, "[[items]]"))
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def hex_to_rgba(hex_str: str) -> Gdk.RGBA:
    rgba = Gdk.RGBA()
    s = hex_str.strip().lstrip("#")
    try:
        if len(s) == 6:
            rgba.red = int(s[0:2], 16) / 255.0
            rgba.green = int(s[2:4], 16) / 255.0
            rgba.blue = int(s[4:6], 16) / 255.0
            rgba.alpha = 1.0
            return rgba
        if len(s) == 8:
            rgba.red = int(s[0:2], 16) / 255.0
            rgba.green = int(s[2:4], 16) / 255.0
            rgba.blue = int(s[4:6], 16) / 255.0
            rgba.alpha = int(s[6:8], 16) / 255.0
            return rgba
    except ValueError:
        pass
    rgba.parse("#1e212a")
    return rgba


def rgba_to_hex(rgba: Gdk.RGBA) -> str:
    r = max(0, min(255, round(rgba.red * 255)))
    g = max(0, min(255, round(rgba.green * 255)))
    b = max(0, min(255, round(rgba.blue * 255)))
    a = max(0, min(255, round(rgba.alpha * 255)))
    return f"#{r:02x}{g:02x}{b:02x}{a:02x}"


def parse_font_size(font_str: str, fallback: float = 10.0) -> float:
    m = re.search(r"(\d+(?:\.\d+)?)\s*$", font_str.strip())
    return float(m.group(1)) if m else fallback


def replace_font_size(font_str: str, size: float) -> str:
    base = re.sub(r"\s*\d+(?:\.\d+)?\s*$", "", font_str.strip()) or "Sans"
    val = f"{size:.1f}".rstrip("0").rstrip(".")
    return f"{base} {val}"


def detect_item_mode(item: dict, app_cmds: set[str]) -> str:
    if item.get("submenu"):
        return "submenu"
    action = item.get("action") or {}
    exec_cmd = action.get("exec", "")
    if not exec_cmd:
        return "command"
    if exec_cmd in app_cmds:
        return "app"
    stripped = exec_cmd.strip()
    for prefix in ("sh ", "bash ", "zsh ", "python3 ", "python "):
        if stripped.startswith(prefix):
            rest = stripped[len(prefix) :].strip().strip('"').strip("'")
            if rest.startswith("/") or rest.startswith("~") or rest.endswith((".sh", ".py")):
                return "script"
    unquoted = stripped.strip('"').strip("'")
    if (unquoted.startswith("/") or unquoted.startswith("~/")) and " " not in unquoted:
        return "script"
    if unquoted.endswith((".sh", ".py")):
        return "script"
    return "command"


def extract_script_path(exec_cmd: str) -> str:
    s = exec_cmd.strip()
    for prefix in ("sh ", "bash ", "zsh ", "python3 ", "python "):
        if s.startswith(prefix):
            s = s[len(prefix) :].strip()
            break
    try:
        parts = shlex.split(s)
        return parts[0] if parts else s
    except ValueError:
        return s.strip('"').strip("'")


def build_script_exec(path_str: str) -> str:
    path_str = path_str.strip()
    if not path_str:
        return ""
    p = Path(path_str).expanduser()
    quoted = shlex.quote(path_str)
    if p.exists() and os.access(p, os.X_OK):
        return quoted
    if path_str.endswith(".py"):
        return f"python3 {quoted}"
    if path_str.endswith(".sh"):
        return f"sh {quoted}"
    return quoted


class PengdolConfigWindow(Adw.ApplicationWindow):
    def __init__(self, app: Adw.Application, config_path: Path):
        super().__init__(application=app, title="Pengdol")
        self.set_default_size(760, 560)
        self.set_size_request(640, 460)

        self.config_path = config_path
        self.data = self._load_config()
        # Ensure appearance dict has all defaults filled in
        app_cfg = dict(APPEARANCE_DEFAULTS)
        app_cfg.update(self.data.get("appearance") or {})
        self.data["appearance"] = app_cfg

        self.installed_apps = scan_installed_apps()
        self.app_cmds = {cmd for _, cmd in self.installed_apps}

        self.nav_path: list[int] = []
        self.selected_index: int = -1
        self._updating_ui = False

        self.toast_overlay = Adw.ToastOverlay()
        self.set_content(self.toast_overlay)

        root_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        self.toast_overlay.set_child(root_box)

        # Header bar with Logo + Tab Switcher + Test & Save buttons
        header = Adw.HeaderBar()
        root_box.append(header)

        brand_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        logo_path = find_logo_path()
        if logo_path:
            pic = Gtk.Image.new_from_file(str(logo_path))
            pic.set_pixel_size(26)
            brand_box.append(pic)
        brand_lbl = Gtk.Label(label="Pengdol")
        brand_lbl.add_css_class("heading")
        brand_box.append(brand_lbl)
        header.pack_start(brand_box)

        # Center tab switcher: Opciones | Apariencia
        tabs_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=4)
        self.tab_items_btn = Gtk.ToggleButton(label="Opciones")
        self.tab_items_btn.add_css_class("pengdol-tab-btn")
        self.tab_items_btn.set_active(True)
        self.tab_appearance_btn = Gtk.ToggleButton(label="Apariencia")
        self.tab_appearance_btn.add_css_class("pengdol-tab-btn")
        self.tab_appearance_btn.set_group(self.tab_items_btn)
        self.tab_items_btn.connect("toggled", self._on_tab_changed, "items")
        self.tab_appearance_btn.connect("toggled", self._on_tab_changed, "appearance")
        tabs_box.append(self.tab_items_btn)
        tabs_box.append(self.tab_appearance_btn)
        header.set_title_widget(tabs_box)

        test_btn = Gtk.Button(label="Probar")
        test_btn.set_tooltip_text("Guarda y abre el menú radial para verlo al instante")
        test_btn.connect("clicked", self._on_test_clicked)
        header.pack_end(test_btn)

        save_btn = Gtk.Button(label="Guardar")
        save_btn.add_css_class("pengdol-save-btn")
        save_btn.connect("clicked", self._on_save_clicked)
        header.pack_end(save_btn)

        # Main Stack (Opciones / Apariencia)
        self.main_stack = Gtk.Stack()
        self.main_stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.main_stack.set_transition_duration(120)
        self.main_stack.set_vexpand(True)
        root_box.append(self.main_stack)

        self.main_stack.add_named(self._build_items_page(), "items")
        self.main_stack.add_named(self._build_appearance_page(), "appearance")

        self._populate_app_list("")
        self._refresh_list(select_idx=0)
        self._load_appearance_into_ui()

        key_ctrl = Gtk.EventControllerKey()
        key_ctrl.connect("key-pressed", self._on_key_pressed)
        self.add_controller(key_ctrl)

    def _on_tab_changed(self, btn, page: str):
        if btn.get_active():
            self.main_stack.set_visible_child_name(page)

    # ------------------------------------------------------------------
    # TAB 1: OPCIONES
    # ------------------------------------------------------------------
    def _build_items_page(self) -> Gtk.Widget:
        paned = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        paned.set_vexpand(True)

        # LEFT PANE
        left = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        left.set_size_request(255, -1)
        left.add_css_class("pengdol-sidebar")
        paned.append(left)

        self.crumb_bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        self.crumb_bar.set_margin_start(10)
        self.crumb_bar.set_margin_end(10)
        self.crumb_bar.set_margin_top(10)
        self.back_btn = Gtk.Button(label="← Volver")
        self.back_btn.connect("clicked", self._on_nav_back)
        self.crumb_lbl = Gtk.Label(xalign=0)
        self.crumb_lbl.add_css_class("pengdol-section-title")
        self.crumb_lbl.set_hexpand(True)
        self.crumb_bar.append(self.back_btn)
        self.crumb_bar.append(self.crumb_lbl)
        left.append(self.crumb_bar)

        list_scroll = Gtk.ScrolledWindow()
        list_scroll.set_vexpand(True)
        list_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        left.append(list_scroll)

        self.listbox = Gtk.ListBox()
        self.listbox.add_css_class("pengdol-list")
        self.listbox.set_selection_mode(Gtk.SelectionMode.SINGLE)
        self.listbox.connect("row-selected", self._on_row_selected)
        list_scroll.set_child(self.listbox)

        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=4)
        bar.set_margin_start(8)
        bar.set_margin_end(8)
        bar.set_margin_bottom(8)
        bar.set_margin_top(4)

        add_btn = Gtk.Button(label="+ Añadir")
        add_btn.set_hexpand(True)
        add_btn.connect("clicked", self._on_add_item)
        up_btn = Gtk.Button(label="↑")
        up_btn.set_tooltip_text("Subir")
        up_btn.connect("clicked", lambda *_: self._move_item(-1))
        down_btn = Gtk.Button(label="↓")
        down_btn.set_tooltip_text("Bajar")
        down_btn.connect("clicked", lambda *_: self._move_item(1))
        del_btn = Gtk.Button(label="✕")
        del_btn.set_tooltip_text("Eliminar opción")
        del_btn.connect("clicked", self._on_delete_item)

        for b in (add_btn, up_btn, down_btn, del_btn):
            bar.append(b)
        left.append(bar)

        # RIGHT PANE
        right_scroll = Gtk.ScrolledWindow()
        right_scroll.set_hexpand(True)
        right_scroll.set_vexpand(True)
        right_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        paned.append(right_scroll)

        self.editor_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        self.editor_box.set_margin_start(20)
        self.editor_box.set_margin_end(20)
        self.editor_box.set_margin_top(16)
        self.editor_box.set_margin_bottom(20)
        right_scroll.set_child(self.editor_box)

        meta_card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        meta_card.add_css_class("pengdol-card")
        self.editor_box.append(meta_card)

        meta_hdr = Gtk.Label(label="OPCIÓN", xalign=0)
        meta_hdr.add_css_class("pengdol-section-title")
        meta_card.append(meta_hdr)

        row_top = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        meta_card.append(row_top)

        self.icon_entry = Gtk.Entry()
        self.icon_entry.set_placeholder_text("⌘")
        self.icon_entry.set_width_chars(4)
        self.icon_entry.set_max_length(4)
        self.icon_entry.set_alignment(0.5)
        self.icon_entry.connect("changed", self._on_meta_changed)
        row_top.append(self.icon_entry)

        self.label_entry = Gtk.Entry()
        self.label_entry.set_placeholder_text("Nombre en la rueda")
        self.label_entry.set_hexpand(True)
        self.label_entry.connect("changed", self._on_meta_changed)
        row_top.append(self.label_entry)

        sym_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=4)
        for sym in MINIMAL_SYMBOLS:
            btn = Gtk.Button(label=sym)
            btn.add_css_class("pengdol-sym-btn")
            btn.connect("clicked", self._on_pick_symbol, sym)
            sym_box.append(btn)
        meta_card.append(sym_box)

        act_card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        act_card.add_css_class("pengdol-card")
        act_card.set_vexpand(True)
        self.editor_box.append(act_card)

        act_hdr = Gtk.Label(label="ACCIÓN", xalign=0)
        act_hdr.add_css_class("pengdol-section-title")
        act_card.append(act_hdr)

        mode_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        act_card.append(mode_row)

        self.mode_buttons: dict[str, Gtk.ToggleButton] = {}
        first_btn = None
        for key, label in [
            ("app", "Aplicación"),
            ("script", "Script"),
            ("command", "Comando"),
            ("submenu", "Submenú"),
        ]:
            btn = Gtk.ToggleButton(label=label)
            btn.add_css_class("pengdol-mode-btn")
            btn.set_hexpand(True)
            if first_btn is None:
                first_btn = btn
            else:
                btn.set_group(first_btn)
            btn.connect("toggled", self._on_mode_toggled, key)
            self.mode_buttons[key] = btn
            mode_row.append(btn)

        self.mode_stack = Gtk.Stack()
        self.mode_stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.mode_stack.set_transition_duration(100)
        self.mode_stack.set_vexpand(True)
        act_card.append(self.mode_stack)

        # App picker
        app_page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        self.app_search = Gtk.SearchEntry()
        self.app_search.set_placeholder_text("Buscar aplicación instalada...")
        self.app_search.connect("search-changed", self._on_app_search_changed)
        app_page.append(self.app_search)

        app_scroll = Gtk.ScrolledWindow()
        app_scroll.set_min_content_height(175)
        app_scroll.set_vexpand(True)
        app_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        app_page.append(app_scroll)

        self.app_listbox = Gtk.ListBox()
        self.app_listbox.add_css_class("pengdol-app-list")
        self.app_listbox.connect("row-selected", self._on_app_selected)
        app_scroll.set_child(self.app_listbox)

        self.app_exec_preview = Gtk.Label(xalign=0)
        self.app_exec_preview.add_css_class("dim-label")
        self.app_exec_preview.add_css_class("pengdol-mono")
        self.app_exec_preview.set_ellipsize(3)
        app_page.append(self.app_exec_preview)
        self.mode_stack.add_named(app_page, "app")

        # Script picker
        script_page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        script_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.script_entry = Gtk.Entry()
        self.script_entry.set_placeholder_text("/ruta/a/mi-script.sh")
        self.script_entry.set_hexpand(True)
        self.script_entry.add_css_class("pengdol-mono")
        self.script_entry.connect("changed", self._on_script_changed)
        script_row.append(self.script_entry)

        browse_btn = Gtk.Button(label="Elegir archivo…")
        browse_btn.connect("clicked", self._on_browse_script)
        script_row.append(browse_btn)
        script_page.append(script_row)

        script_hint = Gtk.Label(
            label="Soporta scripts ejecutables, .sh o .py. Si no tiene permiso +x se lanzará automáticamente con sh o python3.",
            xalign=0,
            wrap=True,
        )
        script_hint.add_css_class("dim-label")
        script_page.append(script_hint)
        self.mode_stack.add_named(script_page, "script")

        # Command
        cmd_page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        self.cmd_entry = Gtk.Entry()
        self.cmd_entry.set_placeholder_text("Ej: konsole, spectacle -r, loginctl lock-session")
        self.cmd_entry.add_css_class("pengdol-mono")
        self.cmd_entry.connect("changed", self._on_command_changed)
        cmd_page.append(self.cmd_entry)

        cmd_hint = Gtk.Label(
            label="Se ejecuta con `sh -c`, así que puedes usar variables ($HOME), tuberías o argumentos.",
            xalign=0,
            wrap=True,
        )
        cmd_hint.add_css_class("dim-label")
        cmd_page.append(cmd_hint)
        self.mode_stack.add_named(cmd_page, "command")

        # Submenu
        sub_page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        self.sub_info_lbl = Gtk.Label(xalign=0, wrap=True)
        self.sub_info_lbl.add_css_class("dim-label")
        sub_page.append(self.sub_info_lbl)

        open_sub_btn = Gtk.Button(label="Editar opciones del submenú →")
        open_sub_btn.set_halign(Gtk.Align.START)
        open_sub_btn.connect("clicked", self._on_enter_submenu)
        sub_page.append(open_sub_btn)
        self.mode_stack.add_named(sub_page, "submenu")

        return paned

    # ------------------------------------------------------------------
    # TAB 2: APARIENCIA
    # ------------------------------------------------------------------
    def _build_appearance_page(self) -> Gtk.Widget:
        scroll = Gtk.ScrolledWindow()
        scroll.set_vexpand(True)
        scroll.set_hexpand(True)
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)

        clamp = Adw.Clamp()
        clamp.set_maximum_size(640)
        scroll.set_child(clamp)

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        box.set_margin_start(20)
        box.set_margin_end(20)
        box.set_margin_top(16)
        box.set_margin_bottom(24)
        clamp.set_child(box)

        # Card 1: Quick contrast presets
        preset_card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        preset_card.add_css_class("pengdol-card")
        box.append(preset_card)

        p_hdr = Gtk.Label(label="ESTILOS RÁPIDOS (CONTRASTE)", xalign=0)
        p_hdr.add_css_class("pengdol-section-title")
        preset_card.append(p_hdr)

        p_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        for name, values in PRESETS:
            btn = Gtk.Button(label=name)
            btn.add_css_class("pengdol-preset-btn")
            btn.set_hexpand(True)
            btn.connect("clicked", self._on_apply_preset, values, name)
            p_row.append(btn)
        preset_card.append(p_row)

        # Card 2: Scale & Geometry
        size_card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        size_card.add_css_class("pengdol-card")
        box.append(size_card)

        s_hdr = Gtk.Label(label="ESCALA Y TAMAÑO", xalign=0)
        s_hdr.add_css_class("pengdol-section-title")
        size_card.append(s_hdr)

        self.scale_slider, self.scale_val = self._make_slider_row(
            size_card, "Escala general", 0.75, 1.80, 0.05, self._on_scale_changed
        )
        self.radius_slider, self.radius_val = self._make_slider_row(
            size_card, "Radio del anillo", 60.0, 200.0, 2.0, self._on_radius_changed
        )
        self.inner_slider, self.inner_val = self._make_slider_row(
            size_card, "Tamaño del centro", 32.0, 72.0, 1.0, self._on_inner_changed
        )
        self.font_slider, self.font_val = self._make_slider_row(
            size_card, "Tamaño de fuente", 8.0, 16.0, 0.5, self._on_font_size_changed
        )

        # Shape selector: Cápsulas (Ref 3) | Anillo fino (Ref 2) | Donut (Ref 1)
        shape_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        shape_lbl = Gtk.Label(label="Tipo de anillo", xalign=0)
        shape_lbl.set_hexpand(True)
        self.shape_buttons: dict[str, Gtk.ToggleButton] = {}
        first_sb = None
        for skey, slbl in [("capsule", "Cápsulas"), ("arc", "Anillo fino"), ("donut", "Donut")]:
            sb = Gtk.ToggleButton(label=slbl)
            sb.add_css_class("pengdol-mode-btn")
            if first_sb is None:
                first_sb = sb
            else:
                sb.set_group(first_sb)
            sb.connect("toggled", self._on_shape_toggled, skey)
            self.shape_buttons[skey] = sb
            shape_row.append(sb)
        size_card.append(shape_row)

        # Card 3: Colors & Visibility
        color_card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        color_card.add_css_class("pengdol-card")
        box.append(color_card)

        c_hdr = Gtk.Label(label="COLORES Y VISIBILIDAD", xalign=0)
        c_hdr.add_css_class("pengdol-section-title")
        color_card.append(c_hdr)

        self.color_buttons: dict[str, Gtk.ColorDialogButton] = {}
        color_fields = [
            ("background_color", "Fondo del círculo central"),
            ("text_color", "Texto del centro"),
            ("border_color", "Borde sutil del centro / guía"),
        ]
        for key, label in color_fields:
            row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            lbl = Gtk.Label(label=label, xalign=0)
            lbl.set_hexpand(True)
            dlg = Gtk.ColorDialog(with_alpha=True)
            cbtn = Gtk.ColorDialogButton(dialog=dlg)
            cbtn.connect("notify::rgba", self._on_color_changed, key)
            self.color_buttons[key] = cbtn
            row.append(lbl)
            row.append(cbtn)
            color_card.append(row)

        self.dim_slider, self.dim_val = self._make_slider_row(
            color_card, "Oscurecer pantalla al abrir", 0.0, 0.65, 0.02, self._on_dim_changed
        )

        orbit_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        orbit_lbl = Gtk.Label(label="Mostrar anillo guía circular", xalign=0)
        orbit_lbl.set_hexpand(True)
        self.orbit_switch = Gtk.Switch()
        self.orbit_switch.set_valign(Gtk.Align.CENTER)
        self.orbit_switch.connect("state-set", self._on_orbit_toggled)
        orbit_row.append(orbit_lbl)
        orbit_row.append(self.orbit_switch)
        color_card.append(orbit_row)

        return scroll

    def _make_slider_row(
        self, parent: Gtk.Box, label: str, vmin: float, vmax: float, step: float, cb
    ) -> tuple[Gtk.Scale, Gtk.Label]:
        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        lbl = Gtk.Label(label=label, xalign=0)
        lbl.set_size_request(185, -1)
        adj = Gtk.Adjustment(value=vmin, lower=vmin, upper=vmax, step_increment=step)
        scale = Gtk.Scale(orientation=Gtk.Orientation.HORIZONTAL, adjustment=adj)
        scale.set_draw_value(False)
        scale.set_hexpand(True)
        scale.connect("value-changed", cb)
        val_lbl = Gtk.Label(xalign=1)
        val_lbl.add_css_class("pengdol-val-lbl")
        row.append(lbl)
        row.append(scale)
        row.append(val_lbl)
        parent.append(row)
        return scale, val_lbl

    def _load_appearance_into_ui(self):
        self._updating_ui = True
        a = self.data["appearance"]

        sc = float(a.get("scale", 1.0))
        self.scale_slider.set_value(sc)
        self.scale_val.set_label(f"{sc:.2f}x")

        rad = float(a.get("radius", 120.0))
        self.radius_slider.set_value(rad)
        self.radius_val.set_label(f"{int(round(rad))} px")

        inn = float(a.get("inner_radius", 24.0))
        self.inner_slider.set_value(inn)
        self.inner_val.set_label(f"{int(round(inn))} px")

        fsize = parse_font_size(str(a.get("font", "Sans 10")), 10.0)
        self.font_slider.set_value(fsize)
        self.font_val.set_label(f"{fsize:.1f} pt")

        dim = float(a.get("dim_screen", 0.26))
        self.dim_slider.set_value(dim)
        self.dim_val.set_label(f"{int(round(dim * 100))}%")

        self.orbit_switch.set_active(bool(a.get("show_orbit_ring", False)))

        shape = str(a.get("shape", "capsule")).lower()
        if shape not in self.shape_buttons:
            shape = "capsule"
        self.shape_buttons[shape].set_active(True)

        for key, btn in self.color_buttons.items():
            btn.set_rgba(hex_to_rgba(str(a.get(key, APPEARANCE_DEFAULTS[key]))))

        self._updating_ui = False

    def _on_shape_toggled(self, btn, shape: str):
        if not self._updating_ui and btn.get_active():
            self.data["appearance"]["shape"] = shape

    def _on_apply_preset(self, _btn, values: dict, name: str):
        self.data["appearance"].update(values)
        self._load_appearance_into_ui()
        self._toast(f"Estilo aplicado: {name} (pulsa Probar o Guardar)")

    def _on_scale_changed(self, slider):
        if self._updating_ui:
            return
        v = round(slider.get_value(), 2)
        self.data["appearance"]["scale"] = v
        self.scale_val.set_label(f"{v:.2f}x")

    def _on_radius_changed(self, slider):
        if self._updating_ui:
            return
        v = float(round(slider.get_value()))
        self.data["appearance"]["radius"] = v
        self.radius_val.set_label(f"{int(v)} px")

    def _on_inner_changed(self, slider):
        if self._updating_ui:
            return
        v = float(round(slider.get_value()))
        self.data["appearance"]["inner_radius"] = v
        self.inner_val.set_label(f"{int(v)} px")

    def _on_font_size_changed(self, slider):
        if self._updating_ui:
            return
        v = round(slider.get_value() * 2.0) / 2.0
        a = self.data["appearance"]
        a["font"] = replace_font_size(str(a.get("font", "Sans 10")), v)
        a["icon_font"] = replace_font_size(str(a.get("icon_font", "Sans 11")), v + 1.0)
        self.font_val.set_label(f"{v:.1f} pt")

    def _on_dim_changed(self, slider):
        if self._updating_ui:
            return
        v = round(slider.get_value(), 2)
        self.data["appearance"]["dim_screen"] = v
        self.dim_val.set_label(f"{int(round(v * 100))}%")

    def _on_orbit_toggled(self, _switch, state: bool):
        if not self._updating_ui:
            self.data["appearance"]["show_orbit_ring"] = bool(state)
        return False

    def _on_color_changed(self, btn, _pspec, key: str):
        if self._updating_ui:
            return
        self.data["appearance"][key] = rgba_to_hex(btn.get_rgba())

    # ------------------------------------------------------------------
    # SHARED LOGIC
    # ------------------------------------------------------------------
    def _on_key_pressed(self, _ctrl, keyval, _keycode, state):
        if keyval == Gdk.KEY_Escape:
            self.close()
            return True
        if (state & Gdk.ModifierType.CONTROL_MASK) and keyval in (Gdk.KEY_s, Gdk.KEY_S):
            self._save_config()
            return True
        return False

    def _load_config(self) -> dict:
        if not self.config_path.exists():
            subprocess.run(
                [find_pengdol_bin(), "init-config", "--config", str(self.config_path)],
                check=False,
            )
        try:
            with self.config_path.open("rb") as f:
                return tomllib.load(f)
        except Exception:
            return {"appearance": {}, "items": []}

    def _current_items(self) -> list[dict]:
        items = self.data.setdefault("items", [])
        for idx in self.nav_path:
            items = items[idx].setdefault("submenu", [])
        return items

    def _current_item(self) -> dict | None:
        items = self._current_items()
        if 0 <= self.selected_index < len(items):
            return items[self.selected_index]
        return None

    def _item_badge(self, item: dict) -> str:
        if item.get("submenu"):
            return f"Submenú ({len(item['submenu'])}) ›"
        mode = detect_item_mode(item, self.app_cmds)
        if mode == "app":
            return "App"
        if mode == "script":
            return "Script"
        action = item.get("action") or {}
        if "url" in action:
            return "URL"
        if "copy" in action:
            return "Copiar"
        return "Comando"

    def _refresh_list(self, select_idx: int = 0):
        self._updating_ui = True

        if self.nav_path:
            self.back_btn.set_visible(True)
            names = []
            cur = self.data.get("items", [])
            for idx in self.nav_path:
                names.append(cur[idx].get("label", "Submenú"))
                cur = cur[idx].get("submenu", [])
            self.crumb_lbl.set_label(" › ".join(names).upper())
        else:
            self.back_btn.set_visible(False)
            self.crumb_lbl.set_label("MENÚ PRINCIPAL")

        while child := self.listbox.get_first_child():
            self.listbox.remove(child)

        items = self._current_items()
        for item in items:
            row = Gtk.ListBoxRow()
            box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            icon_lbl = Gtk.Label(label=item.get("icon") or "·")
            icon_lbl.set_width_chars(2)
            name_lbl = Gtk.Label(label=item.get("label") or "(Sin nombre)", xalign=0)
            name_lbl.set_hexpand(True)
            name_lbl.set_ellipsize(3)
            badge = Gtk.Label(label=self._item_badge(item))
            badge.add_css_class("pengdol-badge")

            box.append(icon_lbl)
            box.append(name_lbl)
            box.append(badge)
            row.set_child(box)
            self.listbox.append(row)

        self._updating_ui = False

        if items:
            clamped = max(0, min(select_idx, len(items) - 1))
            row = self.listbox.get_row_at_index(clamped)
            if row is not None:
                self.listbox.select_row(row)
        else:
            self.selected_index = -1
            self.editor_box.set_sensitive(False)

    def _update_selected_row_labels(self):
        item = self._current_item()
        if item is None:
            return
        row = self.listbox.get_row_at_index(self.selected_index)
        if row is None:
            return
        box = row.get_child()
        icon_lbl = box.get_first_child()
        name_lbl = icon_lbl.get_next_sibling()
        badge = name_lbl.get_next_sibling()
        icon_lbl.set_label(item.get("icon") or "·")
        name_lbl.set_label(item.get("label") or "(Sin nombre)")
        badge.set_label(self._item_badge(item))

    def _on_row_selected(self, _listbox, row):
        if self._updating_ui:
            return
        if row is None:
            self.selected_index = -1
            self.editor_box.set_sensitive(False)
            return
        self.selected_index = row.get_index()
        self.editor_box.set_sensitive(True)
        self._load_item_into_editor()

    def _load_item_into_editor(self):
        item = self._current_item()
        if item is None:
            return
        self._updating_ui = True

        self.label_entry.set_text(item.get("label") or "")
        self.icon_entry.set_text(item.get("icon") or "")

        mode = detect_item_mode(item, self.app_cmds)
        action = item.get("action") or {}
        exec_cmd = action.get("exec", "")

        self.mode_buttons[mode].set_active(True)
        self.mode_stack.set_visible_child_name(mode)

        self.cmd_entry.set_text(exec_cmd)
        self.script_entry.set_text(extract_script_path(exec_cmd) if mode == "script" else "")
        self.app_exec_preview.set_label(
            f"Ejecuta: {exec_cmd}" if exec_cmd else "Selecciona una aplicación arriba"
        )

        sub_count = len(item.get("submenu") or [])
        self.sub_info_lbl.set_label(
            f"Este submenú tiene {sub_count} opción(es). Entra para añadir aplicaciones, scripts o comandos dentro."
        )

        self._updating_ui = False

    def _populate_app_list(self, query: str):
        while child := self.app_listbox.get_first_child():
            self.app_listbox.remove(child)

        q = query.strip().lower()
        shown = 0
        for name, cmd in self.installed_apps:
            if q and q not in name.lower() and q not in cmd.lower():
                continue
            row = Gtk.ListBoxRow()
            row._app_name = name
            row._app_cmd = cmd
            box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
            n_lbl = Gtk.Label(label=name, xalign=0)
            n_lbl.set_hexpand(True)
            n_lbl.set_ellipsize(3)
            c_lbl = Gtk.Label(label=cmd.split()[0])
            c_lbl.add_css_class("dim-label")
            c_lbl.add_css_class("pengdol-mono")
            box.append(n_lbl)
            box.append(c_lbl)
            row.set_child(box)
            self.app_listbox.append(row)
            shown += 1
            if shown >= 120:
                break

    def _on_app_search_changed(self, entry):
        self._populate_app_list(entry.get_text())

    def _on_app_selected(self, _listbox, row):
        if self._updating_ui or row is None:
            return
        item = self._current_item()
        if item is None:
            return
        name = getattr(row, "_app_name", "")
        cmd = getattr(row, "_app_cmd", "")
        item.pop("submenu", None)
        item["action"] = {"exec": cmd}
        self.cmd_entry.set_text(cmd)
        self.app_exec_preview.set_label(f"Ejecuta: {cmd}")
        if not item.get("label") or item.get("label") == "Nueva opción":
            item["label"] = name
            self._updating_ui = True
            self.label_entry.set_text(name)
            self._updating_ui = False
        self._update_selected_row_labels()

    def _on_meta_changed(self, _entry):
        if self._updating_ui:
            return
        item = self._current_item()
        if item is None:
            return
        item["label"] = self.label_entry.get_text().strip() or "Opción"
        icon = self.icon_entry.get_text().strip()
        if icon:
            item["icon"] = icon
        else:
            item.pop("icon", None)
        self._update_selected_row_labels()

    def _on_pick_symbol(self, _btn, sym: str):
        self.icon_entry.set_text(sym)

    def _on_mode_toggled(self, btn, mode: str):
        if self._updating_ui or not btn.get_active():
            return
        item = self._current_item()
        if item is None:
            return
        self.mode_stack.set_visible_child_name(mode)
        if mode == "submenu":
            item.pop("action", None)
            sub = item.setdefault("submenu", [])
            if not sub:
                sub.append({"label": "Nueva opción", "icon": "▸", "action": {"exec": ""}})
            self.sub_info_lbl.set_label(
                f"Este submenú tiene {len(sub)} opción(es). Entra para añadir aplicaciones, scripts o comandos dentro."
            )
        else:
            item.pop("submenu", None)
            if "action" not in item:
                item["action"] = {"exec": ""}
            if mode == "script":
                self.script_entry.set_text(extract_script_path(item["action"].get("exec", "")))
            elif mode == "command":
                self.cmd_entry.set_text(item["action"].get("exec", ""))
            elif mode == "app":
                cmd = item["action"].get("exec", "")
                self.app_exec_preview.set_label(
                    f"Ejecuta: {cmd}" if cmd else "Selecciona una aplicación arriba"
                )
        self._update_selected_row_labels()

    def _on_script_changed(self, entry):
        if self._updating_ui:
            return
        item = self._current_item()
        if item is None:
            return
        path_str = entry.get_text().strip()
        item.pop("submenu", None)
        item["action"] = {"exec": build_script_exec(path_str)}
        if (not item.get("label") or item.get("label") == "Nueva opción") and path_str:
            stem = Path(path_str).stem
            if stem:
                item["label"] = stem
                self._updating_ui = True
                self.label_entry.set_text(stem)
                self._updating_ui = False
        self._update_selected_row_labels()

    def _on_browse_script(self, _btn):
        dialog = Gtk.FileDialog(title="Elegir script")
        dialog.set_initial_folder(Gio.File.new_for_path(str(Path.home())))

        def on_done(dlg, result):
            try:
                gfile = dlg.open_finish(result)
            except GLib.Error:
                return
            if gfile and gfile.get_path():
                self.script_entry.set_text(gfile.get_path())

        dialog.open(self, None, on_done)

    def _on_command_changed(self, entry):
        if self._updating_ui:
            return
        item = self._current_item()
        if item is None:
            return
        item.pop("submenu", None)
        item["action"] = {"exec": entry.get_text()}
        self._update_selected_row_labels()

    def _on_add_item(self, _btn):
        items = self._current_items()
        items.append({"label": "Nueva opción", "icon": "▸", "action": {"exec": ""}})
        self._refresh_list(select_idx=len(items) - 1)
        self.label_entry.grab_focus()
        self.label_entry.select_region(0, -1)

    def _on_delete_item(self, _btn):
        items = self._current_items()
        if len(items) <= 1 and not self.nav_path:
            self._toast("Debe quedar al menos una opción en el menú principal")
            return
        if 0 <= self.selected_index < len(items):
            items.pop(self.selected_index)
            self._refresh_list(select_idx=max(0, self.selected_index - 1))

    def _move_item(self, delta: int):
        items = self._current_items()
        i = self.selected_index
        j = i + delta
        if 0 <= i < len(items) and 0 <= j < len(items):
            items[i], items[j] = items[j], items[i]
            self._refresh_list(select_idx=j)

    def _on_enter_submenu(self, _btn):
        item = self._current_item()
        if item is None:
            return
        sub = item.setdefault("submenu", [])
        if not sub:
            sub.append({"label": "Nueva opción", "icon": "▸", "action": {"exec": ""}})
        self.nav_path.append(self.selected_index)
        self._refresh_list(select_idx=0)

    def _on_nav_back(self, _btn):
        if self.nav_path:
            parent_idx = self.nav_path.pop()
            self._refresh_list(select_idx=parent_idx)

    def _save_config(self) -> bool:
        try:
            self.config_path.parent.mkdir(parents=True, exist_ok=True)
            content = dump_config_toml(self.data)
            tomllib.loads(content)
            self.config_path.write_text(content, encoding="utf-8")
            self._toast("Configuración guardada")
            return True
        except Exception as e:
            self._toast(f"Error guardando: {e}")
            return False

    def _on_save_clicked(self, _btn):
        self._save_config()

    def _on_test_clicked(self, _btn):
        if self._save_config():
            subprocess.Popen(
                [find_pengdol_bin(), "show", "--config", str(self.config_path)],
                start_new_session=True,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

    def _toast(self, msg: str):
        t = Adw.Toast(title=msg)
        t.set_timeout(2)
        self.toast_overlay.add_toast(t)


class PengdolConfigApp(Adw.Application):
    def __init__(self, config_path: Path):
        super().__init__(application_id="dev.pengdol.config")
        self.config_path = config_path

    def do_activate(self):
        Adw.StyleManager.get_default().set_color_scheme(Adw.ColorScheme.FORCE_DARK)
        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_display(
            Gdk.Display.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

        win = self.props.active_window
        if not win:
            win = PengdolConfigWindow(self, self.config_path)
        win.present()


def main() -> int:
    parser = argparse.ArgumentParser(description="Panel de configuración de Pengdol")
    parser.add_argument("--config", "-c", type=Path, default=default_config_path())
    args, remaining = parser.parse_known_args()
    app = PengdolConfigApp(args.config)
    return app.run([sys.argv[0], *remaining])


if __name__ == "__main__":
    raise SystemExit(main())
