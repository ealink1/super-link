#!/usr/bin/env bash
# SuperLink one-line installer for macOS.
# Usage: curl -fsSL https://raw.githubusercontent.com/ealink1/super-link/main/scripts/install.sh | bash
set -euo pipefail

REPO="ealink1/super-link"
API="https://api.github.com/repos/${REPO}/releases/latest"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This installer supports macOS only. Download a package from https://github.com/${REPO}/releases/latest" >&2
  exit 1
fi

case "$(uname -m)" in
  arm64) ASSET_RE='macos-arm64\.dmg$' ;;
  x86_64) ASSET_RE='macos-amd64\.dmg$' ;;
  *) echo "Unsupported macOS architecture: $(uname -m)" >&2; exit 1 ;;
esac

TMP="$(mktemp -d "${TMPDIR:-/tmp}/superlink-install.XXXXXX")"
MOUNT="$TMP/mount"
cleanup() {
  if [[ -d "$MOUNT" ]]; then
    hdiutil detach "$MOUNT" -quiet >/dev/null 2>&1 || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

echo "→ 查询最新版本…"
curl -fsSL -H "Accept: application/vnd.github+json" "$API" -o "$TMP/latest.json"
URL="$(grep -Eo '"browser_download_url": *"[^"]+"' "$TMP/latest.json" | sed -E 's/.*"([^"]+)"/\1/' | grep -E "$ASSET_RE" | head -n 1 || true)"
if [[ -z "$URL" ]]; then
  echo "找不到适合当前 Mac 的安装包，请到 https://github.com/${REPO}/releases/latest 手动下载。" >&2
  exit 1
fi
NAME="${URL##*/}"

echo "→ 下载 $NAME …"
curl -fsSL "$URL" -o "$TMP/$NAME"

SUMS_URL="$(grep -Eo '"browser_download_url": *"[^"]+SHA256SUMS\.txt"' "$TMP/latest.json" | sed -E 's/.*"([^"]+)"/\1/' | head -n 1 || true)"
if [[ -n "$SUMS_URL" ]]; then
  curl -fsSL "$SUMS_URL" -o "$TMP/SHA256SUMS.txt"
  EXPECTED="$(awk -v name="$NAME" '$2 == name { print $1 }' "$TMP/SHA256SUMS.txt" | head -n 1)"
  ACTUAL="$(shasum -a 256 "$TMP/$NAME" | awk '{ print $1 }')"
  if [[ -n "$EXPECTED" && "$EXPECTED" != "$ACTUAL" ]]; then
    echo "SHA-256 校验失败，已停止安装。" >&2
    exit 1
  fi
  echo "→ SHA-256 校验通过"
fi

echo "→ 安装…"
mkdir -p "$MOUNT"
hdiutil attach -nobrowse -quiet -mountpoint "$MOUNT" "$TMP/$NAME"
APP="$(find "$MOUNT" -maxdepth 1 -name '*.app' -print -quit)"
if [[ -z "$APP" ]]; then
  echo "安装包中没有找到 SuperLink.app。" >&2
  exit 1
fi

DEST="${SUPERLINK_INSTALL_DIR:-/Applications}"
if [[ ! -d "$DEST" ]]; then
  mkdir -p "$DEST" 2>/dev/null || true
fi
if [[ ! -w "$DEST" ]]; then
  DEST="$HOME/Applications"
  mkdir -p "$DEST"
fi
if [[ -d "$DEST/SuperLink.app" ]]; then
  rm -rf "$DEST/SuperLink.app"
fi
ditto "$APP" "$DEST/SuperLink.app"
xattr -dr com.apple.quarantine "$DEST/SuperLink.app" >/dev/null 2>&1 || true

echo "✓ SuperLink 已安装到 $DEST/SuperLink.app"
echo "  打开：open \"$DEST/SuperLink.app\""
