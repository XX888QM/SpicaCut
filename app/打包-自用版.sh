#!/bin/bash

set -u
REPLACE=0
if [ "$#" = 1 ] && [ "$1" = "--replace" ]; then
  REPLACE=1
elif [ "$#" != 0 ]; then
  echo "用法：$0 [--replace]" >&2
  exit 2
fi
unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH
unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD
SIGN_ID="${APPLE_SIGNING_IDENTITY:-}"
if [ -z "$SIGN_ID" ] || [ "$SIGN_ID" = "-" ]; then
  echo "自用版要用本机开发者身份签名：先设 APPLE_SIGNING_IDENTITY（不能空、不能是 -）。临时签名开了加固运行后加载不了包里的运行库，人脸打码、抠像会用不了" >&2
  exit 2
fi

R="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$R/app/src-tauri"
export CARGO_TARGET_DIR="$R/target/UI" CARGO_NET_OFFLINE=true
TAURI="${CARGO_TAURI:-cargo-tauri}"
NAME="帧穗 SpicaCut"; ID="com.yunxinzc.jianji.rs"
APPDIR="$CARGO_TARGET_DIR/release/bundle/macos/$NAME.app"
VER="$(/usr/bin/python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$SRC/tauri.conf.json" 2>/dev/null)" && [[ "$VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || {
  echo "无法读取 tauri.conf.json 的有效版本号" >&2
  exit 2
}
ORT_SHA="0181c2458590a90540a64ec218a78c9a4879f55747349253e54fa97d0d8de7eb"
ORT_ARM64_SHA="113dd6a1e2c28e74d2724320098733e72a393c354190016d0d66e3a41d4bb862"
ORT_LICENSE="$R/app/licenses/ONNX-RUNTIME-LICENSE.txt"
ORT_SRC="${YX_E2E_ORT:-}"
for f in "$R/target/slow-models/packs/asr-runtime-macos/2.0.4/lib/libonnxruntime.dylib" "$R/tests-e2e/.models-cache/packs/asr-runtime-macos/2.0.4/lib/libonnxruntime.dylib"; do
  [ -z "$ORT_SRC" ] && [ -f "$f" ] && { ORT_SRC="$f"; break; }
done
TAURI="$(command -v "$TAURI")" && [ -f "$TAURI" ] && [ -x "$TAURI" ] || { echo "没有打包工具 cargo-tauri，请检查 CARGO_TAURI 或 PATH（见 app/打包.md）" >&2; exit 2; }
[[ "$TAURI" = /* ]] || TAURI="$PWD/$TAURI"
[ -f "$ORT_SRC" ] || { echo "没有本地解好的运行库，请用 YX_E2E_ORT 指定 libonnxruntime.dylib（见 app/打包.md）" >&2; exit 2; }
[ -f "$ORT_LICENSE" ] || { echo "没有运行库许可证：$ORT_LICENSE" >&2; exit 2; }
for d in "$R/target" "$CARGO_TARGET_DIR" "$CARGO_TARGET_DIR/release" "$CARGO_TARGET_DIR/release/bundle" "$CARGO_TARGET_DIR/release/bundle/macos"; do
  [ ! -L "$d" ] || { echo "打包目录不能是符号链接：$d" >&2; exit 2; }
done
mkdir -p "$CARGO_TARGET_DIR/release" || exit 2
LOCK="$CARGO_TARGET_DIR/release/.自用版打包锁"
mkdir "$LOCK" 2>/dev/null || { echo "自用版打包锁已存在：$LOCK" >&2; exit 2; }
STAGE=""
restore_app() {
  mkdir -p "${APPDIR%/*}" || return 1
  if [ -e "$APPDIR" ] || [ -L "$APPDIR" ]; then
    mv -- "$APPDIR" "$STAGE/failed.app" || return 1
  fi
  mv -- "$STAGE/previous.app" "$APPDIR"
}
finish() {
  local status=$?
  trap '' HUP INT TERM
  if [ -n "$STAGE" ] && [ "$status" != 0 ] && [ -d "$STAGE/previous.app" ]; then
    if restore_app; then
      echo "打包失败，已恢复旧包：$APPDIR" >&2
    else
      echo "旧包恢复失败，已保留备份：$STAGE/previous.app" >&2
      STAGE=""
    fi
  fi
  [ -z "$STAGE" ] || rm -rf -- "$STAGE"
  rmdir "$LOCK"
  exit "$status"
}
trap finish EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

sign() { codesign --force --timestamp=none --options runtime --sign "$SIGN_ID" "$@"; }
team() {
  local info id
  info="$(codesign -dvv "$1" 2>&1)" || return 1
  grep -Eq '^CodeDirectory .* flags=[^[:space:]]*[(,]runtime[,)]' <<< "$info" || return 1
  id="$(sed -n 's/^TeamIdentifier=//p' <<< "$info")" || return 1
  [[ "$id" != *$'\n'* ]] || return 1
  printf '%s\n' "$id"
}
STAGE="$(mktemp -d "$CARGO_TARGET_DIR/.spicacut-pack.XXXXXX")" || exit 2
ORT="$STAGE/libonnxruntime.dylib"
GOT_SRC="$(shasum -a 256 "$ORT_SRC" | cut -d' ' -f1)"
[ "$GOT_SRC" = "$ORT_SHA" ] || { echo "源运行库 SHA256 不对（${GOT_SRC:-算不出}），不签不打：$ORT_SRC" >&2; exit 2; }
/usr/bin/lipo -extract arm64 "$ORT_SRC" -output "$ORT" || { echo "抽取运行库 arm64 切片失败：$ORT_SRC" >&2; exit 2; }
GOT="$(shasum -a 256 "$ORT" | cut -d' ' -f1)"
[ "$GOT" = "$ORT_ARM64_SHA" ] || { echo "运行库 arm64 切片 SHA256 不对（${GOT:-算不出}），不签不打：$ORT" >&2; exit 2; }
{ sign "$ORT" && codesign --verify --strict "$ORT"; } >/dev/null 2>&1 || { echo "运行库副本签不上：APPLE_SIGNING_IDENTITY 不是本机钥匙串里能用的签名身份" >&2; exit 2; }
TEAM="$(team "$ORT")" || { echo "运行库签名信息读取失败或未开启加固运行" >&2; exit 2; }
case "$TEAM" in ""|"not set") echo "签名身份没有团队号，主程序加载不了包里的运行库，换本机开发者身份" >&2; exit 2 ;; esac

(cd "$R/app" && sh "$SRC/scripts/sidecars.sh" --check) || exit 2

if [ -e "$APPDIR" ] || [ -L "$APPDIR" ]; then
  if [ "$REPLACE" = 1 ]; then
    [ -d "$APPDIR" ] && [ ! -L "$APPDIR" ] && mv -- "$APPDIR" "$STAGE/previous.app" || {
      echo "无法安全备份旧包：$APPDIR" >&2
      exit 2
    }
  else
    echo "已有自用版包，请先移走（或加 --replace）：$APPDIR" >&2
    exit 2
  fi
fi

LOG="$(mktemp -t yx-pack-self)" || exit 2
BEFORE="$STAGE/before"
(set -o pipefail; cd "$CARGO_TARGET_DIR/release" && find . -path ./bundle -prune -o -type f -print | sort > "$BEFORE") || exit 2

echo "打自用版 ${VER}（过程记在 ${LOG}）"
T0=$(date +%s)
(cd "$SRC" && env -u VITE_MOCK -u YUNXIN_DATA_DIR -u YUNXIN_UPDATE_URL \
  APPLE_SIGNING_IDENTITY=- \
  "$TAURI" build --bundles app --config tauri.self.conf.json) > "$LOG" 2>&1
BUILT=$?
SECS=$(( $(date +%s) - T0 ))

BAD=0; ROWS=""
row() {
  if [ "$3" = 1 ]; then ROWS="$ROWS  对    $1：$2"$'\n'; else ROWS="$ROWS  不对  $1：$2"$'\n'; BAD=$((BAD+1)); fi
}

if [ $BUILT -ne 0 ] || [ ! -d "$APPDIR" ]; then
  row "编译打包" "没成（退出码 ${BUILT}），请本机查看日志 $LOG" 0
else
  row "编译打包" "成了，用了 $((SECS / 60)) 分 $((SECS % 60)) 秒" 1
  C="$APPDIR/Contents"
  pack_ort() {
    mkdir -p "$C/Frameworks" "$C/Resources/licenses" || return 1
    cp -X -- "$ORT" "$C/Frameworks/libonnxruntime.dylib" || return 1
    cp -X -- "$ORT_LICENSE" "$C/Resources/licenses/ONNX-RUNTIME-LICENSE.txt" || return 1
    for b in ffmpeg ffprobe yunxin-mcp; do sign --preserve-metadata=entitlements "$C/MacOS/$b" || return 1; done
    sign --entitlements "$SRC/Entitlements.plist" "$APPDIR"
  }
  MAIN="$APPDIR/Contents/MacOS/yunxin-jianji-rs"
  MCP="$APPDIR/Contents/MacOS/yunxin-mcp"
  OK=0
  ORT_ARCHS=""
  MAIN_ARCHS=""
  if pack_ort >> "$LOG" 2>&1 \
    && cmp -s "$ORT" "$C/Frameworks/libonnxruntime.dylib" \
    && codesign --verify --strict "$C/Frameworks/libonnxruntime.dylib" 2>/dev/null; then
    ORT_ARCHS="$(/usr/bin/lipo -archs "$C/Frameworks/libonnxruntime.dylib" 2>/dev/null)"
    MAIN_ARCHS="$(/usr/bin/lipo -archs "$MAIN" 2>/dev/null)"
    if [ "$ORT_ARCHS" = "arm64" ] && [ "$ORT_ARCHS" = "$MAIN_ARCHS" ]; then
      OK=1
    fi
  fi
  row "包内运行库" "$( [ $OK = 1 ] && echo "Contents/Frameworks/libonnxruntime.dylib 是核对过 SHA256 的 ${ORT_ARCHS} 切片，与主程序架构一致，已签好" || echo "没装好、架构不一致或没签上（运行库 ${ORT_ARCHS:-未知}，主程序 ${MAIN_ARCHS:-未知}；看 ${LOG}）")" $OK
  SAME=1
  for f in "$APPDIR" "$C/Frameworks/libonnxruntime.dylib" "$C/MacOS/ffmpeg" "$C/MacOS/ffprobe" "$C/MacOS/yunxin-mcp"; do
    FOUND="$(team "$f")" && [ "$FOUND" = "$TEAM" ] || SAME=0
  done
  row "同队签名" "$( [ $SAME = 1 ] && echo '主程序、运行库、3 个附带程序同一团队，都开了加固运行' || echo '有的不是同一团队或没开加固运行')" $SAME
  LIC=0; cmp -s "$ORT_LICENSE" "$C/Resources/licenses/ONNX-RUNTIME-LICENSE.txt" && LIC=1
  row "运行库许可证" "$( [ $LIC = 1 ] && echo 'Contents/Resources/licenses/ONNX-RUNTIME-LICENSE.txt 在' || echo 没有)" $LIC
  P="$APPDIR/Contents/Info.plist"
  pl() { /usr/libexec/PlistBuddy -c "Print :$1" "$P" 2>/dev/null; }
  is() { [ "$1" = "$2" ] && echo 1 || echo 0; }
  row "名字" "$(pl CFBundleName) / $(pl CFBundleDisplayName)" "$(is "$(pl CFBundleName)|$(pl CFBundleDisplayName)" "$NAME|$NAME")"
  row "标识" "$(pl CFBundleIdentifier)" "$(is "$(pl CFBundleIdentifier)" "$ID")"
  row "版本" "$(pl CFBundleShortVersionString)（tauri.conf.json 是 ${VER}）" "$(is "$(pl CFBundleShortVersionString)" "$VER")"
  SCHEME="$(pl CFBundleURLTypes:0:CFBundleURLSchemes:0)"
  row "深链协议" "${SCHEME:-没有}" "$(is "$SCHEME" "yunxin-jianji-rs")"
  SIG="$(codesign --verify --deep --strict "$APPDIR" 2>&1)"; S=$?
  if [ $S = 0 ]; then row "签名" "过" 1; else row "签名" "$(echo "$SIG" | tail -1)" 0; fi
  MIC=0; codesign -d --entitlements - "$APPDIR" 2>/dev/null | grep -aq 'com.apple.security.device.audio-input' && MIC=1
  row "麦克风授权" "$( [ $MIC = 1 ] && echo 在 || echo 没有)" $MIC
  SAY="$(pl NSMicrophoneUsageDescription)"
  row "麦克风那句话" "${SAY:-没有}" "$( [ -n "$SAY" ] && echo 1 || echo 0)"
  BINS="$(ls "$APPDIR/Contents/MacOS" | sort | tr '\n' ' ')"
  row "里面的程序" "$BINS" "$(is "$BINS" "ffmpeg ffprobe yunxin-jianji-rs yunxin-mcp ")"
  DEV=""
  for bin in "$MAIN" "$MCP"; do
    for k in YUNXIN_DEBUG_JS YUNXIN_FAKE_MIC YUNXIN_FAKE_PICK YUNXIN_FAKE_VOICE YUNXIN_FAKE_PLAY YUNXIN_QUIET_START YUNXIN_DEV_PORT YUNXIN_START_PAGE YUNXIN_HISTORY_EVERY_MS YX_PROPS_PORT debug_preview_frame debug_menu_text debug_snapshot; do
      LC_ALL=C grep -aqF -- "$k" "$bin"
      case $? in 0) DEV="$DEV $(basename "$bin"):$k" ;; 1) ;; *) DEV="$DEV $(basename "$bin"):读取失败" ;; esac
    done
  done
  if [ -z "$DEV" ]; then row "开发口子" "都没有（假选文件框、假麦克风、藏窗口、调试脚本、开发端口、调试命令）" 1; else row "开发口子" "还在：$DEV" 0; fi
  CSP=0; LC_ALL=C grep -aqF "default-src 'self' ipc:" "$MAIN" && CSP=1
  row "网页安全策略" "$( [ $CSP = 1 ] && echo 'CSP 已编入正式二进制（tauri.self.conf.json）' || echo '未检测到正式 CSP')" $CSP
  APP_KB="$(du -sk "$APPDIR" 2>/dev/null | awk 'NR==1 && $1 ~ /^[0-9]+$/ {print $1}')"
  SIZE_OK=0
  if [ -n "$APP_KB" ] && [ "$APP_KB" -gt 0 ] && [ "$APP_KB" -le 256000 ]; then
    SIZE_OK=1
  fi
  APP_MIB="$( [ -n "$APP_KB" ] && awk -v kb="$APP_KB" 'BEGIN { printf "%.1f", kb / 1024 }' || echo 未知 )"
  row "安装包大小" "$( [ $SIZE_OK = 1 ] && echo "${APP_MIB} MiB（≤ 250 MiB）" || echo "${APP_MIB} MiB（超过 250 MiB 上限）")" $SIZE_OK
fi

if [ -z "${KEEP_BUILD:-}" ]; then
  AFTER="$STAGE/after"
  (set -o pipefail; cd "$CARGO_TARGET_DIR/release" && find . -path ./bundle -prune -o -type f -print | sort > "$AFTER") || exit 2
  (cd "$CARGO_TARGET_DIR/release" && comm -13 "$BEFORE" "$AFTER" | tr '\n' '\0' | xargs -0 rm -f)
  find "$CARGO_TARGET_DIR/release" -mindepth 1 -type d -empty -not -path "$LOCK" -not -path "$CARGO_TARGET_DIR/release/bundle*" -delete 2>/dev/null
fi

SIZE="$( [ -d "$APPDIR" ] && du -sh "$APPDIR" | cut -f1 | tr -d ' ' || echo –)"
cat <<EOF

═══ 自用版打包结果 ═══
包：${APPDIR}（${SIZE}）
版本 ${VER}，$(date '+%Y-%m-%d %H:%M')
$ROWS
中间文件：$( [ -n "${KEEP_BUILD:-}" ] && echo '留着（KEEP_BUILD）' || echo '这次新编的已删，包留着')
$( [ $BAD = 0 ] && echo '结论：全对' || echo "结论：$BAD 样不对（看上面「不对」那几行；过程在 ${LOG}）")
EOF
[ $BAD = 0 ] && rm -f "$LOG"
[ $BAD = 0 ]
