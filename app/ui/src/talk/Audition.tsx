import React from 'react';
import { Play, Square } from 'lucide-react';
import { useStore } from '../editor';
import { useT } from '../i18n';
import { Btn } from '../ui/kit';
import { audition, listenSpans } from './listenSpans';
import type { TalkScript } from './marks';

export function Audition({ script, stop }: { script: TalkScript; stop: React.RefObject<(() => void) | null> }) {
  const t = useT(), store = useStore();
  const [focus, setFocus] = React.useState(-1);
  const [active, setActive] = React.useState<'original' | 'edited' | null>(null);
  React.useLayoutEffect(() => {
    const hide = () => stop.current?.();
    window.addEventListener('yx-material-hidden', hide);
    return () => { window.removeEventListener('yx-material-hidden', hide); hide(); };
  }, [stop]);
  const edited = script.lockedAudio ? [] : listenSpans(script, true, focus);
  const button = (kind: 'original' | 'edited') => {
    const on = active === kind;
    const Icon = on ? Square : Play;
    const play = () => {
      stop.current?.();
      if (on || store.state.running) return;
      setActive(kind);
      stop.current = audition(store, kind === 'edited' ? edited : listenSpans(script, false, focus), () => {
        stop.current = null;
        setActive(null);
      });
    };
    return <Btn data-testid={`talk-${kind}`} className="min-w-0 flex-1" disabled={kind === 'edited' && !edited.length}
      aria-pressed={on} onClick={play}><Icon size={13} aria-hidden />{on ? t('talk.preview.stop') : t(`talk.preview.${kind}`)}</Btn>;
  };
  return <>
    <select className="h-7 w-full rounded-md bg-field px-2 text-cap text-fg tabular-nums" aria-label={t('talk.preview.range')}
      value={focus} onChange={(e) => { stop.current?.(); setFocus(Number(e.target.value)); }}>
      <option value={-1}>{t('talk.preview.full', { from: script.at.toFixed(2), to: script.end.toFixed(2) })}</option>
      {script.ranges.map(([a, b], i) => <option key={i} value={i}>{t('talk.preview.point', { n: i + 1, from: a.toFixed(3), to: b.toFixed(3) })}</option>)}
    </select>
    <div className="flex gap-2">{button('original')}{button('edited')}</div>
    {!edited.length && <p className="m-0 text-cap text-warn">{t(script.lockedAudio ? 'talk.preview.lockedSound' : 'talk.preview.empty')}</p>}
  </>;
}
