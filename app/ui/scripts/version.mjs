import { readFileSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const app = fileURLToPath(new URL('../../', import.meta.url));
const read = file => readFileSync(app + file, 'utf8');
const current = JSON.parse(read('src-tauri/tauri.conf.json')).version;
function patch(version) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
  if (!match || !Number.isSafeInteger(Number(match[3]) + 1)) throw Error('应用版本必须是三段数字');
  return match[1] + '.' + match[2] + '.' + (Number(match[3]) + 1);
}
let last;
try {
  last = JSON.parse(execFileSync('git', ['show', 'HEAD:app/src-tauri/tauri.conf.json'],
    { cwd: app, encoding: 'utf8', stdio: ['ignore','pipe','ignore'] })).version;
} catch (e) {
  if (e.status !== 128 && e.code !== 'ENOENT') throw e;
}
if (!last && process.argv[2] === '--patch') throw Error('找不到已提交的应用版本，未改写文件。请先核对当前版本。');
const next = patch(last ?? current);
if (last && current !== last && current !== next) throw Error('本轮应用版本应为 ' + next);
const plans = [
  ['src-tauri/tauri.conf.json', /(^  "version": ")([^"]+)/gm, 1],
  ['src-tauri/Cargo.toml', /(^version = ")([^"]+)/gm, 1],
  ['src-tauri/Cargo.lock', /(name = "yunxin-jianji-rs"\r?\nversion = ")([^"]+)/g, 1],
  ['ui/package.json', /(^  "version": ")([^"]+)/gm, 1],
  ['ui/package-lock.json', /("name": "spicacut-ui",\r?\n\s+"version": ")([^"]+)/g, 2],
  ['ui/src/api/mock.ts', /((?:app_info|app_check_update): .*?(?:version|current): ')([^']+)/g, 2],
];
const changes = plans.map(([file, pattern, count]) => {
  const original = read(file);
  const found = [...original.matchAll(pattern)];
  if (found.length !== count || found.some(m => m[2] !== current)) throw Error('版本不一致，请核对 ' + file);
  return [file, original, original.replace(pattern, (_, before) => before + next)];
});
if (process.argv[2] === '--patch' && current !== next) {
  for (const [file, original] of changes) if (read(file) !== original) throw Error('文件已被修改，请重新检查 ' + file);
  for (const [file, , updated] of changes) writeFileSync(app + file, updated);
  console.log(current + ' → ' + next);
} else {
  console.log('版本一致 ' + current);
}
