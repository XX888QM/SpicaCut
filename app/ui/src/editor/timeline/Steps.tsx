import * as React from 'react';
import { Floating } from './Floating';
import { History } from 'lucide-react';
import { useEd, useStore } from '../store';
import type { EditStep } from '../types';
import { stepName } from './stepNames';
import { hint } from './keymap';
import { useT } from '../../i18n/index.ts';

export function StepsButton() {
  const store = useStore();
  const tx = useT();
  const [at, setAt] = React.useState<HTMLButtonElement | null>(null);
  if (!store.backend.editSteps) return null;
  return (
    <>
      <button type="button" className="ed-tb-btn" data-on={at ? '' : undefined} aria-expanded={!!at} aria-haspopup="dialog" aria-label={tx('editor.steps.title')} title={tx('editor.steps.title')}
        data-testid="steps-open" onClick={(e) => setAt(at ? null : e.currentTarget)}>
        <History size={16} strokeWidth={1.75} />
      </button>
      {at && <StepsPanel trigger={at} onClose={() => setAt(null)} />}
    </>
  );
}

function StepsPanel({ trigger, onClose }: { trigger: HTMLButtonElement; onClose: () => void }) {
  const store = useStore();
  const tx = useT();
  const project = useEd((s) => s.project);
  const [list, setList] = React.useState<{ steps: EditStep[]; at: number } | null>(null);
  const [err, setErr] = React.useState('');
  React.useEffect(() => {
    let live = true;
    store.backend.editSteps!().then((l) => { if (live) { setList(l); setErr(''); } }, (e: { message?: string }) => { if (live) setErr(String(e?.message ?? e)); });
    return () => { live = false; };
  }, [store, project]);
  const rows = (list?.steps ?? []).map((s, i) => ({ s, i })).reverse();
  return (
    <Floating at={trigger} onClose={onClose} className="ed-steps" role="dialog" aria-label={tx('editor.steps.title')} data-testid="steps">
      <div className="ed-steps-head"><b>{tx('editor.steps.title')}</b><span>{tx('editor.steps.hint')}</span></div>
      {err ? <p className="ed-steps-empty" role="alert">{err}</p>
        : !list ? <p className="ed-steps-empty">…</p>
        : !rows.length ? <p className="ed-steps-empty">{tx('editor.steps.empty')}</p>
        : (
          <ol>
            {[...rows, null].map((r) => {
              const to = r ? r.i + 1 : 0, undone = to > list.at, here = to === list.at;
              return (
                <li key={r ? r.i : 'start'}>
                  <button type="button" data-step={to} data-undone={undone ? '' : undefined} aria-current={here ? 'step' : undefined}
                    onClick={() => { onClose(); if (!here) void store.goStep(to); }}>
                    <span>{r ? stepName(r.s) : tx('editor.steps.start')}</span>
                    {here && r ? <kbd>{hint('undo-redo')}</kbd> : null}
                  </button>
                </li>
              );
            })}
          </ol>
        )}
    </Floating>
  );
}
