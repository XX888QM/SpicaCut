import React from 'react';
import { Copy, FileVideo, Plug, Square } from 'lucide-react';
import { call } from '../api';
import { useApp } from '../App';
import { useT } from '../i18n';
import { Btn, Dialog } from '../ui/kit';
import { copyInstruction, createMepSession, type MepView } from './mepSession';

export function useFileSession(id: string) {
  const [view, setView] = React.useState<MepView>({});
  const session = React.useRef<ReturnType<typeof createMepSession> | null>(null);
  React.useEffect(() => {
    const current = createMepSession({
      id,
      read: () => call('mep_status', { id }),
      start: () => call('mep_start', { id }),
      stop: () => call('mep_stop', { id }),
      copy: copyInstruction,
    }, setView);
    session.current = current;
    void current.refresh();
    const leave = () => { void current.dispose(); };
    addEventListener('pagehide', leave);
    return () => { removeEventListener('pagehide', leave); leave(); session.current = null; };
  }, [id]);
  const active = view.status?.state === 'open' || view.message === 'stopError';
  React.useEffect(() => {
    if (!active) return;
    const timer = setInterval(() => void session.current?.refresh(), 5000);
    return () => clearInterval(timer);
  }, [active]);
  return { view, session, active };
}

export function ExternalAssistant({ file, close }: { file: ReturnType<typeof useFileSession>; close: () => void }) {
  const t = useT();
  const { openSettings } = useApp();
  const { view, session, active } = file;
  const { status, busy, message, reason } = view;
  const state = message === 'stopError' ? undefined : status?.state;
  const expires = status?.expiresAt ? new Date(status.expiresAt).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' }) : undefined;
  const dismiss = () => { if (!busy) close(); };
  return <Dialog title={t('chat.activity.external')} onClose={dismiss} className="w-[440px]">
    <div className="flex items-center gap-3 border-b border-line p-4">
      <Plug size={18} aria-hidden className="shrink-0 text-muted" />
      <span className="flex-1 font-semibold">{t('chat.file.mcp')}</span>
      <Btn data-testid="assistant-mcp" disabled={!!busy} onClick={() => { close(); openSettings('connect'); }}>{t('chat.file.configure')}</Btn>
    </div>
    <div className="flex flex-col gap-3 p-4">
      <div className="flex flex-wrap items-center gap-2">
        <FileVideo size={18} aria-hidden className="mr-1 text-muted" />
        <h3 className="m-0 text-body font-semibold">{t('chat.file.heading')}</h3>
        <span data-testid="mep-state" data-state={state} className={`ml-auto text-cap ${active ? 'text-accent' : 'text-muted'}`}>
          {busy ? t(`chat.file.${busy}`) : state ? t(`chat.file.${state}`) : t('chat.file.unknown')}
        </span>
      </div>
      <p className="m-0 leading-relaxed text-muted">{t('chat.file.about')}</p>
      {active && expires && <span className="text-cap text-muted">{t('chat.file.expires', { time: expires })}</span>}
      {message && <p role={message === 'copied' ? 'status' : 'alert'} className={`m-0 text-body ${message === 'copied' ? 'text-ok' : 'text-err-text'}`}>{message === 'copyError' && reason ? reason : t(`chat.file.${message}`)}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Btn disabled={!!busy} onClick={dismiss}>{t('common.close')}</Btn>
        {active ? <Btn tone="danger" data-testid="mep-stop" disabled={!!busy} onClick={() => void session.current?.stop()}>
          <Square size={12} aria-hidden />{t('chat.file.stop')}
        </Btn> : !state || message === 'readError' || state === 'offline' ?
          <Btn disabled={!!busy} onClick={() => void session.current?.refresh()}>{t('chat.file.refresh')}</Btn>
          : <Btn tone="primary" data-testid="mep-start" disabled={!!busy} onClick={() => void session.current?.start()}>
            <Copy size={14} aria-hidden />{t('chat.file.start')}
          </Btn>}
      </div>
    </div>
  </Dialog>;
}
