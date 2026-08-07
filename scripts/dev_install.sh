#!/usr/bin/env bash
# install.sh — install / uninstall plan-refresher as a macOS launchd service.
# Run from the repo root:  ./scripts/dev_install.sh [install|uninstall]

set -euo pipefail

LABEL="com.example.plan-refresher"
STATE_DIR="${HOME:?HOME must be set}/.plan-refresher"
AGENTS_DIR="${HOME}/Library/LaunchAgents"
BIN_DIR="${HOME}/.local/bin"
BIN_NAME="plan-refresher"
BIN_DEST="${BIN_DIR}/${BIN_NAME}"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PLIST_SRC="${REPO_ROOT}/${LABEL}.plist"
PLIST_DEST="${AGENTS_DIR}/${LABEL}.plist"

usage() {
  cat <<USAGE
Usage: $0 [install|uninstall]

install    (default) Build release binary, install to ~/.local/bin, render launchd
                     plist from template, seed config.yaml in ~/.plan-refresher/,
                     and launchctl load it.
uninstall            Unload plist, remove plist + binary. Leaves state dir intact.
USAGE
}

ensure_macos() {
  if [[ "$(uname)" != "Darwin" ]]; then
    echo "error: install.sh is macOS-only (uses launchd)." >&2
    exit 1
  fi
}

ensure_cargo() {
  if ! command -v cargo >/dev/null 2>&1; then
    echo "error: cargo not found. Install Rust via https://rustup.rs/" >&2
    exit 1
  fi
}

do_install() {
  ensure_macos
  ensure_cargo

  echo "==> Building ${BIN_NAME} (release)"
  (cd "${REPO_ROOT}" && cargo build --release)

  echo "==> Installing binary to ${BIN_DEST}"
  mkdir -p "${BIN_DIR}"
  install -m 0755 "${REPO_ROOT}/target/release/${BIN_NAME}" "${BIN_DEST}"
  echo "    (you may want to add ${BIN_DIR} to your PATH if not already)"

  echo "==> Preparing state dir ${STATE_DIR}"
  mkdir -p "${STATE_DIR}"

  if [[ ! -f "${STATE_DIR}/config.yaml" ]]; then
    echo "==> Seeding ${STATE_DIR}/config.yaml from example"
    cp "${REPO_ROOT}/config.example.yaml" "${STATE_DIR}/config.yaml"
    echo "    *** Edit ${STATE_DIR}/config.yaml with real API keys before continuing! ***"
  else
    echo "==> Existing config.yaml found at ${STATE_DIR}; leaving alone"
  fi

  echo "==> Rendering launchd plist -> ${PLIST_DEST}"
  mkdir -p "${AGENTS_DIR}"
  sed -e "s|/usr/local/bin/plan-refresher|${BIN_DEST}|g" \
      -e "s|/Users/YOU/.config/plan-refresher/config.yaml|${STATE_DIR}/config.yaml|g" \
      -e "s|/Users/YOU/.plan-refresher|${STATE_DIR}|g" \
      "${PLIST_SRC}" > "${PLIST_DEST}"

  echo "==> Loading ${LABEL}"
  launchctl unload "${PLIST_DEST}" 2>/dev/null || true
  launchctl load -w "${PLIST_DEST}"

  cat <<DONE

Installed. Next steps:

  1. Edit config:    \$EDITOR ${STATE_DIR}/config.yaml
  2. Validate:       ${BIN_DEST} validate
                     (config defaults to ${STATE_DIR}/config.yaml)
  3. Restart agent:  launchctl kickstart -k gui/\$(id -u)/${LABEL}
  4. Watch logs:     tail -F ${STATE_DIR}/plan-refresher.log
  5. Status:         ${BIN_DEST} status
  6. Stop agent:     launchctl unload ${PLIST_DEST}

launchd auto-restarts on crash; the binary's subcommands (start / stop / status /
reload / logs) also work for manual control without going through launchctl.
DONE
}

do_uninstall() {
  ensure_macos

  echo "==> Unloading ${LABEL} (if loaded)"
  launchctl unload "${PLIST_DEST}" 2>/dev/null || true

  echo "==> Removing plist ${PLIST_DEST}"
  rm -f "${PLIST_DEST}"

  echo "==> Removing binary ${BIN_DEST}"
  rm -f "${BIN_DEST}"

  cat <<DONE

Uninstalled. State dir left in place at:
  ${STATE_DIR}

To remove it manually:
  rm -rf ${STATE_DIR}
DONE
}

case "${1:-install}" in
  install)   do_install ;;
  uninstall) do_uninstall ;;
  -h|--help|help) usage; exit 0 ;;
  *) usage; exit 64 ;;
esac
