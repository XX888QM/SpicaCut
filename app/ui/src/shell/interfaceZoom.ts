import { getCurrentWebview } from '@tauri-apps/api/webview';
import { inTauri } from '../api';

export const ZOOM_LEVELS = [80, 90, 100, 110, 120, 130] as const;
let scale = 1;

export async function zoomInterface(percent: number) {
  if (!ZOOM_LEVELS.some((n) => n === percent)) return;
  const next = percent / 100;
  const before = scale;
  scale = next;
  try {
    if (inTauri) await getCurrentWebview().setZoom(next);
    else document.documentElement.style.zoom = String(next);
  } catch (e) { scale = before; throw e; }
  localStorage.setItem('yx.interfaceZoom', String(percent));
  dispatchEvent(new Event('yx-interface-zoom'));
}

export const zoomPercent = () => Math.round(scale * 100);
export const dropScale = () => (window.devicePixelRatio || 1) * scale;
export const stageRect = (r: DOMRect) => ({ x: r.x * scale, y: r.y * scale, w: r.width * scale, h: r.height * scale });
