#!/bin/bash
set -eu
if [ "$#" -gt 1 ] || { [ "$#" = 1 ] && [ "$1" != "--bundle" ]; }; then
  echo "用法：./check-all.sh [--bundle]" >&2
  exit 2
fi
cd "$(dirname "$0")"
npm run version:check --prefix app/ui
sh app/src-tauri/scripts/library.sh
npm run check --prefix app/ui
for manifest in app/src-tauri/Cargo.toml crates/*/Cargo.toml; do
  cargo metadata --locked --no-deps --format-version 1 --manifest-path "$manifest" >/dev/null
done
[ "$#" = 1 ] || exit 0
cd app/src-tauri
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
case "$CARGO_TARGET_DIR" in
  /*) ;;
  *) echo "请用绝对路径指定 CARGO_TARGET_DIR" >&2; exit 2 ;;
esac
bundle="$CARGO_TARGET_DIR/release/bundle/macos/帧穗 SpicaCut.app"
binary="$bundle/Contents/MacOS/yunxin-jianji-rs"
before=
if [ -L "$bundle" ]; then
  echo "打包路径不能是符号链接" >&2
  exit 2
fi
if [ -e "$bundle" ]; then
  if ! codesign -dv "$bundle" 2>&1 | grep -q '^Signature=adhoc$'; then
    echo "已有非临时签名包，请另选构建目录。" >&2
    exit 2
  fi
  before=$(stat -f '%i:%m:%c' "$binary")
fi
unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH
unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD
APPLE_SIGNING_IDENTITY=- "${CARGO_TAURI:-cargo-tauri}" build --bundles app --config tauri.self.conf.json -- --locked
after=$(stat -f '%i:%m:%c' "$binary")
[ "$before" != "$after" ] || { echo "本次构建没有更新应用程序" >&2; exit 1; }
codesign --verify --deep --strict "$bundle"
version=$(plutil -extract CFBundleShortVersionString raw "$bundle/Contents/Info.plist")
[ "$version" = "$(node -p "require('./tauri.conf.json').version")" ] || { echo "应用版本不一致" >&2; exit 1; }
printf '构建和签名校验通过  %s  %s\n' "$version" "$bundle"
