#!/bin/bash

check_all_rc_valid() {
  case "$1" in
    0|[1-9]|[1-9][0-9]|1[0-9][0-9]|2[0-4][0-9]|25[0-5]) return 0 ;;
    *) return 1 ;;
  esac
}

check_all_is_small_uint() {
  case "$1" in
    0|[1-9]|[1-9][0-9]|[1-9][0-9][0-9]|[1-9][0-9][0-9][0-9]) return 0 ;;
    *) return 1 ;;
  esac
}

check_all_summarize() {
  local work="$1" worker_fail="${2:-0}"
  local i mod out_kind head_line rc_file rc_val rc_valid lines missing_mod=0
  bad=0
  for ((i=0; i<N; i++)); do
    mod="${MODS[$i]}"
    out_kind="missing"
    if [ -f "$work/out/$i" ] && [ -s "$work/out/$i" ]; then
      cat "$work/out/$i" || true
      head_line=""
      IFS= read -r head_line <"$work/out/$i" || [ -n "$head_line" ] || head_line=""
      case "$head_line" in
        "好  ${mod}"|"好  ${mod}（"*"）")
          if printf '%s\n' "$head_line" | grep -Eq '没过 [1-9]'; then
            out_kind="corrupt"
          else
            out_kind="pass"
          fi
          ;;
        "坏  ${mod}"|"坏  ${mod}（"*"）")
          out_kind="fail"
          ;;
        *)
          out_kind="corrupt"
          ;;
      esac
    fi
    rc_file="$work/rc/$i"
    rc_val=""
    rc_valid=0
    if [ -f "$rc_file" ] && [ -s "$rc_file" ]; then
      lines=$(wc -l <"$rc_file" | tr -d ' ') || lines=99
      rc_val=$(cat "$rc_file" 2>/dev/null) || rc_val=""
      if [ "$lines" -le 1 ] && check_all_rc_valid "$rc_val"; then
        rc_valid=1
      fi
    fi
    if [ "$rc_valid" -eq 1 ] && [ "$rc_val" = "0" ] && [ "$out_kind" = "pass" ]; then
      :
    elif [ "$rc_valid" -eq 1 ] && [ "$rc_val" != "0" ] && [ "$out_kind" = "fail" ]; then
      bad=$((bad+1))
    else
      echo "坏  ${mod}（结果缺失、损坏或不一致：out=${out_kind}，rc=${rc_val:-缺}）"
      bad=$((bad+1))
      missing_mod=1
    fi
  done
  if [ "$worker_fail" = "0" ]; then
    :
  elif check_all_is_small_uint "$worker_fail"; then
    if [ "$missing_mod" -eq 0 ]; then
      bad=$((bad+worker_fail))
    fi
  else
    echo "坏  并发工作进程异常状态（${worker_fail:-未知}）"
    bad=$((bad+1))
  fi
  return 0
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0

unset UPDATE UPDATE_GOLDEN YUNXIN_UPDATE_GOLDEN YUNXIN_WRITE_INPUTS YUNXIN_WRITE_FIELDS YUNXIN_WRITE_OPS YX_RECORDING_DIR
R="$(cd "$(dirname "$0")" && pwd)"; mode="${1:-check}"; bad=0
if [ "$#" -gt 1 ] || { [ "$mode" != "check" ] && [ "$mode" != "test" ]; }; then
  echo "坏  不认识的参数：$*（用法：$0 [check|test]）"
  echo "坏了 1 个"
  exit 2
fi
export CARGO_TARGET_DIR="$R/target/UI" CARGO_NET_OFFLINE=true
feats() {
  { [ -f Cargo.toml ] && awk '/^\[\[test\]\]/{t=1;next} /^\[/{t=0} t && /required-features/' Cargo.toml | rg -o '"[^"]+"'
    [ -d tests ] && rg -oI --no-messages 'cfg\((all\()?(test, *)?feature *= *"[^"]+"' tests -g '*.rs' | rg -o '"[^"]+"'
    [ -d src ] && rg -oI --no-messages 'cfg\(all\(test, *feature *= *"[^"]+"' src -g '*.rs' | rg -o '"[^"]+"'; } 2>/dev/null | tr -d '"' | sort -u | paste -sd, -
}
skip_lines() { grep '跳过' | grep -v '^---- ' | grep -v '^    ' | grep -Ev '^[0-9]{4}-[0-9]{2}-[0-9]{2} '; }
one_mod() {
  local d="$1" t f out code used sum skip note
  t=$(date +%s)
  f=$(cd "$R/$d" && feats)
  if [ "$mode" = test ]; then out=$(cd "$R/$d" && cargo test -q ${f:+--features "$f"} -- --show-output 2>&1); else out=$(cd "$R/$d" && cargo check -q --all-targets ${f:+--features "$f"} 2>&1); fi
  code=$?; used=$(( $(date +%s) - t ))
  if [ "$mode" = test ] && [ -n "${CHECK_ALL_FULL:-}" ]; then
    printf '%s\n' "$out" >"$CHECK_ALL_FULL/${d//\//_}.log" && printf '%s\n' "$f" >"$CHECK_ALL_FULL/${d//\//_}.features" || code=1
  fi
  if [ "$mode" = test ]; then
    sum=$(echo "$out" | grep -E '^test result' | sed -E 's/.* ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored.*/\1 \2 \3/' | awk '{p+=$1; f+=$2; i+=$3} END {printf "过 %d、没过 %d、没跑（ignore）%d", p, f, i}')
    if [ "$code" = 0 ] && grep -Eq '^test result: FAILED| [1-9][0-9]* failed;' <<<"$out"; then
      code=1
    fi
    if [ "$code" = 0 ] && ! grep -Eq '^test result: ok\. [1-9][0-9]* passed; 0 failed;' <<<"$out"; then
      code=1
      sum="${sum}，没有通过的测试"
    fi
    skip=$(echo "$out" | skip_lines | grep -c .)
    [ -n "${SKIPF:-}" ] && echo "$skip" >>"$SKIPF"
    note="（$used 秒，$sum$( [ "$skip" -gt 0 ] && echo "，测试自己说跳过 $skip 处" )${f:+，开了 feature $f}）"
  else note="${f:+（开了 feature ${f}）}"; fi
  if [ $code -eq 0 ]; then echo "好  $d$note"; else
    echo "坏  $d$note"
    if [ "$mode" = test ]; then
      { echo "$out" | grep -A1 'panicked at' | grep -v '^--$'; echo "$out" | sed -n '/^failures:$/,/^test result/p' | grep -E '^    [^ ]' | sed 's/^ */没过：/'; echo "$out" | grep -E '^error(\[|:)' -A4 | grep -v 'error: test failed'; } | head -40 | sed 's/^/      /'
    else echo "$out" | grep -E "^error" -A6 | head -24 | sed 's/^/      /'; fi
  fi
  [ "$mode" = test ] && echo "$out" | skip_lines | sort -u | head -8 | sed 's/^/      跳过的：/'
  return $code
}

MODS=()
for d in "$R"/crates/* "$R/app/src-tauri" "$R/tests-e2e"; do
  [ -f "$d/Cargo.toml" ] && MODS+=("${d#"$R/"}")
done
N=${#MODS[@]}
SKIPF=""
if [ "$mode" = test ]; then SKIPF=$(mktemp "${TMPDIR:-/tmp}/yx-check-all-skips.XXXXXX") || exit 2; trap 'rm -f "$SKIPF"' EXIT; fi
if [ "$N" -eq 0 ]; then
  echo "坏  没找到任何 Cargo.toml 模块（${R}）"
  echo "坏了 1 个"
  exit 1
fi

if [ "$mode" = test ] && [ "${YX_TEST_JOBS:-2}" -gt 1 ]; then
  JOBS="${YX_TEST_JOBS:-2}"
  WORK=$(mktemp -d "${TMPDIR:-/tmp}/yx-check-all.XXXXXX") || exit 2
  trap 'rm -rf "$WORK"; rm -f "$SKIPF"' EXIT
  mkdir -p "$WORK/todo" "$WORK/taken" "$WORK/out" "$WORK/rc" || exit 2
  TAURI_IDX=-1
  EXPORT_IDX=-1
  for ((i=0; i<N; i++)); do
    if [ "${MODS[$i]}" = "app/src-tauri" ]; then
      TAURI_IDX=$i
      one_mod "app/src-tauri" >"$WORK/out/$i" 2>&1
      rc=$?
      printf '%s\n' "$rc" >"$WORK/rc/$i.tmp.main" && mv -f "$WORK/rc/$i.tmp.main" "$WORK/rc/$i" || rm -f "$WORK/rc/$i.tmp.main"
    elif [ "${MODS[$i]}" = "crates/export" ]; then
      EXPORT_IDX=$i
    fi
  done
  ORDER=(); USED=" $TAURI_IDX $EXPORT_IDX "
  for pri in crates/engine crates/asr crates/media crates/render crates/interchange crates/draft-out crates/core crates/migrate crates/audio; do
    for ((i=0; i<N; i++)); do
      if [ "${MODS[$i]}" = "$pri" ]; then ORDER+=("$i"); USED="$USED$i "; break; fi
    done
  done
  for ((i=0; i<N; i++)); do
    case "$USED" in *" $i "*) ;; *) ORDER+=("$i") ;; esac
  done
  Q=${#ORDER[@]}
  for ((q=0; q<Q; q++)); do echo "${ORDER[$q]}" >"$WORK/todo/$q" || exit 2; done
  PIDS=()
  for ((w=0; w<JOBS; w++)); do
    (
      trap - EXIT INT TERM
      werr=0
      for ((q=0; q<Q; q++)); do
        mv "$WORK/todo/$q" "$WORK/taken/$q" 2>/dev/null || continue
        idx=$(cat "$WORK/taken/$q") || { werr=1; continue; }
        one_mod "${MODS[$idx]}" >"$WORK/out/$idx" 2>&1
        rc=$?
        printf '%s\n' "$rc" >"$WORK/rc/$idx.tmp.$w" && mv -f "$WORK/rc/$idx.tmp.$w" "$WORK/rc/$idx" || { rm -f "$WORK/rc/$idx.tmp.$w"; werr=1; }
      done
      exit "$werr"
    ) &
    PIDS+=($!)
  done
  worker_fail=0
  for pid in "${PIDS[@]}"; do
    wrc=0
    wait "$pid" || wrc=$?
    if [ "$wrc" -ne 0 ]; then
      echo "坏  并发工作进程异常退出（退出码 ${wrc}）"
      worker_fail=$((worker_fail+1))
    fi
  done
  if [ "$EXPORT_IDX" -ge 0 ]; then
    one_mod "crates/export" >"$WORK/out/$EXPORT_IDX" 2>&1
    rc=$?
    printf '%s\n' "$rc" >"$WORK/rc/$EXPORT_IDX.tmp.main" && mv -f "$WORK/rc/$EXPORT_IDX.tmp.main" "$WORK/rc/$EXPORT_IDX" || rm -f "$WORK/rc/$EXPORT_IDX.tmp.main"
  fi
  check_all_summarize "$WORK" "$worker_fail"
else
  for ((i=0; i<N; i++)); do
    one_mod "${MODS[$i]}" || bad=$((bad+1))
  done
fi
[ "$mode" = test ] && echo "测试自己说跳过的（算在「过」里，什么都没测）：一共 $(awk '{s+=$1} END {print s+0}' "$SKIPF" 2>/dev/null) 处，见上面各行「跳过的」"
[ "$mode" = test ] && echo "（跑了每个模块自己的 cargo test；界面关卡、真软件、e2e 不在这里）" || echo "（只查编不编得过，没跑测试；全部关卡：./accept.sh）"
echo "坏了 $bad 个"; exit $(( bad > 125 ? 125 : bad ))
