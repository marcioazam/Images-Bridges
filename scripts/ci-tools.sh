#!/usr/bin/env bash
# Installs pinned release binaries not covered by taiki-e/install-action into ${TOOLS_BIN:-$HOME/.local/bin},
# verifying the sha256 recorded here (GitHub release asset digests, same pins as marcioazam/nycode
# scripts/ci/install-tools.sh, 2026-11-13). Usage: scripts/ci-tools.sh NAME...   Names: actionlint gitleaks
set -euo pipefail
BIN=${TOOLS_BIN:-$HOME/.local/bin}
mkdir -p "$BIN"
GH=https://github.com

# name|version|url|sha256|member in the tar.gz
spec() {
  case $1 in
  actionlint) echo "1.7.12|$GH/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz|8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8|actionlint" ;;
  gitleaks) echo "8.30.1|$GH/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz|551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb|gitleaks" ;;
  *) return 1 ;;
  esac
}

install_one() {
  local name=$1 line version url sha member tmp
  line=$(spec "$name") || {
    echo "ci-tools: unknown tool $name" >&2
    return 2
  }
  IFS='|' read -r version url sha member <<<"$line"
  tmp=$(mktemp -d)
  curl --fail --silent --show-error --location --retry 3 --proto '=https' --tlsv1.2 -o "$tmp/asset" "$url"
  if [ "$(sha256sum "$tmp/asset" | cut -d' ' -f1)" != "$sha" ]; then
    echo "ci-tools: sha256 mismatch for $name $version" >&2
    return 1
  fi
  tar -xzf "$tmp/asset" -C "$tmp" "$member"
  install -m 0755 "$tmp/$member" "$BIN/$name"
  rm -r "$tmp"
  echo "ci-tools: $name $version -> $BIN/$name"
}

[ $# -gt 0 ] || {
  echo "usage: $0 NAME..." >&2
  exit 2
}
for t in "$@"; do install_one "$t"; done
