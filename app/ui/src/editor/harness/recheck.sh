#!/bin/bash
set -euo pipefail
unset UPDATE UPDATE_GOLDEN YUNXIN_UPDATE_GOLDEN YUNXIN_WRITE_INPUTS YUNXIN_WRITE_FIELDS YUNXIN_WRITE_OPS YX_RECORDING_DIR
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="$(cd ../../../../.. && pwd)/target/UI" CARGO_NET_OFFLINE=true
REC=(payloads.json controls.json timeline-ops.json pixels.json features.json template-dialog.json templates.json)
recording_state() {
  local f
  for f in "${REC[@]}"; do
    if [ -L "contract/$f" ]; then return 1
    elif [ -e "contract/$f" ]; then shasum "contract/$f" || return 1
    else echo "缺 $f"; fi
  done
}
case "${RECHECK_VERIFY:-0}" in 0|1) ;; *) echo "RECHECK_VERIFY 只能是 0 或 1"; exit 2 ;; esac
if [ "${RECHECK_VERIFY:-0}" = 1 ]; then
  echo "① 合同、生成的文件没过期，进了 git 的录像是这一版界面录的（只比不写）"
  (cd contract && cargo test -q --test contract -- generated_files_are_current recordings_are_from_this_ui && cargo test -q --test shell && cargo test -q --test templates template_items)
  trap 'exit 143' TERM; trap 'exit 130' INT; trap 'exit 129' HUP
else
  before=$(recording_state)
  echo "① 生成合同"; (cd contract && UPDATE=1 cargo test -q --test contract generated_files_are_current && UPDATE=1 cargo test -q --test shell && UPDATE=1 cargo test -q --test templates template_items)
fi
echo "② 合同规则、调用对真表"; node --test contract.test.ts calls.test.ts; ./node_modules/.bin/tsc --noEmit -p .
echo "② 界面纯函数自检（npm test：快捷键方案、曲线、口播、素材……各层子文件夹的 *.test.ts）"; (cd ../../.. && npm test --silent)
YX_RECORDING_DIR=$(mktemp -d "${TMPDIR:-/tmp}/yx-recheck-rec.XXXXXX")
trap 'rm -rf "$YX_RECORDING_DIR"' EXIT
export YX_RECORDING_DIR
echo "③ 重录并查播放器"; npx --no-install playwright test contract timeline-b3 pixels features template-dialog player-m3 --reporter=line
echo "③ 模板对话框点出来的 fill 走 opsToAdd"; node --test templates.test.ts
echo "③ 英文界面走一遍（第六波 I4：分割、加字改字、拉滑块、功能按钮按 test id 找，不靠中文；英文界面上没剩中文）"; npx --no-install playwright test i18n --reporter=line
echo "③ 其余样机测试（时间线拖放和编辑、原生预览、接口 v1.6/v1.7、AI 演播动画、模板取景藏层和字体选择器、模板对话框的视频起点、双指缩放、工作室防丢、没填 Key 的对话；shots、k2-shots 只出图不在这里）"
npx --no-install playwright test edit.spec native.spec v16.spec v17.spec live-flights g2-pickers g2-dialog pinch-zoom studio-leave studio-writing chat-key studio-jobs highlights-install --reporter=line
bad=0
echo "④ 真 core 重放、看画面、字段真画了没有、每个滑块拉到头画面变够、模板"; (cd contract && cargo test -q --no-fail-fast -- --nocapture) || bad=$((bad+1))
echo "⑤ 功能输入、模板对话框的一键成片在真 engine 上重放"; (cd ../../../../../crates/engine && cargo test -q --test inputs -- --nocapture) || bad=$((bad+1))
[ $bad = 0 ] || { echo "没过 $bad 步（④ 真 core / 画面 / 模板，⑤ engine）"; exit 1; }
for f in "${REC[@]}"; do [ -s "$YX_RECORDING_DIR/$f" ] || { echo "缺少录像 $f"; exit 1; }; done
if [ "${RECHECK_VERIFY:-0}" != 1 ]; then
  after=$(recording_state)
  [ "$before" = "$after" ] || { echo "录像已被其他任务修改，本次不覆盖"; exit 1; }
  for f in "${REC[@]}"; do mv "$YX_RECORDING_DIR/$f" "contract/$f"; done
fi
echo "全过"
