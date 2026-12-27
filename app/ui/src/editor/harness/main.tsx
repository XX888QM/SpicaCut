import * as React from 'react';
import { createRoot } from 'react-dom/client';
import { Bot, ChevronDown, ChevronUp, Download, Home, Send } from 'lucide-react';
import { EditorProvider, EditorStore, Player, Properties, setModelsOpener, Timeline } from '../index';
import { demoProject, mockBackend, pixelProject } from './mock-core';
import '../../theme/tokens.css';
import '../../theme/editor.css';
import './harness.css';
import { applyLang } from '../../i18n/index.ts';

const q = new URLSearchParams(location.search);
applyLang(q.get('lang') === 'en' ? 'en' : 'zh');
document.documentElement.dataset.theme = q.get('theme') === 'light' ? 'light' : 'dark';
const backend = mockBackend(q.get('pixels') ? pixelProject() : demoProject(Number(q.get('n')) || 0), q.get('native') === '1');
const store = new EditorStore(backend);
Object.assign(window, { __ed: { store, backend } });
setModelsOpener((need) => { Object.assign(window, { __modelsAsked: need }); store.say(`（样机）要下载模型：${need.message}`); });
if (q.get('sel')) setTimeout(() => store.set({ selection: q.get('sel')!.split(','), playhead: Number(q.get('t') ?? 4.2) * 1e6 }), 50);

function aiDemo() {
  const p = backend.get();
  const main = p.tracks.find((t) => t.main)!.clips;
  const b = main[1]!, d = main[3]!;
  const a = b.start + 1_200_000, z = b.start + 2_300_000;
  backend.ai([
    { op: 'split', clip: b.id, at: z },
    { op: 'trim', clip: b.id, edge: 'end', to: a, ripple: true },
    { op: 'delete', clips: [d.id], ripple: true },
  ], [null, '口误', '重说']);
}
Object.assign(window, { __aiDemo: aiDemo });

function ChatDock() {
  const [open, setOpen] = React.useState(q.get('chat') === 'open');
  return (
    <div className="hx-chat" data-open={open ? '' : undefined}>
      <button type="button" className="hx-chat-head" onClick={() => setOpen(!open)} aria-expanded={open}>
        <Bot size={15} /> AI 助手 <span className="hx-dim">新对话</span>
        {open ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
      </button>
      {open && (
        <div className="hx-chat-body">
          <p className="hx-hello">今天想剪点什么？</p>
          {['一键成片', '剪口播', '加字幕', '配乐'].map((x) => <button key={x} type="button" className="hx-pill" onClick={x === '剪口播' ? aiDemo : undefined}>{x}</button>)}
        </div>
      )}
      <div className="hx-chat-input"><span>想怎么改，直接打字说</span><button type="button" aria-label="发送" onClick={aiDemo}><Send size={13} /></button></div>
    </div>
  );
}

function App() {
  return (
    <EditorProvider backend={backend} store={store} onAction={(a) => { if (a.kind === 'talk') aiDemo(); else store.say(`（样机）${a.kind} 交给外框/AI 模块`); }}>
      <div className="hx-app">
        <header className="hx-top">
          <span className="hx-traffic" />
          <Home size={15} /><span className="hx-dim">已自动保存</span>
          <b className="hx-title">验收口播</b>
          <span className="hx-grow" />
          <button type="button" className="hx-export"><Download size={14} />导出</button>
        </header>
        <div className="hx-mid">
          <aside className="hx-panel hx-media">
            <nav className="hx-cats">{['素材', '音频', '文本', '贴纸', '特效', '转场', '字幕', 'AI成片', '滤镜', '模板'].map((x, i) => <span key={x} data-on={i === 0 ? '' : undefined}>{x}</span>)}</nav>
            <div className="hx-media-body">
              <div className="hx-side"><b>我的</b><span>导入</span><span>收藏</span><span>素材库</span></div>
              <div className="hx-cards"><div className="hx-card"><img src="/mock/car-strip.jpg" alt="" /><span>0:41</span></div><small>验收口播</small></div>
            </div>
          </aside>
          <main className="hx-panel hx-player"><Player picture={q.get('native') === '1' ? undefined : <img src="/mock/car-strip.jpg" alt="预览画面（假的）" />} onStageRect={(r) => Object.assign(window, { __stageRect: r.toJSON() })} /></main>
          <aside className="hx-right">
            <ChatDock />
            <div className="hx-panel hx-props"><Properties /></div>
          </aside>
        </div>
        <section className="hx-panel hx-timeline"><Timeline /></section>
      </div>
    </EditorProvider>
  );
}

createRoot(document.getElementById('root')!).render(<App />);
