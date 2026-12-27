import { test } from 'node:test';
import assert from 'node:assert/strict';
import { editorTakesDrop } from './drop.ts';

test('有 aria-modal 的框开着不收，没有就收', () => {
  const doc = (open: boolean) => ({ querySelector: (s: string) => (open && s === '[aria-modal="true"]' ? ({} as Element) : null) });
  assert.equal(editorTakesDrop(doc(false)), true);
  assert.equal(editorTakesDrop(doc(true)), false);
});
