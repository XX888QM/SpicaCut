import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseTime, snapTime, timeOf } from './timing.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const FPS = [1, 12, 15, 23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60, 90, 120, 240];

test('帧起点换算（穷举 15 种帧率 × 帧号 0 到 200000）：向上取整到微秒后按播放器规则向下取帧一定回到原帧；snapTime 落在帧起点上、再吸附不动；帧起点严格递增', () => {
  let n = 0;
  for (const fps of FPS) {
    let prev = -1;
    for (let frame = 0; frame <= 200_000; frame++) {
      const us = timeOf(frame, fps);
      n++;
      assert.ok(us > prev, `fps ${fps} 帧 ${frame}：${us} 没有比前一帧大`);
      prev = us;
      assert.equal(Math.floor((us / 1e6) * fps + 1e-6), frame, `fps ${fps} 帧 ${frame} → ${us} 微秒，回不到原帧`);
      assert.equal(snapTime(us, fps), us, `fps ${fps} 帧 ${frame} 吸附后动了`);
    }
  }
  assert.equal(n, 3_000_015);
});

test('吸附（随机时间）：落在帧起点上、离原时间不超过半帧加 1 微秒、再吸附不动、单调不减', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 2003 + 1);
    const fps = FPS[Math.floor(r() * FPS.length)]!;
    const us = Math.floor(r() * 3.6e9);
    const s = snapTime(us, fps);
    assert.ok(Math.abs(s - us) <= 0.5e6 / fps + 1.5, `seed ${seed} fps ${fps} us ${us} → ${s}`);
    assert.equal(snapTime(s, fps), s);
    const us2 = us + Math.floor(r() * 1e6);
    assert.ok(snapTime(us2, fps) >= s, `seed ${seed} 不单调`);
    assert.equal(Math.floor((s / 1e6) * fps + 1e-6) * 1e6 / fps <= s + 1, true);
  }
});

function timecode(frame: number, nominal: number, parts: 2 | 3 | 4) {
  const total = Math.floor(frame / nominal), f = frame % nominal;
  const s = total % 60, m = Math.floor(total / 60) % 60, h = Math.floor(total / 3600);
  const pad = (v: number) => String(v).padStart(2, '0');
  if (parts === 2) return `${total}:${f}`.replace(/^(\d+):/, (_, a: string) => (Number(a) < 60 ? a : '0') + ':');
  if (parts === 3) return `${Math.floor(total / 60)}:${pad(s)}:${f}`;
  return `${h}:${pad(m)}:${pad(s)}:${f}`;
}

test('时间码（随机帧号 × 15 种帧率）：用显示帧数写出来的时间码读回来正好是那一帧的起点；写法 时:分:秒:帧 前面可以缺', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 7 + 13);
    const fps = FPS[Math.floor(r() * FPS.length)]!;
    const nominal = Math.round(fps);
    const frame = Math.floor(r() * 400_000);
    const want = timeOf(frame, fps);
    const full = timecode(frame, nominal, 4);
    assert.equal(parseTime(full, fps), want, `seed ${seed} fps ${fps} 帧 ${frame} 写成 ${full}`);
    assert.equal(parseTime(` ${full} `, fps), want);
    const sec = Math.floor(frame / nominal), f = frame % nominal;
    if (sec < 60) assert.equal(parseTime(`${sec}:${f}`, fps), want, `seed ${seed} 两段 ${sec}:${f}`);
    if (sec < 3600) assert.equal(parseTime(`${Math.floor(sec / 60)}:${sec % 60}:${f}`, fps), want, `seed ${seed} 三段`);
  }
});

test('时间码（穷举 帧 0 到 nominal+3 × 秒 0 到 63 × 分 0 到 63，3 种帧率）：帧、秒、分任何一个超过进位就拒绝，没超过就是对应帧', () => {
  for (const fps of [24, 29.97, 120]) {
    const nominal = Math.round(fps);
    for (let m = 0; m <= 63; m += 1) {
      for (let s = 0; s <= 63; s++) {
        for (const f of [0, 1, nominal - 1, nominal, nominal + 3]) {
          const got = parseTime(`0:${m}:${s}:${f}`, fps);
          const ok = f < nominal && s < 60 && m < 60;
          if (ok) assert.equal(got, timeOf((m * 60 + s) * nominal + f, fps), `fps ${fps} 0:${m}:${s}:${f}`);
          else assert.equal(got, null, `fps ${fps} 0:${m}:${s}:${f} 应拒绝`);
        }
      }
    }
  }
});

test('秒数写法（随机微秒）：数字读回来是同一个微秒数；乱写的一律拒绝；结果不是 null 就是非负安全整数', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 99 + 5);
    const us = Math.floor(r() * 1e13);
    assert.equal(parseTime(String(us / 1e6), 30), us, `seed ${seed} us=${us}`);
  }
  const junk = ['', ' ', '.', '..5', '1.2.3', '-1', '+1', '1e3', '0x10', '１２', '١٢', '1,5', '1 2', 'a:b', '1:a', '::', '1::2', ':1:2', '1:2:3:4:5', '99999999999999999999', '9'.repeat(30) + ':00', '1:60', '0:0:60', '60:00:00', 'NaN', 'Infinity', '\u200b1', '1\u00a0', '٠:٠٠'];
  for (const j of junk) for (const fps of [30, 29.97, 0, -5, NaN, 0.3]) {
    const got = parseTime(j, fps);
    assert.ok(got === null || (Number.isSafeInteger(got) && got >= 0), `${JSON.stringify(j)}/${fps} → ${got}`);
  }
  for (const j of ['', ' ', '.', '-1', '1e3', '0x10', 'a:b', '::', '1::2', '1:2:3:4:5', 'NaN']) assert.equal(parseTime(j, 30), null, j);
  for (const fps of [0, -5, NaN, 0.3]) assert.equal(parseTime('0:1', fps), null, 'fps ' + fps);
});

test('秒数的三种写法（随机整数秒和小数位）：「5.」「.5」「05.50」这样省掉一头或补零的写法跟完整写法读成同一个数', () => {
  for (let seed = 1; seed <= 5000; seed++) {
    const r = rng(seed * 41 + 9);
    const whole = Math.floor(r() * 100000), digits = 1 + Math.floor(r() * 6);
    const frac = String(Math.floor(r() * 10 ** digits)).padStart(digits, '0');
    const fracUs = Number(frac.padEnd(6, '0'));
    assert.equal(parseTime(`${whole}.`, 30), whole * 1e6, `seed ${seed} 「${whole}.」`);
    assert.equal(parseTime(`.${frac}`, 30), fracUs, `seed ${seed} 「.${frac}」`);
    assert.equal(parseTime(`0${whole}.${frac}0`, 30), whole * 1e6 + fracUs, `seed ${seed} 「0${whole}.${frac}0」`);
  }
});

test('时间码的小时大到换成微秒不是安全整数时拒绝（穷举 4 种帧率 × 小时位 7 到 30 个 9），不回一个不准的大数；刚好还放得下的照常读', () => {
  for (const fps of [24, 29.97, 30, 60]) {
    for (let n = 7; n <= 30; n++) {
      assert.equal(parseTime(`${'9'.repeat(n)}:00:00:00`, fps), null, `fps ${fps} 小时 ${n} 个 9 应拒绝`);
    }
    assert.equal(parseTime('2000000:00:00:00', fps), timeOf(2_000_000 * 3600 * Math.round(fps), fps), `fps ${fps} 两百万小时还放得下`);
  }
});
