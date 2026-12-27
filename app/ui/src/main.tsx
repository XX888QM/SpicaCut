import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import './styles.css';
import { inTauri } from './api';
import { initTheme } from './theme';
import { t } from './i18n';
import { initLang } from './i18n/settings';

const root = createRoot(document.getElementById('root')!);
if (inTauri) {
  initTheme();
  initLang();
  document.documentElement.classList.add('tauri');
  root.render(<StrictMode><App /></StrictMode>);
} else {
  root.render(<main className="grid h-screen place-items-center text-muted">{t('common.desktopRequired')}</main>);
}
