import { test } from 'node:test';
import assert from 'node:assert/strict';
import { followText, leaveText, mediaReveal, pickTab, pinnedClip, type TabNav } from './panelState.ts';

const video = { clip: 'v', text: false }, text = { clip: 't', text: true }, none = { clip: undefined, text: false };

test('按住时点空白取消选中，面板留空而不是画草稿页', () => {
  assert.equal(pinnedClip(video, none), null);
  assert.equal(pinnedClip(text, none), null);
});

test('按住时从文字拖到视频（或反过来），面板仍是按下时的片段', () => {
  assert.equal(pinnedClip(text, video), 't');
  assert.equal(pinnedClip(video, text), 'v');
});

test('没按住、按下时没选中、同类之间换选时跟着实时选区', () => {
  assert.equal(pinnedClip(null, video), undefined);
  assert.equal(pinnedClip(none, video), undefined);
  assert.equal(pinnedClip(video, { clip: 'w', text: false }), undefined);
});

test('因为选中文字切到文本页，取消选中后回到原页签', () => {
  const media: TabNav = { tab: 'media', back: null };
  const auto = followText(followText(media));
  assert.deepEqual(leaveText(pickTab(auto, 'text')), media);
});

test('用户自己切过页签就不再替他切', () => {
  const moved = pickTab(followText({ tab: 'media', back: null }), 'audio');
  assert.deepEqual(leaveText(moved), { tab: 'audio', back: null });
  const own: TabNav = { tab: 'text', back: null };
  assert.equal(leaveText(followText(own)), own);
});

test('选着文字时打开素材栏只是临时的，不存进偏好', () => {
  const closed = { showMedia: false, canMedia: false, pair: false };
  assert.equal(mediaReveal(true, closed, true), 'text-pane');
  assert.deepEqual(mediaReveal(false, closed, true), { media: true, chat: false, props: null });
  assert.equal(mediaReveal(false, { ...closed, showMedia: true }, true), null);
});
