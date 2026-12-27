import * as React from 'react';
import { Heart, House, MessageCircle, Play, Plus, Search, Share2, Star, UserRound } from 'lucide-react';
import { useT, type Key } from '../../i18n/index.ts';

type View = 'feed' | 'grid' | 'notes' | 'wide' | 'square' | 'card';
const VIEWS: Record<string, View[]> = { '9:16': ['feed', 'grid'], '3:4': ['notes', 'grid'], '16:9': ['wide'], '1:1': ['square'] };
const NAME: Record<View, Key> = { feed: 'editor.cover.pfFeed', grid: 'editor.cover.pfGrid', notes: 'editor.cover.pfNotes', wide: 'editor.cover.pfWide', square: 'editor.cover.pfSquare', card: 'editor.cover.pfCard' };

export function Mockups({ ratio, width, height, image, title, seconds }: { ratio: string; width: number; height: number; image: string | null; title: string; seconds: number }) {
  const t = useT();
  const views = VIEWS[ratio] ?? ['card'];
  const [pick, setPick] = React.useState<View>(views[0]!);
  const v = views.includes(pick) ? pick : views[0]!;
  const len = `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
  const cover = (fit: 'cover' | 'contain' = 'cover') => (image ? <img src={image} alt={t('editor.cover.title')} draggable={false} style={{ objectFit: fit }} /> : <i className="ed-mock-blank" />);
  const others = (n: number, from = 0) => Array.from({ length: n }, (_, i) => <i key={i} className="ed-mock-other" data-tone={(i + from) % 4} />);
  return (
    <div className="ed-mock-room" data-testid="cover-mockups" data-view={v}>
      <div className="ed-cover-mode" role="radiogroup" aria-label={t('editor.cover.modePlatform')}>
        {views.map((x) => <button key={x} type="button" role="radio" aria-checked={v === x} onClick={() => setPick(x)} data-view={x}>{t(NAME[x])}</button>)}
      </div>
      <div className="ed-mock-phone" data-wide={v === 'wide' ? '' : undefined}>
        {v === 'feed' && (
          <div className="ed-mock-feed">
            {cover()}
            <div className="ed-mock-tabs"><span>{t('editor.cover.pfFollow')}</span><b>{t('editor.cover.pfForYou')}</b><Search size={16} /></div>
            <div className="ed-mock-actions" aria-hidden><UserRound size={26} /><Heart size={26} /><MessageCircle size={26} /><Star size={26} /><Share2 size={26} /></div>
            <div className="ed-mock-caption"><b>@{t('editor.cover.pfMe')}</b><span>{title}</span></div>
            <nav className="ed-mock-nav" aria-hidden><House size={18} /><Search size={18} /><Plus size={18} /><MessageCircle size={18} /><UserRound size={18} /></nav>
          </div>
        )}
        {v === 'grid' && (
          <div className="ed-mock-profile">
            <div className="ed-mock-head"><i className="ed-mock-avatar" /><b>{t('editor.cover.pfMe')}</b><span className="ed-mock-line" /></div>
            <div className="ed-mock-grid3">
              <span className="ed-mock-cell" data-ours="">{cover()}<small><Play size={10} />{len}</small></span>
              {others(8).map((o, i) => <span key={i} className="ed-mock-cell">{o}</span>)}
            </div>
          </div>
        )}
        {v === 'notes' && (
          <div className="ed-mock-notes">
            {[0, 1].map((col) => (
              <div key={col} className="ed-mock-col">
                {col === 0 && <span className="ed-mock-note" data-ours=""><span className="ed-mock-pic" style={{ aspectRatio: `${width} / ${height}` }}>{cover()}</span><b>{title}</b><span className="ed-mock-by"><i className="ed-mock-avatar" />{t('editor.cover.pfMe')}<Heart size={11} /></span></span>}
                {others(3, col).map((o, i) => <span key={i} className="ed-mock-note"><span className="ed-mock-pic" style={{ aspectRatio: (i + col) % 2 ? '3 / 4' : '1 / 1' }}>{o}</span><span className="ed-mock-line" /><span className="ed-mock-line" data-short="" /></span>)}
              </div>
            ))}
          </div>
        )}
        {v === 'wide' && (
          <div className="ed-mock-wide">
            <span className="ed-mock-card" data-ours=""><span className="ed-mock-pic">{cover()}<small>{len}</small></span><b>{title}</b><span className="ed-mock-line" data-short="" /></span>
            {others(5).map((o, i) => <span key={i} className="ed-mock-card"><span className="ed-mock-pic">{o}</span><span className="ed-mock-line" /><span className="ed-mock-line" data-short="" /></span>)}
          </div>
        )}
        {v === 'square' && (
          <div className="ed-mock-profile">
            <div className="ed-mock-head"><i className="ed-mock-avatar" /><b>{t('editor.cover.pfMe')}</b><span className="ed-mock-line" /></div>
            <div className="ed-mock-grid3" data-square="">
              <span className="ed-mock-cell" data-ours="">{cover()}</span>
              {others(8).map((o, i) => <span key={i} className="ed-mock-cell">{o}</span>)}
            </div>
          </div>
        )}
        {v === 'card' && <div className="ed-mock-single"><span className="ed-mock-pic" style={{ aspectRatio: `${width} / ${height}` }}>{cover('contain')}</span><b>{title}</b></div>}
      </div>
      <p className="ed-cover-hint">{t('editor.cover.pfNote')}</p>
    </div>
  );
}
