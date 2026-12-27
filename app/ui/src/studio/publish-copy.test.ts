import assert from 'node:assert/strict';
import { test } from 'node:test';
import { generatePublication, mergeWritten, publicationFacts, publicationText, privacyKind, publishPlatforms, readPublishDraft, safeLines, skippedCount, type PublishDraft } from './publish-copy.ts';

const blank = { subject: '', points: '', category: 'auto' } as const;
const caption = (text: string, start = 0) => ({ id: `caption-${start}`, start, src_out: 2_800_000, source: { type: 'cue', text } });
const video = (len: number, srcOut = len) => ({ id: 'video', start: 0, len, src_out: srcOut, source: { type: 'video' } });
const empty = () => readPublishDraft({ name: '未命名草稿 2', tracks: [] });

test('跨行或相邻标题中的分段号码全部略过，不影响旁边的普通内容', () => {
  const pieces = ['周末计划', '预约 １３８', '0013', '8000 欢迎光临', '自驾出游'];
  assert.deepEqual(safeLines(pieces), ['周末计划', '自驾出游']);
  assert.deepEqual(safeLines([pieces.join('\n')]), ['周末计划', '自驾出游']);
});

test('空草稿需要主题或实际内容；手填主题可独立生成', () => {
  assert.equal(generatePublication(empty(), blank, 'zh'), null);
  assert.equal(generatePublication(empty(), { ...blank, category: 'product' }, 'zh'), null);
  const result = generatePublication(empty(), { ...blank, subject: '手冲咖啡的水温' }, 'zh');
  assert.ok(result);
  assert.equal(result.subject, '手冲咖啡的水温');
  assert.equal(result.category, 'food');
  assert.equal(new Set(result.titles).size, 5);
  assert.ok(result.titles.every((title) => title.includes(result.subject)));
  assert.ok(result.platforms.xiaohongshu.tags.includes('#美食分享'));
});

test('字幕、画面文字及模板填写内容按时间提取并去重', () => {
  const draft: PublishDraft = { name: '新建草稿', tracks: [
    { clips: [
      caption('检查轮胎胎压。', 2),
      caption('拍照记录车况。', 3),
      caption('检查轮胎胎压！', 4),
      { ...caption('这条已禁用'), disabled: true },
      { id: 'overlay', start: 0, src_out: 5, source: { type: 'text', text: '周末自驾租车' } },
      { id: 'template', start: 5, src_out: 5, source: { type: 'template', params: { fill: { texts: { title: '核对还车时间' } } } } },
    ] },
    { hidden: true, clips: [caption('看不到的旧价格')] },
  ] };
  const lines = readPublishDraft(draft);
  assert.deepEqual(lines.lines, ['周末自驾租车', '检查轮胎胎压。', '拍照记录车况。', '核对还车时间']);
  const result = generatePublication(lines, blank, 'zh');
  assert.ok(result);
  assert.equal(result.category, 'mobility');
  assert.equal(new Set(result.titles).size, 5);
  assert.ok(result.titles.some((title) => title.includes('检查轮胎胎压')));
  assert.equal(new Set(publishPlatforms.map((p) => result.platforms[p].caption)).size, 3);
  assert.match(result.platforms.douyin.caption, /周末自驾租车[\s\S]+检查轮胎胎压/);
  assert.match(result.platforms.xiaohongshu.caption, /- 检查轮胎胎压。\n- 拍照记录车况。\n- 核对还车时间/);
  assert.match(result.platforms.channels.caption, /分享给正在关注/);
  assert.ok(publishPlatforms.every((p) => !/旧价格|¥|￥|元|优惠|免费/.test(publicationText(result, p, 'zh'))));
});

test('字幕不延长成片，保留部分出现在成片中的字幕并排除旧报价', () => {
  const draft = readPublishDraft({ name: '周末自驾租车', tracks: [
    { kind: 'video', clips: [video(10_000_000, 20_000_000)] },
    { kind: 'caption', clips: [
      caption('取车时核对车内配件。', 9_500_000),
      caption('图片外的报价为299元。', 10_000_000),
      caption('旧活动报价99元。', 15_000_000),
    ] },
  ] });
  assert.deepEqual(draft.lines, ['取车时核对车内配件。']);
  const result = generatePublication(draft, blank, 'zh');
  assert.ok(result);
  for (const platform of publishPlatforms) assert.doesNotMatch(publicationText(result, platform, 'zh'), /99元|299元/);
  const justCaptions = readPublishDraft({ name: '未命名草稿', tracks: [{ kind: 'caption', clips: [caption('旧活动报价99元。')] }] });
  assert.equal(generatePublication(justCaptions, blank, 'zh'), null);
});

test('覆盖主题和要点会应用到三套当前文案，可选择不同品类', () => {
  const source = readPublishDraft({ name: '取车指南', tracks: [{ clips: [video(5_000_000), caption('拍照记录车况')] }] });
  const result = generatePublication(source, {
    subject: 'Portable coffee maker', points: 'Rinse the filter after use.\nRinse the filter after use!\nFits in a daypack.', category: 'product',
  }, 'en');
  assert.ok(result);
  assert.equal(result.category, 'product');
  assert.equal(new Set(result.titles.map((title) => title.toLowerCase())).size, 5);
  for (const platform of publishPlatforms) {
    assert.match(result.platforms[platform].caption, /Portable coffee maker/);
    assert.match(result.platforms[platform].caption, /Rinse the filter after use\./);
    assert.doesNotMatch(publicationText(result, platform, 'en'), /取车指南|拍照记录车况/);
    assert.match(result.platforms[platform].tags, /#ProductExperience/);
  }
  assert.equal(result.platforms.xiaohongshu.caption.match(/Rinse the filter/g)?.length, 1);
});

test('联系方式、隐藏控制字符、私有链接、标识符和分段联系方式不会自动生成', () => {
  const draft = readPublishDraft({ name: '客户案例', tracks: [{ clips: [
    video(5_000_000),
    caption('可折叠收纳'), caption('电话：１３８ ００１３ ８０００', 1),
    caption('微信号', 2), caption('private_handle_42', 3), caption('使用可替换配件', 4),
    caption('发送至 person@private.example', 5), caption('https://private.example/customer', 6),
    caption('扫码加 @\u200Bprivate_shop', 7), caption('订单号：ABC2026Z', 8),
    caption('电话是一三八零零一三八零零零', 9),
    { id: 'template', start: 10, source: { type: 'template', params: { fill: { texts: { address: '西安市雁塔区某某路 88 号', contact: 'unlabelled_contact' } } } } },
  ] },
  { id: 'yx-brand-abc', clips: [{ id: 'brand-end', start: 11, source: { type: 'text', text: 'unlabelled_brand_handle' } }] },
  { id: 'shop', clips: [{ id: 'shop-end', start: 12, source: { type: 'text', text: 'unlabelled_shop_handle' } }] }] });
  assert.deepEqual(draft.lines, ['可折叠收纳', '使用可替换配件']);
  assert.equal(generatePublication(empty(), { ...blank, subject: '电话：138-0013-8000' }, 'zh'), null);
  const result = generatePublication(draft, {
    ...blank, points: '真实尺寸见正文\nWeChat ID: special_789\n客服邮箱：direct@example.test',
    brand: { company: '远山器材', sellingPoints: '自带收纳袋\n联系微信：direct_owner', scripts: '可用清水清洗\n订单号：E49' },
  }, 'zh');
  assert.ok(result);
  const text = publishPlatforms.map((p) => publicationText(result, p, 'zh')).join('\n');
  assert.match(text, /远山器材/);
  assert.match(text, /自带收纳袋/);
  assert.match(text, /可用清水清洗/);
  assert.doesNotMatch(text, /138|abc2026z|private|direct|special_789|E49|unlabelled|88 号/i);
  assert.equal(result.platforms.xiaohongshu.tags.split(' ').filter((tag) => tag === '#远山器材').length, 1);
});

test('车牌和带标签的地址不会进入任何平台文案，保留普通的打码说明', () => {
  const draft = readPublishDraft({ name: '提车注意事项', tracks: [{ clips: [video(10_000_000),
    caption('画面中的京A12345是案例。'), caption('粤Ｂ·Ｄ１２３４５', 1), caption('车牌：内部登记文字', 2),
    caption('地址：南城区松林路 18 号', 3), caption('地址：', 4), caption('北城区松林路 9 号', 5),
    caption('车牌要打码。', 6),
  ] }] });
  assert.deepEqual(draft.lines, ['车牌要打码。']);
  const result = generatePublication(draft, { ...blank, points: '先核对车辆状态\n地址：不公开的取车地点' }, 'zh');
  assert.ok(result);
  for (const platform of publishPlatforms) {
    const text = publicationText(result, platform, 'zh');
    assert.match(text, /先核对车辆状态/);
    assert.doesNotMatch(text, /京A12345|粤Ｂ|内部登记|松林路|不公开的取车地点/);
  }
});

test('场记中的虚构凭据、分句账号、地址和本地路径不会变成发布文案', () => {
  const cases = [
    { lines: ['密码：invented-pass-demo'], hidden: 'invented-pass-demo' },
    { lines: ['access_token demo_access_fixture'], hidden: 'demo_access_fixture' },
    { lines: ['"access_token": "synthetic_token_sample"'], hidden: 'synthetic_token_sample' },
    { lines: ['refresh_token：\nrefresh_fixture_placeholder'], hidden: 'refresh_fixture_placeholder' },
    { lines: ['"client_secret": temporary_client_fixture'], hidden: 'temporary_client_fixture' },
    { lines: ['app_secret demo_app_fixture'], hidden: 'demo_app_fixture' },
    { lines: ['api_secret: demo_api_fixture'], hidden: 'demo_api_fixture' },
    { lines: ['-----BEGIN PRIVATE KEY-----\nfixture_only_not_key_material\n-----END PRIVATE KEY-----'], hidden: 'fixture_only_not_key_material' },
    { lines: ['微信号。', 'demo_handle_one'], hidden: 'demo_handle_one' },
    { lines: ['密码：', 'fictional-value-a'], hidden: 'fictional-value-a' },
    { lines: ['refresh_token:', 'fictional-value-b'], hidden: 'fictional-value-b' },
    { lines: ['Authorization: Bearer', 'fictional-value-c'], hidden: 'fictional-value-c' },
    { lines: ['微信号。demo_handle_two 欢迎咨询'], hidden: 'demo_handle_two' },
    { lines: ['微信号 demo_handle_demo 欢迎咨询'], hidden: 'demo_handle_demo' },
    { lines: ['地址是示例路9号'], hidden: '示例路9号' },
    { lines: ['本地位置：/Users/fictional-fixture/media/example.mov'], hidden: 'fictional-fixture' },
    { lines: ['来源：C:\\ExampleProfile\\private\\example.mov'], hidden: 'ExampleProfile' },
  ];
  for (const { lines, hidden } of cases) {
    const draft = readPublishDraft({ name: '未命名草稿', tracks: [{ clips: lines.map((text, start) => ({
      id: `text-${start}`, start, src_out: 5_000_000, source: { type: 'text', text },
    })) }] });
    assert.deepEqual(draft.lines, []);
    assert.equal(generatePublication(draft, blank, 'zh'), null);
    for (const language of ['zh', 'en'] as const) {
      const copy = generatePublication(draft, { ...blank, subject: '安全演示' }, language);
      assert.ok(copy);
      for (const platform of publishPlatforms) assert.ok(!publicationText(copy, platform, language).includes(hidden));
    }
  }
});

test('新版封面以主设计为准，旧封面文字只为老草稿读取', () => {
  const design = (text: string) => ({ layers: [{ source: { type: 'text', text } }] });
  const cover = { text: '已经失效的旧封面', main: 1, designs: [design('旁路封面'), design('当前主封面')] };
  const copy = generatePublication(readPublishDraft({ name: '未命名草稿', tracks: [], cover }), blank, 'zh');
  assert.ok(copy);
  assert.equal(copy.subject, '当前主封面');
  for (const platform of publishPlatforms) assert.doesNotMatch(publicationText(copy, platform, 'zh'), /旧封面|旁路封面/);
  assert.equal(readPublishDraft({ name: '未命名草稿', tracks: [], cover: { ...cover, designs: [{ layers: [] }] } }).subject, '');
  assert.equal(readPublishDraft({ name: '未命名草稿', tracks: [], cover: { ...cover, designs: [] } }).subject, '已经失效的旧封面');
});

test('复制整组读取当前平台选中的标题和手改后的字段', () => {
  const result = generatePublication(empty(), { ...blank, subject: '风景摄影入门' }, 'zh');
  assert.ok(result);
  result.titles[4] = '手改的标题';
  result.platforms.channels = { titleIndex: 4, caption: '手改的正文', tags: '#摄影心得', coverTitle: '封面短标题', coverNote: '封面排版提示' };
  assert.equal(publicationText(result, 'channels', 'zh'), '手改的标题\n\n手改的正文\n\n#摄影心得\n\n封面标题\n封面短标题\n\n封面建议\n封面排版提示');
  assert.doesNotMatch(publicationText(result, 'douyin', 'zh'), /手改的标题|手改的正文/);
});

test('AI 写的文案盖在模板上；发给 AI 的要点不含联系方式；模板本身每次一样', () => {
  const draft = readPublishDraft({ name: '新建草稿', tracks: [{ clips: [video(9_000_000), caption('周末自驾去郊外。'), caption('电话 13800138000。', 3)] }] });
  const input = { ...blank, subject: '周末自驾' };
  const facts = publicationFacts(draft, input)!;
  assert.ok(facts.points.length && facts.points.every((p) => !p.includes('13800138000')));
  const base = generatePublication(draft, input, 'zh')!;
  assert.deepEqual(generatePublication(draft, input, 'zh'), base);
  const one = { caption: '甲正文', tags: ['自驾', '周末'], coverTitle: '甲封面' };
  const merged = mergeWritten(base, { titles: ['a', 'b', 'c', 'd', 'e'], platforms: { douyin: one, xiaohongshu: one, channels: one } }, 'zh');
  assert.deepEqual(merged.titles, ['a', 'b', 'c', 'd', 'e']);
  assert.equal(merged.platforms.douyin.caption, '甲正文');
  assert.equal(merged.platforms.douyin.tags, '#自驾 #周末');
  assert.ok(merged.platforms.douyin.coverNote.includes('甲封面'));
  assert.equal(merged.platforms.channels.titleIndex, base.platforms.channels.titleIndex);
});

const KEPT = [
  '到手价只要12999元', 'iPhone 16 128G 现货', '累计服务50000位车主', '账号注册就送券', '住在小区门口的街坊看过来',
  '支持微信支付', '日租 199 元起', '原价 12800 现价 9999', '2026-12-23 开业', '凭身份证免费入园', '抖音账号运营课', '住在山里的民宿',
  '2024 款', '密码8位以上更安全', '住在这里3年了',
  '取车地址在机场，7座商务车现车', '门店地址在曲江，5座7座都有现车',
];
const BLOCKED = [
  '电话 13812345678', '客服 029-8888 6666', '微信：yunxin_8899', '加V信 abc12345 领券', 'QQ 123456789',
  '身份证 610102199001011234', '住在雁塔区科技路 8 号 2 单元', '密码 abc123', '口令 芝麻开门8899', 'QQ 123456',
  '门锁密码123456', '验证码482913', '客户住在阳光小区3-2-501', '地址是示例市海棠区春风一路阳光城1幢', '加我抖音@sample888', '关注@星河租车',
];

test('隐私对照表：普通价格和说法保留，号码、账号、住址、口令拦下，跟外壳同一套', () => {
  for (const line of KEPT) assert.deepEqual(safeLines([line]), [line], line);
  for (const line of BLOCKED) assert.deepEqual(safeLines([line]), [], line);
});

test('没用上的句子数得出来，主题命中时分清联系方式和口令，价格主题照常', () => {
  const draft = readPublishDraft({ name: '', tracks: [{ clips: [video(9_000_000), caption('微信：yunxin_8899'), caption('支持微信支付', 1)] }] });
  assert.equal(skippedCount(draft, blank), 1);
  assert.equal(skippedCount(draft, { ...blank, points: '到手价只要12999元\n电话 13812345678\nQQ 123456' }), 2);
  assert.equal(privacyKind('到手价只要12999元'), null);
  assert.equal(privacyKind('电话 13812345678'), 'contact');
  assert.equal(privacyKind('密码 abc123'), 'secret');
  assert.equal(privacyKind('门锁密码123456'), 'secret');
});
