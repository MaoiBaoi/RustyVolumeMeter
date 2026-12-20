#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
ICON_DIR="${HOME}/.local/share/icons/hicolor/512x512/apps"
APP_DIR="${HOME}/.local/share/applications"

mkdir -p "${BIN_DIR}" "${ICON_DIR}" "${APP_DIR}"

cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml"

install -m 755 "${ROOT_DIR}/target/release/RustyVolumeMeter" "${BIN_DIR}/RustyVolumeMeter"
install -m 755 "${ROOT_DIR}/target/release/RustyVolumeMeterSettings" "${BIN_DIR}/RustyVolumeMeterSettings"

install -m 644 "${ROOT_DIR}/assets/volumemeter.png" "${ICON_DIR}/rustyvolumemeter.png"
install -m 644 "${ROOT_DIR}/assets/settings.png" "${ICON_DIR}/rustyvolumemeter-settings.png"

install -m 644 "${ROOT_DIR}/packaging/linux/rustyvolumemeter.desktop" "${APP_DIR}/rustyvolumemeter.desktop"
install -m 644 "${ROOT_DIR}/packaging/linux/rustyvolumemeter-settings.desktop" "${APP_DIR}/rustyvolumemeter-settings.desktop"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "${APP_DIR}" || true
fi

echo "Installed RustyVolumeMeter + icons into ~/.local"
