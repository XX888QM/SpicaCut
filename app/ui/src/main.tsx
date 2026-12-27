import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import './styles.css';
import { inTauri, type MenuAction } from './api';
import { mock } from './api/mock';
import { initTheme, setTheme } from './theme';
import { initLang, setLang } from './i18n/settings';

initTheme();
initLang();
if (import.meta.env.DEV) Object.assign(window, { __yxLook: { setTheme, setLang, menu: (action: MenuAction) => mock.emit('menu', { action }) } });

if (inTauri) document.documentElement.classList.add('tauri');

createRoot(document.getElementById('root')!).render(<StrictMode><App /></StrictMode>);
