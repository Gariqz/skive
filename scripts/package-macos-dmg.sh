#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

ARCH_MODE="universal"
OUT_DIR="$ROOT/dist"
VERSION=""
SIGN_IDENTITY="-"
DMG_NAME=""

require_arg() {
  local flag="$1"
  local remaining="$2"
  if [[ "$remaining" -lt 2 ]]; then
    echo "error: missing value for $flag" >&2
    exit 1
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch)
      require_arg "$1" "$#"
      ARCH_MODE="$2"
      shift 2
      ;;
    --output)
      require_arg "$1" "$#"
      OUT_DIR="$2"
      shift 2
      ;;
    --filename|--output-name)
      require_arg "$1" "$#"
      DMG_NAME="$2"
      shift 2
      ;;
    --version)
      require_arg "$1" "$#"
      VERSION="$2"
      shift 2
      ;;
    --sign)
      require_arg "$1" "$#"
      SIGN_IDENTITY="$2"
      shift 2
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/package-macos-dmg.sh [options]

Packages Skive.app and creates a styled, compressed macOS .dmg + .sha256 checksum.

Options:
  --arch <mode>         universal | host | arm64 | x86_64 (default: universal)
  --output <dir>        Output directory for DMG (default: ./dist)
  --filename <name>     Override output DMG filename (alias: --output-name)
  --output-name <name>  Override output DMG filename
  --version <ver>       Override version string (default: read from Cargo.toml)
  --sign <identity>     Codesign identity (default: "-" ad-hoc)
  -h, --help            Show this help
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: package-macos-dmg.sh must be run on macOS." >&2
  exit 1
fi

for cmd in cargo swift codesign hdiutil lipo; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "error: required tool '$cmd' not found in PATH." >&2
    exit 1
  fi
done

if [[ -z "$VERSION" ]]; then
  VERSION="$(awk -F'"' '/^version *= *"/ {print $2; exit}' "$ROOT/Cargo.toml")"
  VERSION="${VERSION:-0.4.0}"
fi

HOST_ARCH="$(uname -m)"
if [[ "$ARCH_MODE" == "host" ]]; then
  ARCH_MODE="$HOST_ARCH"
fi

CARGO_OUT_BASE="${CARGO_TARGET_DIR:-$ROOT/target}"

build_icns() {
  local src_png="$1"
  local out_icns="$2"
  local tmp_iconset
  tmp_iconset="$(mktemp -d "${TMPDIR:-/tmp}/skive-dmg-iconset.XXXXXX")"
  local iconset_dir="$tmp_iconset/AppIcon.iconset"
  mkdir -p "$iconset_dir"

  local sizes=(16 32 128 256 512)
  for s in "${sizes[@]}"; do
    local s2=$((s * 2))
    sips -s format png -z "$s" "$s" "$src_png" --out "$iconset_dir/icon_${s}x${s}.png" >/dev/null
    sips -s format png -z "$s2" "$s2" "$src_png" --out "$iconset_dir/icon_${s}x${s}@2x.png" >/dev/null
  done

  iconutil -c icns "$iconset_dir" -o "$out_icns"
  rm -rf "$tmp_iconset"
}

ensure_rust_target() {
  local triple="$1"
  if command -v rustup >/dev/null 2>&1; then
    if ! rustup target list --installed | grep -qx "$triple"; then
      echo "==> Installing Rust target $triple..."
      rustup target add "$triple"
    fi
  fi
}

STAGE_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/skive-dmg-stage.XXXXXX")"
MOUNT_DEVICE=""
VOLUME_DIR=""
cleanup() {
  if [[ -n "${MOUNT_DEVICE:-}" ]]; then
    hdiutil detach "$MOUNT_DEVICE" -quiet >/dev/null 2>&1 || hdiutil detach "$MOUNT_DEVICE" -force -quiet >/dev/null 2>&1 || true
    MOUNT_DEVICE=""
  fi
  rm -rf "$STAGE_ROOT"
}
trap cleanup EXIT

DMG_STAGE="$STAGE_ROOT/dmg"
APP_DIR="$DMG_STAGE/Skive.app"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

mkdir -p "$MACOS_DIR" "$RESOURCES_DIR/logos" "$OUT_DIR"

if [[ "$ARCH_MODE" == "universal" ]]; then
  if [[ -n "${SKIVE_CLI_BIN:-}" && -x "${SKIVE_CLI_BIN:-}" ]]; then
    echo "==> Using prebuilt skive-cli from SKIVE_CLI_BIN..."
    cp "$SKIVE_CLI_BIN" "$MACOS_DIR/skive-cli"
  else
    echo "==> Building Universal (arm64 + x86_64) skive-cli..."
    ensure_rust_target "aarch64-apple-darwin"
    ensure_rust_target "x86_64-apple-darwin"

    (cd "$ROOT" && cargo build --release --target aarch64-apple-darwin -p skive-cli)
    (cd "$ROOT" && cargo build --release --target x86_64-apple-darwin -p skive-cli)

    lipo -create \
      "$CARGO_OUT_BASE/aarch64-apple-darwin/release/skive-cli" \
      "$CARGO_OUT_BASE/x86_64-apple-darwin/release/skive-cli" \
      -output "$MACOS_DIR/skive-cli"
  fi

  echo "==> Building Universal (arm64 + x86_64) Skive..."
  swift build --package-path "$ROOT/macos" -c release --arch arm64 --product Skive
  ARM_BIN_DIR="$(swift build --package-path "$ROOT/macos" -c release --arch arm64 --show-bin-path)"

  swift build --package-path "$ROOT/macos" -c release --arch x86_64 --product Skive
  X64_BIN_DIR="$(swift build --package-path "$ROOT/macos" -c release --arch x86_64 --show-bin-path)"

  lipo -create \
    "$ARM_BIN_DIR/Skive" \
    "$X64_BIN_DIR/Skive" \
    -output "$MACOS_DIR/Skive"

  DMG_ARCH_LABEL="universal"
else
  case "$ARCH_MODE" in
    arm64|aarch64)
      RUST_TRIPLE="aarch64-apple-darwin"
      SWIFT_ARCH="arm64"
      DMG_ARCH_LABEL="arm64"
      ;;
    x86_64)
      RUST_TRIPLE="x86_64-apple-darwin"
      SWIFT_ARCH="x86_64"
      DMG_ARCH_LABEL="x86_64"
      ;;
    *)
      echo "error: unsupported arch '$ARCH_MODE' (expected universal, host, arm64, or x86_64)" >&2
      exit 1
      ;;
  esac

  echo "==> Building $DMG_ARCH_LABEL skive-cli..."
  ensure_rust_target "$RUST_TRIPLE"
  (cd "$ROOT" && cargo build --release --target "$RUST_TRIPLE" -p skive-cli)
  cp "$CARGO_OUT_BASE/$RUST_TRIPLE/release/skive-cli" "$MACOS_DIR/skive-cli"

  echo "==> Building $DMG_ARCH_LABEL Skive..."
  swift build --package-path "$ROOT/macos" -c release --arch "$SWIFT_ARCH" --product Skive
  SWIFT_BIN_DIR="$(swift build --package-path "$ROOT/macos" -c release --arch "$SWIFT_ARCH" --show-bin-path)"
  cp "$SWIFT_BIN_DIR/Skive" "$MACOS_DIR/Skive"
fi

chmod +x "$MACOS_DIR/Skive" "$MACOS_DIR/skive-cli"
cp "$ROOT/macos/Resources/Info.plist" "$CONTENTS_DIR/Info.plist"
printf 'APPL????' > "$CONTENTS_DIR/PkgInfo"

if [[ -f "$ROOT/assets/brand/skive-icon-128.png" ]] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
  echo "==> Generating AppIcon.icns..."
  build_icns "$ROOT/assets/brand/skive-icon-128.png" "$RESOURCES_DIR/AppIcon.icns"
fi

if [[ -d "$ROOT/assets/logos" ]]; then
  cp "$ROOT/assets/logos/"*.png "$RESOURCES_DIR/logos/" 2>/dev/null || true
fi

echo "==> Codesigning Skive.app ($SIGN_IDENTITY)..."
codesign --force --deep --sign "$SIGN_IDENTITY" "$APP_DIR"

ln -s /Applications "$DMG_STAGE/Applications"

BG_SRC="$ROOT/assets/brand/dmg-background.png"
if [[ ! -f "$BG_SRC" ]] && command -v node >/dev/null 2>&1 && [[ -f "$ROOT/scripts/generate-dmg-bg.mjs" ]]; then
  echo "==> Generating missing DMG background PNG..."
  node "$ROOT/scripts/generate-dmg-bg.mjs" --out "$BG_SRC"
fi

HAS_DMG_BG=0
if [[ -f "$BG_SRC" ]]; then
  mkdir -p "$DMG_STAGE/.background"
  cp "$BG_SRC" "$DMG_STAGE/.background/dmg-background.png"
  HAS_DMG_BG=1
else
  echo "warning: DMG background not found at $BG_SRC; continuing without custom backdrop." >&2
fi

if [[ -z "$DMG_NAME" ]]; then
  if [[ "$DMG_ARCH_LABEL" == "universal" ]]; then
    DMG_NAME="Skive-macOS-Universal.dmg"
  else
    DMG_NAME="Skive-${VERSION}-macos-${DMG_ARCH_LABEL}.dmg"
  fi
fi

DMG_PATH="$OUT_DIR/$DMG_NAME"
rm -f "$DMG_PATH" "${DMG_PATH}.sha256"

STAGE_MB="$(du -sm "$DMG_STAGE" | awk '{print $1}')"
DMG_SIZE_MB=$((STAGE_MB + 32))
RW_DMG="$STAGE_ROOT/Skive-rw.dmg"

echo "==> Creating temporary writable DMG (${DMG_SIZE_MB} MB)..."
hdiutil create \
  -volname "Skive" \
  -srcfolder "$DMG_STAGE" \
  -ov \
  -format UDRW \
  -fs HFS+ \
  -fsargs "-c c=64,a=16,e=16" \
  -size "${DMG_SIZE_MB}m" \
  "$RW_DMG"

echo "==> Attaching writable DMG for Finder customization..."
ATTACH_OUT="$(hdiutil attach -readwrite -noverify -noautoopen "$RW_DMG")"
MOUNT_LINE="$(printf '%s\n' "$ATTACH_OUT" | grep -E '/Volumes/' | tail -n 1 || true)"
MOUNT_DEVICE="$(printf '%s\n' "$MOUNT_LINE" | awk '{print $1}')"
VOLUME_DIR="$(printf '%s\n' "$MOUNT_LINE" | sed -E 's|^.*(/Volumes/.*)$|\1|')"

if [[ -z "$MOUNT_DEVICE" || -z "$VOLUME_DIR" || ! -d "$VOLUME_DIR" ]]; then
  echo "error: failed to locate mounted volume after hdiutil attach." >&2
  printf '%s\n' "$ATTACH_OUT" >&2
  exit 1
fi

VOLUME_NAME="$(basename "$VOLUME_DIR")"
if [[ -d "$VOLUME_DIR/.background" ]] && command -v chflags >/dev/null 2>&1; then
  chflags hidden "$VOLUME_DIR/.background" 2>/dev/null || true
fi

BG_APPLESCRIPT=""
if [[ "$HAS_DMG_BG" -eq 1 ]]; then
  BG_APPLESCRIPT='set background picture of viewOptions to file ".background:dmg-background.png"'
fi

if command -v osascript >/dev/null 2>&1; then
  echo "==> Customizing Finder window layout ($VOLUME_NAME)..."
  if ! osascript <<EOF
with timeout of 30 seconds
  tell application "Finder"
    tell disk "$VOLUME_NAME"
      open
      set current view of container window to icon view
      set toolbar visible of container window to false
      set statusbar visible of container window to false
      set the bounds of container window to {120, 120, 780, 540}
      set viewOptions to the icon view options of container window
      set arrangement of viewOptions to not arranged
      set icon size of viewOptions to 96
      set text size of viewOptions to 13
      $BG_APPLESCRIPT
      set position of item "Skive.app" of container window to {178, 200}
      set position of item "Applications" of container window to {482, 200}
      close
      open
      update without registering applications
      delay 1
    end tell
  end tell
end timeout
EOF
  then
    echo "warning: headless Finder customization skipped" >&2
  fi
else
  echo "warning: headless Finder customization skipped" >&2
fi

sleep 1
sync

echo "==> Detaching writable DMG..."
hdiutil detach "$MOUNT_DEVICE" || {
  sleep 2
  hdiutil detach "$MOUNT_DEVICE" -force
}
MOUNT_DEVICE=""

echo "==> Compressing final DMG $DMG_PATH..."
hdiutil convert "$RW_DMG" \
  -format UDZO \
  -imagekey zlib-level=9 \
  -o "$DMG_PATH"

(cd "$OUT_DIR" && shasum -a 256 "$DMG_NAME" > "${DMG_NAME}.sha256")

echo ""
echo "Packaged DMG: $DMG_PATH"
echo "SHA-256 file: ${DMG_PATH}.sha256"
