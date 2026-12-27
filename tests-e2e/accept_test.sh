#!/bin/bash
set -u
unset YX_E2E_MODELS YX_E2E_VISION YX_MESH_MODEL YX_MESH_LICENSE YX_E2E_ORT

REPO="$(cd "$(dirname "$0")/.." && pwd)"
ROOT_TMP="$(mktemp -d "${TMPDIR:-/tmp}/yx-accept-test.XXXXXX")" || exit 2
trap 'chmod -R u+w "$ROOT_TMP" 2>/dev/null || true; rm -rf "$ROOT_TMP"' EXIT

PASS=0
FAIL=0

ok() {
  PASS=$((PASS + 1))
  echo "好  $1"
}

ng() {
  FAIL=$((FAIL + 1))
  echo "坏  $1"
  [ -n "${2:-}" ] && printf '%s\n' "$2" | sed 's/^/    /'
}

setup_case() {
  local name="$1"
  local dir="$ROOT_TMP/$name"
  local repo="$dir/repo"
  local bin="$dir/bin"
  local tmp="$dir/tmp"
  mkdir -p "$repo" "$bin" "$tmp"
  cp "$REPO/accept.sh" "$repo/accept.sh"
  chmod +x "$repo/accept.sh"

  local d
  for d in core engine templates migrate render audio ai interchange export models vision mcp media; do
    mkdir -p "$repo/crates/$d"
  done
  mkdir -p "$repo/app/src-tauri" \
           "$repo/app/ui/node_modules/.bin" \
           "$repo/app/ui/scripts" \
           "$repo/app/ui/src/editor/harness" \
           "$repo/app/ui/src/talk/real-app" \
           "$repo/app/ui/src/editor/timeline/real-app" \
           "$repo/app/ui/src/editor/props/real-app" \
           "$repo/tests-e2e/src" \
           "$repo/target/UI/debug"

  printf '[package]\nname = "yunxin-jianji-rs"\nversion = "0.6.4"\n' >"$repo/app/src-tauri/Cargo.toml"

  printf '// HOME YUNXIN_DATA_DIR\n' >"$repo/app/ui/scripts/real-check.mjs"
  printf '// HOME YUNXIN_DATA_DIR\n' >"$repo/app/ui/src/talk/real-app/run.mjs"
  printf '// HOME YUNXIN_DATA_DIR\n' >"$repo/app/ui/src/editor/timeline/real-app/run.mjs"
  printf '// HOME YUNXIN_DATA_DIR\n' >"$repo/app/ui/src/editor/props/real-app/run.mjs"
  printf '// HOME YUNXIN_DATA_DIR\n' >"$repo/tests-e2e/src/app.rs"

  printf '#!/bin/sh\n# YUNXIN_DEBUG_JS\nexit 0\n' >"$repo/target/UI/debug/yunxin-jianji-rs"
  chmod +x "$repo/target/UI/debug/yunxin-jianji-rs"
  printf ': debug_snapshot\n' >>"$repo/target/UI/debug/yunxin-jianji-rs"
  for d in yunxin-mcp ffmpeg ffprobe; do
    printf '#!/bin/sh\nexit 0\n' >"$repo/target/UI/debug/$d"
    chmod +x "$repo/target/UI/debug/$d"
  done

  cat >"$repo/app/ui/node_modules/.bin/tsc" <<'EOF'
#!/bin/sh
exit 0
EOF
  chmod +x "$repo/app/ui/node_modules/.bin/tsc"

  cat >"$repo/check-all.sh" <<'EOF'
#!/bin/bash
printf 'check-all %s\n' "${1:-check}" >>"$YX_TEST_CALLS"
echo "坏了 0 个"
exit 0
EOF
  chmod +x "$repo/check-all.sh"

  cat >"$repo/app/ui/src/editor/harness/recheck.sh" <<'EOF'
#!/bin/bash
printf 'recheck verify=%s\n' "${RECHECK_VERIFY:-unset}" >>"$YX_TEST_CALLS"
echo "全过"
exit 0
EOF
  chmod +x "$repo/app/ui/src/editor/harness/recheck.sh"

  cat >"$repo/tests-e2e/run.sh" <<'EOF'
#!/bin/bash
printf 'e2e %s skip_heavy=%s\n' "$*" "${YX_E2E_SKIP_HEAVY:-unset}" >>"$YX_TEST_CALLS"
[ -n "${YX_E2E_REPORT:-}" ] && printf '[通过] 1 正常（0.1s）\n[通过] 11 安装包 ≤ 250 MB（0.1s）：200 MB\n\n合计：通过 2，失败 0，待接 0\n' >"$YX_E2E_REPORT"
echo "全过"
exit 0
EOF
  chmod +x "$repo/tests-e2e/run.sh"

  cat >"$repo/app/打包-自用版.sh" <<'EOF'
#!/bin/bash
printf 'pack %s\n' "$*" >>"$YX_TEST_CALLS"
echo "包：/x/target/UI/release/bundle/macos/帧穗 SpicaCut.app（${YX_TEST_PACK_MB:-200}M）"
for x in 编译打包 名字 标识 版本 深链协议 包内运行库 同队签名 运行库许可证 签名 麦克风授权 麦克风那句话 里面的程序 开发口子 网页安全策略 安装包大小; do
  if [ "$x" = 安装包大小 ]; then
    echo "  对    安装包大小：${YX_TEST_PACK_MB:-200} MiB（≤ 250 MiB）"
  elif [ "$x" = 版本 ]; then
    echo "  对    版本：${YX_TEST_PACK_VERSION:-0.6.4}（tauri.conf.json 是 ${YX_TEST_PACK_VERSION:-0.6.4}）"
  else
    echo "  对    ${x}：正常"
  fi
done
echo "结论：全对"
exit 0
EOF
  chmod +x "$repo/app/打包-自用版.sh"

  cat >"$bin/cargo" <<'EOF'
#!/bin/bash
printf 'cargo %s\n' "$*" >>"$YX_TEST_CALLS"
echo "test result: ok. ${YX_TEST_PASSED:-1} passed; 0 failed; 0 ignored"
exit 0
EOF

  cat >"$bin/node" <<'EOF'
#!/bin/bash
printf 'node %s only=%s\n' "$*" "${ONLY-<unset>}" >>"$YX_TEST_CALLS"
echo "坏了 0 步"
exit 0
EOF

  cat >"$bin/npx" <<'EOF'
#!/bin/bash
printf 'npx %s\n' "$*" >>"$YX_TEST_CALLS"
exit 0
EOF

  cat >"$bin/sleep" <<'EOF'
#!/bin/bash
printf 'sleep %s\n' "$*" >>"$YX_TEST_CALLS"
exit 0
EOF

  cat >"$bin/lsof" <<'EOF'
#!/bin/bash
exit 1
EOF

  chmod +x "$bin/cargo" "$bin/node" "$bin/npx" "$bin/sleep" "$bin/lsof"
  : >"$dir/calls.log"
  echo "$dir"
}

seed_models() {
  local repo="$1" id
  for id in asr-runtime-macos vocal-split-spleeter face-yunet matting-modnet face-mesh-478; do
    mkdir -p "$repo/target/slow-models/packs/$id/v1"
    printf '{"id":"%s","version":"v1"}\n' "$id" >"$repo/target/slow-models/packs/$id/v1/.installed.json"
  done
}

case_model_isolation() {
  local d cache pack link dir
  local YX_E2E_VISION=""
  d=$(setup_case model_isolation)
  cache="$d/cache"
  seed_models "$d/repo"
  for pack in matting-modnet face-mesh-478; do
    mv "$d/repo/target/slow-models/packs/$pack" "$d/$pack"
    mkdir -p "$cache/packs/$pack/old"
    echo keep >"$cache/packs/$pack/old/sentinel"
  done
  mkdir -p "$cache/vision/licenses" "$d/repo/crates/vision/tools/tflite2onnx"
  touch "$cache/vision/portrait.onnx" "$cache/vision/licenses/MODNet-LICENSE.txt" "$cache/vision/licenses/MediaPipe-LICENSE.txt" "$d/repo/crates/vision/tools/tflite2onnx/face_mesh_478.onnx"
  cat >"$d/bin/cargo" <<'EOF'
#!/bin/bash
if [ "$1" = run ]; then
  [ "$4" = install_local ] || exit 51
  mkdir -p "$6/packs/$7/v1" || exit 52
  (cd "$6/packs/$7" && pwd -P) >>"$YX_TEST_CALLS"
  touch "$6/packs/$7/v1/.installed.json" || exit 53
else
  echo 'test result: ok. 1 passed; 0 failed; 0 ignored'
fi
EOF
  YX_E2E_MODELS="$cache" run_accept "$d" 重功能
  if [ "$LAST_RC" = 0 ] && [ "$(wc -l <"$d/calls.log")" -eq 2 ] \
    && [ "$(find "$cache/packs" -name sentinel -exec cat {} \; | grep -c '^keep$')" -eq 2 ] \
    && ! find "$cache/packs" -name .installed.json | grep -q . \
    && ! find "$d/repo/target/slow-models" -type l | grep -q .; then
    ok "未标记的外部模型包保持原样，两个安装均写到隔离目录"
  else
    ng "未标记的模型包被写入或未运行安装" "rc=$LAST_RC $(cat "$d/calls.log")"
  fi

  d=$(setup_case model_copy)
  cache="$d/cache"
  seed_models "$d/repo"
  mv "$d/repo/target/slow-models" "$cache"
  echo keep >"$cache/packs/matting-modnet/v1/sentinel"
  cat >"$d/bin/cargo" <<'EOF'
#!/bin/bash
[ "$1" = test ] || exit 54
file="$YX_MODELS_STORE/packs/matting-modnet/v1/sentinel"
[ -f "$file" ] && [ ! "$file" -ef "$YX_E2E_MODELS/packs/matting-modnet/v1/sentinel" ] || exit 55
echo local >"$file" || exit 56
echo 'test result: ok. 1 passed; 0 failed; 0 ignored'
EOF
  YX_E2E_MODELS="$cache" run_accept "$d" 重功能
  if [ "$LAST_RC" = 0 ] && [ "$(cat "$cache/packs/matting-modnet/v1/sentinel")" = keep ]; then
    ok "完整模型复用独立副本，修改不影响外部文件"
  else
    ng "完整模型未被隔离" "rc=$LAST_RC"
  fi

  for link in target target/slow-models target/slow-models/packs target/slow-models/packs/matting-modnet target/slow-models/packs/face-mesh-478/v1; do
    d=$(setup_case "model_link_${link//\//_}")
    seed_models "$d/repo"
    dir="$d/repo/$link"
    mv "$dir" "$d/external"
    echo keep >"$d/external/sentinel"
    ln -s "$d/external" "$dir"
    run_accept "$d" 重功能
    if [ "$LAST_RC" != 0 ] && [ -L "$dir" ] && [ "$(cat "$d/external/sentinel")" = keep ] && ! grep -q '^cargo ' "$d/calls.log"; then
      ok "拒绝软链模型路径 $link"
    else
      ng "模型路径软链未拦截 $link" "rc=$LAST_RC"
    fi
  done
}

run_accept() {
  local dir="$1"; shift
  local out_file="$dir/stdout.txt"
  local pid_file="$dir/main.pid"
  local rc=0
  (
    export PATH="$dir/bin:$PATH"
    export TMPDIR="$dir/tmp"
    export YX_TEST_CALLS="$dir/calls.log"
    export YX_TEST_MAIN_PID_FILE="$pid_file"
    export YX_TEST_TMP="$dir/tmp"
    /bin/bash -c 'echo $$ >"$1"; shift; exec /bin/bash "$@"' _ "$pid_file" "$dir/repo/accept.sh" "$@"
  ) >"$out_file" 2>&1 || rc=$?
  LAST_RC="$rc"
  LAST_OUT="$out_file"
  local ev_dir
  ev_dir=$(sed -n 's/^证据：//p' "$out_file" | tail -1 || true)
  if [ -n "$ev_dir" ] && [ -f "$ev_dir/总结.md" ]; then
    LAST_SUM="$ev_dir/总结.md"
  else
    LAST_SUM=""
  fi
}

cat_kill_track_snippet() {
  cat <<'EOF'
main_pid=$(cat "$YX_TEST_MAIN_PID_FILE")
cur=$$
while [ -n "$cur" ] && [ "$cur" -gt 1 ]; do
  parent=$(ps -o ppid= -p "$cur" 2>/dev/null | tr -d ' ')
  if [ "$parent" = "$main_pid" ]; then
    kill -9 "$cur"
    exit 137
  fi
  cur="$parent"
done
exit 99
EOF
}

case_full_13() {
  local d; d=$(setup_case full13)
  seed_models "$d/repo"
  run_accept "$d"
  local rows_order dup_count
  rows_order=$(awk -F'|' '/^\| [0-9][0-9] \|/{gsub(/ /,"",$2); printf "%s ", $2}' "$LAST_SUM" 2>/dev/null | sed 's/ $//')
  dup_count=$(awk -F'|' '/^\| [0-9][0-9] \|/{gsub(/ /,"",$2); print $2}' "$LAST_SUM" 2>/dev/null | sort | uniq -d | wc -l | tr -d ' ')
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && [ "$rows_order" = "01 02 03 04 05 06 07 08 09 10 12 11 13" ] \
    && [ "$dup_count" -eq 0 ] \
    && awk '$1=="pack" {build=NR} $1=="e2e" && $2=="all" {checked=NR} END {exit !(build>0 && checked>build)}' "$d/calls.log" \
    && grep -q 'e2e all skip_heavy=unset' "$d/calls.log"; then
    ok "全套 13 关正常通过（顺序固定、零重名、未跳过重功能）"
  else
    ng "全套 13 关正常通过" "rc=$LAST_RC order=[$rows_order] dup=$dup_count sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
  local pending; pending=$(setup_case full13_missing_pack)
  seed_models "$pending/repo"
  e2e_report "$pending" "[待接] 11 安装包 ≤ 250 MB（0.0s）：没有安装包 /x/帧穗 SpicaCut.app"
  run_accept "$pending"
  if [ "$LAST_RC" -ne 0 ] && grep -Fq '| 10 | e2e-all | 没过' "$LAST_SUM"; then
    ok "全套验收不能把旧包或缺包当成已核实"
  else
    ng "全套验收缺包仍然通过" "rc=$LAST_RC"
  fi
  local absent; absent=$(setup_case full13_missing_row)
  seed_models "$absent/repo"
  e2e_report "$absent"
  run_accept "$absent"
  if [ "$LAST_RC" -ne 0 ] && grep -Fq '| 10 | e2e-all | 没过' "$LAST_SUM"; then
    ok "全套验收必须有本轮安装包的核验记录"
  else
    ng "全套验收漏测安装包仍通过" "rc=$LAST_RC"
  fi
}

case_only_check_all() {
  local d; d=$(setup_case only_check_all)
  run_accept "$d" check-all
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 01 | check-all | 过 |' "$LAST_SUM" \
    && ! [ -e "$d/repo/target/slow-models" ] \
    && ! grep -q '^cargo ' "$d/calls.log" \
    && ! grep -q '^e2e ' "$d/calls.log" \
    && ! grep -q '^pack ' "$d/calls.log"; then
    ok "只点名 check-all：单关通过、未选关不算失败、不准备重模型"
  else
    ng "只点名 check-all" "rc=$LAST_RC slow_models_exists=$([ -e "$d/repo/target/slow-models" ] && echo yes || echo no) calls=$(cat "$d/calls.log") sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
}

case_subset_pass() {
  local d; d=$(setup_case subset_pass)
  run_accept "$d" check-all 外框-self
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 01 | check-all | 过 |' "$LAST_SUM" \
    && grep -q '^| 05 | 外框-self | 过 |' "$LAST_SUM" \
    && grep -q '不是这次编的程序.*自用版' "$LAST_SUM" \
    && ! grep -q '^| 02 |' "$LAST_SUM" \
    && ! grep -q '^| 12 |' "$LAST_SUM"; then
    ok "按名称选子集（check-all 外框-self）通过且不把未选关算失败"
  else
    ng "按名称选子集" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d2; d2=$(setup_case only_pack)
  run_accept "$d2" 自用版打包
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 13 | 自用版打包 | 过 |' "$LAST_SUM" \
    && ! [ -e "$d2/repo/target/slow-models" ]; then
    ok "只点名自用版打包：单关通过且不准备重模型"
  else
    ng "只点名自用版打包" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d3; d3=$(setup_case only_heavy)
  seed_models "$d3/repo"
  run_accept "$d3" 重功能
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 11 | 重功能 | 过 |' "$LAST_SUM"; then
    ok "只点名重功能（有模型）：单关通过且不把未选关算失败"
  else
    ng "只点名重功能（有模型）" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
}

case_light_skip() {
  local d; d=$(setup_case light_skip)
  run_accept "$d" --不跑重功能
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 11 | 重功能 | 没跑（带了 --不跑重功能' "$LAST_SUM" \
    && grep -q '^| 13 | 自用版打包 | 没跑（带了 --不跑重功能）' "$LAST_SUM" \
    && grep -q 'e2e all skip_heavy=1' "$d/calls.log" \
    && ! grep -q '^pack ' "$d/calls.log"; then
    ok "--不跑重功能 合法跳过 11/13 且透传 YX_E2E_SKIP_HEAVY=1"
  else
    ng "--不跑重功能 合法跳过" "rc=$LAST_RC calls=$(cat "$d/calls.log") sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
}

case_missing_formal_scripts() {
  local d1; d1=$(setup_case miss_08_only)
  rm -f "$d1/repo/app/ui/src/editor/timeline/real-app/run.mjs"
  run_accept "$d1" 时间线真软件
  if [ "$LAST_RC" -ne 0 ] \
    && ! grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 08 | 时间线真软件 | 没过（' "$LAST_SUM"; then
    ok "缺脚本拦截：点名 08 时间线真软件但缺脚本报非零"
  else
    ng "缺脚本拦截：点名 08 缺脚本" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d2; d2=$(setup_case miss_09_full)
  seed_models "$d2/repo"
  rm -f "$d2/repo/app/ui/src/editor/props/real-app/run.mjs"
  run_accept "$d2"
  if [ "$LAST_RC" -ne 0 ] \
    && ! grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 09 | 属性面板真软件 | 没过（' "$LAST_SUM"; then
    ok "缺脚本拦截：全套运行缺 09 属性面板真软件脚本报非零"
  else
    ng "缺脚本拦截：全套运行缺 09 脚本" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  run_accept "$d1" check-all
  if [ "$LAST_RC" -eq 0 ] && grep -q '没过 0 关' "$LAST_SUM"; then
    ok "缺脚本范围：未选 08 时只跑 check-all 仍通过"
  else
    ng "缺脚本范围：未选 08 跑 check-all" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
}

case_env_and_binary_deps() {
  local d1; d1=$(setup_case env_only_leak)
  ONLY="降噪" run_accept "$d1" 属性面板真软件
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q 'node src/editor/props/real-app/run.mjs only=<unset>' "$d1/calls.log"; then
    ok "环境隔离：外部 export ONLY 不透传给属性面板真软件子脚本"
  else
    ng "环境隔离：外部 export ONLY 透传检查" "rc=$LAST_RC calls=$(cat "$d1/calls.log") sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d2; d2=$(setup_case only_app)
  run_accept "$d2" 外框-self e2e-all
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 05 | 外框-self | 过 |' "$LAST_SUM" \
    && grep -q '^| 10 | e2e-all | 过 |' "$LAST_SUM"; then
    ok "按依赖判程序：单跑自用版与 e2e-all 正常通过"
  else
    ng "按依赖判程序：单跑自用版" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  YX_TEST_PASSED=0 run_accept "$d2" 自定义接口
  if [ "$LAST_RC" -ne 0 ] && ! grep -q '没过 0 关' "$LAST_SUM" && grep -q '^| 06 | 自定义接口 | 没过（' "$LAST_SUM"; then
    ok "自定义接口没有运行测试时报非零"
  else
    ng "自定义接口零测试" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d3; d3=$(setup_case only_missing_app)
  rm -f "$d3/repo/target/UI/debug/yunxin-jianji-rs"
  run_accept "$d3" 自定义接口
  if [ "$LAST_RC" -eq 0 ] \
    && grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 06 | 自定义接口 | 过 |' "$LAST_SUM" \
    && ! grep -q '不是这次编的程序' "$LAST_SUM" \
    && grep -q '^cargo test -q --test against_mock$' "$d3/calls.log" \
    && grep -q '^cargo test -q --test props_ai_net$' "$d3/calls.log"; then
    ok "按依赖判程序：仅缺自用版程序时单跑自定义接口 正常通过"
  else
    ng "按依赖判程序：仅缺自用版跑自定义接口" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
}

case_log_write_failure() {
  local d1; d1=$(setup_case log_proc_fail)
  cat >"$d1/repo/check-all.sh" <<'EOF'
#!/bin/bash
out_dir=$(ls -d "$(dirname "$0")"/验收/* 2>/dev/null | tail -1)
chmod 444 "$out_dir/00-过程.log"
echo "坏了 0 个"
exit 0
EOF
  chmod +x "$d1/repo/check-all.sh"
  run_accept "$d1" check-all
  chmod 644 "$d1/repo/验收"/*/00-过程.log 2>/dev/null || true
  if [ "$LAST_RC" -ne 0 ] \
    && [ -n "$LAST_SUM" ] \
    && ! grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '过程日志写入失败' "$LAST_SUM"; then
    ok "日志写失败拦截：00-过程.log 不可写时退出非零并写入总结异常"
  else
    ng "日志写失败拦截（过程日志）" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d2; d2=$(setup_case log_sum_fail)
  cat >"$d2/repo/check-all.sh" <<'EOF'
#!/bin/bash
out_dir=$(ls -d "$(dirname "$0")"/验收/* 2>/dev/null | tail -1)
chmod 444 "$out_dir/00-过程.log" "$out_dir"
echo "坏了 0 个"
exit 0
EOF
  chmod +x "$d2/repo/check-all.sh"
  run_accept "$d2" check-all
  chmod 755 "$d2/repo/验收"/* 2>/dev/null || true
  if [ "$LAST_RC" -ne 0 ]; then
    ok "日志写失败拦截：总结页目录不可写时退出非零"
  else
    ng "日志写失败拦截（总结页）" "rc=$LAST_RC out=$(cat "$LAST_OUT" 2>/dev/null)"
  fi
}

case_normal_failures() {
  local d1; d1=$(setup_case fail_single)
  cat >"$d1/repo/check-all.sh" <<'EOF'
#!/bin/bash
echo "坏了 1 个"
exit 1
EOF
  chmod +x "$d1/repo/check-all.sh"
  run_accept "$d1" check-all
  if [ "$LAST_RC" -eq 1 ] && grep -q '没过 1 关' "$LAST_SUM"; then
    ok "普通失败：单关 check-all 退出 1 报没过 1 关"
  else
    ng "普通失败：单关 check-all" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d2; d2=$(setup_case fail_heavy_nomodel)
  run_accept "$d2" 重功能
  if [ "$LAST_RC" -eq 1 ] && grep -q '没过 1 关' "$LAST_SUM" && grep -q '没装模型' "$LAST_SUM"; then
    ok "普通失败：点名重功能但缺模型报没过 1 关"
  else
    ng "普通失败：点名重功能缺模型" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d3; d3=$(setup_case fail_build_cascade)
  cat >"$d3/bin/cargo" <<'EOF'
#!/bin/bash
if [ "$1" = "build" ]; then
  echo "error: build failed"
  exit 101
fi
echo "test result: ok. 1 passed; 0 failed; 0 ignored"
exit 0
EOF
  chmod +x "$d3/bin/cargo"
  run_accept "$d3" --不跑重功能
  if [ "$LAST_RC" -eq 1 ] \
    && grep -q '没过 1 关' "$LAST_SUM" \
    && grep -q '^| 04 | 编软件 | 没过' "$LAST_SUM" \
    && grep -q '^| 05 | 外框-self | 没跑（软件编不过' "$LAST_SUM" \
    && grep -q '^| 10 | e2e-all | 没跑（软件编不过' "$LAST_SUM"; then
    ok "普通失败：04 编软件失败时真软件关卡级联跳过，总计没过 1 关"
  else
    ng "普通失败：04 编软件失败级联" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d4; d4=$(setup_case fail_missing_bin)
  rm -f "$d4/repo/target/UI/debug/yunxin-jianji-rs"
  run_accept "$d4" 外框-self
  if [ "$LAST_RC" -ne 0 ] && ! grep -q '没过 0 关' "$LAST_SUM"; then
    ok "漏测拦截：只选外框-self 且缺开发版程序时不误报没过 0 关"
  else
    ng "漏测拦截：缺开发版程序" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d5; d5=$(setup_case fail_unknown_gate)
  run_accept "$d5" 不存在的关
  if [ "$LAST_RC" -ne 0 ] && [ -z "$LAST_SUM" ]; then
    ok "非法参数：未知关卡名直接报非零且不产出误导总结"
  else
    ng "非法参数：未知关卡名" "rc=$LAST_RC out=$(cat "$LAST_OUT" 2>/dev/null)"
  fi
}

case_desktop_overlap() {
  local d; d=$(setup_case desktop_overlap)
  cat >"$d/repo/app/ui/src/editor/harness/recheck.sh" <<'EOF'
#!/bin/bash
touch "$YX_TEST_TMP/recheck-ready" || exit 41
for i in {1..100}; do
  [ -f "$YX_ACCEPT_TARGET/05.bad" ] && exit 37
  /bin/sleep 0.05
done
exit 42
EOF
  cat >"$d/bin/node" <<'EOF'
#!/bin/bash
for i in {1..100}; do
  [ -f "$YX_TEST_TMP/recheck-ready" ] && exit 0
  /bin/sleep 0.05
done
exit 43
EOF
  run_accept "$d" recheck 外框-self
  if [ "$LAST_RC" = 1 ] && grep -q '没过 1 关' "$LAST_SUM" \
    && grep -q '^| 05 | 外框-self | 过 |' "$LAST_SUM" \
    && grep -q '^| 03 | recheck | 没过（退出码 37） |' "$LAST_SUM"; then
    ok "桌面与 recheck 重叠运行，汇总等到后台结束并保留失败码"
  else
    ng "桌面与后台握手或汇总失败" "rc=$LAST_RC $(cat "$LAST_OUT")"
  fi
}

case_parallel_track_a_crash() {
  local d; d=$(setup_case crash_track_a)
  {
    echo '#!/bin/bash'
    echo 'if [ "${1:-check}" = "test" ]; then'
    cat_kill_track_snippet
    echo 'fi'
    echo 'echo "坏了 0 个"; exit 0'
  } >"$d/repo/check-all.sh"
  chmod +x "$d/repo/check-all.sh"
  run_accept "$d" 各模块测试
  if [ "$LAST_RC" -ne 0 ] \
    && ! grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 12 | 各模块测试 | 没过（' "$LAST_SUM"; then
    ok "并行轨道 A（PID_RUST）异常退出：报非零且标明 12 缺失/异常退出"
  else
    ng "并行轨道 A 异常退出" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null) out=$(cat "$LAST_OUT" 2>/dev/null)"
  fi
}

case_parallel_track_b_crash() {
  local d; d=$(setup_case crash_track_b)
  {
    echo '#!/bin/bash'
    cat_kill_track_snippet
  } >"$d/repo/tests-e2e/run.sh"
  chmod +x "$d/repo/tests-e2e/run.sh"
  run_accept "$d" e2e-all 自定义接口
  if [ "$LAST_RC" -ne 0 ] \
    && ! grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 10 | e2e-all | 没过（' "$LAST_SUM" \
    && grep -q '^| 06 | 自定义接口 | 没过（' "$LAST_SUM"; then
    ok "并行轨道 B（PID_SIDE）异常退出：报非零且标明 10/06 缺失/异常退出"
  else
    ng "并行轨道 B 异常退出" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null) out=$(cat "$LAST_OUT" 2>/dev/null)"
  fi
}

case_corrupt_state_e2e() {
  local mode desc
  for mode in del_bad del_row empty_bad garbage_bad empty_row; do
    local d; d=$(setup_case "state_$mode")
    cat >"$d/bin/node" <<EOF
#!/bin/bash
st=\$(ls -d "\$YX_TEST_TMP"/yx-accept-state.* 2>/dev/null | head -1)
case "$mode" in
  del_bad)     rm -f "\$st/01.bad" ;;
  del_row)     rm -f "\$st/01.row" ;;
  empty_bad)   : >"\$st/01.bad" ;;
  garbage_bad) echo "corrupt" >"\$st/01.bad" ;;
  empty_row)   : >"\$st/01.row" ;;
esac
echo "坏了 0 步"
exit 0
EOF
    chmod +x "$d/bin/node"
    run_accept "$d" check-all 外框-self
    if [ "$LAST_RC" -ne 0 ] \
      && ! grep -q '没过 0 关' "$LAST_SUM" \
      && grep -q '^| 01 | check-all | 没过（' "$LAST_SUM"; then
      ok "状态完整性（端到端 ${mode}）：报非零且 01 记没过"
    else
      ng "状态完整性（端到端 ${mode}）" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
    fi
  done
}

case_shared_accept_summarize() {
  local sub_rc=0 sub_out
  if ! grep -q 'accept_summarize()' "$REPO/accept.sh"; then
    ng "共用汇总 accept_summarize 边界单测" "accept.sh 尚未提供 accept_summarize"
    return
  fi
  sub_out=$(/bin/bash -c '
    set -eu
    source "$1/accept.sh" || exit 90
    type accept_summarize >/dev/null 2>&1 || exit 91
    st="$2"

    mkdir -p "$st/a"
    echo "| 01 | check-all | 过 | 0 分 1 秒 | 坏了 0 个 | \`01-check-all.log\` |" >"$st/a/01.row"
    accept_summarize "$st/a" "check-all" 0 0 0
    [ "$BAD" -eq 1 ] || { echo "10a expected BAD=1 got $BAD"; exit 1; }

    mkdir -p "$st/b"
    echo 0 >"$st/b/01.bad"
    accept_summarize "$st/b" "check-all" 0 0 0
    [ "$BAD" -eq 1 ] || { echo "10b expected BAD=1 got $BAD"; exit 2; }

    mkdir -p "$st/c"
    accept_write_gate_state "$st/c" 01 0 "| 01 | check-all | 过 | 0 分 1 秒 | 坏了 0 个 | \`01-check-all.log\` |"
    accept_summarize "$st/c" "check-all" 0 137 0
    [ "$BAD" -eq 1 ] || { echo "10c expected BAD=1 got $BAD"; exit 3; }

    accept_summarize "$st/c" "check-all" 0 0 143
    [ "$BAD" -eq 1 ] || { echo "10d expected BAD=1 got $BAD"; exit 4; }
    accept_summarize "$st/c" "check-all" 0 256 0
    [ "$BAD" -eq 1 ] || { echo "10d2 expected BAD=1 got $BAD"; exit 4; }
    accept_summarize "$st/c" "check-all" 0 0 999999999999999999999999999
    [ "$BAD" -eq 1 ] || { echo "10d3 expected BAD=1 got $BAD"; exit 4; }

    accept_summarize "$st/c" "check-all" 0 0 0
    [ "$BAD" -eq 0 ] || { echo "10e expected BAD=0 got $BAD"; exit 5; }

    mkdir -p "$st/f"
    echo "| 01 | check-all | 过 | 0 分 1 秒 | 坏了 0 个 | \`01-check-all.log\` |" >"$st/f/01.row"
    printf "0\n1\n" >"$st/f/01.bad"
    accept_summarize "$st/f" "check-all" 0 0 0
    [ "$BAD" -eq 1 ] || { echo "10f expected BAD=1 got $BAD"; exit 6; }

    mkdir -p "$st/g"
    echo "| 01 | check-all | 过 | 截断" >"$st/g/01.row"
    echo 0 >"$st/g/01.bad"
    accept_summarize "$st/g" "check-all" 0 0 0
    [ "$BAD" -eq 1 ] || { echo "10g expected BAD=1 got $BAD"; exit 7; }

    mkdir -p "$st/h"
    for bad_row in \
      "| 01 | check-all | 没过（退出码 1） | 0 分 1 秒 | 坏了 1 个 | \`01-check-all.log\` |" \
      "| 01 | check-all | 超时（3 秒） | 0 分 3 秒 | 坏了 1 个 | \`01-check-all.log\` |" \
      "| 01 | check-all | 陌生状态 | 0 分 1 秒 | 坏了 0 个 | \`01-check-all.log\` |" \
      "| 01 | check-all | 过 | 0 分 1 秒 | 坏了 1 个 | \`01-check-all.log\` |" \
      "| 01 | check-all | 过 | 0 分 1 秒 | 坏了 0 个 | \`02-新关卡.log\` |" \
      "| 01 | check-all | 没跑（带了 --不跑重功能） | – | – | – |"
    do
      accept_write_gate_state "$st/h" 01 0 "$bad_row"
      accept_summarize "$st/h" "check-all" 0 0 0
      [ "$BAD" -eq 1 ] || { echo "10h expected BAD=1 for [$bad_row] got $BAD"; exit 8; }
    done

    accept_write_gate_state "$st/h" 01 1 "| 01 | check-all | 过 | 0 分 1 秒 | 坏了 0 个 | \`01-check-all.log\` |"
    accept_summarize "$st/h" "check-all" 0 0 0
    [ "$BAD" -eq 1 ] || { echo "10i expected BAD=1 got $BAD"; exit 9; }
    case "$ROWS" in *"| 01 | check-all | 过 |"*) echo "10i leaked pass row"; exit 9 ;; esac

    accept_write_gate_state "$st/h" 01 1 "| 01 | check-all | 没过（退出码 999） | 0 分 1 秒 | err | \`01-check-all.log\` |"
    accept_summarize "$st/h" "check-all" 0 0 0
    [ "$BAD" -eq 1 ] && [ -n "$SUM_ISSUES" ] || { echo "10j expected BAD=1 + issue"; exit 10; }

    mkdir -p "$st/k"
    accept_write_gate_state "$st/k" 04 0 "| 04 | 编软件 | 过 | 0 分 1 秒 | 编软件坏了 0 处 | \`04-编软件.log\` |"
    accept_write_gate_state "$st/k" 05 0 "| 05 | 外框-self | 没跑（软件编不过，旧程序跑出来不算数） | – | – | – |"
    accept_summarize "$st/k" "编软件 外框-self" 0 0 0
    [ "$BAD" -eq 1 ] || { echo "10k1 expected BAD=1 got $BAD"; exit 11; }
    accept_write_gate_state "$st/k" 04 1 "| 04 | 编软件 | 没过（退出码 1） | 0 分 1 秒 | 编软件坏了 1 处 | \`04-编软件.log\` |"
    accept_summarize "$st/k" "编软件 外框-self" 0 0 0
    [ "$BAD" -eq 1 ] && [ -z "$SUM_ISSUES" ] || { echo "10k2 expected BAD=1 no issues got BAD=$BAD issues=$SUM_ISSUES"; exit 11; }

    mkdir -p "$st/l"
    accept_write_gate_state "$st/l" 01 0 "| 01 | check-all | 过 | 0 分 1 秒 | 坏了 0 个 | \`01-check-all.log\` |"
    accept_write_gate_state "$st/l" 11 0 "| 11 | 重功能 | 没跑（带了 --不跑重功能；e2e 缺模型记待接） | – | – | – |"
    accept_summarize "$st/l" "check-all 重功能" 0 0 0
    [ "$BAD" -eq 1 ] || { echo "10l1 expected BAD=1 got $BAD"; exit 12; }
    accept_summarize "$st/l" "check-all" 1 0 0
    [ "$BAD" -eq 0 ] || { echo "10l2 expected BAD=0 got $BAD"; exit 12; }
  ' _ "$REPO" "$ROOT_TMP/unit_accept" 2>&1) || sub_rc=$?

  if [ "$sub_rc" -eq 0 ]; then
    ok "共用汇总 accept_summarize 边界单测（缺 .bad/.row、损坏内容、轨道异常退出、未选关不误报）"
  else
    ng "共用汇总 accept_summarize 边界单测" "rc=$sub_rc out=$sub_out"
  fi
}

setup_check_all_case() {
  local name="$1"
  local dir="$ROOT_TMP/$name"
  local repo="$dir/repo"
  local bin="$dir/bin"
  local tmp="$dir/tmp"
  mkdir -p "$repo/crates/mod_a" "$repo/crates/mod_b" "$repo/app/src-tauri" "$bin" "$tmp"
  cp "$REPO/check-all.sh" "$repo/check-all.sh"
  chmod +x "$repo/check-all.sh"
  printf '[package]\nname = "a"\nversion = "0.1.0"\n' >"$repo/crates/mod_a/Cargo.toml"
  printf '[package]\nname = "b"\nversion = "0.1.0"\n' >"$repo/crates/mod_b/Cargo.toml"
  printf '[package]\nname = "t"\nversion = "0.1.0"\n' >"$repo/app/src-tauri/Cargo.toml"
  cat >"$bin/cargo" <<'EOF'
#!/bin/bash
echo "test result: ok. 1 passed; 0 failed; 0 ignored"
exit 0
EOF
  chmod +x "$bin/cargo"
  echo "$dir"
}

run_check_all() {
  local dir="$1"; shift
  local out_file="$dir/stdout.txt"
  local pid_file="$dir/main.pid"
  local rc=0
  (
    export PATH="$dir/bin:$PATH"
    export TMPDIR="$dir/tmp"
    export YX_TEST_JOBS=2
    export YX_TEST_MAIN_PID_FILE="$pid_file"
    export YX_TEST_TMP="$dir/tmp"
    /bin/bash -c 'echo $$ >"$1"; shift; exec /bin/bash "$@"' _ "$pid_file" "$dir/repo/check-all.sh" "$@"
  ) >"$out_file" 2>&1 || rc=$?
  LAST_RC="$rc"
  LAST_OUT="$out_file"
}

case_check_all_parallel() {
  local d1; d1=$(setup_check_all_case ca_pass)
  run_check_all "$d1" test
  if [ "$LAST_RC" -eq 0 ] && grep -q '^坏了 0 个$' "$LAST_OUT"; then
    ok "check-all.sh 并行 test 正常通过"
  else
    ng "check-all.sh 并行 test 正常通过" "rc=$LAST_RC out=$(cat "$LAST_OUT")"
  fi

  local d2; d2=$(setup_check_all_case ca_fail)
  cat >"$d2/bin/cargo" <<'EOF'
#!/bin/bash
case "$PWD" in
  */mod_b) echo "test result: FAILED. 0 passed; 1 failed; 0 ignored"; exit 101 ;;
  *) echo "test result: ok. 1 passed; 0 failed; 0 ignored"; exit 0 ;;
esac
EOF
  chmod +x "$d2/bin/cargo"
  run_check_all "$d2" test
  if [ "$LAST_RC" -eq 1 ] && grep -q '^坏了 1 个$' "$LAST_OUT"; then
    ok "check-all.sh 并行 test 单模块失败报坏了 1 个"
  else
    ng "check-all.sh 并行 test 单模块失败" "rc=$LAST_RC out=$(cat "$LAST_OUT")"
  fi

  local d3; d3=$(setup_check_all_case ca_kill)
  {
    echo '#!/bin/bash'
    echo 'case "$PWD" in'
    echo '  */mod_a)'
    cat_kill_track_snippet
    echo '    ;;'
    echo '  *) echo "test result: ok. 1 passed; 0 failed; 0 ignored"; exit 0 ;;'
    echo 'esac'
  } >"$d3/bin/cargo"
  chmod +x "$d3/bin/cargo"
  run_check_all "$d3" test
  if [ "$LAST_RC" -ne 0 ] && ! grep -q '^坏了 0 个$' "$LAST_OUT" && grep -q 'mod_a' "$LAST_OUT"; then
    ok "check-all.sh 并发 worker 异常退出：报非零并指明缺失模块"
  else
    ng "check-all.sh 并发 worker 异常退出" "rc=$LAST_RC out=$(cat "$LAST_OUT")"
  fi

  local d4; d4=$(setup_check_all_case ca_empty_rc)
  cat >"$d4/bin/cargo" <<'EOF'
#!/bin/bash
case "$PWD" in
  */mod_b)
    w=$(ls -d "$YX_TEST_TMP"/yx-check-all.* 2>/dev/null | head -1)
    for f in "$w"/rc/*; do [ -f "$f" ] && : >"$f"; done
    ;;
esac
echo "test result: ok. 1 passed; 0 failed; 0 ignored"
exit 0
EOF
  chmod +x "$d4/bin/cargo"
  run_check_all "$d4" test
  if [ "$LAST_RC" -ne 0 ] && ! grep -q '^坏了 0 个$' "$LAST_OUT"; then
    ok "check-all.sh 损坏空 rc 文件：报非零且不误报坏了 0 个"
  else
    ng "check-all.sh 损坏空 rc 文件" "rc=$LAST_RC out=$(cat "$LAST_OUT")"
  fi

  local sub_rc=0 sub_out
  if ! grep -q 'check_all_summarize()' "$REPO/check-all.sh"; then
    ng "共用汇总 check_all_summarize 边界单测" "check-all.sh 尚未提供 check_all_summarize"
    return
  fi
  sub_out=$(/bin/bash -c '
    set -eu
    source "$1/check-all.sh" || exit 90
    type check_all_summarize >/dev/null 2>&1 || exit 91
    w="$2"
    MODS=(crates/a crates/b)
    N=2

    mkdir -p "$w/1/out" "$w/1/rc"
    echo "好  crates/a" >"$w/1/out/0"; echo 0 >"$w/1/rc/0"
    echo 0 >"$w/1/rc/1"
    check_all_summarize "$w/1" 0 >/dev/null
    [ "$bad" -eq 1 ] || { echo "11e-1 expected bad=1 got $bad"; exit 1; }

    mkdir -p "$w/2/out" "$w/2/rc"
    echo "好  crates/a（0 秒，过 1、没过 0、没跑（ignore）0）" >"$w/2/out/0"; echo 0 >"$w/2/rc/0"
    printf "好  crates/b" >"$w/2/out/1"; echo 0 >"$w/2/rc/1"
    check_all_summarize "$w/2" 0 >/dev/null
    [ "$bad" -eq 0 ] || { echo "11e-ok expected bad=0 got $bad"; exit 2; }
    check_all_summarize "$w/2" 1 >/dev/null
    [ "$bad" -eq 1 ] || { echo "11e-2 expected bad=1 got $bad"; exit 2; }

    for bad_rc in "abc" "256" "99999999999999999999999999999" "00" "01"; do
      echo "$bad_rc" >"$w/2/rc/1"
      check_all_summarize "$w/2" 0 >/dev/null
      [ "$bad" -eq 1 ] || { echo "11e-3 expected bad=1 for rc=$bad_rc got $bad"; exit 3; }
    done
    echo 0 >"$w/2/rc/1"

    for bad_out in \
      "坏  crates/b（失败）" \
      "好  crates/b（1 秒，过 1、没过 2、没跑（ignore）0）" \
      "好  crates/other（1 秒，过 1、没过 0、没跑（ignore）0）" \
      "任意垃圾输出"
    do
      echo "$bad_out" >"$w/2/out/1"
      check_all_summarize "$w/2" 0 >/dev/null
      [ "$bad" -eq 1 ] || { echo "11e-4 expected bad=1 for out=[$bad_out] got $bad"; exit 4; }
    done

    echo "好  crates/b" >"$w/2/out/1"
    check_all_summarize "$w/2" "999999999999999999999999999" >/dev/null
    [ "$bad" -ge 1 ] || { echo "11e-5 expected bad>=1 got $bad"; exit 5; }
  ' _ "$REPO" "$ROOT_TMP/unit_ca" 2>&1) || sub_rc=$?
  if [ "$sub_rc" -eq 0 ]; then
    ok "共用汇总 check_all_summarize 边界单测（缺 out、worker 异常退出、损坏 rc）"
  else
    ng "共用汇总 check_all_summarize 边界单测" "rc=$sub_rc out=$sub_out"
  fi
}

e2e_report() {
  local d="$1" l; shift
  {
    echo '#!/bin/bash'
    echo 'printf "e2e %s skip_heavy=%s\n" "$*" "${YX_E2E_SKIP_HEAVY:-unset}" >>"$YX_TEST_CALLS"'
    echo 'cat >"$YX_E2E_REPORT" <<"R"'
    echo '[通过] 1 什么（0.1s）'
    for l in "$@"; do echo "$l"; done
    echo "合计：通过 1，失败 0，待接 $#"
    echo 'R'
    echo 'echo 合计; exit 0'
  } >"$d/repo/tests-e2e/run.sh"
  chmod +x "$d/repo/tests-e2e/run.sh"
}
case_e2e_pending_and_pack_size() {
  local d; d=$(setup_case e2e_ok_pending)
  e2e_report "$d" "[待接] 11 安装包 ≤ 250 MB（0.0s）：安装包是旧包（这次验收开始前 9 分钟编的），不量"
  run_accept "$d" e2e-all
  if [ "$LAST_RC" -eq 0 ] && grep -q '^| 10 | e2e-all | 过 |' "$LAST_SUM" && grep -q '未验证正式包.*安装包是旧包' "$LAST_SUM" && grep -q '不是这次编的程序.*自用版' "$LAST_SUM"; then
    ok "e2e 待接：旧安装包只记录未测"
  else
    ng "e2e 待接：旧安装包" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d2; d2=$(setup_case e2e_bad_pending)
  e2e_report "$d2" "[待接] 22 一键成片（0.1s）：一键成片停在“要 AI 动脑”那一步"
  run_accept "$d2" e2e-all
  if [ "$LAST_RC" -ne 0 ] && grep -q '^| 10 | e2e-all | 没过' "$LAST_SUM" && grep -q '待接里不认的 1 条' "$d2"/repo/验收/*/10-e2e-all.log; then
    ok "e2e 待接：真故障降成的待接（要 AI 动脑）算没过"
  else
    ng "e2e 待接：不认的算没过" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d3; d3=$(setup_case e2e_model_pending_light)
  seed_models "$d3/repo"
  e2e_report "$d3" "[待接] 4 打码（0.0s）：缺模型（跳过重功能）：人脸模型没装"
  run_accept "$d3" --不跑重功能
  local light_ok=0; [ "$LAST_RC" -eq 0 ] && grep -q '^| 10 | e2e-all | 过 |' "$LAST_SUM" && light_ok=1
  local d4; d4=$(setup_case e2e_model_pending_full)
  seed_models "$d4/repo"
  e2e_report "$d4" "[待接] 4 打码（0.0s）：缺模型（跳过重功能）：人脸模型没装"
  run_accept "$d4"
  if [ "$light_ok" = 1 ] && [ "$LAST_RC" -ne 0 ] && grep -q '^| 10 | e2e-all | 没过' "$LAST_SUM"; then
    ok "e2e 待接：缺模型只在 --不跑重功能 时放过，全跑算没过"
  else
    ng "e2e 待接：缺模型" "light_ok=$light_ok rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi

  local d5; d5=$(setup_case pack_too_big)
  YX_TEST_PACK_MB=300 run_accept "$d5" 自用版打包
  if [ "$LAST_RC" -ne 0 ] && grep -q '^| 13 | 自用版打包 | 没过' "$LAST_SUM" && grep -q '超过 250 MB' "$d5"/repo/验收/*/13-自用版打包.log; then
    ok "自用版打包：这次编的包超过 250 MB 算没过"
  else
    ng "自用版打包：包太大" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
  if grep -q 'recheck verify=1' "$ROOT_TMP/full13/calls.log"; then
    ok "recheck 关带 RECHECK_VERIFY=1（只比不写）"
  else
    ng "recheck 关只比不写" "$(grep recheck "$ROOT_TMP/full13/calls.log" 2>/dev/null)"
  fi
}

case_worktree_untouched() {
  local d; d=$(setup_case tree_clean)
  printf '/验收/\n/target/\n' >"$d/repo/.gitignore"
  echo '{}' >"$d/repo/app/ui/src/editor/harness/rec.json"
  git -C "$d/repo" init -q && git -C "$d/repo" add -A
  run_accept "$d" recheck
  local clean_ok=0; [ "$LAST_RC" -eq 0 ] && ! grep -q '改了工作区' "$LAST_SUM" && ! grep -q '没查跑验收改没改' "$LAST_SUM" && clean_ok=1
  local d2; d2=$(setup_case tree_dirty)
  printf '/验收/\n/target/\n' >"$d2/repo/.gitignore"
  echo '{}' >"$d2/repo/app/ui/src/editor/harness/rec.json"
  printf '#!/bin/bash\necho "{\\"重录\\":1}" >rec.json\necho "全过"\n' >"$d2/repo/app/ui/src/editor/harness/recheck.sh"
  git -C "$d2/repo" init -q && git -C "$d2/repo" add -A
  run_accept "$d2" recheck
  if [ "$clean_ok" = 1 ] && [ "$LAST_RC" -ne 0 ] && grep -q '跑验收改了工作区里的文件' "$LAST_SUM" && grep -q 'rec.json' "$LAST_SUM"; then
    ok "工作区：没改时不报；关卡改了进 git 的文件报没过并点名"
  else
    ng "工作区被改" "clean_ok=$clean_ok rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null)"
  fi
}

case_interrupt_and_limits() {
  local d; d=$(setup_case interrupt)
  export YX_TEST_MARK=$$
  seed_models "$d/repo"
  printf '#!/bin/bash\nif [ "${1:-check}" = test ]; then exec /bin/sleep 296.7$YX_TEST_MARK; fi\necho "坏了 0 个"\n' >"$d/repo/check-all.sh"
  printf '#!/bin/bash\nprintf "cargo %%s\\n" "$*" >>"$YX_TEST_CALLS"\ncase "$PWD" in */crates/core) exec /bin/sleep 295.3$YX_TEST_MARK ;; esac\necho "test result: ok. 1 passed; 0 failed; 0 ignored"\n' >"$d/bin/cargo"
  chmod +x "$d/repo/check-all.sh" "$d/bin/cargo"
  interrupt_one() {
    local gate="$1" mark="$2" pid_file="$d/main.$1.pid" wrapper i n="" cur limited=0 main rc left
    (
      export PATH="$d/bin:$PATH" TMPDIR="$d/tmp" YX_TEST_CALLS="$d/calls.log"
      /bin/bash -c 'echo $$ >"$1"; shift; exec /bin/bash "$@"' _ "$pid_file" "$d/repo/accept.sh" "$gate"
    ) >"$d/stdout.$gate.txt" 2>&1 &
    wrapper=$!
    for i in $(seq 1 150); do n=$(pgrep -f "^/bin/sleep $mark$YX_TEST_MARK$" | head -1); [ -n "$n" ] && break; /bin/sleep 0.1; done
    cur="$n"
    while [ -n "$cur" ] && [ "$cur" -gt 1 ]; do
      ps -o command= -p "$cur" 2>/dev/null | grep -Eq '^timeout [0-9]+ ' && { limited=1; break; }
      cur=$(ps -o ppid= -p "$cur" 2>/dev/null | tr -d ' ')
    done
    main=$(cat "$pid_file" 2>/dev/null)
    [ -n "$main" ] && kill -TERM "$main" 2>/dev/null
    rc=0; wait "$wrapper" || rc=$?
    /bin/sleep 0.5
    left=$(pgrep -f "^/bin/sleep $mark$YX_TEST_MARK$" | tr '\n' ' ')
    [ -n "${left// /}" ] && kill $left 2>/dev/null
    echo "${n:-无} $rc $limited ${left// /}"
  }
  local r1 r2
  r1=$(interrupt_one 新关卡 295.3)
  r2=$(interrupt_one 各模块测试 296.7)
  if [ "${r1%% *}" != 无 ] && [ "$(echo "$r1" | cut -d' ' -f2-)" = "143 1 " ] \
    && [ "${r2%% *}" != 无 ] && [ "$(echo "$r2" | cut -d' ' -f2-)" = "143 1 " ] \
    && grep -q '验收被打断' "$d/stdout.新关卡.txt" && grep -q '验收被打断' "$d/stdout.各模块测试.txt"; then
    ok "打断 accept.sh：前台函数关卡、后台轨道里的关卡都有时限，被打断时一起停掉（退出码 143，不留进程）"
  else
    ng "打断 accept.sh" "新关卡[pid rc limited left]=$r1 各模块测试=$r2 out=$(cat "$d/stdout.新关卡.txt" "$d/stdout.各模块测试.txt")"
  fi
}

case_newgates_checks_12() {
  local d mods="crates_core crates_engine app_src-tauri crates_templates crates_migrate crates_render crates_audio crates_ai crates_interchange crates_export crates_models crates_vision crates_mcp crates_media"
  ng_setup() {
    d=$(setup_case "$1")
    seed_models "$d/repo"
    {
      echo '#!/bin/bash'
      echo 'printf "check-all %s\n" "${1:-check}" >>"$YX_TEST_CALLS"'
      echo 'if [ "${1:-}" = test ] && [ -n "${CHECK_ALL_FULL:-}" ]; then'
      echo "  for m in $mods; do"
      echo '    { echo "successes:"; echo "    a::x"; [ -n "${YX_TEST_DROP:-}" ] || echo "    a::y"; echo; echo "test result: ok. 2 passed; 0 failed; 0 ignored"; } >"$CHECK_ALL_FULL/$m.log"; : >"$CHECK_ALL_FULL/$m.features"'
      echo '  done'
      echo 'fi'
      echo 'echo "坏了 0 个"'
    } >"$d/repo/check-all.sh"
    {
      echo '#!/bin/bash'
      echo 'printf "cargo %s\n" "$*" >>"$YX_TEST_CALLS"'
      echo 'case " $* " in *" --list "*) case " $* " in *" --ignored "*) ;; *) printf "a::x: test\na::y: test\n" ;; esac; exit 0 ;; esac'
      echo 'echo "test result: ok. 1 passed; 0 failed; 0 ignored"'
    } >"$d/bin/cargo"
    chmod +x "$d/repo/check-all.sh" "$d/bin/cargo"
  }
  ng_setup ng_verify_ok
  run_accept "$d" 各模块测试 新关卡
  local ok1=0 runs
  runs=$(grep '^cargo test' "$d/calls.log" | grep -vc -- '--list')
  [ "$LAST_RC" -eq 0 ] && grep -q '^| 02 | 新关卡 | 过 |' "$LAST_SUM" && [ "$runs" -eq 0 ] && grep -q '对 12 的结果核对' "$d"/repo/验收/*/02-新关卡.log && ok1=1
  ng_setup ng_verify_missing
  YX_TEST_DROP=1 run_accept "$d" 各模块测试 新关卡
  if [ "$ok1" = 1 ] && [ "$LAST_RC" -ne 0 ] && grep -q '^| 02 | 新关卡 | 没过' "$LAST_SUM" && grep -q 'a::y' "$d"/repo/验收/*/02-新关卡.log; then
    ok "新关卡：12 跑过就对它的「过了」名单点名核对、不再自己跑；少一个名字算没过"
  else
    ng "新关卡对 12 核对" "ok1=$ok1 runs=$runs rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null) log=$(cat "$d"/repo/验收/*/02-新关卡.log 2>/dev/null | tail -5)"
  fi
}

case_parallel_track_c_crash() {
  local d; d=$(setup_case crash_track_c)
  {
    echo '#!/bin/bash'
    cat_kill_track_snippet
  } >"$d/repo/app/ui/src/editor/harness/recheck.sh"
  chmod +x "$d/repo/app/ui/src/editor/harness/recheck.sh"
  run_accept "$d" recheck
  if [ "$LAST_RC" -ne 0 ] \
    && ! grep -q '没过 0 关' "$LAST_SUM" \
    && grep -q '^| 03 | recheck | 没过（.*并行轨道C异常退出' "$LAST_SUM"; then
    ok "并行轨道 C（PID_UI）异常退出：报非零且标明 03 缺失/异常退出"
  else
    ng "并行轨道 C 异常退出" "rc=$LAST_RC sum=$(cat "$LAST_SUM" 2>/dev/null) out=$(cat "$LAST_OUT" 2>/dev/null)"
  fi
}

case_newgates_multifilter_and_standalone() {
  local d mods="crates_core crates_engine app_src-tauri crates_templates crates_migrate crates_render crates_audio crates_ai crates_interchange crates_export crates_models crates_vision crates_mcp crates_media"
  setup_multifilter_12() {
    d=$(setup_case "$1")
    seed_models "$d/repo"
    cat >"$d/repo/check-all.sh" <<EOF
#!/bin/bash
if [ "\${1:-}" = test ] && [ -n "\${CHECK_ALL_FULL:-}" ]; then
  for m in $mods; do
    {
      echo "successes:"
      echo "    base::ok"
      echo "    settings::t1"
      [ "\${YX_DROP_FILTER:-}" = "options_refuse" ] || echo "    options_refuse::t1"
      echo "    ui_options::t1"
      echo "    docs::t1"
      [ "\${YX_DROP_FILTER:-}" = "slides::" ] || echo "    slides::t1"
      echo
      echo "test result: ok. 6 passed; 0 failed; 0 ignored"
    } >"\$CHECK_ALL_FULL/\$m.log"
    : >"\$CHECK_ALL_FULL/\$m.features"
  done
fi
echo "坏了 0 个"
EOF
    cat >"$d/bin/cargo" <<'EOF'
#!/bin/bash
printf 'cargo %s\n' "$*" >>"$YX_TEST_CALLS"
if [[ " $* " == *" --list "* ]]; then
  last="${!#}"
  is_ign=0
  [[ " $* " == *" --ignored "* ]] && is_ign=1
  if [ "$last" = "--list" ] || [ "$last" = "--ignored" ]; then
    [ "$is_ign" = 1 ] || echo "base::ok: test"
    exit 0
  fi
  if [ "${YX_EMPTY_FILTER:-}" = "$last" ]; then
    exit 0
  fi
  if [ "${YX_IGNORED_FILTER:-}" = "$last" ]; then
    echo "${last}_only_ignored: test"
    exit 0
  fi
  [ "$is_ign" = 1 ] || {
    case "$last" in
      settings|options_refuse|ui_options) echo "${last}::t1: test" ;;
      docs::|slides::) echo "${last}t1: test" ;;
      *) echo "base::ok: test" ;;
    esac
  }
  exit 0
fi
echo "test result: ok. 1 passed; 0 failed; 0 ignored"
EOF
    chmod +x "$d/repo/check-all.sh" "$d/bin/cargo"
  }

  setup_multifilter_12 mf_12_all_ok
  run_accept "$d" 各模块测试 新关卡
  if [ "$LAST_RC" -eq 0 ] && grep -q '^| 02 | 新关卡 | 过 |' "$LAST_SUM"; then
    ok "新关卡多过滤词（对 12 核对）：每个子过滤词均命中非忽略通过测试时正常通过"
  else
    ng "新关卡多过滤词（对 12 核对全中）" "rc=$LAST_RC log=$(cat "$d"/repo/验收/*/02-新关卡.log 2>/dev/null)"
  fi

  setup_multifilter_12 mf_12_empty_sub
  YX_EMPTY_FILTER=options_refuse run_accept "$d" 各模块测试 新关卡
  if [ "$LAST_RC" -ne 0 ] \
    && grep -q '^| 02 | 新关卡 | 没过' "$LAST_SUM" \
    && grep -q '子过滤词未命中非忽略测试（options_refuse）' "$d"/repo/验收/*/02-新关卡.log; then
    ok "新关卡多过滤词（对 12 核对）：并集非空但 options_refuse 退化为 0 条时立即判败"
  else
    ng "新关卡多过滤词（options_refuse 为 0 条）" "rc=$LAST_RC log=$(cat "$d"/repo/验收/*/02-新关卡.log 2>/dev/null)"
  fi

  setup_multifilter_12 mf_12_ignored_sub
  YX_IGNORED_FILTER="slides::" run_accept "$d" 各模块测试 新关卡
  if [ "$LAST_RC" -ne 0 ] \
    && grep -q '^| 02 | 新关卡 | 没过' "$LAST_SUM" \
    && grep -q '子过滤词未命中非忽略测试（slides::）' "$d"/repo/验收/*/02-新关卡.log; then
    ok "新关卡多过滤词（对 12 核对）：docs:: 命中但 slides:: 全为 ignored 时立即判败"
  else
    ng "新关卡多过滤词（slides:: 全被 ignore）" "rc=$LAST_RC log=$(cat "$d"/repo/验收/*/02-新关卡.log 2>/dev/null)"
  fi

  local d_stand; d_stand=$(setup_case mf_standalone_zero)
  seed_models "$d_stand/repo"
  cat >"$d_stand/bin/cargo" <<'EOF'
#!/bin/bash
for a in "$@"; do
  if [ "$a" = "options_refuse" ]; then
    echo "test result: ok. 0 passed; 0 failed; 1 ignored"
    exit 0
  fi
done
echo "test result: ok. 2 passed; 0 failed; 0 ignored"
EOF
  chmod +x "$d_stand/bin/cargo"
  run_accept "$d_stand" 新关卡
  if [ "$LAST_RC" -ne 0 ] \
    && grep -q '^| 02 | 新关卡 | 没过' "$LAST_SUM" \
    && grep -q 'options_refuse：没有通过的测试' "$d_stand"/repo/验收/*/02-新关卡.log; then
    ok "单跑新关卡多过滤词：任一子过滤词 0 条通过（仅并集 > 0）立即判败"
  else
    ng "单跑新关卡多过滤词退化拦截" "rc=$LAST_RC log=$(cat "$d_stand"/repo/验收/*/02-新关卡.log 2>/dev/null)"
  fi

  local d_env; d_env=$(setup_case ng_standalone_env_feat)
  seed_models "$d_env/repo"
  mkdir -p "$d_env/repo/crates/render/src" "$d_env/repo/crates/export/tests"
  printf '[package]\nname = "templates"\nversion = "0.1.0"\n\n[[test]]\nname = "fill"\nrequired-features = ["gpu"]\n' >"$d_env/repo/crates/templates/Cargo.toml"
  printf '#[cfg(all(test, feature = "render_gate_feat"))]\nmod t {}\n' >"$d_env/repo/crates/render/src/lib.rs"
  printf '#[cfg(feature = "export_gate_feat")]\nfn t() {}\n' >"$d_env/repo/crates/export/tests/alpha_fps.rs"
  cat >"$d_env/bin/cargo" <<'EOF'
#!/bin/bash
printf 'pwd=%s args=[%s] face=%s mesh=%s mat=%s sep=%s store=%s\n' \
  "${PWD##*/repo/}" "$*" \
  "${YUNXIN_FACE_MODEL:-unset}" \
  "${YUNXIN_FACE_MESH_MODEL:-unset}" \
  "${YUNXIN_MATTING_MODEL:-unset}" \
  "${YUNXIN_SEPARATION_DIR:-unset}" \
  "${YX_MODELS_STORE:-unset}" >>"$YX_TEST_CALLS"
echo "test result: ok. 1 passed; 0 failed; 0 ignored"
EOF
  chmod +x "$d_env/bin/cargo"
  run_accept "$d_env" 新关卡
  local store_root
  store_root=$(sed -n 's/.* store=//p' "$d_env/calls.log" | head -1)
  if [ "$LAST_RC" -eq 0 ] && [[ "$store_root" = "$d_env/tmp/yx-accept-state."*/slow-models ]] && [ ! -e "$store_root" ] \
    && grep -q '^| 02 | 新关卡 | 过 |' "$LAST_SUM" \
    && grep -Fq "face=$store_root/packs/face-yunet/v1/face_detection_yunet_2023mar.onnx" "$d_env/calls.log" \
    && grep -Fq "mesh=$store_root/packs/face-mesh-478/v1/face_mesh_478.onnx" "$d_env/calls.log" \
    && grep -Fq "mat=$store_root/packs/matting-modnet/v1/portrait.onnx" "$d_env/calls.log" \
    && grep -Fq "sep=$store_root/packs/vocal-split-spleeter/v1" "$d_env/calls.log" \
    && grep -Fq "store=$store_root" "$d_env/calls.log" \
    && grep -Fq 'pwd=crates/templates args=[test -q --features gpu --test fill --]' "$d_env/calls.log" \
    && grep -Fq 'pwd=crates/render args=[test -q --features render_gate_feat --lib -- face]' "$d_env/calls.log" \
    && grep -Fq 'pwd=crates/export args=[test -q --features export_gate_feat --test alpha_fps --test compound_audio --]' "$d_env/calls.log"; then
    ok "单跑新关卡：自动导出全部模型环境变量并自动开启各模块测试 feature"
  else
    ng "单跑新关卡模型环境与自动 feature" "rc=$LAST_RC calls=$(cat "$d_env/calls.log" 2>/dev/null)"
  fi

  local d_ca; d_ca=$(setup_check_all_case ca_bad_arg)
  run_check_all "$d_ca" tests
  if [ "$LAST_RC" -ne 0 ] && ! grep -q '^坏了 0 个$' "$LAST_OUT"; then
    ok "check-all.sh 非法模式参数拦截：写错成 tests 时报非零且不退化为只查编译"
  else
    ng "check-all.sh 非法模式参数拦截" "rc=$LAST_RC out=$(cat "$LAST_OUT" 2>/dev/null)"
  fi
}

case_accept_evidence() {
  local d; d=$(setup_case empty_gates)
  YX_TEST_PASSED=0 run_accept "$d" 新关卡
  if [ "$LAST_RC" -ne 0 ] && grep -q '^| 02 | 新关卡 | 没过' "$LAST_SUM" && grep -q '没有通过的测试' "$d"/repo/验收/*/02-新关卡.log; then
    ok "只跑新关卡时没有实际用例算没过"
  else
    ng "只跑新关卡时没有实际用例" "rc=$LAST_RC"
  fi
  d=$(setup_check_all_case empty_module)
  printf '#!/bin/bash\necho "test result: ok. 0 passed; 0 failed; 2 ignored"\n' >"$d/bin/cargo"
  run_check_all "$d" test
  if [ "$LAST_RC" -eq 3 ] && grep -q '坏了 3 个' "$LAST_OUT"; then
    ok "模块测试只有忽略用例算没过"
  else
    ng "模块测试只有忽略用例" "rc=$LAST_RC"
  fi
  d=$(setup_case missing_bundle)
  e2e_report "$d" "[待接] 11 安装包 ≤ 250 MB（0.0s）：没有安装包 /x/帧穗 SpicaCut.app"
  run_accept "$d" e2e-all
  if [ "$LAST_RC" -eq 0 ] && grep -q '未验证正式包.*没有安装包' "$LAST_SUM"; then
    ok "只跑 e2e 缺安装包时在总结中明确未验证"
  else
    ng "e2e 缺包提示" "rc=$LAST_RC"
  fi
  d=$(setup_case wrong_version)
  YX_TEST_PACK_VERSION=0.6.3 run_accept "$d" 自用版打包
  if [ "$LAST_RC" -ne 0 ] && grep -q '^| 13 | 自用版打包 | 没过' "$LAST_SUM"; then
    ok "自用版打包不接受旧版本的结果"
  else
    ng "自用版打包版本校验" "rc=$LAST_RC"
  fi
  local suffix
  for suffix in '' '合计：通过 1，失败 0，待接 1'; do
    d=$(setup_case "bad_report_${#suffix}")
    cat >"$d/repo/tests-e2e/run.sh" <<'EOF'
#!/bin/bash
printf '[通过] 1 正常（0.1s）\n%s\n' "$YX_TEST_SUFFIX" >"$YX_E2E_REPORT"
EOF
    YX_TEST_SUFFIX="$suffix" run_accept "$d" e2e-all
    if [ "$LAST_RC" -ne 0 ] && grep -q '^| 10 | e2e-all | 没过' "$LAST_SUM" && grep -q '报告不完整' "$d"/repo/验收/*/10-e2e-all.log; then
      ok "e2e 拒绝报告缺失或不符的合计 [$suffix]"
    else
      ng "e2e 报告完整性 [$suffix]" "rc=$LAST_RC"
    fi
  done
}

case_recording_isolation() {
  local d h f rc=0
  d=$(setup_case recording_isolation)
  h="$d/repo/app/ui/src/editor/harness"
  mkdir -p "$h/contract" "$h/node_modules/.bin"
  cp "$REPO/app/ui/src/editor/harness/recheck.sh" "$h/recheck.sh"
  cp "$d/repo/app/ui/node_modules/.bin/tsc" "$h/node_modules/.bin/tsc"
  cp "$h/node_modules/.bin/tsc" "$d/bin/npm"
  for f in payloads controls timeline-ops pixels features template-dialog templates; do echo old >"$h/contract/$f.json"; done
  cat >"$d/bin/npx" <<'EOF'
#!/bin/bash
if [[ "$*" == *" test contract "* ]]; then
  [[ "$YX_RECORDING_DIR" == "$TMPDIR"/yx-recheck-rec.* ]] || exit 41
  for f in payloads controls timeline-ops pixels features template-dialog templates; do echo new >"$YX_RECORDING_DIR/$f.json"; done
  if [ "${YX_TEST_EDIT:-1}" = 1 ]; then echo concurrent >contract/features.json; fi
fi
if [[ "$*" == *" test edit.spec "* && "$*" == *" studio-leave "* && "$*" == *" studio-writing "* ]]; then
  echo "studio-regressions" >>"$YX_TEST_CALLS"
fi
EOF
  cat >"$d/bin/cargo" <<'EOF'
#!/bin/bash
[ -z "${YUNXIN_WRITE_INPUTS+x}" ] || exit 42
if [ "${RECHECK_VERIFY:-0}" = 1 ] || [[ "$*" == *" --nocapture"* ]]; then [ -z "${UPDATE+x}" ] || exit 42; fi
if [[ "$*" == *" --nocapture"* ]]; then
  [ "$(cat "$YX_RECORDING_DIR/features.json")" = new ] || exit 43
  echo "$PWD" >>"$YX_TEST_CALLS"
  [ "${YX_TEST_FORCE_FAIL:-0}" = 0 ] || exit 44
else
  [ -z "${YX_RECORDING_DIR+x}" ] || exit 45
fi
echo "test result: ok. 2 passed; 0 failed; 0 ignored"
EOF
  chmod +x "$d/bin/cargo" "$d/bin/npx"
  local fail
  for fail in 0 1; do
    echo old >"$h/contract/features.json"
    rc=0
    PATH="$d/bin:$PATH" TMPDIR="$d/tmp" YX_TEST_CALLS="$d/calls.log" YX_TEST_FORCE_FAIL="$fail" UPDATE=1 YUNXIN_WRITE_INPUTS=1 YX_RECORDING_DIR="$h/contract" RECHECK_VERIFY=1 "$h/recheck.sh" >"$d/record.log" 2>&1 || rc=$?
    if [ "$fail" = 0 ]; then
      if grep -qx 'studio-regressions' "$d/calls.log"; then ok "回归入口包含编辑、工作室退出和文案"; else ng "缺少编辑或工作室回归入口"; fi
    fi
    if [ "$rc" = "$fail" ] && [ "$(cat "$h/contract/features.json")" = concurrent ] && [ "$(cat "$h/contract/controls.json")" = old ] && ! compgen -G "$d/tmp/yx-recheck-rec.*" >/dev/null && grep -q '/crates/engine$' "$d/calls.log" && grep -q '/harness/contract$' "$d/calls.log"; then
      ok "隔离重录后两个回放共用新录像，保留并发修改，失败注入 $fail"
    else
      ng "隔离重录，失败注入 $fail" "rc=$rc $(cat "$d/record.log")"
    fi
    : >"$d/calls.log"
  done
  local edit
  for edit in 1 0; do
    echo old >"$h/contract/features.json"
    rc=0
    PATH="$d/bin:$PATH" TMPDIR="$d/tmp" YX_TEST_CALLS="$d/calls.log" YX_TEST_EDIT="$edit" RECHECK_VERIFY=0 "$h/recheck.sh" >"$d/record.log" 2>&1 || rc=$?
    if [ "$edit" = 1 ] && [ "$rc" = 1 ] && [ "$(cat "$h/contract/features.json")" = concurrent ] && [ "$(cat "$h/contract/controls.json")" = old ]; then
      ok "主动更新时遇到并发修改拒绝覆盖"
    elif [ "$edit" = 0 ] && [ "$rc" = 0 ] && [ "$(grep -l '^new$' "$h"/contract/*.json | wc -l)" -eq 7 ]; then
      ok "主动更新在两次回放通过后写入全部七份录像"
    else
      ng "主动更新录像，修改注入 $edit" "rc=$rc $(cat "$d/record.log")"
    fi
  done
}

case_program_snapshots() {
  local d app mode
  for mode in build existing; do
    d=$(setup_case "snap_$mode")
    cp "$REPO/tests-e2e/run.sh" "$d/repo/tests-e2e/run.sh"
    cat >"$d/repo/check-all.sh" <<'EOF'
#!/bin/bash
if [ "$1" = test ]; then
  for f in "$CARGO_TARGET_DIR"/debug/*; do echo replaced >"$f"; done
  touch "$YX_TEST_TMP/changed"
fi
echo "坏了 0 个"
EOF
    cat >"$d/bin/cp" <<'EOF'
#!/bin/bash
if [ "$1" = -cp ]; then exit 1; fi
exec /bin/cp "$@"
EOF
    cat >"$d/bin/cargo" <<'EOF'
#!/bin/bash
if [ "$1" = build ]; then
  case "$*" in
    *"--bin yunxin-mcp") printf ': YUNXIN_DEBUG_JS debug_snapshot\n' >"$APP" ;;
  esac
fi
if [ "$1" = run ]; then
  [ "${YX_ACCEPT_VERSION:-}" = "$YX_TEST_VERSION" ] || exit 40
  [ "$3" = --target-dir ] && [ "$4" = "$R/target/UI" ] || exit 41
  [ "$CARGO_TARGET_DIR" = "$YX_ACCEPT_TARGET" ] && [ "$CARGO_TARGET_DIR" != "$4" ] || exit 42
  for i in {1..100}; do [ -f "$YX_TEST_TMP/changed" ] && break; /bin/sleep 0.05; done
  [ -f "$YX_TEST_TMP/changed" ] || exit 43
  for f in yunxin-jianji-rs yunxin-mcp ffmpeg ffprobe; do
    grep -q replaced "$4/debug/$f" && grep -q 'exit 0' "$CARGO_TARGET_DIR/debug/$f" || exit 44
  done
  printf '[通过] 11 窗口截图（0.1s）\n合计：通过 1，失败 0，待接 0\n' >"$YX_E2E_REPORT"
fi
EOF
    cat >"$d/bin/node" <<'EOF'
#!/bin/bash
[ "${YX_ACCEPT_VERSION:-}" = "$YX_TEST_VERSION" ] || exit 40
[ -z "${EVAL+x}" ] || exit 46
case "$*" in
  *real-check.mjs\ self) b="$BIN"; name=yunxin-jianji-rs ;;
  *) b="$YX_APP"; name=yunxin-jianji-rs ;;
esac
[ "$b" = "$YX_ACCEPT_TARGET/debug/$name" ] && grep -q 'exit 0' "$b" || exit 45
echo "$b" >>"$YX_TEST_TMP/desktop-calls"
EOF
    cat >"$d/bin/npx" <<'EOF'
#!/bin/bash
echo replaced >"$CARGO_TARGET_DIR/debug/yunxin-mcp"
EOF
    chmod +x "$d/bin/cp" "$d/bin/node" "$d/bin/cargo"
    local gates=(各模块测试 e2e-all 外框-self 口播真软件 时间线真软件 属性面板真软件)
    local expected=""
    if [ "$mode" = build ]; then gates+=(编软件); expected=0.6.4; fi
    EVAL=/dev/null YX_ACCEPT_VERSION=old YX_TEST_VERSION="$expected" run_accept "$d" "${gates[@]}"
    if [ "$LAST_RC" -eq 0 ] && [ "$(wc -l <"$d/tmp/desktop-calls")" -eq 4 ] && ! compgen -G "$d/tmp/yx-accept-state.*" >/dev/null; then
      ok "并行覆盖四个程序仍使用同一批副本，复制回退和收尾正常 $mode"
    else
      ng "验收程序副本 $mode" "rc=$LAST_RC $(cat "$LAST_OUT")"
    fi
  done
  d=$(setup_case missing_shots)
  app="$d/repo/target/UI/debug/yunxin-jianji-rs"
  printf '#!/bin/sh\n: YUNXIN_DEBUG_JS\nexit 0\n' >"$app"
  run_accept "$d" e2e-all
  if [ "$LAST_RC" -ne 0 ] && grep -q '缺少 debug_snapshot' "$d"/repo/验收/*/10-e2e-all.log && ! grep -q '^e2e ' "$d/calls.log"; then
    ok "单独跑 e2e 时拦截没有截图能力的开发程序"
  else
    ng "单独跑 e2e 时缺少截图能力" "rc=$LAST_RC"
  fi
  run_accept "$d" 编软件
  if [ "$LAST_RC" -ne 0 ] && grep -q '缺少 debug_snapshot' "$d"/repo/验收/*/04-编软件.log; then
    ok "编软件关核对截图能力"
  else
    ng "编软件关缺少截图能力" "rc=$LAST_RC"
  fi
}

case_model_isolation
case_program_snapshots
case_accept_evidence
case_recording_isolation
case_full_13
case_only_check_all
case_subset_pass
case_light_skip
case_missing_formal_scripts
case_env_and_binary_deps
case_log_write_failure
case_normal_failures
case_desktop_overlap
case_parallel_track_a_crash
case_parallel_track_b_crash
case_corrupt_state_e2e
case_shared_accept_summarize
case_check_all_parallel
case_e2e_pending_and_pack_size
case_worktree_untouched
case_interrupt_and_limits
case_newgates_checks_12
case_parallel_track_c_crash
case_newgates_multifilter_and_standalone

echo
echo "合计：通过 $PASS 项，失败 $FAIL 项"
[ "$FAIL" -eq 0 ]
