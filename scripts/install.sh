#!/usr/bin/env bash
# Builds the release binary and installs it with the Xvfb :94 user unit.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
share="${HOME}/.local/share/azam-images-bridge"
bin_dir="${share}/bin"
unit_dir="${HOME}/.config/systemd/user"
unit=azam-images-bridge-xvfb.service

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${HOME}/.cache/azam-images-bridge/target}"
(cd "${repo}" && cargo build --release --locked)

mkdir -p "${share}" "${bin_dir}"
chmod 0700 "${share}" "${bin_dir}"
install -m 0700 "${CARGO_TARGET_DIR}/release/azam-images-bridge" "${bin_dir}/azam-images-bridge"

mkdir -p "${unit_dir}"
install -m 0644 "${repo}/infra/${unit}" "${unit_dir}/${unit}"
systemctl --user daemon-reload
systemctl --user enable --now "${unit}"
echo "instalado: ${bin_dir}/azam-images-bridge (Xvfb ${AZAM_IMAGES_DISPLAY:-:94} ativo)"
