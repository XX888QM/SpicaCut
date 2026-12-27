import assert from 'node:assert/strict';
import test from 'node:test';
import { modelSettings } from './modelSettings.ts';

const baseUrl = 'https://example.org/v1';
const ai = { provider: 'custom' as const, baseUrl, model: 'demo', keys: { custom: '••••' }, vision: true, thinking: false };

test('a new address needs its own key and fresh preview permission', () => {
  const address = 'https://example.net/v1';
  const changed = modelSettings(ai, address, ai.model, '');
  assert.equal(changed.savedKey, false);
  assert.equal(changed.canSave, false);
  assert.equal(changed.canAllow, false);
  assert.equal(changed.patch.vision, false);
  assert.equal(changed.patch.keys, undefined);
  const filled = modelSettings(ai, address, ai.model, 'replacement');
  assert.equal(filled.canSave, true);
  assert.equal(filled.canAllow, false);
  assert.equal(filled.patch.vision, false);
});

test('a new model can use the existing key but needs fresh preview permission', () => {
  const changed = modelSettings(ai, baseUrl, 'other', '');
  assert.equal(changed.canSave, true);
  assert.equal(changed.canAllow, false);
  assert.deepEqual(changed.patch, { baseUrl, model: 'other', vision: false });
});

test('only a saved, complete configuration allows opt-in and saving never grants it', () => {
  const saved = modelSettings({ ...ai, vision: false }, baseUrl, ai.model, '');
  assert.equal(saved.canAllow, true);
  assert.deepEqual(saved.patch, { baseUrl, model: ai.model });
  assert.equal(modelSettings(ai, baseUrl, ' ', '').canSave, false);
  assert.equal(modelSettings({ ...ai, keys: {} }, baseUrl, ai.model, ' ').canAllow, false);
  assert.equal(modelSettings(ai, baseUrl, ai.model, 'replacement').canAllow, false);
});
