#!/usr/bin/env bash
# Repository gate: the same stages run locally and in CI (.github/workflows/ci.yml, ADR-0010).
# Usage: scripts/gate.sh [static|test|coverage|security|all]   (default: all)
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo}"

MAX_LINES=800
MAX_CODE_FILES_PER_DIR=7
MIN_LINE_COVERAGE=80

step() { printf '\n== %s\n' "$*"; }
die() {
  printf 'gate: %s\n' "$*" >&2
  exit 1
}
need() {
  command -v "$1" >/dev/null 2>&1 || die "$1 not found; install it ($2)"
}

# Tracked code files only (target/ and other build output are never tracked).
code_files() { git ls-files '*.rs' '*.sh' '*.html'; }

structure() {
  local file lines failed=0
  while IFS= read -r file; do
    lines=$(wc -l <"${file}")
    if [ "${lines}" -gt "${MAX_LINES}" ]; then
      echo "over ${MAX_LINES} lines: ${file} (${lines})"
      failed=1
    fi
  done < <(code_files)
  while read -r count dir; do
    if [ "${count}" -gt "${MAX_CODE_FILES_PER_DIR}" ]; then
      echo "over ${MAX_CODE_FILES_PER_DIR} code files: ${dir}/ (${count})"
      failed=1
    fi
  done < <(code_files | xargs -n1 dirname | sort | uniq -c)
  [ "${failed}" -eq 0 ] || die "structure limits exceeded"
  echo "structure ok"
}

# libtest's --skip matches substrings, so the coverage stage's --skip live_ also drops any test whose
# name merely contains live_ (2026-11-25: a_stale_socket_file_is_not_a_live_display; 2026-12-11:
# check_ui_maps_elements_and_live_options_without_sending). Only tests/live.rs may use it.
live_names() {
  local hits
  hits=$(git ls-files '*.rs' | grep -v '^tests/live\.rs$' | xargs grep -nE 'fn [A-Za-z0-9_]*live_' || true)
  [ -z "${hits}" ] || die "live_ in a function name outside tests/live.rs (--skip live_ would skip it): ${hits}"
  echo "test names ok"
}

stage_static() {
  need cargo "rustup; toolchain from rust-toolchain.toml"
  step "fmt"
  cargo fmt --all --check
  step "clippy (all features)"
  cargo clippy --locked --all-targets --all-features -- -D warnings
  step "clippy (no default features)"
  cargo clippy --locked --all-targets --no-default-features -- -D warnings
  step "structure"
  structure
  step "test names (only tests/live.rs may contain live_)"
  live_names
  step "systemd unit"
  if command -v systemd-analyze >/dev/null 2>&1; then
    systemd-analyze --user verify infra/*.service
  else
    echo "SKIP: systemd-analyze not installed"
  fi
}

stage_test() {
  need cargo "rustup; toolchain from rust-toolchain.toml"
  step "tests without Chrome (no default features)"
  cargo test --locked --no-default-features
}

xvfb_pid=""
stop_xvfb() { if [ -n "${xvfb_pid}" ]; then kill "${xvfb_pid}" 2>/dev/null || true; fi; }

# Starts a private Xvfb on the dedicated display unless one already listens there.
ensure_xvfb() {
  local display="${AZAM_IMAGES_DISPLAY:-:94}" socket
  socket="/tmp/.X11-unix/X${display#:}"
  if [ -S "${socket}" ]; then
    echo "Xvfb ${display} already running"
    return
  fi
  need Xvfb "apt install xvfb"
  Xvfb "${display}" -screen 0 1280x800x24 -nolisten tcp &
  xvfb_pid=$!
  trap stop_xvfb EXIT
  for _ in $(seq 50); do
    [ -S "${socket}" ] && return
    sleep 0.2
  done
  die "Xvfb ${display} did not start"
}

stage_coverage() {
  need cargo "rustup; toolchain from rust-toolchain.toml"
  need cargo-llvm-cov "cargo install cargo-llvm-cov"
  need jq "apt install jq"
  need "${AZAM_IMAGES_CHROME:-/usr/bin/google-chrome}" "Google Chrome"
  ensure_xvfb
  export AZAM_IMAGES_DISPLAY="${AZAM_IMAGES_DISPLAY:-:94}"
  export DISPLAY="${AZAM_IMAGES_DISPLAY}"
  step "all tests with Chrome fixture under coverage (live_ skipped: real generations never run here)"
  cargo llvm-cov clean --workspace
  cargo llvm-cov --locked --all-features --no-report -- --include-ignored --skip live_ --test-threads=1
  step "line coverage >= ${MIN_LINE_COVERAGE}% per src/ file"
  cargo llvm-cov report --json --summary-only >target/coverage.json
  jq -r --arg root "${repo}/" '.data[0].files[]
      | select(.filename | startswith($root + "src/"))
      | [(.filename | ltrimstr($root)), .summary.lines.covered, .summary.lines.count, .summary.lines.percent]
      | @tsv' target/coverage.json |
    awk -F'\t' -v min="${MIN_LINE_COVERAGE}" '
      { printf "%-32s %5d/%-5d %6.2f%%%s\n", $1, $2, $3, $4, ($4 < min ? "  < " min " FAIL" : ""); n++; if ($4 < min) bad++ }
      END { if (n == 0) { print "no src/ files in the report"; exit 1 } if (bad) { print bad " file(s) below " min "%"; exit 1 } }'
}

stage_security() {
  need gitleaks "scripts/ci-tools.sh gitleaks"
  need cargo-deny "cargo install cargo-deny"
  need actionlint "scripts/ci-tools.sh actionlint"
  need zizmor "pipx install zizmor"
  need shellcheck "apt install shellcheck"
  step "secrets (gitleaks, full history)"
  gitleaks git --redact --no-banner .
  step "dependencies (cargo deny)"
  cargo deny --locked check
  step "workflows (actionlint, zizmor)"
  actionlint
  zizmor --offline --min-severity medium --config .github/zizmor.yml .github/workflows
  step "shell (shellcheck)"
  shellcheck scripts/*.sh
}

case "${1:-all}" in
static) stage_static ;;
test) stage_test ;;
coverage) stage_coverage ;;
security) stage_security ;;
all)
  stage_static
  stage_test
  stage_coverage
  stage_security
  ;;
*)
  echo "usage: $0 [static|test|coverage|security|all]" >&2
  exit 2
  ;;
esac
printf '\ngate: %s ok\n' "${1:-all}"
