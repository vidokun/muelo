#!/bin/sh
# Muelo installer for Linux — installs the universal AppImage build.
#
#   curl -fsSL https://raw.githubusercontent.com/vidokun/muelo/main/install.sh | sh
#
# Works on Debian, Ubuntu, Arch, Fedora and most other distributions:
# the AppImage bundles its own libraries, so no distro package is needed.
# Everything lands in your home directory — no sudo required.
#
# Optional: pin a version with  MUELO_VERSION=v0.1.1  (default: latest)
# Optional: change location with MUELO_INSTALL_DIR     (default: ~/.local/bin)

set -eu

REPO="vidokun/muelo"
APP_NAME="Muelo"
BIN_DIR="${MUELO_INSTALL_DIR:-$HOME/.local/bin}"
APP_DIR="$HOME/.local/share/muelo"
DESKTOP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons"
APPIMAGE_PATH="$APP_DIR/Muelo.AppImage"

fail() {
  echo "install.sh: $*" >&2
  exit 1
}

# --- Platform checks -------------------------------------------------------

[ "$(uname -s)" = "Linux" ] || fail "this installer is for Linux only — grab the Windows/macOS build from https://github.com/$REPO/releases"

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64) ;;
  aarch64|arm64) fail "ARM64 Linux builds are not published yet (your machine reports $ARCH)" ;;
  *) fail "unsupported architecture: $ARCH (only x86_64 builds are published)" ;;
esac

command -v curl >/dev/null 2>&1 || fail "curl is required but was not found"

# --- Resolve the release ---------------------------------------------------

API="https://api.github.com/repos/$REPO/releases"
if [ -n "${MUELO_VERSION:-}" ]; then
  RELEASE_JSON="$(curl -fsSL "$API/tags/$MUELO_VERSION")" \
    || fail "could not find release $MUELO_VERSION"
else
  RELEASE_JSON="$(curl -fsSL "$API/latest")" \
    || fail "could not fetch the latest release info"
fi

# Pull Muelo's own .AppImage download URL out of the JSON without needing
# jq. Matching the product name matters: a release must never hand out a
# similarly-suffixed tool by accident.
APPIMAGE_URL="$(printf '%s' "$RELEASE_JSON" \
  | grep -o '"browser_download_url": *"[^"]*"' \
  | grep -i 'Muelo[^"]*\.AppImage"' \
  | head -n 1 \
  | sed 's/.*": *"//; s/"$//')"

[ -n "$APPIMAGE_URL" ] || fail "no AppImage asset found in this release"
CHECKSUM_URL="$APPIMAGE_URL.sha256"

echo "Downloading Muelo from:"
echo "  $APPIMAGE_URL"

mkdir -p "$BIN_DIR" "$APP_DIR" "$DESKTOP_DIR" "$ICON_DIR"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

curl -fL --progress-bar -o "$TMP_DIR/Muelo.AppImage" "$APPIMAGE_URL"

# Verify the checksum when the release provides one (best effort).
if curl -fsSL -o "$TMP_DIR/Muelo.AppImage.sha256" "$CHECKSUM_URL" 2>/dev/null \
   && command -v sha256sum >/dev/null 2>&1; then
  EXPECTED="$(awk '{print $1}' "$TMP_DIR/Muelo.AppImage.sha256")"
  ACTUAL="$(sha256sum "$TMP_DIR/Muelo.AppImage" | awk '{print $1}')"
  [ "$EXPECTED" = "$ACTUAL" ] || fail "checksum mismatch — download is corrupt, please retry"
  echo "Checksum OK."
fi

mv "$TMP_DIR/Muelo.AppImage" "$APPIMAGE_PATH"
chmod +x "$APPIMAGE_PATH"

# --- FUSE fallback ---------------------------------------------------------
# Some minimal/container installs have no FUSE; then extract the AppImage
# once and point everything at the extracted AppRun instead.
EXEC_PATH="$APPIMAGE_PATH"
if ! "$APPIMAGE_PATH" --appimage-version >/dev/null 2>&1; then
  echo "AppImage cannot run directly (FUSE missing?) — extracting it instead…"
  rm -rf "$APP_DIR/extracted"
  mkdir -p "$APP_DIR/extracted"
  (cd "$APP_DIR/extracted" && "$APPIMAGE_PATH" --appimage-extract >/dev/null 2>&1) \
    || fail "AppImage extraction failed"
  EXEC_PATH="$APP_DIR/extracted/squashfs-root/AppRun"
  chmod +x "$EXEC_PATH"
fi

# --- Launcher, icon and desktop entry --------------------------------------

ln -sf "$EXEC_PATH" "$BIN_DIR/muelo"

# Icon (best effort — the app still works without it).
curl -fsSL -o "$ICON_DIR/muelo.png" \
  "https://raw.githubusercontent.com/$REPO/main/src-tauri/icons/128x128.png" 2>/dev/null || true

ICON_LINE="muelo"
[ -f "$ICON_DIR/muelo.png" ] && ICON_LINE="$ICON_DIR/muelo.png"

cat > "$DESKTOP_DIR/muelo.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=$APP_NAME
Comment=Muse Easy Login — multi-profile Muse browser
Exec=$EXEC_PATH
Icon=$ICON_LINE
Terminal=false
Categories=Network;WebBrowser;
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true
fi

echo ""
echo "Muelo installed."
echo "  Run it from your app menu, or with:  muelo"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "  Note: $BIN_DIR is not on your PATH yet — restart your shell or add it to PATH to use the 'muelo' command." ;;
esac
