import * as React from 'react';
import { createRoot } from 'react-dom/client';
import { call } from '../../api';
import { applyLang } from '../../i18n/index.ts';
import { ChatPanel } from '../../chat/ChatPanel';

applyLang('zh');
await call('settings_set', { patch: { ai: { provider: 'custom', baseUrl: 'https://example.invalid/v1', model: 'test', keys: { custom: null } } } });
Object.assign(window, { __chat: { call } });
createRoot(document.getElementById('root')!).render(<ChatPanel draftId="d1" open onOpen={() => {}} ask={null} />);
