import { expect, test, type Page } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { recording, sources } from '../sources';

const OUT = recording('template-dialog.json');
const NORMAL = ['road', 'card', 'burn', 'menu', 'nail'];
const MAKE = ['make:product', 'make:car', 'make:promo', 'make:talk'];

type Rec = { used?: unknown; runs: { name: string; input: unknown }[]; toasts: string[] };
const rec = (page: Page) => page.evaluate(() => (window as unknown as { __tpl: Rec }).__tpl);

async function open(page: Page, id: string) {
  await page.goto(`/template.html?tpl=${encodeURIComponent(id)}`);
  await page.getByRole('button', { name: /放到播放头|开始做片子/ }).waitFor();
  const themes = page.getByRole('radiogroup', { name: '配色' }).getByRole('radio');
  if ((await themes.count()) > 1) await themes.nth(1).click();
}

test('30 套模板：对话框拼出来的 fill（配色、每段素材、改字）录下来', async ({ page }) => {
  const out: { template: string; picks: string[]; fill: unknown }[] = [];
  for (const id of NORMAL) {
    await open(page, id);
    const slots = page.locator('select[aria-label^="第 "]');
    const n = await slots.count();
    expect(n, `${id} 没有放素材的空位`).toBeGreaterThan(0);
    const picks: string[] = [];
    for (let i = 0; i < n; i++) {
      const opts = (await slots.nth(i).locator('option').evaluateAll((o) => o.map((x) => (x as HTMLOptionElement).value))).filter(Boolean);
      const v = n >= 3 && i === 1 ? '' : opts[i % opts.length] ?? '';
      if (v) await slots.nth(i).selectOption(v);
      picks.push(v);
    }
    const boxes = page.locator('form input:not([type]), form input[type=text], form textarea');
    for (let i = 0; i < Math.min(2, await boxes.count()); i++) {
      const max = Number((await boxes.nth(i).getAttribute('maxlength')) ?? 99);
      await boxes.nth(i).fill(`改字${i + 1}号`.slice(0, Math.max(1, max)));
    }
    await page.getByRole('button', { name: '放到播放头' }).click();
    const r = await rec(page);
    expect(r.used, `${id}：点了「放到播放头」，onUse 没收到 fill`).toBeTruthy();
    out.push({ template: id, picks, fill: r.used });
  }

  const make: { template: string; input: unknown }[] = [];
  for (const id of MAKE) {
    await open(page, id);
    const form = page.locator('form');
    const labels = await form.locator('label').evaluateAll((ls) => ls.map((l) => ({ text: (l.firstChild?.textContent ?? '').trim(), for: l.getAttribute('for') })));
    for (const l of labels) {
      if (!l.for) continue;
      const box = page.locator(`[id="${l.for}"]`);
      const tag = await box.evaluate((e) => e.tagName);
      const hint = (await box.getAttribute('placeholder')) ?? '';
      const times = /时间|秒|0:0|\d+\s/.test(hint) && tag === 'TEXTAREA';
      await box.fill(tag === 'TEXTAREA' ? (times ? '1 开场就说重点\n5 押金全退' : '第一条\n第二条') : `${l.text}填的字`.slice(0, 12));
    }
    for (const fs of await form.locator('fieldset').all()) {
      const btns = fs.locator('button[aria-pressed]');
      for (let i = 0; i < Math.min(2, await btns.count()); i++) await btns.nth(i).click();
    }
    await page.getByRole('button', { name: '开始做片子' }).click();
    await expect.poll(async () => (await rec(page)).runs.length, { message: `${id}：点了「开始做片子」，没叫 engine` }).toBeGreaterThan(0);
    const r = await rec(page);
    expect(r.runs[0]!.name).toBe('yunxin.make-film');
    make.push({ template: id, input: r.runs[0]!.input });
  }
  writeFileSync(OUT, JSON.stringify({ note: '「使用模板」对话框真拼出来的（tests/template-dialog.spec.ts 生成）：30 套的 fill → templates.test.ts；一键成片的 make-film 输入 → crates/engine 的 tests/inputs.rs', sources: sources(), normal: out, make }, null, 1));
});
