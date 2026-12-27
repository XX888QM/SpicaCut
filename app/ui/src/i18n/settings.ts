import { call, inTauri, on } from '../api';
import { applyLang, currentLang, isLangChoice, langChoice, onLang, type LangChoice } from './index.ts';


export async function setLang(c: LangChoice): Promise<void> {
  applyLang(c);
  await call('settings_set', { patch: { ui: { lang: c } } });
}

let told: string | null = null;
function tellShell() {
  const l = currentLang();
  if (!inTauri || told === l) return;
  told = l;
  void call('shell_set_lang', { lang: l }).catch(() => { told = null; });
}

let started = false;
export function initLang(): void {
  if (started) return;
  started = true;
  applyLang(langChoice());
  onLang(tellShell);
  tellShell();
  const fromSettings = (ui: Record<string, unknown> | undefined) => {
    const v = isLangChoice(ui?.lang) ? ui.lang : 'zh';
    if (v !== langChoice()) applyLang(v);
  };
  void call('settings_get').then((s) => fromSettings(s.ui), () => {});
  on('settings:changed', (s) => fromSettings(s.ui));
  addEventListener('languagechange', () => { if (langChoice() === 'system') applyLang('system'); });
}
