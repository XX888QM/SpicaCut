import React from 'react';
import { AudioLines, Search } from 'lucide-react';
import { call, fileSrc, usingMock } from '../../api';
import { useT } from '../../i18n';
import { Btn, Check2, Dialog } from '../../ui/kit';
import { useEd, useStore } from '../store';
import type { Clip } from '../types';
import { LIB } from './library.gen';
import { libName } from './libName';

export function ChangeVoice({ clip }: { clip: Clip }) {
  const t = useT();
  const store = useStore();
  const id = store.backend.draftId?.();
  const audible = useEd((s) => {
    const track = s.project?.tracks.find((tr) => tr.clips.some((c) => c.id === clip.id));
    return s.selection.length === 1 && !!track && !track.locked && !track.hidden && !track.muted &&
      (track.solo || !s.project?.tracks.some((tr) => tr.solo));
  });
  const [selected, setSelected] = React.useState<Clip | null>(null);
  if (usingMock || !id || !audible || clip.disabled || clip.reverse || clip.audio?.muted || (clip.audio?.volume ?? 1) <= 0 ||
    clip.src_out - clip.src_in < 300_000 || !['audio', 'video'].includes(clip.source.type)) return null;
  return <>
    <Btn className="mt-2 w-full" data-testid="change-voice" onClick={() => { store.pause(); setSelected(clip); }}>
      <AudioLines size={15} aria-hidden />{t('editor.changeVoice.title')}
    </Btn>
    {selected && <ChangeVoiceDialog id={id} clip={selected} close={() => setSelected(null)} />}
  </>;
}

const field = 'h-8 min-w-0 rounded-md bg-well px-2 text-body text-fg placeholder:text-muted';

function ChangeVoiceDialog({ id, clip, close }: { id: string; clip: Clip; close: () => void }) {
  const t = useT();
  const [query, setQuery] = React.useState('');
  const [voice, setVoice] = React.useState('');
  const [consent, setConsent] = React.useState(false);
  const [busy, setBusy] = React.useState<'make' | 'apply' | null>(null);
  const [error, setError] = React.useState('');
  const [made, setMade] = React.useState('');
  const live = React.useRef(true);
  const preview = React.useRef('');
  const length = clip.src_out - clip.src_in;
  const source = 'path' in clip.source ? clip.source.path : '';
  const stream = (clip.source.type === 'audio' ? clip.source.stream ?? 0 : 0) + 1;
  const long = length > 1_200_000_000;
  const choices = LIB.voices.filter((v) => [libName(v), v.id].some((s) => s.toLowerCase().includes(query.trim().toLowerCase())));
  const discard = React.useCallback(() => {
    const path = preview.current;
    preview.current = '';
    if (path) void call('voice_change_use', { id, preview: path, apply: false }).catch(() => {});
  }, [id]);
  React.useEffect(() => {
    live.current = true;
    return () => { live.current = false; discard(); };
  }, [discard]);

  const run = async (action: NonNullable<typeof busy>) => {
    if (busy) return;
    setBusy(action);
    setError('');
    try {
      if (action === 'apply') {
        await call('voice_change_use', { id, preview: made, apply: true });
        preview.current = '';
        close();
      } else if (voice && consent && !long) {
        setConsent(false);
        preview.current = await call('voice_change_make', { id, clip, voice, apiKey: '@offline', confirmed: consent });
        if (live.current) setMade(preview.current);
        else discard();
      }
    } catch (e) {
      setError((e as { code?: string; message?: string })?.code === 'voice_change' ? (e as Error).message : t('editor.changeVoice.failed'));
    } finally { setBusy(null); }
  };

  return <Dialog title={t('editor.changeVoice.title')} onClose={() => { if (!busy) close(); }} className="w-[456px] max-w-full">
    <div className="flex min-h-0 flex-col gap-3 overflow-y-auto p-4 text-body" data-testid="change-voice-dialog">
      <div>
        <div className="truncate font-semibold" title={clip.name}>{clip.name || source.split('/').pop()}</div>
        <div className="break-all text-cap text-muted">{t('editor.changeVoice.source', { source, stream })}</div>
        <div className="text-muted">{t('editor.changeVoice.span', { from: clip.src_in / 1e6, to: clip.src_out / 1e6, length: length / 1e6 })}</div>
      </div>
      {long ? <p className="m-0 text-muted">{t('editor.changeVoice.long')}</p> : <>
        <fieldset hidden={!!made} disabled={!!busy} className="m-0 min-w-0 space-y-3 border-0 p-0">
          <div>
            <label className="flex items-center gap-1 rounded-md bg-well pl-2">
              <Search aria-hidden size={14} className="text-muted" />
              <input type="search" data-autofocus aria-label={t('editor.changeVoice.search')} className={field + ' flex-1'} placeholder={t('editor.changeVoice.search')} value={query} onChange={(e) => { setQuery(e.target.value); setVoice(''); setConsent(false); }} />
            </label>
            <div className="mt-1 grid max-h-[25vh] grid-cols-2 gap-1 overflow-y-auto">
              {choices.map((v) => <button key={v.id} type="button" aria-pressed={voice === v.id} data-voice-choice={v.id}
                className="min-w-0 rounded-md px-2 py-1.5 text-left font-semibold hover:bg-hover aria-pressed:bg-selected aria-pressed:text-accent"
                onClick={() => { setVoice(v.id); setConsent(false); }}>
                {libName(v)}
              </button>)}
              {!choices.length && <p className="col-span-2 text-muted">{t('editor.changeVoice.none')}</p>}
            </div>
          </div>
          <p className="m-0 leading-relaxed text-muted">{t('editor.changeVoice.cost')}</p>
          <Check2 on={consent} onChange={setConsent}>{t('editor.changeVoice.consent')}</Check2>
        </fieldset>
        {made && <audio controls preload="metadata" aria-label={t('editor.changeVoice.result')} className="h-10 w-full" src={fileSrc(made)} />}
      </>}
      {error && <p role="alert" className="m-0 text-err-text">{error}</p>}
    </div>
    <footer className="flex shrink-0 flex-wrap justify-end gap-2 border-t border-line px-4 py-3">
      <Btn tone="quiet" disabled={!!busy} onClick={close}>{t('common.cancel')}</Btn>
      {made ? <>
        <Btn disabled={!!busy} onClick={() => { discard(); setMade(''); setError(''); }}>{t('editor.changeVoice.again')}</Btn>
        <Btn tone="primary" disabled={!!busy} data-testid="voice-apply" onClick={() => void run('apply')}>{t('editor.changeVoice.apply')}</Btn>
      </> : !long && <Btn tone="primary" disabled={!!busy || !consent || !voice}
        data-testid="voice-generate" onClick={() => void run('make')}>{t(busy === 'make' ? 'editor.changeVoice.wait' : 'editor.changeVoice.go')}</Btn>}
    </footer>
  </Dialog>;
}
