#!/usr/bin/env bash
# install.sh — install / uninstall plan-refresher as a macOS launchd service
# by downloading a pre-built release binary from GitHub.
#
# Run from the repo root:  ./install.sh [install|uninstall] [version]
#
# Without a version arg, the latest GitHub release is fetched.

set -euo pipefail

LABEL="com.example.plan-refresher"
REPO="dkisser/plan-refresher"
STATE_DIR="${HOME:?HOME must be set}/.plan-refresher"
AGENTS_DIR="${HOME}/Library/LaunchAgents"
BIN_DIR="${HOME}/.local/bin"
BIN_NAME="plan-refresher"
BIN_DEST="${BIN_DIR}/${BIN_NAME}"
# Resolve the script's own directory. When invoked as `./install.sh`
# (or `bash ./install.sh`), BASH_SOURCE[0] is the script path. When piped
# from stdin via `curl ... | bash` or `bash <(curl ...)`, it isn't, so we
# fall back to a temp dir populated with the companion files we need
# (`*.plist`, `config.example.yaml`). Companion files change rarely, so
# always fetching from `main` is fine even for pinned-tag installs.
SCRIPT_DIR=""
_src="${BASH_SOURCE[0]:-}"
if [[ -n "${_src}" && "${_src}" != "bash" && -f "${_src}" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "${_src}")" && pwd)"
fi
if [[ -z "${SCRIPT_DIR}" || ! -f "${SCRIPT_DIR}/${LABEL}.plist" ]]; then
  SCRIPT_DIR="$(mktemp -d -t plan-refresher.XXXXXX)"
  _BASE="https://raw.githubusercontent.com/${REPO}/main"
  echo "==> Fetching companion files to ${SCRIPT_DIR}"
  if ! curl -fsSL --retry 3 -o "${SCRIPT_DIR}/${LABEL}.plist" "${_BASE}/${LABEL}.plist"; then
    echo "error: failed to fetch ${LABEL}.plist from ${_BASE}" >&2
    exit 1
  fi
  if ! curl -fsSL --retry 3 -o "${SCRIPT_DIR}/config.example.yaml" "${_BASE}/config.example.yaml"; then
    echo "error: failed to fetch config.example.yaml from ${_BASE}" >&2
    exit 1
  fi
fi
PLIST_SRC="${SCRIPT_DIR}/${LABEL}.plist"
PLIST_DEST="${AGENTS_DIR}/${LABEL}.plist"

usage() {
  cat <<USAGE
Usage: $0 [install|uninstall] [version]

install    (default) Download the latest release binary to ~/.local/bin, render
                     launchd plist from template, seed config.yaml in
                     ~/.plan-refresher/, and launchctl load it.
uninstall            Unload plist, remove plist + binary. Leaves state dir intact.

If 'version' is given (e.g. v0.1.0), install that tagged release instead of the
latest. Uninstall does not take a version.
USAGE
}

ensure_macos() {
  if [[ "$(uname)" != "Darwin" ]]; then
    echo "error: install.sh is macOS-only (uses launchd)." >&2
    exit 1
  fi
}

# Map `uname -m` output to the rust target triple used in release asset names.
# As of v0.1.0 only arm64 binaries are published (the GitHub Actions release
# pipeline dropped x86_64 because GitHub removed the `macos-13` runner image,
# the last Intel macOS hosted runner).
detect_target() {
  case "$(uname -m)" in
    arm64)
      echo "aarch64-apple-darwin"
      ;;
    x86_64)
      cat >&2 <<'EOF'
error: this release only publishes Apple Silicon (arm64) binaries.

Pick one of:
  1. Run the arm64 binary under Rosetta:
        arch -arm64 ~/.local/bin/plan-refresher --help
     (or right-click your terminal app → Get Info → Open using Rosetta,
      then re-run the install)
  2. Build from source — needs the Rust toolchain:
        git clone https://github.com/dkisser/plan-refresher
        cd plan-refresher
        ./scripts/dev_install.sh
EOF
      exit 1
      ;;
    *)
      echo "error: unsupported architecture: $(uname -m)" >&2
      echo "       supported: arm64 (Apple Silicon)" >&2
      exit 1
      ;;
  esac
}

# Resolve the version to install. Echoes the tag (e.g. "v0.1.0").
# Args:
#   $1 (optional) — explicit version tag; if absent, query GitHub for latest.
resolve_version() {
  local explicit="${1:-}"
  if [[ -n "${explicit}" ]]; then
    echo "${explicit}"
    return
  fi

  if ! command -v curl >/dev/null 2>&1; then
    echo "error: curl not found (needed to query the GitHub API)." >&2
    exit 1
  fi

  local latest
  latest="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
            | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p')"
  if [[ -z "${latest}" ]]; then
    echo "error: could not determine latest release for ${REPO}." >&2
    echo "       Pass an explicit version: $0 install v0.1.0" >&2
    exit 1
  fi
  echo "${latest}"
}

# Verify the downloaded tarball against the checksums.txt in the same release.
# Args:
#   $1 — path to the .tar.gz
#   $2 — path to checksums.txt (already downloaded)
#   $3 — asset filename (basename of $1)
verify_checksum() {
  local archive="$1"
  local checksums="$2"
  local asset_name="$3"

  local expected actual
  expected="$(awk -v n="${asset_name}" '$2 == n { print $1 }' "${checksums}")"
  if [[ -z "${expected}" ]]; then
    echo "error: ${asset_name} not found in checksums.txt — was the release published correctly?" >&2
    exit 1
  fi

  # macOS ships `shasum -a 256`; linux has `sha256sum`. Try mac first.
  if command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "${archive}" | awk '{ print $1 }')"
  elif command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "${archive}" | awk '{ print $1 }')"
  else
    echo "error: need 'shasum -a 256' (macOS) or 'sha256sum' (linux) to verify download." >&2
    exit 1
  fi

  if [[ "${expected}" != "${actual}" ]]; then
    echo "error: checksum mismatch for ${asset_name}" >&2
    echo "       expected: ${expected}" >&2
    echo "       actual:   ${actual}" >&2
    exit 1
  fi
}

do_install() {
  ensure_macos

  local explicit_version="${1:-}"
  local version target asset_base url archive checksums tmp asset_name

  version="$(resolve_version "${explicit_version}")"
  target="$(detect_target)"
  asset_base="${BIN_NAME}-${version}-${target}"
  asset_name="${asset_base}.tar.gz"
  url="https://github.com/${REPO}/releases/download/${version}/${asset_name}"

  echo "==> Installing ${BIN_NAME} ${version} (${target})"

  if ! command -v curl >/dev/null 2>&1; then
    echo "error: curl not found." >&2
    exit 1
  fi
  if ! command -v tar >/dev/null 2>&1; then
    echo "error: tar not found." >&2
    exit 1
  fi

  tmp="$(mktemp -d -t plan-refresher.XXXXXX)"
  trap 'rm -rf "${tmp:-}"' EXIT

  archive="${tmp}/${asset_name}"
  checksums="${tmp}/checksums.txt"

  echo "==> Downloading ${asset_name}"
  if ! curl -fsSL --retry 3 -o "${archive}" "${url}"; then
    echo "error: download failed: ${url}" >&2
    echo "       Check that the tag exists and has a ${target} asset." >&2
    exit 1
  fi

  echo "==> Downloading checksums.txt"
  if ! curl -fsSL --retry 3 -o "${checksums}" \
       "https://github.com/${REPO}/releases/download/${version}/checksums.txt"; then
    echo "error: download failed: checksums.txt" >&2
    exit 1
  fi

  echo "==> Verifying checksum"
  verify_checksum "${archive}" "${checksums}" "${asset_name}"

  echo "==> Extracting ${asset_name}"
  tar -xzf "${archive}" -C "${tmp}"
  if [[ ! -f "${tmp}/${BIN_NAME}" ]]; then
    echo "error: archive did not contain ${BIN_NAME} binary." >&2
    exit 1
  fi

  echo "==> Installing binary to ${BIN_DEST}"
  mkdir -p "${BIN_DIR}"
  install -m 0755 "${tmp}/${BIN_NAME}" "${BIN_DEST}"
  echo "    (you may want to add ${BIN_DIR} to your PATH if not already)"

  echo "==> Preparing state dir ${STATE_DIR}"
  mkdir -p "${STATE_DIR}"

  if [[ ! -f "${STATE_DIR}/config.yaml" ]]; then
    echo "==> Seeding ${STATE_DIR}/config.yaml from example"
    cp "${SCRIPT_DIR}/config.example.yaml" "${STATE_DIR}/config.yaml"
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

Installed ${BIN_NAME} ${version}. Next steps:

  1. Edit config:    \$EDITOR ${STATE_DIR}/config.yaml
  2. Validate:       ${BIN_DEST} validate
                     (config defaults to ${STATE_DIR}/config.yaml)
  3. Restart agent:  launchctl kickstart -k gui/\$(id -u)/${LABEL}
  4. Watch logs:     tail -F ${STATE_DIR}/plan-refresher.log
  5. Status:         ${BIN_DEST} status
  6. Stop agent:     launchctl unload ${PLIST_DEST}

launchd auto-restarts on crash; the binary's subcommands (start / stop / status /
reload / logs) also work for manual control without going through launchctl.

To upgrade later: re-run $0 (or $0 install vX.Y.Z for a specific tag).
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

main() {
  local cmd="${1:-install}"
  local version_arg="${2:-}"

  case "${cmd}" in
    install)
      do_install "${version_arg}"
      ;;
    uninstall)
      if [[ -n "${version_arg}" ]]; then
        echo "warning: 'uninstall' ignores extra arguments (got: ${version_arg})" >&2
      fi
      do_uninstall
      ;;
    -h|--help|help)
      usage
      exit 0
      ;;
    *)
      usage
      exit 64
      ;;
  esac
}

main "$@"
