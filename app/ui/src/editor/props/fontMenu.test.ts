import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fontMenu, latest, matchScore, pushRecent, RECENT_MAX, usedFonts } from './fontMenu.ts';

const fonts = [
  { family: 'Smiley Sans', name: '得意黑' },
  { family: 'Songti SC', name: '宋体' },
  { family: 'PingFang SC', name: '苹方' },
  { family: 'Helvetica', name: 'Helvetica', cjk: false },
  { family: 'Helvetica Neue', name: 'Helvetica Neue', cjk: false },
  { family: 'Arial', name: 'Arial', cjk: false },
];
const ids = (g: { rows: { family: string }[] }) => g.rows.map((r) => r.family);

test('分组：草稿里用到的（草稿带的在最前）→ 最近用的 → 中日韩 → 西文；没有的字体照原名标出来', () => {
  const own = [{ family: 'My Hand', file: 'assets/fonts/my.woff2' }];
  const menu = fontMenu({ fonts, own, used: ['Songti SC', 'Gone Font', 'My Hand'], recent: ['Arial', 'Not Here', 'Smiley Sans'] });
  assert.deepEqual(menu.map((g) => g.id), ['inDraft', 'recent', 'cjk', 'latin']);
  assert.deepEqual(ids(menu[0]!), ['My Hand', 'Songti SC', 'Gone Font'], '草稿带的字体排最前，不重复');
  assert.equal(menu[0]!.rows[0]!.draftFile, 'assets/fonts/my.woff2', '草稿带的字体按需加载要用它的文件');
  assert.ok(menu[0]!.rows[2]!.gone && !menu[0]!.rows[1]!.gone, '电脑上没有、草稿也没带的才标');
  assert.deepEqual(ids(menu[1]!), ['Arial', 'Smiley Sans'], '最近用的：新的在前，已经没有的字体不列');
  assert.deepEqual(ids(menu[2]!), ['Smiley Sans', 'Songti SC', 'PingFang SC'], '中日韩：照外壳给的顺序（字体包在前）');
  assert.deepEqual(ids(menu[3]!), ['Helvetica', 'Helvetica Neue', 'Arial']);
  assert.deepEqual(fontMenu({ fonts, own: [], used: [], recent: [] }).map((g) => g.id), ['cjk', 'latin']);
});

test('搜：中文名、英文名都认，最像的在前，搜的时候不列最近用的', () => {
  const menu = fontMenu({ fonts, own: [], used: ['Helvetica Neue'], recent: ['Arial'], query: 'helvetica' });
  assert.deepEqual(menu.map((g) => g.id), ['inDraft', 'latin']);
  assert.deepEqual(ids(menu[1]!), ['Helvetica', 'Helvetica Neue'], '整个一样的在前');
  assert.deepEqual(ids(fontMenu({ fonts, own: [], used: [], recent: [], query: '得意' })[0]!), ['Smiley Sans']);
  assert.deepEqual(ids(fontMenu({ fonts, own: [], used: [], recent: [], query: 'neue' })[0]!), ['Helvetica Neue'], '某个词开头一样');
  assert.deepEqual(fontMenu({ fonts, own: [], used: [], recent: [], query: '没有这款' }), []);
  assert.equal(matchScore({ family: 'Songti SC', name: '宋体' }, '宋'), 3);
  assert.equal(matchScore({ family: 'Songti SC', name: '宋体' }, 'sc'), 2);
});

test('草稿里用到的字体：每段字、几个字单独改的、多条时间线、复合片段里面都算，模板参数里的字体编号不算', () => {
  const project = {
    tracks: [
      { clips: [{ source: { type: 'text', style: { font: 'Songti SC' }, runs: [{ from: 0, to: 2, font: 'Kaiti SC' }, { from: 2, to: 3 }] } },
        { source: { type: 'template', template: 'burn', params: { fill: { vars: { font: 'hei' } } } } },
        { source: { type: 'text', style: { font: '' } } }] },
      { style: { font: 'Track Caption Font' }, clips: [{ source: { type: 'compound', project: { tracks: [{ clips: [{ source: { type: 'text', style: { font: 'Inside' } } }] }] } } }] },
    ],
    timelines: [{ id: 't2', body: { tracks: [{ clips: [{ source: { type: 'cue', style: { font: 'Other Timeline' } } }] }] } }],
  };
  assert.deepEqual(usedFonts(project).sort(), ['Inside', 'Kaiti SC', 'Other Timeline', 'Songti SC', 'Track Caption Font']);
  assert.deepEqual(usedFonts(null), []);
});

test('最近用的：选了放最前，不重复，最多 8 个，默认字体不记', () => {
  let list: string[] = [];
  for (let i = 0; i < 10; i++) list = pushRecent(list, `F${i}`);
  assert.equal(list.length, RECENT_MAX);
  assert.equal(list[0], 'F9');
  assert.deepEqual(pushRecent(list, 'F5').slice(0, 2), ['F5', 'F9']);
  assert.equal(pushRecent(list, 'F5').length, RECENT_MAX);
  assert.deepEqual(pushRecent(['A'], ''), ['A']);
});

test('试看：一次只发一个，快速划过只发头尾，最后停在哪个画面就是哪个；跟上次一样的不重发', async () => {
  const sent: (string | null)[] = [];
  let done: (() => void)[] = [];
  const send = (v: string | null) => { sent.push(v); return new Promise<void>((r) => done.push(r)); };
  const flush = async () => { while (done.length) { const d = done; done = []; d.forEach((r) => r()); await new Promise((r) => setTimeout(r, 0)); } };
  const show = latest(send, null);
  show('A'); show('B'); show('C'); show('D');
  assert.deepEqual(sent, ['A'], '发着的时候不再发');
  await flush();
  assert.deepEqual(sent, ['A', 'D'], '发完接着发最后指着的那款，中间划过的不发');
  show('D');
  await flush();
  assert.deepEqual(sent, ['A', 'D'], '跟上次一样的不重发');
  show('E'); show(null);
  await flush();
  assert.deepEqual(sent, ['A', 'D', 'E', null], '关掉：最后一定发收起');
  show(null);
  await flush();
  assert.equal(sent.length, 4, '已经收起了不再发');
  const failing = latest((v: string | null) => { sent.push(v); return Promise.reject(new Error('x')); }, null);
  failing('F'); failing(null);
  await new Promise((r) => setTimeout(r, 0)); await new Promise((r) => setTimeout(r, 0));
  assert.deepEqual(sent.slice(4), ['F', null]);
  const quiet: unknown[] = [];
  latest((v: string | null) => { quiet.push(v); return Promise.resolve(); }, null)(null);
  assert.deepEqual(quiet, []);
});
