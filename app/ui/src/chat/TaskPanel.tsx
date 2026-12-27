import React from 'react';
import { ChevronDown, Pause, Play, SkipForward, Undo2 } from 'lucide-react';
import { call, on, type ChatTask, type Commands } from '../api';
import { useApp } from '../App';
import { StoreContext } from '../editor/store';
import type { ProjectChanged } from '../editor/types';
import { useT } from '../i18n';
import { Btn } from '../ui/kit';
import type { Part } from './chatSync';
import { fmtTime } from './refs';
import { latestTask, planSteps } from './taskFlow';
import { describeTool } from './toolCard';

export function useTask(id: string, running: boolean, hasMessages: boolean) {
  const [task, setTask] = React.useState<ChatTask | null>(null);
  React.useEffect(() => {
    if (!hasMessages && !running) { setTask(null); return; }
    let live = true;
    const update = (next: ChatTask) => { if (live) setTask(old => latestTask(id, old, next)); };
    const refresh = () => void call('ai_chat_task', { id }).then(next => { if (next) update(next); }, () => {});
    const steps = on('ai:task', update);
    const changes = on('project:changed', event => { if (event.id === id && event.by !== 'ai') refresh(); });
    void Promise.all([steps.ready, changes.ready]).then(refresh, refresh);
    const timer = running ? window.setInterval(refresh, 1500) : undefined;
    return () => { live = false; steps(); changes(); window.clearInterval(timer); };
  }, [id, running, hasMessages]);
  return task?.id === id && (running || hasMessages) ? task : null;
}

export function TaskPanel({ task, features, parts, blocked }: {
  task: ChatTask; features: Record<string, string>; parts: Part[]; blocked: boolean;
}) {
  const t = useT();
  const { toast } = useApp();
  const store = React.useContext(StoreContext);
  const [pending, setPending] = React.useState(false);
  const [expanded, setExpanded] = React.useState(false);
  const { id, step, phase, paused, stale, before, after } = task;
  const active = phase === 'planning' || phase === 'waiting' || phase === 'running';
  const waiting = phase === 'waiting';
  const changed = after.revision !== before.revision;
  const plan = planSteps(task, parts);
  if (!active && !plan.length && !changed) return null;
  const control = async (action: Commands['ai_chat_control'][0]['action']) => {
    if (pending) return;
    setPending(true);
    const request = () => call('ai_chat_control', { id, task: task.task, step, action });
    try {
      if (action === 'undo' && store) {
        const result = await store.undoChecked(after.revision, async () => {
          const edit = await request();
          if (!edit || edit.id !== id) throw new Error(t('chat.activity.undoFailed'));
          return edit as unknown as ProjectChanged;
        });
        if (result !== 'undone') toast(t(result === 'stale' ? 'chat.task.stale' : 'chat.activity.undoFailed'), true);
      } else await request();
    } catch {
      toast(t('chat.task.controlFailed'), true);
    } finally { setPending(false); }
  };
  const label = (s: typeof plan[number]) => describeTool(s.name, s.args, key => features[key] ?? features[`yunxin.${key}`]).title;
  const status = task.undone ? 'undone' : stale ? 'stale' : paused ? (phase === 'running' ? 'pausing' : 'paused') : waiting ? 'willRun' : phase;
  return <section data-testid="assistant-task" data-phase={phase} className="mx-2 mt-2 max-h-[38%] shrink-0 overflow-y-auto border-b border-line px-1 pb-2 text-cap [overflow-wrap:anywhere]">
    <div className="flex flex-wrap items-baseline justify-between gap-x-2">
      <button type="button" onClick={() => setExpanded(!expanded)} aria-expanded={expanded} className="inline-flex min-h-7 items-center gap-1 text-left font-semibold text-fg hover:text-accent">
        <ChevronDown size={13} aria-hidden className={expanded ? '' : '-rotate-90'} />
        {t('chat.task.plan', { n: plan.length })}
      </button>
      <span role="status" className={stale || phase === 'failed' ? 'text-err-text' : 'text-muted'}>{t(`chat.task.${status}`)}</span>
    </div>
    {expanded ? <ol className="m-0 mb-1 list-none p-0">
      {plan.map((s, i) => <li key={i} className="flex items-baseline gap-2 py-1" data-step-state={s.state}>
        <span className="min-w-0 flex-1">{i + 1}. {label(s)}</span>
        <span className={s.state === 'failed' ? 'shrink-0 text-err-text' : 'shrink-0 text-muted'}>{t(`chat.task.${s.state}`)}</span>
      </li>)}
    </ol> : (waiting || phase === 'running') && plan[step - 1] ? <p className="m-0 mb-1 text-body font-medium">{step}. {label(plan[step - 1]!)}</p> : null}
    {active && !stale && <div className="flex flex-wrap items-center gap-1">
      {!paused && <Btn data-testid="assistant-pause" className="h-7 px-2! text-cap!" disabled={pending} onClick={() => void control('pause')}><Pause size={13} aria-hidden />{t('chat.task.pause')}</Btn>}
      {(waiting || paused) && <Btn data-testid="assistant-resume" tone="primary" className="h-7 px-2! text-cap!" disabled={pending} onClick={() => void control('resume')}><Play size={13} aria-hidden />{t(paused ? 'chat.task.resume' : 'chat.task.now')}</Btn>}
      {waiting && <Btn data-testid="assistant-skip" tone="quiet" className="h-7 px-2! text-cap!" disabled={pending} onClick={() => void control('skip')}><SkipForward size={13} aria-hidden />{t('chat.task.skip')}</Btn>}
    </div>}
    {changed && <details data-testid="assistant-compare">
      <summary className="cursor-pointer py-1 font-medium hover:text-accent">{t('chat.task.compare')}</summary>
      <table aria-label={t('chat.task.compare')} className="mb-1 w-full text-right tabular-nums">
        <thead><tr className="text-muted"><th /><th>{t('chat.task.before')}</th><th>{t('chat.task.after')}</th></tr></thead>
        <tbody>{(['duration', 'clips', 'cues', 'tracks', 'revision'] as const).map(key =>
          <tr key={key}><th scope="row" className="text-left font-normal text-muted">{t(`chat.task.${key}`)}</th>
            <td>{key === 'duration' ? fmtTime(before[key]) : before[key]}</td>
            <td className={after[key] !== before[key] ? 'font-semibold text-fg' : 'text-muted'}>{key === 'duration' ? fmtTime(after[key]) : after[key]}</td>
          </tr>)}</tbody>
      </table>
    </details>}
    {!active && task.canUndo && !task.undone && !stale && <Btn data-testid="assistant-undo" className="h-7 px-2! text-cap!" disabled={pending || blocked} onClick={() => void control('undo')}>
      <Undo2 size={13} aria-hidden />{t('chat.task.undo')}
    </Btn>}
  </section>;
}
