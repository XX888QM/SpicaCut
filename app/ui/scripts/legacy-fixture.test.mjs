import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { copyOldDraft } from './legacy-fixture.mjs';

test('旧稿、配置目录和设置文件为链接时，验收只在新副本写入', t => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'old-draft-'));
  t.after(() => fs.rmSync(tmp, { recursive: true, force: true }));
  const real = path.join(tmp, 'real'), link = path.join(tmp, 'link'), external = path.join(tmp, 'other');
  fs.mkdirSync(real);
  fs.writeFileSync(path.join(real, 'film.html'), 'film');
  fs.symlinkSync(real, link);
  assert.throws(() => copyOldDraft(link, path.join(tmp, 'a')), /普通目录/);
  fs.mkdirSync(external);
  const sentinel = path.join(external, 'settings.json'), meta = path.join(real, '.openfilm');
  fs.writeFileSync(sentinel, 'untouched');
  fs.symlinkSync(external, meta);
  copyOldDraft(real, path.join(tmp, 'b'));
  fs.unlinkSync(meta);
  fs.mkdirSync(meta);
  fs.symlinkSync(sentinel, path.join(meta, 'settings.json'));
  copyOldDraft(real, path.join(tmp, 'c'));
  for (const name of ['b', 'c']) {
    assert.equal(JSON.parse(fs.readFileSync(path.join(tmp, name, '.openfilm/settings.json'), 'utf8')).fps, 29.97);
    assert.equal(fs.readFileSync(path.join(tmp, name, 'film.html'), 'utf8'), 'film');
  }
  fs.symlinkSync(external, path.join(real, 'assets'));
  assert.throws(() => copyOldDraft(real, path.join(tmp, 'd')), /普通文件/);
  assert.equal(fs.readFileSync(sentinel, 'utf8'), 'untouched');
  assert.equal(fs.lstatSync(path.join(meta, 'settings.json')).isSymbolicLink(), true);
});
