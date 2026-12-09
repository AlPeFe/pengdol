#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

echo "🐧 Compilando Pengdol en modo release (LTO)..."
cargo build --release

echo "📦 Instalando binarios y recursos en ~/.local/..."
install -Dm755 target/release/pengdol "$HOME/.local/bin/pengdol"
install -Dm755 target/release/pengdol-daemon "$HOME/.local/bin/pengdol-daemon"
install -Dm755 ui/pengdol-config.py "$HOME/.local/bin/pengdol-config"
install -Dm644 assets/pengdol.png "$HOME/.local/share/pengdol/pengdol.png"
install -Dm644 packaging/pengdol.service "$HOME/.config/systemd/user/pengdol.service"

"$HOME/.local/bin/pengdol" init-config
systemctl --user daemon-reload

echo ""
echo "✅ Instalación completada."
echo ""
echo "Para activar el disparo automático con el click central (una sola vez):"
echo "  sudo usermod -aG input \"\$USER\""
echo "  sudo cp packaging/99-pengdol-uinput.rules /etc/udev/rules.d/"
echo "  sudo udevadm control --reload-rules && sudo udevadm trigger /dev/uinput"
echo "  systemctl --user enable --now pengdol.service"
echo ""
echo "Opcional (desactivar la nota pegada por defecto de KDE Plasma al hacer click central):"
echo "  kwriteconfig6 --file plasma-org.kde.plasma.desktop-appletsrc --group ActionPlugins --group 0 --key 'MiddleButton;NoModifier' --delete"
