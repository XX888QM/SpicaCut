import React from 'react';
import { ArrowRight, Captions, Gift, Layers, MessageSquareText, Clapperboard, Package, Scissors, SquarePlus, WandSparkles, type LucideIcon } from 'lucide-react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { StudioMenu } from '../studio/StudioMenu';
import { openStudio } from '../studio/tools';
import { inTauri, toError } from '../api';
import { editorTakesDrop } from '../editor/drop';
import { useApp } from '../App';
import { useT, type Key } from '../i18n';
import { Btn } from '../ui/kit';
import { homePrompt } from './homePrompt';

const CARDS: { id: string; name: Key; icon: LucideIcon; query: string; tip: Key }[] = [
  { id: 'auto', name: 'home.start.card.auto', icon: WandSparkles, query: 'tab=ai&make=auto', tip: 'home.start.tip.auto' },
  { id: 'talk', name: 'home.start.card.talk', icon: Scissors, query: 'tab=ai&make=talk', tip: 'home.start.tip.talk' },
  { id: 'captions', name: 'home.start.card.captions', icon: Captions, query: 'tab=caption', tip: 'home.start.tip.captions' },
  { id: 'product', name: 'home.start.card.product', icon: Package, query: 'tab=template&pick=make:product', tip: 'home.start.tip.product' },
  { id: 'promo', name: 'home.start.card.promo', icon: Gift, query: 'tab=template&pick=make:promo', tip: 'home.start.tip.promo' },
];

export function Start({ begin, busy }: { begin: (query?: string, paths?: string[], initialChatText?: string) => Promise<void>; busy: boolean }) {
  const t = useT();
  const { toast } = useApp();
  const [over, setOver] = React.useState(false);
  const [text, setText] = React.useState('');
  const prompt = homePrompt(text);
  const start = () => {
    if (busy || !prompt) return;
    if (prompt.kind === 'batch') openStudio('batch', { instruction: prompt.instruction });
    else void begin(prompt.query, [], prompt.initialChatText);
  };
  React.useEffect(() => {
    if (!inTauri) return;
    let live = true;
    const un = getCurrentWebview().onDragDropEvent(({ payload: p }) => {
      if (!live) return;
      const accepts = editorTakesDrop(document);
      setOver(accepts && (p.type === 'enter' || p.type === 'over'));
      if (accepts && p.type === 'drop' && p.paths.length) void begin('', p.paths);
    }).catch((e) => { if (live) toast(toError(e).message, true); });
    return () => { live = false; void un.then((f) => f?.()); };
  }, [begin, toast]);

  return (
    <section aria-labelledby="start-title" className="yx-launch border-b border-line pb-5">
      <div className="yx-launch-row">
        <h1 id="start-title" className="sr-only">{t('home.nav.home')}</h1>
        <button type="button" disabled={busy} onClick={() => void begin()} title={t('home.start.import')}
          aria-label={t('home.start.begin')} aria-keyshortcuts="Meta+N Control+N"
          className="yx-launch-create rounded-xl bg-primary px-5 py-3.5 text-left text-on-primary transition-colors enabled:hover:bg-primary-hover"
          data-over={over}
          onDragOver={(e) => { if (!inTauri && e.dataTransfer.types.includes('Files')) { e.preventDefault(); setOver(true); } }}
          onDragLeave={() => setOver(false)}
          onDrop={(e) => { if (inTauri || !e.dataTransfer.types.includes('Files')) return; e.preventDefault(); setOver(false); void begin(); }}>
          <span className="flex w-full items-center gap-2.5 font-semibold">
            <SquarePlus size={22} aria-hidden />
            <span className="text-sub">{busy ? t('home.start.creating') : over ? t('home.start.drop') : t('home.start.begin')}</span>
            <kbd aria-hidden className="ml-auto rounded border border-current/30 px-1.5 font-sans text-cap">⌘N</kbd>
          </span>
          <span className="mt-1.5 block text-cap">{t('home.start.import')}</span>
        </button>
        <div className="yx-launch-actions grid-cols-9! max-[1025px]:grid-cols-3!">
          <button type="button" data-testid="chat-start" disabled={busy} className="yx-launch-item" title={t('chat.startTip')} onClick={() => void begin('chat=1')}>
            <MessageSquareText size={21} strokeWidth={1.75} className="text-accent!" aria-hidden />{t('chat.start')}
          </button>
          <button type="button" disabled={busy} className="yx-launch-item" onClick={() => openStudio('batch')}><Layers size={21} strokeWidth={1.75} aria-hidden />{t('home.start.batch')}</button>
          <button type="button" disabled={busy} className="yx-launch-item" onClick={() => openStudio('highlights')}><Clapperboard size={21} strokeWidth={1.75} aria-hidden />{t('home.start.highlights')}</button>
          {CARDS.map(({ id, name, icon: Icon, query, tip }) => (
            <button key={id} type="button" className="yx-launch-item" title={t(tip)} disabled={busy} onClick={() => void begin(query)}>
              <Icon size={21} strokeWidth={1.75} aria-hidden />{t(name)}
            </button>
          ))}
          <StudioMenu />
        </div>
      </div>
      <div className="mt-3 flex items-center gap-2 rounded-lg border border-line bg-field p-1 pl-3 focus-within:outline-2 focus-within:outline-accent">
        <input value={text} disabled={busy} autoComplete="off" spellCheck={false} aria-label={t('home.start.ask')} placeholder={t('home.start.askHint')}
          className="h-8 min-w-0 flex-1 bg-transparent text-body text-fg outline-none placeholder:text-muted"
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== 'Enter' || e.repeat || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
            e.preventDefault();
            start();
          }} />
        <Btn tone="primary" className="shrink-0" disabled={busy || !prompt} onClick={start}>
          {prompt?.kind === 'batch' ? t('home.start.openBatch') : t('home.start.openChat')}<ArrowRight size={15} aria-hidden />
        </Btn>
      </div>
      {over ? <div role="status" className="pointer-events-none fixed inset-x-4 top-12 bottom-4 z-40 grid place-items-center rounded-lg border-2 border-dashed border-accent bg-page/90 text-title font-semibold">{t('home.start.drop')}</div> : null}
    </section>
  );
}
