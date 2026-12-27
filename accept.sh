#!/bin/bash

ACCEPT_GATES=(
  "01|check-all|main"
  "02|新关卡|rust"
  "03|recheck|ui"
  "04|编软件|main"
  "05|外框-self|main"
  "06|自定义接口|side"
  "07|口播真软件|main"
  "08|时间线真软件|main"
  "09|属性面板真软件|main"
  "10|e2e-all|side"
  "12|各模块测试|rust"
  "11|重功能|rust"
  "13|自用版打包|side"
)

accept_is_known_gate() {
  local target="$1" item rest name
  for item in "${ACCEPT_GATES[@]}"; do
    rest=${item#*|}
    name=${rest%%|*}
    [ "$name" = "$target" ] && return 0
  done
  return 1
}

accept_want() {
  local only="$1" name="$2"
  [ -z "$only" ] || case " $only " in *" $name "*) return 0 ;; *) return 1 ;; esac
}

accept_write_gate_state() {
  local state_dir="$1" no="$2" bad_val="$3" row="$4"
  local row_tmp="$state_dir/$no.row.tmp.$$" bad_tmp="$state_dir/$no.bad.tmp.$$"
  printf '%s\n' "$row" >"$row_tmp" && mv -f "$row_tmp" "$state_dir/$no.row" || { rm -f "$row_tmp"; return 1; }
  printf '%s\n' "$bad_val" >"$bad_tmp" && mv -f "$bad_tmp" "$state_dir/$no.bad" || { rm -f "$bad_tmp"; return 1; }
}

accept_is_nonzero_exit_code() {
  case "$1" in
    [1-9]|[1-9][0-9]|1[0-9][0-9]|2[0-4][0-9]|25[0-5]) return 0 ;;
    *) return 1 ;;
  esac
}

accept_is_valid_exit_code() {
  case "$1" in
    0) return 0 ;;
    *) accept_is_nonzero_exit_code "$1" ;;
  esac
}

accept_is_uint() {
  case "$1" in
    0|[1-9]|[1-9][0-9]|[1-9][0-9][0-9]|[1-9][0-9][0-9][0-9]|[1-9][0-9][0-9][0-9][0-9]|[1-9][0-9][0-9][0-9][0-9][0-9]|[1-9][0-9][0-9][0-9][0-9][0-9][0-9]) return 0 ;;
    *) return 1 ;;
  esac
}

accept_is_pos_int() {
  [ "$1" != "0" ] && accept_is_uint "$1"
}

accept_is_valid_duration() {
  local dur="$1" mins secs
  case "$dur" in
    *" 分 "*" 秒") ;;
    *) return 1 ;;
  esac
  mins="${dur%% 分 *}"
  secs="${dur#* 分 }"
  secs="${secs% 秒}"
  accept_is_uint "$mins" || return 1
  case "$secs" in
    [0-9]|[1-5][0-9]) return 0 ;;
    *) return 1 ;;
  esac
}

accept_split_row() {
  local file="$1" lines content pipes rest
  ROW_C1=""; ROW_C2=""; ROW_C3=""; ROW_C4=""; ROW_C5=""; ROW_C6=""
  [ -f "$file" ] && [ -s "$file" ] || return 1
  lines=$(wc -l <"$file" | tr -d ' ') || return 1
  [ "$lines" -le 1 ] || return 1
  content=$(cat "$file" 2>/dev/null) || return 1
  case "$content" in
    *$'\n'*) return 1 ;;
    "| "*" |") ;;
    *) return 1 ;;
  esac
  pipes="${content//[^|]/}"
  [ "${#pipes}" -eq 7 ] || return 1

  rest="${content#| }"
  rest="${rest% |}"
  case "$rest" in *" | "*) ;; *) return 1 ;; esac
  ROW_C1="${rest%% | *}"; rest="${rest#* | }"
  case "$rest" in *" | "*) ;; *) return 1 ;; esac
  ROW_C2="${rest%% | *}"; rest="${rest#* | }"
  case "$rest" in *" | "*) ;; *) return 1 ;; esac
  ROW_C3="${rest%% | *}"; rest="${rest#* | }"
  case "$rest" in *" | "*) ;; *) return 1 ;; esac
  ROW_C4="${rest%% | *}"; rest="${rest#* | }"
  case "$rest" in *" | "*) ;; *) return 1 ;; esac
  ROW_C5="${rest%% | *}"; ROW_C6="${rest#* | }"
  return 0
}

accept_summary_contradicts_pass() {
  printf '%s\n' "$1" | grep -Eq '(坏了|没过|失败|结果页对不上|脚本退出码) [1-9]|(^| )[1-9][0-9]* failed|test result: FAILED'
}

accept_classify_row() {
  local no="$1" name="$2" only="$3" light="$4" build_failed_04="$5"
  local expected_log="\`${no}-${name}.log\`" ec sec miss reason
  ROW_KIND="invalid"
  ROW_REASON=""

  if [ "$ROW_C1" != "$no" ] || [ "$ROW_C2" != "$name" ]; then
    ROW_REASON="门号或门名不匹配"
    return 0
  fi

  case "$ROW_C3" in
    "过")
      if ! accept_is_valid_duration "$ROW_C4"; then
        ROW_REASON="通过行用时格式异常"
      elif [ "$ROW_C6" != "$expected_log" ]; then
        ROW_REASON="日志列与关卡不匹配"
      elif accept_summary_contradicts_pass "$ROW_C5"; then
        ROW_REASON="日志摘要含失败计数但状态写为过"
      else
        ROW_KIND="pass"
      fi
      ;;
    "没过（退出码 "*"）")
      ec="${ROW_C3#没过（退出码 }"
      ec="${ec%）}"
      if [ "$ROW_C3" != "没过（退出码 ${ec}）" ] || ! accept_is_nonzero_exit_code "$ec"; then
        ROW_REASON="失败行退出码非法（${ec}）"
      elif ! accept_is_valid_duration "$ROW_C4"; then
        ROW_REASON="失败行用时格式异常"
      elif [ "$ROW_C6" != "$expected_log" ]; then
        ROW_REASON="日志列与关卡不匹配"
      else
        ROW_KIND="fail"
      fi
      ;;
    "超时（"*" 秒）")
      sec="${ROW_C3#超时（}"
      sec="${sec% 秒）}"
      if [ "$ROW_C3" != "超时（${sec} 秒）" ] || ! accept_is_pos_int "$sec"; then
        ROW_REASON="超时行秒数非法（${sec}）"
      elif ! accept_is_valid_duration "$ROW_C4"; then
        ROW_REASON="超时行用时格式异常"
      elif [ "$ROW_C6" != "$expected_log" ]; then
        ROW_REASON="日志列与关卡不匹配"
      else
        ROW_KIND="fail"
      fi
      ;;
    "**没过：没装模型（缺 "*"）**")
      miss="${ROW_C3#\*\*没过：没装模型（缺 }"
      miss="${miss%）\*\*}"
      if [ "$no" != "11" ] || [ -z "$miss" ] || [ "$ROW_C4" != "–" ] || [ "$ROW_C5" != "–" ] || [ "$ROW_C6" != "–" ]; then
        ROW_REASON="缺模型失败行格式不匹配"
      else
        ROW_KIND="fail"
      fi
      ;;
    "没过（"*"）")
      reason="${ROW_C3#没过（}"
      reason="${reason%）}"
      if [ -z "$reason" ]; then
        ROW_REASON="失败原因为空"
      elif [ "$ROW_C4" = "–" ] && [ "$ROW_C5" = "–" ] && [ "$ROW_C6" = "–" ]; then
        ROW_KIND="fail"
      elif accept_is_valid_duration "$ROW_C4" && [ "$ROW_C6" = "$expected_log" ]; then
        ROW_KIND="fail"
      else
        ROW_REASON="失败行列格式不匹配"
      fi
      ;;
    "没跑（"*"）")
      if [ "$ROW_C4" != "–" ] || [ "$ROW_C5" != "–" ] || [ "$ROW_C6" != "–" ]; then
        ROW_REASON="跳过行列格式不匹配"
      elif [ "$no" = "11" ] && [ "$ROW_C3" = "没跑（带了 --不跑重功能；e2e 缺模型记待接）" ]; then
        if [ "$light" = "1" ] && ! { [ -n "$only" ] && accept_want "$only" "重功能"; }; then
          ROW_KIND="skip"
        else
          ROW_REASON="当前计划不允许按 --不跑重功能 跳过重功能"
        fi
      elif [ "$no" = "11" ] && [ "$ROW_C3" = "没跑（点名时没点它；e2e 缺模型记待接）" ]; then
        if [ -n "$only" ] && ! accept_want "$only" "重功能"; then
          ROW_KIND="skip"
        else
          ROW_REASON="重功能在当前计划内，不允许按未点名跳过"
        fi
      elif [ "$no" = "13" ] && [ "$ROW_C3" = "没跑（带了 --不跑重功能）" ]; then
        if [ "$light" = "1" ] && ! { [ -n "$only" ] && accept_want "$only" "自用版打包"; }; then
          ROW_KIND="skip"
        else
          ROW_REASON="当前计划不允许按 --不跑重功能 跳过自用版打包"
        fi
      elif [ "$no" = "13" ] && [ "$ROW_C3" = "没跑（点名时没点它）" ]; then
        if [ -n "$only" ] && ! accept_want "$only" "自用版打包"; then
          ROW_KIND="skip"
        else
          ROW_REASON="自用版打包在当前计划内，不允许按未点名跳过"
        fi
      elif [ "$ROW_C3" = "没跑（软件编不过，旧程序跑出来不算数）" ]; then
        case "$no" in
          05|07|08|09|10)
            if [ "$build_failed_04" -eq 1 ]; then
              ROW_KIND="skip"
            else
              ROW_REASON="04 编软件未失败，不允许以编不过为由跳过"
            fi
            ;;
          *) ROW_REASON="该关卡不允许以编不过为由跳过" ;;
        esac
      else
        ROW_REASON="非允许的跳过模式（${ROW_C3}）"
      fi
      ;;
    *)
      ROW_REASON="未知或非合规状态（${ROW_C3}）"
      ;;
  esac
  return 0
}

accept_bad_status() {
  local file="$1"
  [ -f "$file" ] || { echo "missing"; return 0; }
  [ -s "$file" ] || { echo "corrupt"; return 0; }
  local lines raw
  lines=$(wc -l <"$file" | tr -d ' ') || { echo "corrupt"; return 0; }
  [ "$lines" -le 1 ] || { echo "corrupt"; return 0; }
  raw=$(cat "$file" 2>/dev/null) || { echo "corrupt"; return 0; }
  case "$raw" in
    *$'\n'*) echo "corrupt" ;;
    0) echo "ok" ;;
    1) echo "fail" ;;
    *) echo "corrupt" ;;
  esac
}

accept_rc_bad() {
  case "$1" in
    0) return 1 ;;
    *) return 0 ;;
  esac
}

accept_summarize() {
  local state_dir="$1" only="$2" light="$3" rc_rust="$4" rc_side="$5" rc_ui="${6:-0}"
  ROWS=""
  BAD=0
  SUM_ISSUES=""
  local rust_accounted=0 side_accounted=0 ui_accounted=0 planned_count=0 build_failed_04=0
  local bad_name item no rest name track planned row_file bad_file row_state bad_state why row_text

  case "$light" in
    0|1) ;;
    *)
      BAD=$((BAD+1))
      SUM_ISSUES="${SUM_ISSUES}- 非法跳过开关参数：light=${light:-空}"$'\n'
      ;;
  esac

  if [ -n "$only" ]; then
    for bad_name in $only; do
      if ! accept_is_known_gate "$bad_name"; then
        BAD=$((BAD+1))
        SUM_ISSUES="${SUM_ISSUES}- 未知关卡名：${bad_name}"$'\n'
        ROWS="${ROWS}| – | ${bad_name} | 没过（未知关卡名） | – | – | – |"$'\n'
      fi
    done
  fi

  for item in "${ACCEPT_GATES[@]}"; do
    no=${item%%|*}
    rest=${item#*|}
    name=${rest%%|*}
    track=${rest#*|}

    planned=0
    if accept_want "$only" "$name"; then
      planned=1
      planned_count=$((planned_count+1))
    fi

    row_file="$state_dir/$no.row"
    bad_file="$state_dir/$no.bad"

    if [ -f "$row_file" ]; then
      if accept_split_row "$row_file"; then
        row_state="ok"
        row_text=$(cat "$row_file" 2>/dev/null) || { row_state="corrupt"; row_text=""; }
      else
        row_state="corrupt"
        row_text=""
      fi
    else
      row_state="missing"
      row_text=""
    fi

    bad_state=$(accept_bad_status "$bad_file")

    if [ "$planned" -eq 0 ] && [ "$row_state" = "missing" ] && [ "$bad_state" = "missing" ]; then
      continue
    fi

    if [ "$row_state" = "ok" ]; then
      accept_classify_row "$no" "$name" "$only" "$light" "$build_failed_04"
    else
      ROW_KIND="invalid"
      ROW_REASON=""
    fi

    if [ "$row_state" = "ok" ] && { [ "$ROW_KIND" = "pass" ] || [ "$ROW_KIND" = "skip" ]; } && [ "$bad_state" = "ok" ]; then
      ROWS="${ROWS}${row_text}"$'\n'
    elif [ "$row_state" = "ok" ] && [ "$ROW_KIND" = "fail" ] && [ "$bad_state" = "fail" ]; then
      ROWS="${ROWS}${row_text}"$'\n'
      BAD=$((BAD+1))
      if [ "$no" = "04" ] && [ "$planned" -eq 1 ]; then
        build_failed_04=1
      fi
    else
      why=""
      if [ "$row_state" = "missing" ] && [ "$bad_state" = "missing" ]; then
        why="缺少结果文件（.row/.bad）"
      elif [ "$row_state" = "ok" ] && [ "$ROW_KIND" = "invalid" ]; then
        why="${ROW_REASON:-结果行无效}"
        case "$bad_state" in
          missing) why="${why}且缺少状态文件（.bad）" ;;
          corrupt) why="${why}且状态文件损坏（.bad）" ;;
        esac
      elif [ "$row_state" = "ok" ] && { [ "$ROW_KIND" = "pass" ] || [ "$ROW_KIND" = "skip" ]; } && [ "$bad_state" = "fail" ]; then
        why="结果列与 .bad 冲突（行显示通过或跳过但 .bad=1）"
      elif [ "$row_state" = "ok" ] && [ "$ROW_KIND" = "fail" ] && [ "$bad_state" = "ok" ]; then
        why="结果列与 .bad 冲突（行显示失败但 .bad=0）"
      else
        case "$row_state" in
          missing) why="缺少结果行（.row）" ;;
          corrupt) why="结果行损坏（.row）" ;;
        esac
        case "$bad_state" in
          missing) why="${why:+${why}且}缺少状态文件（.bad）" ;;
          corrupt) why="${why:+${why}且}状态文件损坏（.bad）" ;;
          fail)    why="${why:+${why}且}原关卡失败" ;;
        esac
      fi
      if [ "$track" = "rust" ] && accept_rc_bad "$rc_rust"; then
        why="${why}；并行轨道A异常退出 ${rc_rust:-未知}"
        rust_accounted=1
      elif [ "$track" = "side" ] && accept_rc_bad "$rc_side"; then
        why="${why}；并行轨道B异常退出 ${rc_side:-未知}"
        side_accounted=1
      elif [ "$track" = "ui" ] && accept_rc_bad "$rc_ui"; then
        why="${why}；并行轨道C异常退出 ${rc_ui:-未知}"
        ui_accounted=1
      fi
      ROWS="${ROWS}| ${no} | ${name} | 没过（${why}） | – | – | – |"$'\n'
      BAD=$((BAD+1))
      SUM_ISSUES="${SUM_ISSUES}- 关卡 ${no} ${name}：${why}"$'\n'
    fi
  done

  if accept_rc_bad "$rc_rust"; then
    if accept_is_valid_exit_code "$rc_rust"; then
      SUM_ISSUES="${SUM_ISSUES}- 并行轨道A（12 各模块测试 → 02 新关卡 → 11 重功能）异常退出（退出码 ${rc_rust}）"$'\n'
    else
      SUM_ISSUES="${SUM_ISSUES}- 并行轨道A（12 各模块测试 → 02 新关卡 → 11 重功能）退出码非法（${rc_rust:-空}）"$'\n'
    fi
    if [ "$rust_accounted" -eq 0 ]; then
      ROWS="${ROWS}| – | 并行轨道A | 没过（子进程异常退出 ${rc_rust:-未知}） | – | – | \`00-过程.log\` |"$'\n'
      BAD=$((BAD+1))
    fi
  fi

  if accept_rc_bad "$rc_side"; then
    if accept_is_valid_exit_code "$rc_side"; then
      SUM_ISSUES="${SUM_ISSUES}- 并行轨道B（13 自用版打包 → 10 e2e-all → 06 自定义接口）异常退出（退出码 ${rc_side}）"$'\n'
    else
      SUM_ISSUES="${SUM_ISSUES}- 并行轨道B（13 自用版打包 → 10 e2e-all → 06 自定义接口）退出码非法（${rc_side:-空}）"$'\n'
    fi
    if [ "$side_accounted" -eq 0 ]; then
      ROWS="${ROWS}| – | 并行轨道B | 没过（子进程异常退出 ${rc_side:-未知}） | – | – | \`00-过程.log\` |"$'\n'
      BAD=$((BAD+1))
    fi
  fi

  if accept_rc_bad "$rc_ui"; then
    if accept_is_valid_exit_code "$rc_ui"; then
      SUM_ISSUES="${SUM_ISSUES}- 并行轨道C（03 recheck）异常退出（退出码 ${rc_ui}）"$'\n'
    else
      SUM_ISSUES="${SUM_ISSUES}- 并行轨道C（03 recheck）退出码非法（${rc_ui:-空}）"$'\n'
    fi
    if [ "$ui_accounted" -eq 0 ]; then
      ROWS="${ROWS}| – | 并行轨道C | 没过（子进程异常退出 ${rc_ui:-未知}） | – | – | \`00-过程.log\` |"$'\n'
      BAD=$((BAD+1))
    fi
  fi

  if [ "$planned_count" -eq 0 ]; then
    BAD=$((BAD+1))
    SUM_ISSUES="${SUM_ISSUES}- 没有匹配到任何计划关卡"$'\n'
  fi
  return 0
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0

R="$(cd "$(dirname "$0")" && pwd)"
unset UPDATE UPDATE_GOLDEN YUNXIN_UPDATE_GOLDEN YUNXIN_WRITE_INPUTS YUNXIN_WRITE_FIELDS YUNXIN_WRITE_OPS YX_RECORDING_DIR
unset ONLY
ACCEPT_ONLY=""; LIGHT=0
for a in "$@"; do
  case "$a" in
    --不跑重功能) LIGHT=1 ;;
    -*) echo "不认识的开关：${a}（只有 --不跑重功能）"; exit 2 ;;
    *)
      if ! accept_is_known_gate "$a"; then
        echo "不认识的关卡：${a}（可选：check-all 新关卡 recheck 编软件 外框-self 自定义接口 口播真软件 时间线真软件 属性面板真软件 e2e-all 各模块测试 重功能 自用版打包）"
        exit 2
      fi
      case " $ACCEPT_ONLY " in *" $a "*) ;; *) ACCEPT_ONLY="$ACCEPT_ONLY $a" ;; esac
      ;;
  esac
done
ACCEPT_ONLY="${ACCEPT_ONLY# }"
STAMP="$(date +%Y-%m-%d-%H%M%S)"
OUT="$R/验收/$STAMP"
[ -e "$OUT" ] && { STAMP="${STAMP}-$$"; OUT="$R/验收/$STAMP"; }
mkdir -p "$OUT" || exit 2
SUM="$OUT/总结.md"
T0=$(date +%s)
export YUNXIN_QUIET_START=hidden YUNXIN_FAKE_MIC=1
unset YUNXIN_DEV_PORT PORT YX_PROPS_PORT
[ ! -L "$R/target" ] || { echo "验收目录不能是符号链接：$R/target" >&2; exit 3; }
export CARGO_TARGET_DIR="$R/target/UI" CARGO_NET_OFFLINE=true
export YX_E2E_SAMPLE="${YX_E2E_SAMPLE:-$R/crates/engine/tests/fixtures/验收口播.mp4}"
export SAMPLE="$YX_E2E_SAMPLE"
unset BIN YX_APP YX_ACCEPT_TARGET YX_ACCEPT_VERSION APP_LOG SHOTS_DIR YX_E2E_OUT YX_E2E_ONLY ONLY EVAL
unset YUNXIN_DATA_DIR YUNXIN_FACE_MODEL YUNXIN_FACE_MESH_MODEL YUNXIN_MATTING_MODEL YUNXIN_SEPARATION_DIR
SLOW_STORE="$R/target/slow-models"
export YX_E2E_BUNDLE="$CARGO_TARGET_DIR/release/bundle/macos/帧穗 SpicaCut.app"
export YX_E2E_MODELS="${YX_E2E_MODELS:-$R/tests-e2e/.models-cache}"
export YX_E2E_FACE_MODEL="$SLOW_STORE/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx"
if [ -z "${YX_E2E_ORT:-}" ]; then
  for runtime in "$SLOW_STORE" "$YX_E2E_MODELS"; do
    lib="$runtime/packs/asr-runtime-macos/2.0.4/lib/libonnxruntime.dylib"
    if [ -f "$lib" ]; then export YX_E2E_ORT="$lib"; break; fi
  done
fi
export YX_FACE_MODEL="$YX_E2E_FACE_MODEL"
APP="$R/target/UI/debug/yunxin-jianji-rs"
export R OUT SLOW_STORE APP
export YX_E2E_BUNDLE_SINCE="$T0"
HEAVY=0; PACK=0
{ [ -z "$ACCEPT_ONLY" ] && [ $LIGHT = 0 ]; } && HEAVY=1 && PACK=1
case " $ACCEPT_ONLY " in *" 重功能 "*) HEAVY=1 ;; esac
case " $ACCEPT_ONLY " in *" 自用版打包 "*) PACK=1 ;; esac
export PACK
[ $HEAVY = 1 ] && unset YX_E2E_SKIP_HEAVY || export YX_E2E_SKIP_HEAVY=1
E2E_WORK=""
STATE=$(mktemp -d "${TMPDIR:-/tmp}/yx-accept-state.XXXXXX") || exit 2
trap 'rm -rf "$STATE"' EXIT
accept_descendants() { local c; for c in $(pgrep -P "$1" 2>/dev/null); do accept_descendants "$c"; echo "$c"; done; }
accept_stop_all() {
  local all; all=$(accept_descendants $$ | tr '\n' ' ')
  [ -n "${all// /}" ] || return 0
  kill -STOP $all 2>/dev/null; kill -TERM $all 2>/dev/null; kill -CONT $all 2>/dev/null
  return 0
}
accept_interrupted() {
  trap - INT TERM HUP
  echo "!!! 验收被打断（$1）：停掉这次起的后台关卡、真软件和测试" | tee -a "$OUT/00-过程.log" >&2
  accept_stop_all; sleep 2; accept_stop_all
  exit "$2"
}
trap 'accept_interrupted INT 130' INT
trap 'accept_interrupted TERM 143' TERM
trap 'accept_interrupted HUP 129' HUP
ROWS=""
BAD=0
SUM_ISSUES=""
STEP_WRITE_ERR=0
LOG_WRITE_ERR=0

say() {
  echo "$*" | tee -a "$OUT/00-过程.log"
  local rc=${PIPESTATUS[1]}
  if [ "$rc" -ne 0 ]; then
    LOG_WRITE_ERR=1
    echo "!!! 写过程日志失败：$OUT/00-过程.log（退出码 ${rc}）" >&2
    return "$rc"
  fi
  return 0
}
want() { accept_want "$ACCEPT_ONLY" "$1"; }
lastline() {
  local l; l=$(grep -E ' [1-9][0-9]* failed|panicked|Error|error\[|坏了 [1-9]|没过 [1-9]|失败 [1-9]' "$1" 2>/dev/null | grep -v 'error: test failed' | tail -1)
  [ -n "$l" ] || l=$(grep -E '坏了|通过|合计|全过|passed' "$1" 2>/dev/null | tail -1)
  [ -n "$l" ] || l=$(grep -v '^[[:space:]]*$' "$1" 2>/dev/null | tail -1)
  echo "$l" | sed 's/|/／/g' | cut -c1-160
}

step() {
  local no="$1" name="$2" limit="$3" dir="$4"; shift 4
  STEP_WRITE_ERR=0
  want "$name" || return 0
  local log="$OUT/$no-$name.log" t=$(date +%s)
  say "▶ $no ${name}（$(date +%H:%M:%S)）"
  if [ "$(type -t "$1")" = function ]; then (cd "$dir" && timeout "$limit" bash -c '"$@"' accept-gate "$@") >"$log" 2>&1 &
  else (cd "$dir" && timeout "$limit" "$@") >"$log" 2>&1 & fi
  wait $!
  local code=$? used=$(( $(date +%s) - t ))
  local res="过" b=0
  if [ "$code" -ne 0 ]; then
    res="没过（退出码 ${code}）"; b=1
    [ "$code" -eq 124 ] && res="超时（$limit 秒）"
  elif [ ! -f "$log" ]; then
    res="没过（日志文件缺失）"; b=1; code=1
  fi
  local ll row; ll="$(lastline "$log")"
  say "  [$no $name] ${res}，$((used/60)) 分 $((used%60)) 秒：$ll"
  row=$(printf '| %s | %s | %s | %d 分 %d 秒 | %s | `%s-%s.log` |' "$no" "$name" "$res" "$((used/60))" "$((used%60))" "$ll" "$no" "$name")
  if ! accept_write_gate_state "$STATE" "$no" "$b" "$row"; then
    STEP_WRITE_ERR=1
    [ $code -eq 0 ] && code=1
  fi
  return $code
}
skip() {
  want "$2" || return 0
  say "· $1 $2：$3"
  local row
  row=$(printf '| %s | %s | %s | – | – | – |' "$1" "$2" "$3")
  accept_write_gate_state "$STATE" "$1" 0 "$row"
}
fail_gate() {
  want "$2" || return 0
  say "✗ $1 $2：$3"
  local row
  row=$(printf '| %s | %s | %s | – | – | – |' "$1" "$2" "$3")
  accept_write_gate_state "$STATE" "$1" 1 "$row"
}

iso="$OUT/00-隔离检查.log"
(
  echo "== 开发版：只用 target/UI/debug 下的调试版（标识自动加 .dev+数据目录指纹，单实例、数据目录都跟装好的分开）"
  for b in "$APP"; do
    [ -f "$b" ] || { echo "还没编：${b}（编软件那一关会编）"; continue; }
    LC_ALL=C grep -aqF YUNXIN_DEBUG_JS "$b" || { echo "坏：$b 不是开发版（没有开发口子），可能是正式包，不能拿来测"; exit 3; }
    echo "好：$b 是开发版"
  done
  echo "== 每个真软件脚本都换了 HOME 和数据目录"
  for f in app/ui/scripts/real-check.mjs app/ui/src/talk/real-app/run.mjs app/ui/src/editor/timeline/real-app/run.mjs app/ui/src/editor/props/real-app/run.mjs tests-e2e/src/app.rs; do
    [ -f "$R/$f" ] || { echo "（没有 ${f}）"; continue; }
    grep -q 'HOME' "$R/$f" && grep -q 'YUNXIN_DATA_DIR' "$R/$f" || { echo "坏：$f 没换 HOME / YUNXIN_DATA_DIR"; exit 3; }
    echo "好：$f"
  done
  echo "== 端口没人占（recheck 5191、口播 5192/5893、时间线 5193、属性面板 5196、备用 5197）"
  for p in 5191 5192 5193 5196 5197 5893; do
    lsof -nP -iTCP:$p -sTCP:LISTEN >/dev/null 2>&1 && { echo "坏：$p 有人在用"; lsof -nP -iTCP:$p -sTCP:LISTEN; exit 3; }
    echo "好：$p 空着"
  done
  echo "== 全程 YUNXIN_QUIET_START=${YUNXIN_QUIET_START}，YUNXIN_FAKE_MIC=$YUNXIN_FAKE_MIC"
) >"$iso" 2>&1
if [ $? -ne 0 ]; then
  cat "$iso"; echo "隔离没查过，一关都没跑。证据：$iso"; exit 3
fi
say "隔离查过了（${iso}）"
accept_tree_state() {
  git -C "$R" rev-parse --is-inside-work-tree >/dev/null 2>&1 || return 1
  git -C "$R" -c core.quotePath=false status --porcelain=v1 --untracked-files=all -z | tr '\0' '\n' | cut -c4- | while IFS= read -r f; do
    [ -n "$f" ] || continue
    if [ -f "$R/$f" ]; then printf '%s  %s\n' "$(shasum "$R/$f" | cut -d' ' -f1)" "$f"; else printf '没了  %s\n' "$f"; fi
  done | sort
}
TREE_OK=0; accept_tree_state >"$STATE/tree.before" 2>/dev/null && TREE_OK=1
step 01 check-all 1800 "$R" ./check-all.sh

newgates() {
  local NEWGATES=(
  "== core：字段表、操作表没过期"
  "crates/core|--test fields --test ops_manifest||"
  "== engine：功能输入表、入口照输入写法挡、界面录下的输入和模板对话框的一键成片在真 Session::run 上重放"
  "crates/engine|--lib|inputs|"
  "crates/engine|--test inputs||1"
  "== engine：踩过点的音乐切开以后再踩，两半各换各的、用户的标记不动（第四轮复核 N4）"
  "crates/engine|--test features|踩点|"
  "== 外壳：界面传进来的结构体（导出 options、播放器 rect）、设置补丁，写错的字段、认不出的选项值（码率档、编码、自定义模型配置）报错"
  "app/src-tauri|--lib|settings options_refuse ui_options|"
  "== templates：填素材、改字，写错的字段名报错"
  "crates/templates|--test fill||"
  "== migrate：迁移写的都合 core 的字段表、都画得出；换算的值对不对（CSS 滤镜、位置大小真画了跟 CSS 比，美颜、绿幕、倍速、音量查数）（已知没过的单列）"
  "crates/migrate|--test manifest --test values||1"
  "== 调色台：HSL、曲线、色轮跟现版的数学和预览对、画得出，旧草稿的带过来"
  "crates/render|--test grading --test colour_tools||"
  "crates/migrate|--test grade||"
  "== 声音（第四波 F2）：人声增强量频谱和响度、进混音能撤销、试听不改草稿、画面等配音、克隆声音对着假程序"
  "crates/audio|--test enhance||1"
  "crates/ai|--test local_tts||"
  "crates/engine|--test sound||1"
  "== 导入 PDF / PPT（第六波 H3）：页数、像素大小、不是空白、页的顺序、转过的页、再导不重画、按页上主轨一步撤销、停了不留半截、PPT 有字的让导出 PDF；外壳命令和拖进来；导出画面（挑帧照现版、PPT 零件跟现版一字不差、导出的 PPT / PDF 再导回来对得上）"
  "crates/engine|--test docs --test slides||"
  "crates/engine|--lib|docs:: slides::|"
  "app/src-tauri|--lib|docs_import|"
  "== 导出别的剪辑软件的工程（第六波 H2）：跟现版写的 XML / FCPXML / OTIO 逐项比、入出点在 23.976/25/30/60 帧一帧不差、OTIO 读回来量、带不过去的进报告、不覆盖；功能和外壳命令"
  "crates/interchange|||"
  "crates/engine|--test nle||"
  "app/src-tauri|--lib|interchange|"
  "== 透明视频、120 帧、复合片段的声音（第六波 H4）：ProRes 4444 / HEVC 带透明 / VP9 读回 RGBA 背景全透、主体不透、字边软边去预乘不发暗、有声音；120 帧不重帧、30 帧素材每帧停 4 帧、29.97 对；复合片段（放进来的时间线）混出来跟没打包一样；外壳的透明选项"
  "crates/export|--test alpha_fps --test compound_audio||"
  "app/src-tauri|--lib|alpha_and_high_rates|"
  "== 美颜补到 19 项（第六波 H8）：478 点模型包离线装、关键点去抖跟得上嘴、每一项从草稿 JSON 画到像素（该变的地方按方向变、脸外不动）、大眼后亮眼跟着眼睛走、对比开关、旧的 5 点文件照旧、视频帧；识别人脸、缺模型的说法；迁移 19 项全带"
  "crates/models|--test face_mesh||"
  "crates/vision|--lib|face::|"
  "crates/render|--lib|face|"
  "crates/render|--test face_beauty||"
  "crates/engine|--test reshape||"
  "crates/migrate|--lib|style|"
  "== MCP（A15）：fields.json 每条属性（多层路径）经 jianji_timeline 真改上、自带智能体同一套；声明成文件的参数（core files / ops 的片段素材、engine x-file）出草稿的照样拦，属性路径不当文件"
  "crates/mcp|--features agent --test files --test mcp||"
  "== 第八波：重选时画面动画留在片段原处、音量表区分左右、运动模糊按导出帧率画、截原画面与只读节拍"
  "crates/core|--test slip||"
  "app/src-tauri|--lib|meters::|"
  "crates/export|--test delivery|motion_blur_follows_the_export_rate|"
  "crates/engine|--test pic_frame_beats||"
  "== 打码分屏（第八波续）：分屏导出逐帧复查不再一帧帧重量、紧挨着缝的漏脸照拦；分屏按人脸取景（脸在格子中间、不被缝切到）"
  "crates/engine|--lib|split_line_face_|"
  "crates/engine|--test mosaic_outlets|split_line_face_|"
  "crates/engine|--test picture_beat|分屏按脸取景_|"
  "== 导出失败重试与续传、mkv 声音比画面长、老草稿超范围样式、整页大图 PPT、导入不覆盖同名文件、封面打码原图、电话识别、重新链接重名、协作目录清理、发布文案和查错字的隐私过滤、mkv 画面长度是量到的还是猜的、素材后半段缺失时导出要报错、跨盘和不支持硬链接时的导入、同一块盘上带禁止删除规则的素材导入不留垃圾、临时名字被占时不卡死"
  "crates/core|--test timelines|old_draft_with_out_of_range_styles saved_undo_history_with_out_of_range_styles|"
  "crates/migrate|--test values|out_of_range_font_weight|"
  "crates/media|--test media|matroska_video_end video_end_counts_as_guessed_only_without_stream_length_or_tag|"
  "crates/media|--lib|duration_tags_are_end_times video_end_is_guessed_only_when_the_stream_gives_no_length|"
  "crates/export|--test project_more|matroska_with_audio_longer footage_missing_its_second_half_fails_the_export_instead_of_freezing|"
  "crates/export|--lib|seeking_far_past_the_last_frame_keeps_only_that_frame|"
  "crates/export|--test encoder_retry||"
  "crates/engine|--test docs|整页大图|"
  "crates/engine|--test import_copy --test cover_design||"
  "crates/engine|--lib|place_copy_moves_the_temp_copy_when_hard_links_are_unsupported place_copy_keeps_an_existing_file_and_the_temp_copy_when_hard_links_are_unsupported other_volume_is_true_across_devices_and_false_within_one place_copy_fails_without_reporting_a_name_clash_when_the_temp_name_is_taken place_copy_moves_a_copy_that_took_a_no_delete_rule_when_hard_links_are_unsupported|"
  "crates/ai|--lib|原话里点号和长横线|"
  "app/src-tauri|--lib|relink:: mep writing::|"
  )
  newgates_run "${NEWGATES[@]}"
}
newgates_passed() {
  awk '/^successes:$/{buf="";col=1;next} /^failures:$/{buf="";col=0;next} /^---- /{buf="";next} /^test result/{printf "%s",buf;buf="";col=0;next} col && /^    [^ ]/{sub(/^    /,"");buf=buf $0 "\n"}' "$1" | sort -u
}
checked_cargo_test() {
  local result rc=0
  result=$(cargo test -q "$@" 2>&1) || rc=$?
  printf '%s\n' "$result"
  [ "$rc" -eq 0 ] || return "$rc"
  if grep -Eq '^test result: FAILED| [1-9][0-9]* failed;' <<<"$result"; then
    echo "坏  $PWD $*：存在失败的测试"
    return 1
  fi
  grep -Eq '^test result: ok\. [1-9][0-9]* passed; 0 failed;' <<<"$result" || { echo "坏  $PWD $*：没有通过的测试"; return 1; }
}
newgates_feats() {
  {
    [ -f Cargo.toml ] && awk '/^\[\[test\]\]/{t=1;next} /^\[/{t=0} t && /required-features/' Cargo.toml | rg -o '"[^"]+"'
    [ -d tests ] && rg -oI --no-messages 'cfg\((all\()?(test, *)?feature *= *"[^"]+"' tests -g '*.rs' | rg -o '"[^"]+"'
    [ -d src ] && rg -oI --no-messages 'cfg\(all\(test, *feature *= *"[^"]+"' src -g '*.rs' | rg -o '"[^"]+"'
  } 2>/dev/null | tr -d '"' | sort -u | paste -sd, -
}
slow_model_exports() {
  local x d
  x=""
  for d in "$SLOW_STORE/packs/face-yunet"/*/; do [ -d "$d" ] && { x="$d"; break; }; done
  [ -n "$x" ] && export YUNXIN_FACE_MODEL="${x}face_detection_yunet_2023mar.onnx"
  x=""
  for d in "$SLOW_STORE/packs/face-mesh-478"/*/; do [ -d "$d" ] && { x="$d"; break; }; done
  [ -n "$x" ] && export YUNXIN_FACE_MESH_MODEL="${x}face_mesh_478.onnx"
  x=""
  for d in "$SLOW_STORE/packs/matting-modnet"/*/; do [ -d "$d" ] && { x="$d"; break; }; done
  [ -n "$x" ] && export YUNXIN_MATTING_MODEL="${x}portrait.onnx"
  x=""
  for d in "$SLOW_STORE/packs/vocal-split-spleeter"/*/; do [ -d "$d" ] && { x="$d"; break; }; done
  [ -n "$x" ] && export YUNXIN_SEPARATION_DIR="${x%/}"
  export YX_MODELS_STORE="$SLOW_STORE"
}
newgates_run() {
  local bad=0 full="$OUT/12-全部输出" item dir sel filt cap log feat names ign want miss n
  local seen=0 ran=0 sub sub_want sub_n zero_filts list_rc item_bad passed_list
  local filts=() subs=()
  slow_model_exports
  for item in "$@"; do
    case "$item" in "== "*) echo "$item"; continue ;; esac
    IFS='|' read -r dir sel filt cap <<<"$item"
    filts=()
    if [ -n "$filt" ]; then
      read -r -a filts <<<"$filt"
      subs=("${filts[@]}")
    else
      subs=("")
    fi
    log="$full/${dir//\//_}.log"
    if [ -s "$log" ] && [ -f "$full/${dir//\//_}.features" ]; then
      seen=$((seen+1))
      feat=$(cat "$full/${dir//\//_}.features")
      passed_list=$(newgates_passed "$log")
      want=""
      zero_filts=""
      list_rc=0
      for sub in "${subs[@]}"; do
      # shellcheck disable=SC2086
      names=$(cd "$dir" && cargo test -q ${feat:+--features "$feat"} $sel -- --list ${sub:+"$sub"} 2>/dev/null) || { list_rc=1; break; }
      # shellcheck disable=SC2086
      ign=$(cd "$dir" && cargo test -q ${feat:+--features "$feat"} $sel -- --list --ignored ${sub:+"$sub"} 2>/dev/null) || { list_rc=2; break; }
      ign=$(printf '%s\n' "$ign" | sed -n 's/: test$//p' | sort -u)
      sub_want=$(printf '%s\n' "$names" | sed -n 's/: test$//p' | sort -u | comm -23 - <(printf '%s\n' "$ign" | sed '/^$/d'))
      sub_n=$(printf '%s\n' "$sub_want" | sed '/^$/d' | wc -l | tr -d ' ')
      if [ "$sub_n" -eq 0 ]; then
        zero_filts="${zero_filts:+$zero_filts }${sub:-全部}"
      else
        want="${want}${sub_want}"$'\n'
      fi
      done
      if [ "$list_rc" -eq 1 ]; then echo "坏  $dir $sel ${filt}：列不出测试名（编不过？）"; bad=$((bad+1)); continue; fi
      if [ "$list_rc" -ne 0 ]; then echo "坏  $dir $sel ${filt}：列不出忽略的测试名"; bad=$((bad+1)); continue; fi
      if [ -n "$zero_filts" ]; then
        if [ "${#filts[@]}" -le 1 ]; then
          echo "坏  $dir $sel ${filt}：一个测试都没列出来（过滤写错了？）"
        else
          echo "坏  $dir $sel ${filt}：子过滤词未命中非忽略测试（${zero_filts}）"
        fi
        bad=$((bad+1))
        continue
      fi
      want=$(printf '%s\n' "$want" | sed '/^$/d' | sort -u)
      n=$(printf '%s\n' "$want" | sed '/^$/d' | wc -l | tr -d ' ')
      miss=$(printf '%s\n' "$want" | sed '/^$/d' | comm -23 - <(printf '%s\n' "$passed_list" | sed '/^$/d'))
      if [ -n "$miss" ]; then
        echo "坏  $dir $sel ${filt}：$n 条里这些不在 12 的「过了」名单里（没过或没跑）：$(printf '%s' "$miss" | tr '\n' ' ')"; bad=$((bad+1))
      else
        echo "好  $dir $sel ${filt}：$n 条都在 12 里跑过、过了（12 带的 feature：${feat:-无}）"
      fi
    else
      ran=$((ran+1))
      feat=$(cd "$dir" && newgates_feats)
      item_bad=0
      for sub in "${subs[@]}"; do
      # shellcheck disable=SC2086
      (cd "$dir" && checked_cargo_test ${feat:+--features "$feat"} $sel -- ${sub:+"$sub"} ${cap:+--nocapture}) || item_bad=1
      done
      [ "$item_bad" -eq 0 ] || bad=$((bad+1))
    fi
  done
  echo "（对 12 的结果核对 $seen 项、自己跑 $ran 项）"
  echo "新关卡坏了 $bad 处"; return $bad
}
export -f newgates newgates_run newgates_passed newgates_feats slow_model_exports checked_cargo_test

snapshot_programs() {
  local src dst
  mkdir -p "$YX_ACCEPT_TARGET/debug" || return 1
  for src in "$@"; do
    dst="$YX_ACCEPT_TARGET/debug/${src##*/}"
    [ ! -e "$dst" ] && [ ! -L "$dst" ] || { echo "验收副本已存在：$dst"; return 1; }
    [ -f "$src" ] && [ -x "$src" ] && [ ! -L "$src" ] || { echo "缺少可执行程序：$src"; return 1; }
    cp -cp "$src" "$dst" 2>/dev/null || cp -p "$src" "$dst" || return 1
    [ -x "$dst" ] && cmp -s "$src" "$dst" || { echo "验收副本与原程序不符：$src"; return 1; }
    if [ "$src" = "$APP" ]; then
      LC_ALL=C grep -aqF YUNXIN_DEBUG_JS "$dst" || { echo "验收副本不是开发版：$src"; return 1; }
    fi
    shasum -a 256 "$dst" || return 1
  done
}

check_shots() {
  LC_ALL=C grep -aqF debug_snapshot "$1" || { echo "自用版开发程序缺少 debug_snapshot，请先跑 编软件"; return 1; }
}

build() {
  local bad=0
  [ -n "$YX_ACCEPT_VERSION" ] || { echo "读不到桌面程序版本"; return 1; }
  echo "== 自用版（带 shots，e2e 要）"
  (cd app/src-tauri && cargo build --features shots && snapshot_programs "$APP" "$CARGO_TARGET_DIR"/debug/{ffmpeg,ffprobe} && check_shots "$YX_ACCEPT_TARGET/debug/yunxin-jianji-rs") || bad=$((bad+1))
  echo "== yunxin-mcp"
  (cd crates/mcp && cargo build --bin yunxin-mcp && snapshot_programs "$CARGO_TARGET_DIR/debug/yunxin-mcp") || bad=$((bad+1))
  echo "== 界面类型检查"; (cd app/ui && ./node_modules/.bin/tsc -b) || bad=$((bad+1))
  echo "== 界面 dist（e2e 用）"; (cd app/ui && npx --no-install vite build) || bad=$((bad+1))
  for b in "$YX_ACCEPT_TARGET/debug/yunxin-jianji-rs"; do [ -f "$b" ] && echo "$(basename "$b")：$(stat -f '%Sm' "$b")，待验版本 $YX_ACCEPT_VERSION"; done
  echo "编软件坏了 $bad 处"; return $bad
}

slow_models() {
  local vision="${YX_E2E_VISION:-$YX_E2E_MODELS/vision}" cache id src marker links
  mkdir "$SLOW_STORE" && mkdir "$SLOW_STORE/packs" || return 1
  [ ! -L "$R/tests-e2e" ] || { echo "测试目录不能是符号链接" >&2; return 1; }
  for cache in "$R/target/slow-models" "$YX_E2E_MODELS"; do
    [ ! -L "$cache" ] && [ ! -L "$cache/packs" ] || { echo "模型缓存不能是符号链接：$cache" >&2; return 1; }
    for id in asr-runtime-macos vocal-split-spleeter face-yunet matting-modnet face-mesh-478; do
      src="$cache/packs/$id"
      [ -d "$src" ] || [ -L "$src" ] || continue
      links=$(find "$src" -type l -print) || return 1
      [ -z "$links" ] || { echo "模型包含符号链接：$src" >&2; return 1; }
      [ ! -e "$SLOW_STORE/packs/$id" ] || continue
      for marker in "$src"/*/.installed.json; do
        [ -f "$marker" ] || continue
        mkdir -p "$SLOW_STORE/packs/$id" || return 1
        cp -cRP "${marker%/*}" "$SLOW_STORE/packs/$id/" || return 1
      done
    done
  done
  links=$(find "$SLOW_STORE" -type l -print) || return 1
  [ -z "$links" ] || { echo "隔离模型库含符号链接" >&2; return 1; }
  have() { ls "$SLOW_STORE/packs/$1"/*/.installed.json >/dev/null 2>&1; }
  inst() { local id=$1; shift; have "$id" && return 0; for f in "$@"; do [ -f "$f" ] || return 0; done
    (cd "$R/crates/models" && cargo run -q --example install_local -- "$SLOW_STORE" "$id" "$@") >&2; }
  inst matting-modnet "$vision/portrait.onnx" "$vision/licenses/MODNet-LICENSE.txt" || return 1
  inst face-mesh-478 "${YX_MESH_MODEL:-$R/crates/vision/tools/tflite2onnx/face_mesh_478.onnx}" "${YX_MESH_LICENSE:-$vision/licenses/MediaPipe-LICENSE.txt}" || return 1
  for id in asr-runtime-macos vocal-split-spleeter face-yunet matting-modnet face-mesh-478; do have "$id" || echo "$id"; done
}
heavy() {
  local bad=0
  echo "== engine：界面发的重功能真跑（打码、抠像、美型、防抖补帧、人声分离）"
  export YX_MODELS_STORE="$SLOW_STORE"
  (cd crates/engine && checked_cargo_test --test inputs 界面发的重功能 -- --ignored --nocapture) || bad=$((bad+1))
  echo "== 外壳：批量成片的配音和报价同步、预览不建草稿"
  (cd app/src-tauri && checked_cargo_test --lib batch:: -- --ignored --nocapture) || bad=$((bad+1))
  echo "重功能坏了 $bad 处"; return $bad
}
alltests() {
  slow_model_exports
  export CHECK_ALL_FULL="$OUT/12-全部输出"
  mkdir -p "$CHECK_ALL_FULL"
  echo "== 模型（隔离库 ${SLOW_STORE}）：人脸 ${YUNXIN_FACE_MODEL:-没装}；478 点 ${YUNXIN_FACE_MESH_MODEL:-没装}；抠像 ${YUNXIN_MATTING_MODEL:-没装}；人声分离 ${YUNXIN_SEPARATION_DIR:-没装}"
  ./check-all.sh test
}
pack() {
  local out="$OUT/13-自用版打包.结果页.txt" bad=0 x
  timeout 3600 ./app/打包-自用版.sh | tee "$out"; local code=${PIPESTATUS[0]}
  for x in 编译打包 名字 标识 版本 深链协议 包内运行库 同队签名 运行库许可证 签名 麦克风授权 麦克风那句话 里面的程序 开发口子 网页安全策略 安装包大小; do
    grep -q "^  对    ${x}：" "$out" || { echo "结果页上「${x}」不是「对」"; bad=$((bad+1)); }
  done
  local version
  version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' app/src-tauri/Cargo.toml | head -1)
  if [ -z "$version" ] || ! LC_ALL=C grep -Fxq "  对    版本：${version}（tauri.conf.json 是 ${version}）" "$out"; then
    echo "打包核验版本与本次代码版本 $version 不一致"; bad=$((bad+1))
  fi
  grep -q '^  不对' "$out" && { echo "结果页上有「不对」"; bad=$((bad+1)); }
  grep -q '结论：全对' "$out" || bad=$((bad+1))
  x=$(sed -n 's/^  对    安装包大小：\([0-9][0-9.]*\) MiB（≤ 250 MiB）$/\1/p' "$out" | head -1)
  if ! [[ "$x" =~ ^[0-9]+([.][0-9]+)?$ ]] || ! awk -v m="$x" 'BEGIN { exit !(m > 0) }'; then echo "结果页没写有效包大小"; bad=$((bad+1))
  elif awk -v m="$x" 'BEGIN { exit !(m > 250) }'; then echo "安装包 ${x} MB，超过 250 MB"; bad=$((bad+1))
  else echo "安装包 ${x} MB（≤250）"; fi
  echo "自用版打包：脚本退出码 ${code}，结果页对不上 $bad 处"
  [ "$code" = 0 ] && [ $bad = 0 ]
}

e2e_gate() {
  local report="$OUT/e2e-report.txt" code left
  check_shots "$APP" || return 1
  YX_E2E_WORK="$E2E_WORK/work" YX_E2E_REPORT="$report" ./run.sh all; code=$?
  [ -s "$report" ] || { echo "e2e 没写报告"; return 1; }
  awk '
    /^\[通过\] / { p++ }
    /^\[失败\] / { f++ }
    /^\[待接\] / { w++ }
    END { exit !(p+f > 0 && $0 == sprintf("合计：通过 %d，失败 %d，待接 %d", p, f, w)) }
  ' "$report" || { echo "e2e 报告不完整或合计与记录不符"; return 1; }
  if [ "$code" -eq 0 ] && grep -q '^\[失败\] ' "$report"; then code=1; fi
  if [ "$PACK" = 1 ] && { grep -q '^\[待接\] 11 安装包' "$report" || [ "$(grep -c '^\[通过\] 11 安装包 ≤ 250 MB（' "$report")" != 1 ]; }; then
    echo "本次打包结果还没有在真软件验收中核实"
    return 1
  fi
  left=$(grep '^\[待接\]' "$report" 2>/dev/null | grep -Ev '^\[待接\] 11 安装包 ≤ 250 MB（[0-9.]+s）：(安装包是旧包（|没有安装包 )' | { if [ "${YX_E2E_SKIP_HEAVY:-}" = 1 ]; then grep -v '缺模型（跳过重功能）'; else cat; fi; })
  if [ -n "$left" ]; then
    echo "待接里不认的 $(printf '%s\n' "$left" | wc -l | tr -d ' ') 条（只认：跳过重功能时缺模型、安装包缺失或过期）："; printf '%s\n' "$left" | sed 's/^/  /'
    [ "$code" -eq 0 ] && code=1
  fi
  return $code
}

custom_api() {
  checked_cargo_test --test against_mock && checked_cargo_test --test props_ai_net
}

export -f build slow_models heavy alltests pack e2e_gate snapshot_programs check_shots custom_api
export YX_ACCEPT_TARGET="$STATE"

OLD=""; FRESH=0; BUILD_FAILED=0
if want 编软件; then
  YX_ACCEPT_VERSION=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$R/app/src-tauri/Cargo.toml" | head -1)
  export YX_ACCEPT_VERSION
  if step 04 编软件 3600 "$R" build; then FRESH=1; else BUILD_FAILED=1; fi
fi
HAVE_APP=0
if [ "$FRESH" = 0 ] && [ "$BUILD_FAILED" = 0 ]; then
  programs=()
  if [ -f "$APP" ] && { want 外框-self || want 口播真软件 || want 时间线真软件 || want 属性面板真软件 || want e2e-all; }; then
    OLD="自用版 $(stat -f '%Sm' "$APP")"
    programs+=("$APP")
  fi
  if [ "${#programs[@]}" -gt 0 ]; then
    if want 外框-self || want e2e-all; then programs+=("$CARGO_TARGET_DIR/debug/yunxin-mcp"); fi
    snapshot_programs "${programs[@]}" "$CARGO_TARGET_DIR"/debug/{ffmpeg,ffprobe} >>"$iso" 2>&1 || { cat "$iso"; exit 3; }
  fi
fi
APP="$YX_ACCEPT_TARGET/debug/yunxin-jianji-rs"
if [ "$BUILD_FAILED" = 0 ]; then
  [ -x "$APP" ] && HAVE_APP=1
fi

MISS=""
if [ "$HEAVY" = 1 ] || want 各模块测试 || want 新关卡; then
  SLOW_STORE="$STATE/slow-models"
  export YX_E2E_FACE_MODEL="$SLOW_STORE/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx"
  export YX_FACE_MODEL="$YX_E2E_FACE_MODEL"
  sm_out=$(slow_models 2>>"$OUT/00-过程.log") || { echo "模型隔离准备失败，验收已停止：$OUT/00-过程.log" >&2; exit 3; }
  MISS=$(printf '%s' "$sm_out" | tr '\n' ' ' | sed 's/^ *//; s/ *$//')
fi
if [ "$HAVE_APP" = 1 ] && want e2e-all; then
  E2E_WORK=$(mktemp -d "${TMPDIR:-/tmp}/yunxin-accept-e2e.XXXXXX") || exit 2
  export E2E_WORK
fi

(
  trap - EXIT INT TERM
  track_err=0
  LOG_WRITE_ERR=0
  step 12 各模块测试 7200 "$R" alltests; [ "$STEP_WRITE_ERR" -ne 0 ] && track_err=1
  step 02 新关卡 3600 "$R" newgates; [ "$STEP_WRITE_ERR" -ne 0 ] && track_err=1
  if [ "$HEAVY" = 1 ]; then
    if [ -z "$MISS" ]; then
      step 11 重功能 5400 "$R" heavy; [ "$STEP_WRITE_ERR" -ne 0 ] && track_err=1
    else
      say "!!! 没过：没装模型（缺 ${MISS}）——重功能一项都没真跑（要跳过就带 --不跑重功能）"
      row=$(printf '| 11 | 重功能 | **没过：没装模型（缺 %s）** | – | – | – |' "$MISS")
      accept_write_gate_state "$STATE" 11 1 "$row" || track_err=1
    fi
  else
    row=$(printf '| 11 | 重功能 | 没跑（%s；e2e 缺模型记待接） | – | – | – |' "$( [ "$LIGHT" = 1 ] && echo '带了 --不跑重功能' || echo '点名时没点它')")
    accept_write_gate_state "$STATE" 11 0 "$row" || track_err=1
  fi
  [ "$LOG_WRITE_ERR" -ne 0 ] && track_err=1
  exit "$track_err"
) &
PID_RUST=$!

(
  trap - EXIT INT TERM
  track_err=0
  LOG_WRITE_ERR=0
  want 各模块测试 && sleep 18
  if [ "$PACK" = 1 ]; then
    step 13 自用版打包 3600 "$R" pack; [ "$STEP_WRITE_ERR" -ne 0 ] && track_err=1
  else
    row=$(printf '| 13 | 自用版打包 | 没跑（%s） | – | – | – |' "$( [ "$LIGHT" = 1 ] && echo '带了 --不跑重功能' || echo '点名时没点它')")
    accept_write_gate_state "$STATE" 13 0 "$row" || track_err=1
  fi
  if [ "$HAVE_APP" = 1 ]; then
    if want e2e-all; then
      step 10 e2e-all 5400 "$R/tests-e2e" e2e_gate; [ "$STEP_WRITE_ERR" -ne 0 ] && track_err=1
    fi
  else
    if [ "$BUILD_FAILED" = 1 ]; then
      skip 10 e2e-all "没跑（软件编不过，旧程序跑出来不算数）" || track_err=1
    else
      fail_gate 10 e2e-all "没过（缺少自用版开发程序，请先跑 编软件）" || track_err=1
    fi
  fi
  step 06 自定义接口 2700 "$R/crates/ai" custom_api; [ "$STEP_WRITE_ERR" -ne 0 ] && track_err=1
  [ "$LOG_WRITE_ERR" -ne 0 ] && track_err=1
  exit "$track_err"
) &
PID_SIDE=$!

(
  trap - EXIT INT TERM
  track_err=0
  LOG_WRITE_ERR=0
  want 各模块测试 && sleep 18
  step 03 recheck 3600 "$R/app/ui/src/editor/harness" env YUNXIN_DEV_PORT=5191 RECHECK_VERIFY=1 ./recheck.sh; [ "$STEP_WRITE_ERR" -ne 0 ] && track_err=1
  [ "$LOG_WRITE_ERR" -ne 0 ] && track_err=1
  exit "$track_err"
) &
PID_UI=$!

if [ "$HAVE_APP" = 1 ]; then
  step 05 外框-self 3600 "$R/app/ui" env BIN="$APP" node scripts/real-check.mjs self
  step 07 口播真软件 2400 "$R/app/ui" env YX_APP="$APP" node src/talk/real-app/run.mjs
  for x in "08 时间线真软件 src/editor/timeline/real-app/run.mjs D3 5193" "09 属性面板真软件 src/editor/props/real-app/run.mjs D5 5196"; do
    set -- $x
    if [ -f "$R/app/ui/$3" ]; then
      step "$1" "$2" 2400 "$R/app/ui" env YX_APP="$APP" YX_PROPS_PORT="$5" YUNXIN_DEV_PORT="$5" node "$3"
    else
      fail_gate "$1" "$2" "没过（缺少真软件脚本：$4 的 $3 不存在）"
    fi
  done
else
  for x in "05 外框-self" "07 口播真软件" "08 时间线真软件" "09 属性面板真软件"; do
    if [ "$BUILD_FAILED" = 1 ]; then
      skip $x "没跑（软件编不过，旧程序跑出来不算数）"
    else
      fail_gate $x "没过（缺少自用版开发程序，请先跑 编软件）"
    fi
  done
fi

RC_RUST=0; wait "$PID_RUST" || RC_RUST=$?
RC_SIDE=0; wait "$PID_SIDE" || RC_SIDE=$?
RC_UI=0; wait "$PID_UI" || RC_UI=$?
[ "$RC_RUST" -ne 0 ] && say "!!! 并行轨道A（12/02/11）异常退出：退出码 ${RC_RUST}"
[ "$RC_SIDE" -ne 0 ] && say "!!! 并行轨道B（13/10/06）异常退出：退出码 ${RC_SIDE}"
[ "$RC_UI" -ne 0 ] && say "!!! 并行轨道C（03）异常退出：退出码 ${RC_UI}"

accept_summarize "$STATE" "$ACCEPT_ONLY" "$LIGHT" "$RC_RUST" "$RC_SIDE" "$RC_UI"
if [ "$TREE_OK" = 1 ] && accept_tree_state >"$STATE/tree.after" 2>/dev/null; then
  touched=$(diff "$STATE/tree.before" "$STATE/tree.after" | sed -n 's/^[<>] [^ ]*  //p' | sort -u)
  if [ -n "$touched" ]; then
    BAD=$((BAD+1))
    SUM_ISSUES="${SUM_ISSUES}- **跑验收改了工作区里的文件**（关卡只该比不该写；跑的时候有人在改也会这样）：$(printf '%s' "$touched" | tr '\n' ' ')"$'\n'
  fi
else
  SUM_ISSUES="${SUM_ISSUES}- 没查跑验收改没改工作区里的文件（不是 git 仓库或 git 用不了）"$'\n'
fi
if [ "$LOG_WRITE_ERR" -ne 0 ]; then
  BAD=$((BAD+1))
  SUM_ISSUES="${SUM_ISSUES}- 过程日志写入失败（00-过程.log）"$'\n'
fi

TOTAL=$(( $(date +%s) - T0 ))
if {
  echo "# 验收 $STAMP"
  echo
  echo "**一共用了 $((TOTAL/60)) 分 $((TOTAL%60)) 秒。没过 $BAD 关。** 全程不出窗口（YUNXIN_QUIET_START=hidden）、假麦克风、不出声；真软件都是隔离的 HOME、数据目录和开发版标识。"
  echo
  echo "| # | 关卡 | 结果 | 用时 | 最后一行 | 原始输出 |"
  echo "|---|---|---|---|---|---|"
  printf "%s" "$ROWS"
  echo
  echo "## 要知道的"
  [ -n "$SUM_ISSUES" ] && printf "%s" "$SUM_ISSUES"
  [ -f "$OUT/01-check-all.log" ] && echo "- check-all 最后一行：$(lastline "$OUT/01-check-all.log")"
  [ -f "$OUT/12-各模块测试.log" ] && grep -h '^测试自己说跳过的' "$OUT/12-各模块测试.log" | sed 's/^/- 各模块测试里/'
  { [ -f "$OUT/02-新关卡.log" ] || [ -d "$OUT/12-全部输出" ]; } && {
    nd=$(grep -rh '^待画' "$OUT/02-新关卡.log" "$OUT/03-recheck.log" "$OUT/12-全部输出" 2>/dev/null | sort -u)
    [ -n "$nd" ] && { echo "- 能写、画面还不画（清单里标着，界面不许出控件）："; echo "$nd" | sed 's/^/  - /'; }
    km=$(grep -rh '^已知没过' "$OUT/02-新关卡.log" "$OUT/03-recheck.log" "$OUT/12-全部输出" 2>/dev/null | sort -u)
    [ -n "$km" ] && { echo "- 已知没过（测试里列着，修好了要从清单拿掉）："; echo "$km" | sed 's/^/  - /'; }
  }
  [ -f "$OUT/e2e-report.txt" ] && echo "- e2e：$(lastline "$OUT/e2e-report.txt")（报告 \`e2e-report.txt\`；抓帧在 ${E2E_WORK}，临时的）"
  grep -h '对照图' "$OUT"/03-recheck.log 2>/dev/null | tail -2 | sed 's/^/- /'
  [ -f "$OUT/04-编软件.log" ] && grep -h 'yunxin-jianji-rs' "$OUT/04-编软件.log" | grep '版本' | sed 's/^/- 程序：/'
  [ -n "$OLD" ] && echo "- **真软件关卡用的不是这次编的程序**（版本未核实）：$OLD"
  if [ -f "$OUT/e2e-report.txt" ]; then
    grep '^\[待接\] 11 安装包 ≤ 250 MB（' "$OUT/e2e-report.txt" | sed 's/^/- e2e 未验证正式包，打包验收见第 13 关。/'
  fi
  echo "- 隔离检查：\`00-隔离检查.log\`；过程：\`00-过程.log\`"
} >"$SUM" && [ -s "$SUM" ]; then
  echo; cat "$SUM"; echo; echo "证据：$OUT"
else
  echo "!!! 写入总结失败：$SUM" >&2
  [ "$BAD" -eq 0 ] && BAD=1
fi
exit $(( BAD > 125 ? 125 : BAD ))
