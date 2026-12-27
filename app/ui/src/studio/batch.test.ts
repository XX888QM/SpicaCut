import { test } from 'node:test';
import assert from 'node:assert/strict';
import { batchBrand, batchDetails, batchQueue, confirmMedia, editBatchRow, isBatchRequest, parseBatchInstruction, parseBatchTable, groupMedia, fillMedia, fillDetails, emptyRow, quoteIssue, resolveBatchVoice, withQuote } from './batchPlan.ts';
import { newBrand } from './brandKit.ts';

test('多条制作提供本地入口，普通问题与导出命令不误判', () => {
  assert.ok(isBatchRequest('把今天拍的十台车剪成十条抖音视频，每条30秒，自动配音'));
  assert.ok(isBatchRequest('制作 ５ 条商品视频'));
  for (const text of ['导出 10 条视频', '剪一条旅行视频', '两台车怎么租', '制作 101 条视频']) assert.equal(isBatchRequest(text), false);
});

test('十台车指令只给出可确认的设置', () => {
  assert.deepEqual(parseBatchInstruction('今天拍的十台车剪成十条抖音视频，每条30秒，自动配音，带门店信息，价格放在最后，全部导出'), {
    count: 10, seconds: 30, template: 'car', needShop: true, needPrice: true, voice: true, music: true,
    omitShop: false, omitPrice: false, priceLast: true, exportAll: true, douyin: true,
  });
  const next = parseBatchInstruction('二十款电商产品，十五秒，不要配音，无配乐，价格放开头');
  assert.equal(next.count, 20);
  assert.equal(next.seconds, 15);
  assert.equal(next.template, 'product');
  assert.equal(parseBatchInstruction('百条视频，每条一百二十秒').seconds, 120);
  assert.equal(parseBatchInstruction('百条视频').count, 100);
  assert.ok(!next.priceLast && !next.voice && !next.music);
  assert.equal(withQuote('车型\n卖点', '价格', true), '车型\n卖点\n价格');
  assert.equal(withQuote('介绍', '价格', false), '价格\n介绍');
});

test('否定词区分并列与独立指令，不能从导入表格或已有品牌补回排除的字段', () => {
  for (const text of ['不需要配音', '不需要 自动配音', '别加配音', '配音不要', '无需旁白']) {
    assert.equal(parseBatchInstruction(text).voice, false, text);
  }
  const [item] = parseBatchTable('车型,价格,卖点\n样车,8万元,天窗')!;
  for (const text of ['不要价格，不要门店信息', '不要价格和门店信息', '不显示价格、门店信息', '门店信息和报价都不要']) {
    const plan = parseBatchInstruction(text);
    assert.ok(!plan.needShop && !plan.needPrice, text);
    assert.deepEqual(batchDetails(plan, '测试店', '联系地址', item!.price), { shop: '', contact: '', price: '' });
  }
  for (const text of ['只加字幕', '仅字幕', '配音改为只要字幕', '仅生成字幕和背景音乐']) {
    assert.equal(parseBatchInstruction(text).voice, false, text);
  }
  assert.equal(parseBatchInstruction('只加字幕，改成自动配音').voice, true);
  const mixed = parseBatchInstruction('做十条，不用配音和背景音乐，保留门店信息，不要报价');
  assert.ok(!mixed.voice && !mixed.music && mixed.needShop && !mixed.needPrice);
  assert.deepEqual(batchDetails(mixed, '测试店', '联系地址', item!.price), { shop: '测试店', contact: '联系地址', price: '' });
  const corrected = parseBatchInstruction('不要价格，改成价格放最后，带配音但不要配乐，不带门店信息');
  assert.ok(corrected.needPrice && corrected.priceLast && corrected.voice && !corrected.music && corrected.omitShop);
  assert.deepEqual(batchDetails(parseBatchInstruction('十条'), '测试店', '联系地址', item!.price),
    { shop: '测试店', contact: '联系地址', price: '8万元' });
});

test('品牌本机声音失效时提示并传默认值，无可用声音时只允许仅字幕', () => {
  const installed = [{ id: 'Tingting' }];
  assert.equal(resolveBatchVoice('say:missing', null).issue, 'common.loading');
  assert.equal(resolveBatchVoice('say:missing', []).issue, 'brand.noVoice');
  assert.deepEqual(resolveBatchVoice('say:missing', installed), { voice: true, voiceId: '', fallback: true, issue: '' });
  assert.deepEqual(resolveBatchVoice('say:Tingting', installed), { voice: true, voiceId: 'say:Tingting', fallback: false, issue: '' });
  assert.deepEqual(resolveBatchVoice('', []), { voice: false, voiceId: '', fallback: false, issue: '' });
});

test('CSV、TSV、换行、引号、错列和超限', () => {
  assert.deepEqual(parseBatchTable('\uFEFF卖点,车型,价格\r\n"多行\n""亮点""",A,"8,000 元"'), [
    { name: 'A', features: '多行\n"亮点"', price: '8,000 元' },
  ]);
  assert.equal(parseBatchTable('A\t100\t新款,现货')?.[0]?.features, '新款,现货');
  for (const s of ['A,1,"x', 'A,1,x,y', 'A,1', '车型,价格,卖点', 'A,1,x\n'.repeat(101)]) assert.equal(parseBatchTable(s), null);
});

test('20 组按自然顺序对应表格，过滤同名前缀目录和音频，修复时不影响已完成项', () => {
  const paths = Array.from({length: 20}, (_, i) => ['/a/' + (20-i) + '/2.mp4', '/a/' + (20-i) + '/1.jpg']).flat();
  const media = groupMedia([...paths, '/a/1/a.wav', '/ab/other.png', '/a/.hidden/photo.png', '/a/../other.png', '/a/1/.private.mp4'], '/a');
  assert.equal(media.length, 20);
  assert.deepEqual(media[1], ['/a/2/1.jpg', '/a/2/2.mp4']);
  const table = Array.from({ length: 20 }, (_, i) => ({ name: String(i+1), price: '10', features: '' }));
  const rows = fillDetails(fillMedia([emptyRow()], media), table);
  assert.deepEqual(rows[9]?.paths, ['/a/10/1.jpg', '/a/10/2.mp4']);
  assert.equal(rows[9]?.name, '10');
  rows[0]!.draft = 'p1';
  assert.equal(fillDetails(rows, [...table].reverse())[0], rows[0]);
  assert.equal(fillMedia(rows, [['/a/another.mp4']])[0], rows[0]);
});

test('表格倒序、嵌套子文件夹和全角编号，先选素材或先贴表格都能唯一匹配', () => {
  const table = parseBatchTable('唯一编号\t车型\t价格\t卖点\nＢ０２\t同款\t２９９元/天\tB\nA01\t同款\t199元/天\tA')!;
  const media = groupMedia(['/a/a01-车/内饰/1.jpg', '/a/B02 车/1.jpg'], '/a');
  for (const rows of [
    fillDetails(fillMedia([emptyRow()], media, '/a'), table),
    fillMedia(fillDetails([emptyRow()], table), media, '/a'),
  ]) {
    assert.equal(rows.length, 2);
    assert.ok(rows.every(row => !row.review));
    assert.equal(rows.find(r => r.paths[0]?.includes('a01'))?.price, '199元/天');
    assert.equal(rows.find(r => r.paths[0]?.includes('B02'))?.features, 'B');
  }
  const models = fillDetails(fillMedia([emptyRow()], [['/a/AB.mp4'], ['/a/A.png']]), parseBatchTable('A,1元,A\nAB,2元,AB')!);
  assert.deepEqual(models.map(r => [r.name, r.review]), [['AB', false], ['A', false]]);
  const folders = parseBatchTable('文件夹,车型,价格,卖点\n02门口,门店乙,9万元,隔离门口\n01展厅,门店甲,8万元,隔离展厅')!;
  const groups = groupMedia(['C:\\a\\02门口\\1.mp4', 'C:\\a\\01展厅\\1.jpg'], 'C:\\a');
  assert.deepEqual(fillDetails(fillMedia([emptyRow()], groups, 'C:\\a'), folders).map(r => [r.name, r.review]),
    [['门店甲', false], ['门店乙', false]]);
  const named = ['甲车', '乙车'].map((name, i) => ({ ...emptyRow(), name, paths: ['/a/' + i + '.jpg'] }));
  assert.deepEqual(fillDetails(named, parseBatchTable('乙车,299元,x\n甲车,199元,y')!).map(r => [r.price, r.review]),
    [['199元', false], ['299元', false]]);
});

test('同名、重复编号、缺失和冲突的组不能直接生成，手动换组后另一组仍需核对', () => {
  const media = fillMedia([emptyRow()], [['/a/A/1.jpg'], ['/a/B/1.jpg']], '/a');
  for (const text of ['A,1元,甲\nA,2元,乙', '编号,车型,价格\nA,甲,1元\nA,乙,2元', '甲,1元,x\n乙,2元,y',
    '文件夹,编号,车型,价格\nA,B,甲,1元\nB,A,乙,2元']) {
    const rows = fillDetails(media, parseBatchTable(text)!);
    assert.ok(rows.every(r => r.review));
    const swapped = confirmMedia(rows, 0, 1);
    assert.deepEqual(swapped.map(r => [r.paths[0], r.review]), [['/a/B/1.jpg', false], ['/a/A/1.jpg', true]]);
    const confirmed = confirmMedia(swapped, 1, 1);
    assert.ok(confirmed.every(r => !r.review));
    confirmed[0]!.draft = 'done';
    assert.equal(confirmMedia(confirmed, 1, 0), confirmed);
  }
  const missing = fillDetails(media, parseBatchTable('B,299元/天,现车')!);
  assert.ok(missing[0]?.review && !missing[0]?.price);
  assert.equal(missing[1]?.price, '299元/天');
  assert.equal(parseBatchTable('车型,报价,报价\nA,1元,2元'), null);
});

test('手动换片后旧来源失效，重填表格或恢复草稿不能代替人工核对', () => {
  const table = parseBatchTable('文件夹,车型,价格\nA,甲车,199元/天')!;
  const [row] = fillDetails(fillMedia([emptyRow()], [['/素材/A/1.jpg']], '/素材'), table);
  assert.equal(row!.source, 'A');
  const added = editBatchRow(row!, { paths: [...row!.paths, '/素材/B/2.jpg'] });
  assert.equal(added.source, undefined);
  assert.ok(fillDetails([added], table)[0]!.review);
  const replaced = editBatchRow(added, { paths: added.paths.slice(1) });
  const restored = JSON.parse(JSON.stringify([replaced]));
  const next = fillDetails(restored, table);
  assert.equal(next[0]!.source, undefined);
  assert.deepEqual(next[0]!.paths, ['/素材/B/2.jpg']);
  assert.ok(next[0]!.review);
  assert.ok(fillDetails(next, parseBatchTable('文件夹,车型,价格\nB,乙车,299元/天')!)[0]!.review);
  assert.equal(confirmMedia(next, 0, 0)[0]!.review, false);
  const cleared = editBatchRow(replaced, { paths: [] });
  assert.ok(fillMedia([cleared], [['/素材/A/1.jpg']], '/素材')[0]!.review);
  assert.ok(!editBatchRow(emptyRow(), { paths: ['/素材/A/1.jpg'] }).review);
});

test('换表时保留已完成和未变的手改内容，换价或换车后不沿用旧话术', () => {
  const media = fillMedia([emptyRow()], [['/a/A/1.jpg'], ['/a/B/1.jpg'], ['/a/C/1.jpg']], '/a');
  const rows = fillDetails(media, parseBatchTable('A,1元,甲\nB,2元,乙\nC,3元,丙')!);
  rows[0]!.draft = 'created';
  rows[1]!.custom = '旧报价是2元';
  rows[2]!.custom = '保留的介绍';
  const next = fillDetails(rows, parseBatchTable('B,20元,乙\nC,3元,丙\nA,10元,甲')!);
  assert.equal(next[0], rows[0]);
  assert.equal(next[1]?.price, '20元');
  assert.equal(next[1]?.custom, undefined);
  assert.equal(next[2]?.custom, '保留的介绍');
  assert.equal(fillDetails(rows, parseBatchTable('新车型,2元,乙')!)[1]?.custom, undefined);
});

test('只有带单位的金额才可报价，禁报价与可选空报价不阻塞，正文旧价格不能混入', () => {
  const plan = parseBatchInstruction('要求报价');
  assert.equal(quoteIssue(plan, '', ''), 'batch.needPrice');
  for (const price of ['299', '299/天', '元', '8万公里', '199元\n另收100元', '9.2.2元', '-1元', 'USD 299元', '￥199美元', '€199 GBP/天']) {
    assert.equal(quoteIssue(plan, price, ''), 'batch.needUnit', price);
  }
  for (const price of ['299元/天', '8.8万元', '￥ 299', '8,800 元', 'USD 99/day', '$99', '２８８元起', '2万', 'CNY 299元/天', '$88 USD']) {
    assert.equal(quoteIssue(plan, price, '续航600公里，已行驶2万公里'), '', price);
  }
  for (const body of ['旧价 199 元', '日租199', '¥299', 'The price is CNY 88/day.', '原价199/天', '今日特价１９９／天', '仅需 199 / 月', '199/day']) {
    assert.equal(quoteIssue(plan, '299元/天', body), 'batch.duplicate', body);
    assert.equal(quoteIssue(parseBatchInstruction('不要报价'), '', body), 'batch.duplicate', body);
  }
  assert.equal(quoteIssue(parseBatchInstruction('不要报价'), '199', '只介绍车型'), '');
  assert.equal(quoteIssue(parseBatchInstruction('不要报价'), '199', '售价199元'), 'batch.duplicate');
  assert.equal(quoteIssue(parseBatchInstruction('门店介绍'), '', '只介绍门店'), '');
  assert.deepEqual(parseBatchTable('车型,卖点\nA,全景天窗'), [{ name: 'A', price: '', features: '全景天窗' }]);
});

test('租金、日周月租和按时计费均算报价，里程和其他数量不误伤', () => {
  const omit = parseBatchInstruction('不要日租价'), plan = parseBatchInstruction('租金放开头');
  assert.ok(omit.omitPrice && plan.needPrice && !plan.priceLast);
  assert.equal(parseBatchTable('车型,日租金,卖点\nA,199元/天,省油')?.[0]?.price, '199元/天');
  const quotes = ['日租价199', '每天租金199', '租金199一天', '日租金199，周租金999', '周租金999', '月租两千', '年租费 8888',
    '每小时 99', '包月999', '租金每周999', '199一小时', '租金199一小时', '租车费只需99', '租赁费：９９', '199/晚', '99/星期', '5万多公里，周租金999'];
  for (const text of quotes) {
    assert.equal(quoteIssue(omit, '', text), 'batch.duplicate', text);
    assert.equal(quoteIssue(plan, '299元/天', text), 'batch.duplicate', text);
  }
  for (const text of ['里程5万多公里', '5 万余 公里', '5万公里/年', '五万多公里', '1.5 万 km', '每天199公里', '每小时80公里', '每天8点发车', '每周3次', '7座商务车', '5000万像素']) {
    assert.equal(quoteIssue(omit, '', text), '', text);
    assert.equal(quoteIssue(plan, '5万', text), '', text);
  }
  const brand = { ...newBrand(), company: '门店', sellingPoints: '日租金199\n里程5万多公里' };
  assert.equal(batchBrand(brand, plan, { ...emptyRow(), price: '5万' }, '门店').features, '里程5万多公里');
});

test('试剪只建首条，首条失败时重试同一条，确认后仅继续未完成和失败组', () => {
  const rows = [emptyRow(), emptyRow(), emptyRow(), emptyRow()];
  assert.deepEqual(batchQueue([emptyRow()]), [0]);
  assert.deepEqual(batchQueue(rows), [0]);
  rows[0]!.error = 'failed';
  assert.deepEqual(batchQueue(rows), [0]);
  rows[0]!.draft = 'first';
  assert.deepEqual(batchQueue(rows), [1, 2, 3]);
  rows[1]!.error = 'failed';
  rows[2]!.draft = 'third';
  assert.deepEqual(batchQueue(JSON.parse(JSON.stringify(rows))), [1, 3]);
  rows[1]!.draft = 'second';
  rows[3]!.draft = 'fourth';
  assert.deepEqual(batchQueue(rows), []);
});
