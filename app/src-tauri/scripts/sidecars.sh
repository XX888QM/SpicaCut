#!/bin/sh
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
rs="$(cd "$here/../.." && pwd)"
dir="${CARGO_TARGET_DIR:-$here/target}"
bins="$here/binaries"
target=aarch64-apple-darwin
[ ! -L "$bins" ] || { echo "工具目录不能是符号链接：$bins" >&2; exit 2; }
mkdir -p "$bins"
for name in ffmpeg ffprobe yunxin-mcp; do
  dest="$bins/$name-$target"
  [ ! -L "$dest" ] && [ ! -d "$dest" ] || { echo "工具目标不能是符号链接或目录：$dest" >&2; exit 2; }
done
sh "$here/scripts/library.sh"
stage="$(mktemp -d "$bins/.sidecars.XXXXXX")"
trap 'rm -f "$stage/tool"; rmdir "$stage"' EXIT

install_tool() {
  src="$1"
  dest="$bins/$2-$target"
  if [ ! "$src" -ef "$dest" ] || [ ! -w "$dest" ]; then
    cp "$src" "$stage/tool"
    chmod u+w "$stage/tool"
    mv -f "$stage/tool" "$dest"
  fi
}

media_tool() {
  name="$1"
  src="$2"
  if [ -z "$src" ]; then
    if [ -n "${YUNXIN_FFMPEG_DIR:-}" ]; then
      src="$YUNXIN_FFMPEG_DIR/$name"
    elif [ -x "$bins/$name-$target" ]; then
      src="$bins/$name-$target"
    else
      src="$(command -v "$name" || true)"
    fi
  fi
  [ -f "$src" ] && [ -x "$src" ] && /usr/bin/lipo -verify_arch arm64 "$src" || {
    echo "缺少可执行的 arm64 ${name}，请检查 YUNXIN_FFMPEG_DIR 或 PATH" >&2
    exit 2
  }
  if [ "$mode" = "--check" ]; then
    deps="$(/usr/bin/otool -arch arm64 -L "$src")"
    if printf '%s\n' "$deps" | awk 'NR > 1 && $1 !~ /^\/(System\/Library|usr\/lib)\// {bad=1} END {exit !bad}'; then
      echo "$name 依赖外部动态库，签名打包请指定只依赖系统库的版本" >&2
      exit 2
    fi
  else
    install_tool "$src" "$name"
  fi
}

mode="${1:-}"
[ "$#" -eq 0 ] || { [ "$#" -eq 1 ] && [ "$mode" = "--check" ]; } || { echo "用法：$0 [--check]" >&2; exit 2; }
media_tool ffmpeg "${YUNXIN_FFMPEG:-}"
media_tool ffprobe "${YUNXIN_FFPROBE:-}"
[ "$mode" != "--check" ] || exit 0
CARGO_TARGET_DIR="$dir" cargo build --locked --release --manifest-path "$rs/crates/mcp/Cargo.toml" --bin yunxin-mcp
install_tool "$dir/release/yunxin-mcp" yunxin-mcp
