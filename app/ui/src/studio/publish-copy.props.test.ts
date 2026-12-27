import assert from 'node:assert/strict';
import { test } from 'node:test';
import { generatePublication, mergeWritten, publicationFacts, publicationText, publishCategories, publishPlatforms, readPublishDraft, type PlatformCopy, type PublishDraft, type Publication } from './publish-copy.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }

const PRIVATE: { text: string; mark: string }[] = [
  { text: '联系电话13800138000', mark: '13800138000' }, { text: '电话 138-0013-8000', mark: '0013' }, { text: '手机：13900001111', mark: '13900001111' },
  { text: '微信号 yunxin_zc88', mark: 'yunxin_zc88' }, { text: '加V：wxid_abc123', mark: 'wxid_abc123' }, { text: '官网 https://shop.example.cn/a?x=1', mark: 'shop.example' },
  { text: 'www.example-shop.com/路径', mark: 'example-shop' }, { text: '邮箱 boss@example.com', mark: 'boss@example' }, { text: '联系 sales2@mail.example.org', mark: 'sales2' },
  { text: '关注 @zhang_san_88', mark: 'zhang_san_88' }, { text: '文件在 /Users/me/Desktop/视频素材.mp4', mark: '视频素材' }, { text: '~/Movies/secret_clip.mov', mark: 'secret_clip' },
  { text: 'C:\\Users\\bossdir\\a.mp4', mark: 'bossdir' }, { text: 'password: hunter2xyz', mark: 'hunter2xyz' }, { text: 'sk-abcdefghijklmnop123', mark: 'abcdefghijklmnop123' },
  { text: '车牌 陕A12345', mark: 'A12345' }, { text: '身份证 61010419900101123X', mark: '61010419900101' }, { text: '幺三八零零一三八零零零', mark: '幺三八零零' },
  { text: '地址：高新路88号科技大厦', mark: '科技大厦' }, { text: 'WeChat: wx_demo_id_77', mark: 'wx_demo_id_77' }, { text: 'Call me at 415 555 0132', mark: '0132' },
];
const BENIGN = ['周末自驾租车很划算', '提前三天订车更便宜', '车内空间大，适合一家出游', 'Free cancellation within 24 hours', 'Great value for weekend trips', '新手也能轻松上手', '取车只要十分钟', '门店就在高铁站旁边', '好用不贵'];
const DELIMS = ['\n', ' ', '；', '。', '，', ' | ', '\n\n'];

function textFor(r: () => number, marks: string[]): string {
  const parts: string[] = [];
  for (let i = 0, n = 1 + Math.floor(r() * 4); i < n; i++) {
    if (r() < 0.45) { const p = PRIVATE[Math.floor(r() * PRIVATE.length)]!; marks.push(p.mark); parts.push(p.text); } else parts.push(BENIGN[Math.floor(r() * BENIGN.length)]!);
  }
  let out = parts[0]!;
  for (const p of parts.slice(1)) out += DELIMS[Math.floor(r() * DELIMS.length)] + p;
  return out;
}

function randomDraft(r: () => number, marks: string[]): PublishDraft {
  const clip = (i: number, type: string, text: string, start: number) => ({ id: 'c' + i, start, src_in: 0, src_out: 2e6, source: { type, text } });
  const tracks = [
    { id: 'v', kind: 'video', clips: [{ id: 'main', start: 0, src_in: 0, src_out: 30e6, source: { type: 'video' } }] },
    { id: 't', kind: 'text', clips: Array.from({ length: Math.floor(r() * 3) }, (_, i) => clip(i, 'text', textFor(r, marks), i * 3e6)) },
    { id: 's', kind: 'caption', clips: Array.from({ length: Math.floor(r() * 4) }, (_, i) => clip(10 + i, 'cue', textFor(r, marks), i * 2e6)) },
    { id: 'tpl', kind: 'text', clips: r() < 0.5 ? [] : [{ id: 'tp', start: 0, src_in: 0, src_out: 2e6, source: { type: 'template', params: { fill: { texts: { title: textFor(r, marks), phone: '13711112222', wechat: 'wx_tpl_secret', address: '某某路99号', note: textFor(r, marks) } } } } }] },
  ];
  marks.push(...(tracks[3]!.clips.length ? ['13711112222', 'wx_tpl_secret', '某某路99号'] : []));
  return { name: r() < 0.3 ? '联系电话13800138000.mp4' : '周末自驾', tracks: tracks as never, cover: r() < 0.4 ? { text: textFor(r, marks) } : undefined, meta: r() < 0.5 ? { topic: textFor(r, marks), category: textFor(r, marks) } : undefined } as PublishDraft;
}

test('发布文案不外泄（随机草稿文字 × 21 种电话/微信/网址/邮箱/路径/钥匙/车牌/地址写法 × 7 种连接符 × 中英文）：生成出来的所有标题、正文、话题、封面字里找不到任何一个隐私片段', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 8191 + 7);
    const marks: string[] = [];
    const draft = randomDraft(r, marks);
    const input = {
      subject: r() < 0.5 ? textFor(r, marks) : '', points: Array.from({ length: Math.floor(r() * 4) }, () => textFor(r, marks)).join('\n'),
      category: publishCategories[Math.floor(r() * publishCategories.length)]!,
      ...(r() < 0.5 ? { brand: { company: textFor(r, marks), sellingPoints: textFor(r, marks), scripts: textFor(r, marks) } } : {}),
    };
    const source = readPublishDraft(draft);
    const facts = JSON.stringify([source, publicationFacts(source, input)]);
    for (const lang of ['zh', 'en'] as const) {
      const out = generatePublication(source, input, lang);
      const all = facts + JSON.stringify(out) + (out ? publishPlatforms.map((p) => publicationText(out, p, lang)).join('\n') : '');
      for (const m of marks) assert.ok(!all.includes(m), `seed ${seed} ${lang}：「${m}」漏进了文案\n草稿=${JSON.stringify(draft.tracks.map((t) => t.clips.map((c) => c.source)))}\n输入=${JSON.stringify(input)}\n结果=${all.slice(0, 600)}`);
    }
  }
});

test('不外泄的对照：全是普通文字时，这些字一定出现在结果里（防止上面的检查因为什么都没生成而空过）', () => {
  for (let seed = 1; seed <= 500; seed++) {
    const r = rng(seed * 17 + 3);
    const line = BENIGN[Math.floor(r() * BENIGN.length)]!;
    const out = generatePublication(readPublishDraft({ name: '', tracks: [] }), { subject: line, points: '', category: 'auto' }, 'zh');
    assert.ok(out && JSON.stringify(out).includes(Array.from(line).slice(0, 4).join('')), `seed ${seed} ${line}`);
  }
});

test('不该读的轨道和片段（随机）：隐藏轨、品牌轨（yx-brand- 开头）、shop 轨、关掉的片段、超出成片之后的字幕里的字，一个都不进「要点」', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed * 331 + 13);
    const clip = (id: string, type: string, text: string, start: number, extra: object = {}) => ({ id, start, src_in: 0, src_out: 2e6, source: { type, text }, ...extra });
    const visible = ['可见字一', '可见字二', '可见字三'].slice(0, 1 + Math.floor(r() * 3));
    const tracks = [
      { id: 'v', kind: 'video', clips: [{ id: 'm', start: 0, src_in: 0, src_out: 10e6, source: { type: 'video' } }] },
      { id: 't', kind: 'text', clips: visible.map((t, i) => clip('a' + i, 'text', t, i * 1e6)) },
      { id: 'h', kind: 'text', hidden: true, clips: [clip('h1', 'text', '隐藏轨文字', 0)] },
      { id: 'yx-brand-' + Math.floor(r() * 9), kind: 'text', clips: [clip('b1', 'text', '品牌轨文字', 0)] },
      { id: 'shop', kind: 'text', clips: [clip('s1', 'text', '店名轨文字', 0)] },
      { id: 'd', kind: 'text', clips: [clip('d1', 'text', '关掉的片段', 0, { disabled: true })] },
      { id: 'late', kind: 'caption', clips: [clip('l0', 'cue', '压着片尾的字幕', 10e6 - 1 - Math.floor(r() * 1e6)), clip('l1', 'cue', '成片之后的字幕', r() < 0.3 ? 10e6 : 10e6 + Math.floor(r() * 5e6))] },
    ];
    const source = readPublishDraft({ name: '', tracks: tracks as never });
    const text = JSON.stringify(source);
    for (const bad of ['隐藏轨文字', '品牌轨文字', '店名轨文字', '关掉的片段', '成片之后的字幕']) assert.ok(!text.includes(bad), `seed ${seed} ${bad} 进来了：${text}`);
    for (const ok of [...visible, '压着片尾的字幕']) assert.ok(source.lines.includes(ok), `seed ${seed} 可见字 ${ok} 丢了：${text}`);
  }
});

test('读草稿文字的顺序（随机时间、故意有重复的字）：lines 正好是「按出现先后排、同一时刻按轨道顺序、同样的字只留第一次」；标题正好是其中出现在文字轨上的那些', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed * 577 + 21);
    const n = 1 + Math.floor(r() * 8), kinds = 1 + Math.floor(r() * n);
    const items = Array.from({ length: n }, (_, i) => ({ id: 'x' + i, start: Math.floor(r() * 50) * 1e5, text: '第' + (i % kinds) + '句话的内容', type: r() < 0.5 ? 'text' : 'cue' }));
    const tracks = [
      { id: 'v', kind: 'video', clips: [{ id: 'm', start: 0, src_in: 0, src_out: 60e6, source: { type: 'video' } }] },
      { id: 't', kind: 'text', clips: items.filter((x) => x.type === 'text').map((x) => ({ id: x.id, start: x.start, src_in: 0, src_out: 1e6, source: { type: 'text', text: x.text } })) },
      { id: 's', kind: 'caption', clips: items.filter((x) => x.type === 'cue').map((x) => ({ id: x.id, start: x.start, src_in: 0, src_out: 1e6, source: { type: 'cue', text: x.text } })) },
    ];
    const got = readPublishDraft({ name: '', tracks: tracks as never });
    const inTrackOrder = [...items.filter((x) => x.type === 'text'), ...items.filter((x) => x.type === 'cue')];
    const byTime = inTrackOrder.map((x, i) => ({ x, i })).sort((a, b) => a.x.start - b.x.start || a.i - b.i).map((o) => o.x);
    const lines: string[] = [];
    for (const x of byTime) if (!lines.includes(x.text)) lines.push(x.text);
    const info = `seed ${seed} ${JSON.stringify(items.map((x) => [x.type, x.start, x.text]))}`;
    assert.deepEqual(got.lines, lines, info);
    assert.equal(got.lines.length, kinds, `${info} 句子丢了或重了`);
    assert.deepEqual(got.titles, lines.filter((l) => items.some((x) => x.type === 'text' && x.text === l)), `${info} 标题`);
  }
});

test('生成结果的形状（随机主题和要点 × 7 个品类 × 中英文）：有主题就一定有结果，没有就是 null；5 个标题；话题最多 6 个、都以 # 开头、不重复、每个不超 28 字；主题不超 48 字加省略号；3 个平台齐全；序号在范围内；不出现 undefined/{ 之类没替换的占位', () => {
  const SUBJECTS = ['', ' ', '周末自驾租车', 'Weekend road trip rental', '很长的主题'.repeat(30), '汉兰达 #自驾 #省油', '#开头的话题', 'a'.repeat(120), '😀😀😀', '价格 399 元/天'];
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed * 1907 + 5);
    const input = {
      subject: SUBJECTS[Math.floor(r() * SUBJECTS.length)]!,
      points: Array.from({ length: Math.floor(r() * 6) }, () => ['提前三天订车更便宜 #省钱', '车内空间大 #家用', 'x'.repeat(200), '', '  ', '第二条\n第三条', '话题堆 #甲 #乙 #丙 #丁 #戊 #己 #庚 #辛 #壬 #癸'][Math.floor(r() * 7)]!).join('\n'),
      category: publishCategories[Math.floor(r() * publishCategories.length)]!,
    };
    const source = readPublishDraft({ name: r() < 0.5 ? '周末自驾' : '', tracks: [] });
    for (const lang of ['zh', 'en'] as const) {
      const out = generatePublication(source, input, lang);
      const info = `seed ${seed} ${lang} ${JSON.stringify(input)}`;
      const facts = publicationFacts(source, input);
      assert.equal(out === null, facts === null, info);
      if (!out) { assert.ok(!/\p{L}/u.test(input.subject + input.points), info + ' 明明有字却没出结果'); continue; }
      assert.equal(out.titles.length, 5, info);
      assert.ok(Array.from(out.subject).length <= 49 && out.subject.trim().length > 0, info);
      assert.notEqual(out.category as string, 'auto', info);
      for (const p of publishPlatforms) {
        const c: PlatformCopy = out.platforms[p];
        assert.ok(Number.isInteger(c.titleIndex) && c.titleIndex >= 0 && c.titleIndex < out.titles.length, info);
        const tags: string[] = c.tags ? c.tags.split(' ') : [];
        assert.ok(tags.length <= 6 && tags.every((t) => /^#\S+$/.test(t) && Array.from(t).length <= 29), `${info} 话题 ${c.tags}`);
        assert.equal(new Set(tags.map((t) => t.toLowerCase())).size, tags.length, `${info} 话题重复 ${c.tags}`);
        const text = publicationText(out, p, lang);
        assert.ok(text.trim() === text && !/undefined|\{\w+\}|NaN|\[object/.test(text), `${info} ${p} ${text}`);
        assert.ok(Array.from(c.coverTitle).length <= (lang === 'zh' ? 19 : 35), info + ' 封面标题太长');
      }
      const again = generatePublication(source, input, lang);
      assert.deepEqual(again, out, info + ' 同样输入结果不同');
    }
  }
});

test('用写好的文案盖模板（随机）：标题换成写的、每个平台的正文/封面标题换成写的、话题重排后仍是合法话题；标题序号和别的字段不动；不改输入', () => {
  const base = generatePublication(readPublishDraft({ name: '周末自驾', tracks: [] }), { subject: '周末自驾租车', points: '提前三天订\n车内空间大', category: 'auto' }, 'zh') as Publication;
  assert.ok(base);
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 4093 + 7);
    const tagsPool = ['自驾', '省钱', '周末 出游', '#已带井号', '', '😀', 'a'.repeat(40), '汉兰达', '汉兰达', '123'];
    const fresh = {
      titles: Array.from({ length: Math.floor(r() * 7) }, (_, i) => '写的标题' + i),
      platforms: Object.fromEntries(publishPlatforms.map((p) => [p, { caption: '写的正文 ' + p + seed, tags: Array.from({ length: Math.floor(r() * 9) }, () => tagsPool[Math.floor(r() * tagsPool.length)]!), coverTitle: '封面' + Math.floor(r() * 99) }])),
    } as Parameters<typeof mergeWritten>[1];
    const frozen = JSON.stringify([base, fresh]);
    const out = mergeWritten(base, fresh, r() < 0.5 ? 'zh' : 'en');
    assert.equal(JSON.stringify([base, fresh]), frozen, '输入被改了');
    assert.deepEqual(out.titles, fresh.titles);
    assert.equal(out.subject, base.subject);
    for (const p of publishPlatforms) {
      assert.equal(out.platforms[p].caption, fresh.platforms[p].caption);
      assert.equal(out.platforms[p].coverTitle, fresh.platforms[p].coverTitle);
      assert.equal(out.platforms[p].titleIndex, base.platforms[p].titleIndex);
      const tags = out.platforms[p].tags ? out.platforms[p].tags.split(' ') : [];
      assert.ok(tags.length <= 6 && tags.every((t) => /^#\S+$/.test(t) && Array.from(t).length <= 29), `seed ${seed} ${out.platforms[p].tags}`);
      assert.equal(new Set(tags.map((t) => t.toLowerCase())).size, tags.length);
      assert.ok(out.platforms[p].coverNote.includes(fresh.platforms[p].coverTitle), '封面建议要带上新的封面标题');
    }
  }
});

test('常见的联系方式、账号写法（v信、薇信、拆开写的微 信、6 位 QQ 号、账号、住址句子、pwd）也不能漏进文案', () => {
  const probes: [string, string][] = [
    ['v信：abc12345', 'abc12345'], ['薇信：abc12345', 'abc12345'], ['加我微 信 abc12345', 'abc12345'], ['QQ号 987654', '987654'], ['账号 zhangsan001', 'zhangsan001'],
    ['住在高新路88号', '高新路88号'], ['pwd: hunter2', 'hunter2'], ['AKIAIOSFODNN7EXAMPLE', 'AKIAIOSFODNN7'], ['Plate ABC-1234 call', 'ABC-1234'],
    ['mail me: john dot doe at gmail dot com', 'gmail dot com'], ['whatsapp +86 138', '+86'],
  ];
  const leaked: string[] = [];
  for (const [text, mark] of probes) {
    const out = generatePublication(readPublishDraft({ name: '', tracks: [] }), { subject: '周末自驾租车', points: text, category: 'auto' }, 'zh');
    if (JSON.stringify(out).includes(mark)) leaked.push(text);
  }
  assert.deepEqual(leaked, []);
});
