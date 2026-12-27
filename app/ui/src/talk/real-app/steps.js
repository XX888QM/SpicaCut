export const steps = [
  ["准备：建草稿、导入口播样片、放上主轨、先听一遍", async () => {
    const p = await inv('project_create', { name: '剪口播验收' });
    const m = await inv('media_import', { id: p.id, paths: [S] });
    const t = (await inv('project_open', { id: p.id })).project.tracks.find((x) => x.main);
    await inv('edit_apply', { id: p.id, ops: [{ op: 'insert_clip', track: t.id, at: 0, clip: { name: m[0].name, start: 0, src_in: 0, src_out: m[0].duration, source: { type: 'video', path: m[0].path, duration: m[0].duration } } }] });
    await inv('feature_run', { id: p.id, name: 'yunxin.talk-listen', input: {} });
    return { id: p.id, features: await inv('feature_list') };
  }],
  ["工具条「剪口播」：逐字稿、红字和原因都出来，一刀没剪", async () => {
    await openTalk();
    await until(() => $$('.ed-row[data-main] [data-word-tick]').length > 3);
    const ticks = $$('.ed-row[data-main] [data-word-tick]');
    ok(ticks.every((el, i) => el.title && (!i || parseFloat(el.style.left) - parseFloat(ticks[i - 1].style.left) >= 3.99)), '逐字刻度缺字或间距过小');
    const why = $$('[data-testid=talk-lines] p').map((x) => x.textContent).filter((x) => x.startsWith('剪：'));
    ok($('[role=tab][aria-selected=true]')?.textContent === 'AI成片', '没切到 AI成片 页');
    ok(lines().length >= 4 && reds().length >= 2 && why.length >= 2, `逐字稿不对：${lines().length} 行、${reds().length} 处红字`);
    ok(/要剪 \d+ 处/.test(summary()), summary());
    ok((await main()).clips.length === 1, '还没确认就剪了');
    return { lines: lines().length, reds: reds().map((b) => b.textContent), why, summary: summary() };
  }],
  ["剪前试听：静音原生播放器，原版经过删减区，剪后直接跳过去，草稿不变", async () => {
    await openTalk();
    const script = (await run('yunxin.talk-read', { clip: S })).data;
    const index = script.ranges.findIndex(([a, b], i, list) => a - (list[i - 1]?.[1] ?? script.at) > 0.45 && b - a > 0.45 && (list[i + 1]?.[0] ?? script.end) - b > 0.45);
    ok(index >= 0, '样片没有两侧可试听的剪点');
    const [a, b] = script.ranges[index];
    const before = JSON.stringify(await tracks());
    const range = await until(() => $('[data-testid=talk-panel] select'));
    ok(range.options.length === script.places + 1, '试听范围和拟剪点数不符');
    range.value = String(index);
    range.dispatchEvent(new Event('change', { bubbles: true }));
    await wait(100);
    const states = [];
    const off = await window.__TAURI__.event.listen('preview:state', (e) => {
      if (e.payload.id === ID) states.push({ playing: e.payload.playing, at: e.payload.at / 1e6 });
    });
    const original = $('[data-testid=talk-original]'), edited = $('[data-testid=talk-edited]');
    const pressed = (el) => el.getAttribute('aria-pressed') === 'true';
    await inv('preview_volume', { volume: 0, muted: true });
    try {
      original.click();
      await until(() => pressed(original) && states.some((s) => s.playing && s.at > a + 0.1 && s.at < b - 0.1), 15000);
      original.click();
      await until(() => !pressed(original) && states.at(-1)?.playing === false, 5000);
      states.length = 0;
      edited.click();
      await until(() => pressed(edited) && states.some((s) => s.playing && s.at < a), 5000);
      await until(() => states.some((s) => s.playing && s.at >= b), 6000);
      ok(!states.some((s) => s.playing && s.at > a + 0.15 && s.at < b - 0.1), '剪后仍播放了标记中间的内容');
      range.value = '-1';
      range.dispatchEvent(new Event('change', { bubbles: true }));
      await until(() => !pressed(edited) && states.at(-1)?.playing === false, 5000);
      ok(JSON.stringify(await tracks()) === before, '试听修改了时间线');
      ok((await run('yunxin.talk-read', { clip: S })).data.planId === script.planId, '试听改动了方案');
      const track = (await main()).id;
      const lock = await inv('edit_apply', { id: ID, ops: [{ op: 'set_track', track, path: '/locked', value: true }] });
      try {
        await until(() => $('[data-testid=talk-edited]')?.disabled && byText('[data-testid=talk-panel] p', '剪后试听无法同步'), 5000);
        ok(!$('[data-testid=talk-original]').disabled && $('[data-testid=talk-cut]').disabled, '锁定口播后只应保留原版试听');
      } finally {
        await inv('edit_undo', { id: ID, expectedRevision: lock.revision });
      }
      return { range: [a, b], samples: states.length };
    } finally {
      await inv('preview_pause', { id: ID });
      off();
    }
  }],
  ["点红字留下、勾选整句剪掉再留下、红字全点掉（真 engine 的 talk-mark，全留下用 clear）", async () => {
    await run('yunxin.talk-mark', { clip: S });
    await openTalk();
    const a = summary(), red = reds().find((b) => b.textContent === '我们的') ?? reds()[0], text = red.textContent;
    red.click();
    await until(() => idle() && summary() !== a);
    const b = summary();
    ok(!reds().some((x) => x.textContent === text) || reds().length < 5, '点了没留下');
    lineEl(1).querySelector('button[aria-label^="整句剪掉"]').click();
    await until(() => idle() && /手动划掉/.test(lineEl(1).innerText));
    const c = lineEl(1).innerText;
    lineEl(1).querySelector('button[aria-label^="整句留下"]').click();
    await until(() => idle() && !/手动划掉/.test(lineEl(1).innerText));
    const back = (await run('yunxin.talk-read', { clip: S })).data;
    ok(!back.lines[0].parts.some((x) => x.cut), 'engine 里第 1 句还标着');
    const left = () => [...reds(), ...$$('[data-testid=talk-lines] button[aria-pressed=true]')];
    for (let i = 0; left().length && i < 20; i++) { const s0 = summary(); left()[0].click(); await until(() => idle() && summary() !== s0); }
    const none = (await run('yunxin.talk-read', { clip: S })).data;
    ok(summary() === '没有标要剪的' && none.places === 0 && none.cuts.length === 0, `全点掉以后 engine 里还有：${summary()}`);
    return { a, kept: text, b, cut1: c.split('\n').filter(Boolean), places: back.places, allKept: summary() };
  }],
  ["逐字稿中框选几个字，只标这一截，点红字取消", async () => {
    await openTalk();
    const line = lineEl(1), words = line.querySelector('[data-testid=talk-words]'), span = words.querySelector('span');
    ok(span && span.textContent.length > 3, '第一行没有能划的字');
    const range = document.createRange(), sel = getSelection();
    const target = span.textContent.slice(0, 3);
    const marked = target + (span.textContent.slice(3).match(/^[，。！？、,.!?]+/)?.[0] ?? '');
    range.setStart(span.firstChild, 0); range.setEnd(span.firstChild, 3);
    sel.removeAllRanges(); sel.addRange(range);
    ok(sel.toString() === target, '逐字稿选区没选到目标文字');
    words.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, button: 0 }));
    const red = await until(() => idle() && reds().find((b) => b.textContent === marked && lineEl(1).contains(b)));
    const read = async () => (await run('yunxin.talk-read', { clip: S })).data.lines[0].parts;
    const cuts = async () => (await read()).filter((x) => x.cut).map((x) => x.text);
    const saved = await cuts();
    ok(saved.length === 1 && saved[0] === marked, '划词落盘的范围不对：' + JSON.stringify(saved));
    red.click();
    await until(() => idle() && !red.isConnected);
    ok(!(await cuts()).length, '点红字没有留下');
    return { target, marked };
  }],
  ["小铅笔改认错的字：记进词表，「重新听」以后还是对的", async () => {
    await run('yunxin.talk-fix', { clip: S, line: 1, text: '' });
    await openTalk();
    lineEl(1).querySelector('button[aria-label^="改字"]').click();
    const ta = await until(() => lineEl(1).querySelector('textarea'));
    const wrong = ta.value.match(/\p{Script=Han}{2}/u)?.[0];
    ok(wrong, '第一行缺少可校对的词');
    const fixed = wrong === '各位' ? '大家' : '各位';
    ta.value = ta.value.replace(wrong, fixed);
    ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await until(() => idle() && lineEl(1).textContent.includes(fixed));
    const told = $('[data-testid=talk-done]')?.innerText ?? '';
    ok(/已记进词表：.+ → .+/.test(told), `没说记进词表：${told}`);
    $('[data-testid=talk-again]').click();
    await until(() => $('[data-testid=talk-running]'), 5000);
    await until(() => idle() && /要剪 \d+ 处|没有标要剪的/.test(summary()), 30000);
    const got = (await run('yunxin.talk-read', { clip: S })).data.lines[0];
    ok(got.text.includes(fixed) && lineEl(1).textContent.includes(fixed), `重新听以后又错了：${got.text}`);
    return { wrong, told, again: got.text };
  }],
  ["点句子，播放器跳过去", async () => {
    await openTalk();
    const t0 = $('[data-testid=tc-now]')?.textContent;
    lineEl(3).querySelector('p').click();
    await wait(500);
    const t1 = $('[data-testid=tc-now]')?.textContent;
    ok(t1 && t1 !== t0, `播放头没动：${t0} → ${t1}`);
    return [t0, t1];
  }],
  ["动画页：点「加到播放头」、从卡片拖到时间线，都加到主轨画面上（真 library_list 的动画、真 edit_apply）", async () => {
    const all = await inv('library_list', { tab: 'animation' });
    const inA = all.find((x) => x.ref.startsWith('in-')), outA = all.find((x) => x.ref.startsWith('out-'));
    ok(all.length > 10 && inA && outA, `动画只有 ${all.length} 个`);
    await tab('animation');
    (await until(() => $(`button[aria-label="「${inA.name}」加到播放头"]:enabled`))).click();
    const clip = async () => (await main()).clips[0];
    await until(async () => (await clip()).visual?.anim?.in?.name === inA.ref, 10000);
    const afterAdd = (await clip()).visual?.anim ?? {};
    ok(afterAdd.in?.name === inA.ref, `加到播放头没加上：${JSON.stringify(afterAdd)}`);
    const card = $(`button[aria-label="「${outA.name}」加到播放头"]`).closest('[draggable]');
    const lanes = $('[data-testid=lanes]'), r = lanes.getBoundingClientRect();
    const video = await clip();
    const tile = await until(() => $$('.ed-row [data-clip-id]').find((el) => el.dataset.clipId === video.id));
    const rect = tile.getBoundingClientRect();
    const x = (Math.max(rect.left, r.left) + Math.min(rect.right, r.right)) / 2;
    const y = (Math.max(rect.top, r.top) + Math.min(rect.bottom, r.bottom)) / 2;
    ok(x > rect.left && x < rect.right && y > rect.top && y < rect.bottom && lanes.contains(document.elementFromPoint(x, y)), '主轨画面没有可见落点');
    const dt = new DataTransfer();
    card.dispatchEvent(new DragEvent('dragstart', { bubbles: true, dataTransfer: dt }));
    const at = { bubbles: true, cancelable: true, dataTransfer: dt, clientX: x, clientY: y };
    lanes.dispatchEvent(new DragEvent('dragover', at));
    lanes.dispatchEvent(new DragEvent('drop', at));
    await until(async () => (await clip()).visual?.anim?.out?.name === outA.ref, 10000);
    const afterDrop = (await clip()).visual?.anim ?? {};
    ok(afterDrop.out?.name === outA.ref && afterDrop.in?.name === inA.ref, `拖下去没加上：${JSON.stringify(afterDrop)}`);
    return { count: all.length, in: afterDrop.in, out: afterDrop.out, tabs: $$('[role=tab]').map((x) => x.textContent).join(' ') };
  }],
  ["「确认剪掉」：真剪，说剪了几处、短了几秒", async () => {
    await run('yunxin.talk-mark', { clip: S });
    await openTalk();
    const before = length((await main()).clips);
    $('[data-testid=talk-cut]').click();
    await until(() => $('[data-testid=talk-done]'));
    await wait(500);
    const done = $('[data-testid=talk-done]').innerText, after = length((await main()).clips);
    const [, n, secs] = /剪掉 (\d+) 处，片子短了 ([\d.]+) 秒/.exec(done) ?? [];
    ok(n > 0 && Math.abs(before - after - Number(secs)) < 0.2, `小结和草稿对不上：${done}；${before} → ${after}`);
    const last = ev('project:changed').at(-1);
    ok(last?.by === 'ui' && last.undoLabel === '剪口播', '不是一步撤销');
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
      ok($$('[data-testid=live-cursor]').some(el => el.innerText.includes('剪掉片段')), '剪口播没有演示落点');
      ok($$('.ed-live-blade').length > 0, '剪口播没有标明合拢后的接缝');
    }
    await inv('edit_undo', { id: ID });
    await until(() => !$('[data-testid=live-flights]'));
    ok(Math.abs(length((await main()).clips) - before) < 0.01, '撤销没回去');
    return { done, before, after, notes: last.notes.slice(0, 3) };
  }],
  ["「重新听」有进度；「停」能停", async () => {
    await openTalk();
    $('[data-testid=talk-again]').click();
    const bar = (await until(() => $('[data-testid=talk-running]'), 5000)).innerText;
    await wait(300);
    byText('[data-testid=talk-running] button', '停').click();
    await until(idle, 20000);
    const stopped = $('[data-testid=talk-panel] [role=alert]')?.textContent ?? '';
    ok(/停下/.test(stopped), `停了没说：${stopped}`);
    $('[data-testid=talk-start]').click();
    await until(() => idle() && /要剪 \d+ 处/.test(summary()), 30000);
    return { bar, stopped, again: summary() };
  }],
  ["字幕页「开始识别」：出「口播字幕」轨", async () => {
    await tab('caption');
    (await until(() => byText('button', '开始识别'))).click();
    await until(() => idle() && said(), 30000);
    const cap = (await tracks()).find((x) => x.kind === 'caption');
    ok(cap?.name === '口播字幕' && cap.clips.length > 3, `没出字幕：${said()}`);
    return { said: said(), cues: cap.clips.length, first: cap.clips[0].source.text };
  }],
  ["照稿子出字幕：先试配（字幕不动）看对上几成、漏了哪句，点「放上去」才写；中英双语没有 AI 时照实说", async () => {
    await tab('caption');
    const box = await until(() => $('textarea[placeholder^="字用稿子上的"]'));
    const script = (await run('yunxin.talk-read', { clip: S })).data.lines.map((l) => l.text);
    script[0] = script[0].replace(/\p{Script=Han}{2}/u, '同学');
    script.splice(-1, 0, '湖边还有一座小木桥。');
    setValue(box, script.join('\n'));
    const capText = async () => (await tracks()).find((x) => x.kind === 'caption')?.clips.map((c) => c.source.text).join('|') ?? '';
    const was = await capText();
    (await until(() => byText('button', '照稿子出字幕'))).click();
    const check = (await until(() => idle() && $('[data-testid=script-check]'), 30000)).innerText;
    ok(/对上了 \d+%/.test(check) && /还没放上去/.test(check) && /湖边还有一座小木桥/.test(check), check);
    ok((await capText()) === was, '还没点放上去，字幕就变了');
    $('[data-testid=script-apply]').click();
    await until(() => idle() && said(), 30000);
    const now = await capText();
    ok(now !== was && now.includes('同学') && !now.includes('小木桥'), `放上去以后不对：${now.slice(0, 80)}`);
    setValue(box, '');
    byText('[role=radio], button', '中英双语').click();
    await wait(100);
    byText('button', '开始识别').click();
    await until(() => idle() && said(), 30000);
    await wait(300);
    ok(/需要 AI|英文/.test(said()), said());
    return { check: check.split('\n').filter(Boolean).slice(0, 3), applied: said().split('\n')[0], two: said().split('\n').filter(Boolean).at(-1) };
  }],
  ["一键成片（促销、不配音：用填的原话，不用 AI）→ 用了哪几个 → 整个撤回（先问一句）", async () => {
    await tab('ai');
    byText('[role=radio], button', '一键成片').click();
    byText('[role=radio], button', '促销').click();
    await wait(100);
    setValue(byText('label', '活动标题').querySelector('input'), '春日赏花会');
    setValue(byText('label', '优惠').querySelector('textarea'), '赠送种子\n免费体验插花');
    $$('label').find((l) => l.textContent.trim() === '配音').querySelector('input').click();
    await wait(100);
    const before = (await tracks()).map((x) => `${x.kind}:${x.clips.length}`).join(' ');
    $$('button').find((x) => x.textContent.includes('开始一键成片')).click();
    await until(() => idle() && said(), 40000);
    await wait(300);
    const made = said(), mid = (await tracks()).map((x) => `${x.kind}:${x.clips.length}`).join(' ');
    ok(/做好了/.test(made) && /用了 \d+ 个/.test(made) && mid !== before, made);
    $('[data-testid=make-undo]').click();
    (await until(() => $('[data-testid=make-undo-yes]'))).click();
    await until(() => idle() && !said(), 20000);
    await wait(500);
    const after = (await tracks()).map((x) => `${x.kind}:${x.clips.length}`).join(' ');
    ok(after === before, `没撤回去：${before} → ${after}`);
    return { made: made.split('\n').filter(Boolean), before, mid, after };
  }],
  ["一键成片（口播，没填 AI）：按规则剪、出字幕、配乐，做完；能整个撤回", async () => {
    await tab('ai');
    byText('[role=radio], button', '一键成片').click();
    byText('[role=radio], button', '口播').click();
    await wait(100);
    const before = (await tracks()).map((x) => `${x.kind}:${x.clips.length}`).join(' ');
    $$('button').find((x) => x.textContent.includes('开始一键成片')).click();
    await until(() => idle() && said(), 60000);
    await wait(300);
    const made = said(), mid = (await tracks()).map((x) => `${x.kind}:${x.clips.length}`).join(' ');
    ok(/剪了 \d+ 处|没有要剪的/.test(made) && /条字幕/.test(made) && mid !== before, made);
    $('[data-testid=make-undo]').click();
    (await until(() => $('[data-testid=make-undo-yes]'))).click();
    await until(() => idle() && !said(), 20000);
    await wait(500);
    const after = (await tracks()).map((x) => `${x.kind}:${x.clips.length}`).join(' ');
    ok(after === before, `没撤回去：${before} → ${after}`);
    return { made: made.split('\n').filter(Boolean), before, mid, after };
  }],
  ["一键成片（产品、要配音，没填 AI）：用填的原话、电脑声音配音，做完；「去掉配音」把配音和配音字幕拿掉", async () => {
    await tab('ai');
    byText('[role=radio], button', '一键成片').click();
    byText('[role=radio], button', '产品').click();
    await wait(100);
    setValue(byText('label', '产品名').querySelector('input'), '陶制花盆');
    setValue(byText('label', '卖点').querySelector('textarea'), '透气\n底部排水');
    await wait(100);
    $$('button').find((x) => x.textContent.includes('开始一键成片')).click();
    await until(() => idle() && said(), 90000);
    await wait(300);
    const made = said();
    const voiced = async () => (await tracks()).filter((x) => /一键配音/.test(x.name ?? '')).reduce((k, x) => k + x.clips.length, 0);
    const v0 = await voiced();
    ok(/做好了/.test(made) && /用了 \d+ 个/.test(made), made);
    ok(!/没配上音/.test(made), `这台电脑没配上音，去掉配音没法验：${made}`);
    ok(v0 > 0 && $('[data-testid=make-novoice]'), `配了音却没有「去掉配音」：${v0}`);
    $('[data-testid=make-novoice]').click();
    await until(() => idle() && !$('[data-testid=make-novoice]'), 20000);
    await wait(300);
    const v1 = await voiced();
    ok(v1 === 0, `配音没去掉：${v0} → ${v1}`);
    return { made: made.split('\n').filter(Boolean), voiceClips: [v0, v1], last: said().split('\n').filter(Boolean).at(-1) };
  }],
  ["逐句改：拆行、搜索、加一行、删一行、单条样式恢复轨道", async () => {
    const track = 'test-cues', id = 'test-words';
    await inv('edit_apply', { id: ID, ops: [
      { op: 'add_track', id: track, kind: 'caption' },
      { op: 'add_cue', track, id, cue: { start: 0, end: 2000000, text: '行程安排' } },
    ] });
    const el = await until(() => $('.ed-row [data-clip-id="test-words"]'));
    const r = el.getBoundingClientRect();
    for (const type of ['pointerdown', 'pointerup']) el.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, buttons: type === 'pointerdown' ? 1 : 0, pointerId: 1, pointerType: 'mouse', isPrimary: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
    const pane = async (name) => (await until(() => byText('[data-testid=props] [role=tab]', name))).click();
    const cues = async () => (await tracks()).find((x) => x.id === track).clips;
    await pane('整体样式');
    const toggle = await until(() => $('[data-testid=cue-style]'));
    toggle.click();
    await until(() => toggle.textContent.includes('用轨道样式'));
    await until(async () => (await cues())[0].caption_style, 5000);
    toggle.click();
    await until(() => toggle.textContent.includes('单独改这条'));
    await until(async () => !(await cues())[0].caption_style, 5000);
    await pane('逐句改');
    const box = await until(() => $('textarea[data-cue-id="test-words"]'));
    box.focus(); box.setSelectionRange(2, 2);
    box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    const rows = () => $$('.ed-cues textarea');
    await until(() => rows().length === 2);
    await until(async () => (await cues()).map((x) => x.source.text).join('|') === '行程|安排', 5000);
    const search = $('[data-testid=props] input[type=search]');
    setValue(search, '安排');
    await until(() => rows().length === 1 && rows()[0].value === '安排');
    $('[data-caption-add-after]').click();
    await until(() => rows().length === 3);
    const added = rows()[2].dataset.cueId;
    await until(async () => (await cues()).some((x) => x.id === added), 5000);
    $$('[data-caption-remove]')[2].click();
    const left = await until(async () => {
      const list = await cues();
      return list.length === 2 && !list.some((x) => x.id === added) && list;
    }, 5000);
    ok(left.map((x) => x.source.text).join('|') === '行程|安排', '删除时动了其他字幕');
    return left.map((x) => x.source.text);
  }],
  ["字幕批量校对：查找、保存并重新读取术语，按预览替换两句、套用独立样式，各自一步撤销", async () => {
    const track = 'proof-track', id = 'proof-one', second = 'proof-two';
    const first = await inv('edit_apply', { id: ID, ops: [
      { op: 'add_track', id: track, kind: 'caption' },
      { op: 'add_cue', track, id, cue: { start: 0, end: 1000000, text: '晴川花园', second: 'Garden' } },
      { op: 'add_cue', track, id: second, cue: { start: 1500000, end: 2500000, text: '晴川花圃' } },
    ] });
    const style = first.project.tracks.find((x) => x.id === track).caption_style;
    const larger = style.text.size + 8;
    await inv('edit_apply', { id: ID, ops: [
      { op: 'set', clip: second, path: '/caption_style', value: { ...style, text: { ...style.text, size: larger } } },
    ] });
    const el = await until(() => $('.ed-row [data-clip-id="proof-one"]'));
    const rect = el.getBoundingClientRect();
    for (const type of ['pointerdown', 'pointerup']) el.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, buttons: type === 'pointerdown' ? 1 : 0, pointerId: 1, pointerType: 'mouse', isPrimary: true, clientX: rect.left + rect.width / 2, clientY: rect.top + rect.height / 2 }));
    const pane = async (label) => (await until(() => byText('[data-testid=props] [role=tab]', label))).click();
    const cues = async () => (await tracks()).find((x) => x.id === track).clips;
    const apply = () => $('[data-testid=caption-batch-apply]');
    const close = async () => {
      $('[role=dialog] header button').click();
      await until(() => !$('[role=dialog]'));
    };
    const undo = async () => (await until(() => byText('[role=dialog] button', '撤销本次修改'))).click();
    const preview = () => $$('[data-testid=caption-preview] tbody tr');
    const original = JSON.stringify(await cues());
    await pane('逐句改');
    (await until(() => $('[data-testid=caption-replace]'))).click();
    await until(() => $('[role=dialog] input'));
    const [from, to] = $$('[role=dialog] input');
    setValue(from, '晴川');
    setValue(to, '青川');
    await until(() => preview().length === 2 && preview().every((r) => r.cells[2].textContent.includes('青川')));
    ok(JSON.stringify(await cues()) === original, '预览提前改了字幕');
    byText('[role=dialog] button', '存入词典').click();
    await until(() => byText('[role=dialog] [role=status]', '已保存到本机'));
    await close();
    $('[data-testid=caption-terms]').click();
    await until(() => preview().length === 2 && !apply().disabled);
    apply().click();
    await until(async () => (await cues()).map((c) => c.source.text).join('|') === '青川花园|青川花圃');
    ok((await cues())[0].source.second === 'Garden', '替换主字幕改到了译文');
    await undo();
    await until(async () => JSON.stringify(await cues()) === original);
    $('[role=dialog] button[aria-label="删除词条「晴川」"]').click();
    await until(() => !preview().length);
    await close();
    await pane('整体样式');
    (await until(() => $('[data-testid=caption-style]'))).click();
    await until(() => apply() && !apply().disabled);
    apply().click();
    await until(async () => (await cues())[1].caption_style.text.size === style.text.size);
    await undo();
    await until(async () => JSON.stringify(await cues()) === original);
    await until(() => apply() && !apply().disabled);
    apply().click();
    await until(() => byText('[role=dialog] button', '撤销本次修改'));
    const applied = await inv('project_open', { id: ID });
    await inv('edit_apply', { id: ID, ops: [{ op: 'edit_cue', clip: second, text: '后续编辑' }] });
    await until(() => byText('[role=dialog] [role=status]', '草稿已有新编辑'));
    ok(!byText('[role=dialog] button', '撤销本次修改'), '已有新编辑，仍允许撤销之前的批量样式');
    let rejected;
    try { await inv('edit_undo', { id: ID, expectedRevision: applied.revision }); } catch (error) { rejected = error.code; }
    ok(rejected === 'stale' && (await cues())[1].source.text === '后续编辑', '旧撤销请求覆盖了后续编辑');
    await close();
    return { corrected: 2, restoredSize: larger };
  }],
];
