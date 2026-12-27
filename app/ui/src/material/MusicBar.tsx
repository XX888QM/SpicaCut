import React from 'react';
import { Music, Trash2 } from 'lucide-react';
import { useEd, useStore } from '../editor';
import { errLine, hasFeature, runFeature } from '../talk/run';
import { Btn } from '../ui/kit';
import { useT, type Key } from '../i18n';

const SCENES = [
  { id: 'koubo', name: 'material.music.sceneAuto' }, { id: 'product', name: 'material.music.sceneProduct' }, { id: 'promo', name: 'material.music.scenePromo' },
] as const satisfies readonly { id: string; name: Key }[];

export function MusicBar() {
  const t = useT();
  const store = useStore();
  const running = useEd((s) => s.running);
  const [scene, setScene] = React.useState<string>('koubo');
  const [can, setCan] = React.useState({ music: false, clean: false });
  const [said, setSaid] = React.useState<{ text: string; bad?: boolean } | null>(null);
  React.useEffect(() => { void Promise.all([hasFeature(store, 'yunxin.auto-music'), hasFeature(store, 'yunxin.auto-clean')]).then(([music, clean]) => setCan({ music, clean })); }, [store]);
  if (!can.music && !can.clean) return null;

  const run = async (name: string, input: Record<string, unknown>, label: string) => {
    setSaid(null);
    try { const r = await runFeature(store, name, input, label); setSaid({ text: r.lines[0] ?? t('material.music.done') }); } catch (e) { setSaid({ text: errLine(e), bad: true }); }
  };
  return (
    <div className="mx-2 mb-1 flex flex-col gap-1.5 rounded-md bg-well p-2" data-testid="music-bar">
      <div className="flex items-center gap-1.5">
        <Music size={14} aria-hidden className="shrink-0 text-muted" />
        <select value={scene} onChange={(e) => setScene(e.target.value)} aria-label={t('material.music.sceneAria')} className="h-7 min-w-0 flex-1 rounded-md bg-field px-1.5 text-cap text-fg outline-none">
          {SCENES.map((s) => <option key={s.id} value={s.id}>{t(s.name)}</option>)}
        </select>
        {can.music ? <Btn tone="primary" className="h-7 px-2.5" disabled={!!running} onClick={() => void run('yunxin.auto-music', { kind: scene }, t('material.music.add'))}>{t('material.music.add')}</Btn> : null}
        {can.clean ? <Btn className="h-7 px-2" disabled={!!running} onClick={() => void run('yunxin.auto-clean', { what: 'music' }, t('material.music.remove'))}><Trash2 size={13} aria-hidden />{t('material.music.remove')}</Btn> : null}
      </div>
      {said ? <p role={said.bad ? 'alert' : 'status'} className={`m-0 text-cap ${said.bad ? 'text-err-text' : 'text-muted'}`}>{said.text}</p> : null}
    </div>
  );
}
