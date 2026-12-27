import { useT, type Key } from '../../i18n/index.ts';
import type { Op } from '../types';
import { PairRow, Row, Seg, SliderRow, Toggle } from './controls';
import type { MoreCtx } from './More';

type Stroke = { color: string; width: number; position: 'inside' | 'center' | 'outside'; style: 'solid' | 'dashed' | 'dotted' };
type Shadow = { color: string; x: number; y: number; blur: number; spread?: number };
type Fade = { left: boolean; top: boolean; right: boolean; bottom: boolean; size: number };
type Look = {
  stroke?: Stroke; mask_stroke?: Stroke; shadow?: Shadow; inner_shadow?: Shadow; backdrop_blur?: number;
  fade?: Fade; fill?: { type: 'blur' | 'cover' } | { type: 'color'; color: string };
};
const sides = [['left', 'editor.props.cropLeft'], ['top', 'editor.props.cropTop'], ['right', 'editor.props.cropRight'], ['bottom', 'editor.props.cropBottom']] as const;
export const clipLookPaths: [string, unknown][] = [
  ['/visual/stroke', null], ['/visual/shadow', null], ['/visual/inner_shadow', null],
  ['/visual/backdrop_blur', 0], ['/visual/fade', null], ['/visual/fill', null],
];

export function ClipLook({ t, apply, drag, maskStroke }: MoreCtx & { maskStroke?: boolean }) {
  const tx = useT();
  const v = (t.clip.visual ?? {}) as Look;
  const ops = (key: keyof Look, value: unknown): Op[] => [{ op: 'set', clip: t.clip.id, path: '/visual/' + key, value }];
  const set = (key: keyof Look, value: unknown) => apply(ops(key, value));
  const toggle = <K extends keyof Look>(key: K, label: Key, initial: Look[K]) => (
    <Row label={tx(label)}><span data-testid={'clip-look-' + key}>
      <Toggle label={tx(label)} on={!!v[key]} onChange={(on) => set(key, on ? initial : key === 'backdrop_blur' ? 0 : null)} />
    </span></Row>
  );
  const slider = (key: keyof Look, label: Key, value: number, to: (x: number) => unknown, min = 0, max = 1000, unit = 'px', step = 1) => (
    <SliderRow label={tx(label)} value={value} min={min} max={max} unit={unit} step={step}
      onLive={drag ? (x) => drag.move(ops(key, to(x))) : undefined} onCommit={(x) => (drag ? drag.end : apply)(ops(key, to(x)))} />
  );
  const color = (key: keyof Look, data: { color: string }) => {
    const c = data.color;
    const label = tx(key === 'fill' ? 'editor.draft.bgColor' : 'editor.text.color');
    return <>
      <Row label={label}>
        <input type="color" className="ed-color" aria-label={label} value={c.slice(0, 7).toLowerCase()}
          onChange={(e) => set(key, { ...data, color: e.target.value.toUpperCase() + c.slice(7) })} />
        <code className="ed-color-hex">{c}</code>
      </Row>
      {key !== 'fill' && slider(key, 'editor.props.opacity', Math.round(parseInt(c.slice(7) || 'FF', 16) / 2.55),
        (x) => ({ ...data, color: c.slice(0, 7) + Math.round(x * 255 / 100).toString(16).padStart(2, '0').toUpperCase() }), 0, 100, '%')}
    </>;
  };
  const strokeKey = maskStroke ? 'mask_stroke' : 'stroke';
  const stroke = v[strokeKey];
  const outline = <>
    {toggle(strokeKey, 'editor.text.stroke', { color: '#FFFFFF', width: maskStroke ? 4 : 2, position: maskStroke ? 'center' : 'inside', style: 'solid' })}
    {stroke && <>
      {color(strokeKey, stroke)}
      <Row label={tx('editor.props.position')}><Seg small label={tx('editor.props.position')} value={stroke.position}
        options={[['inside', tx('editor.clipLook.inside')], ['center', tx('editor.text.alignCenter')], ['outside', tx('editor.clipLook.outside')]]}
        onChange={(position) => set(strokeKey, { ...stroke, position })} /></Row>
      {slider(strokeKey, 'editor.text.strokeWidth', stroke.width, (width) => ({ ...stroke, width }))}
      {!maskStroke && <Row label={tx('editor.clipLook.style')}><Seg small label={tx('editor.clipLook.style')} value={stroke.style}
        options={[['solid', tx('editor.clipLook.solid')], ['dashed', tx('editor.clipLook.dashed')], ['dotted', tx('editor.clipLook.dotted')]]}
        onChange={(style) => set(strokeKey, { ...stroke, style })} /></Row>}
    </>}
  </>;
  if (maskStroke) return outline;

  const fade = v.fade;
  return <>
    {outline}
    {(['shadow', 'inner_shadow'] as const).map((key) => {
      const s = v[key];
      const inner = key === 'inner_shadow';
      return <div key={key}>
        {inner ? toggle(key, 'editor.clipLook.inner', { color: '#00000066', x: 0, y: 4, blur: 12, spread: 0 })
          : toggle(key, 'editor.clipLook.shadow', { color: '#00000073', x: 0, y: 8, blur: 24 })}
        {s && <>
          {color(key, s)}
          <PairRow label={tx('editor.clipLook.offset')} a={s.x} b={s.y} names={['X', 'Y']}
            onCommit={(index, x) => set(key, { ...s, [index ? 'y' : 'x']: x })} />
          {slider(key, 'editor.text.blur', s.blur, (blur) => ({ ...s, blur }))}
          {inner && slider(key, 'editor.clipLook.spread', s.spread ?? 0, (spread) => ({ ...s, spread }), -1000)}
        </>}
      </div>;
    })}
    {toggle('backdrop_blur', 'editor.clipLook.backdrop', 8)}
    {!!v.backdrop_blur && <>
      {slider('backdrop_blur', 'editor.text.blur', v.backdrop_blur, (x) => x, 1)}
      <p className="ed-hint">{tx('editor.clipLook.hint')}</p>
    </>}
    {toggle('fade', 'editor.clipLook.fade', { size: 15, left: true, right: false, top: false, bottom: false })}
    {fade && <>
      <Row label={tx('editor.clipLook.sides')}>{sides.map(([side, label]) => (
        <button key={side} type="button" className="ed-chip" aria-pressed={fade[side]} onClick={() => {
          const next = { ...fade, [side]: !fade[side] };
          set('fade', sides.some(([k]) => next[k]) ? next : null);
        }}>{tx(label)}</button>
      ))}</Row>
      {slider('fade', 'editor.clipLook.size', fade.size, (size) => ({ ...fade, size }), 0.5, 50, '%', 0.5)}
    </>}
    {['video', 'image', 'freeze'].includes(t.clip.source.type) && <>
      <Row label={tx('editor.clipLook.fill')}>
        <span data-testid="clip-look-fill">
          <select className="ed-select" aria-label={tx('editor.clipLook.fill')} value={v.fill?.type ?? 'off'} onChange={(e) => {
            const type = e.target.value;
            set('fill', type === 'off' ? null : type === 'color' ? { type, color: '#FFFFFF' } : { type });
          }}>
            <option value="off">{tx('editor.props.remove')}</option>
            <option value="blur">{tx('editor.draft.blur')}</option>
            <option value="color">{tx('editor.draft.solid')}</option>
            <option value="cover">{tx('editor.clipLook.cover')}</option>
          </select>
        </span>
      </Row>
      {v.fill?.type === 'color' && color('fill', v.fill)}
    </>}
  </>;
}
