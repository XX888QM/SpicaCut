import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const SRC = fileURLToPath(new URL('../../', import.meta.url));
export function recording(name: string) {
  return join(process.env.YX_RECORDING_DIR || join(SRC, 'editor/harness/contract'), name);
}

export const ROOTS = [
  'editor/props', 'editor/timeline', 'editor/player', 'editor/commands.ts', 'editor/store.ts', 'editor/geom.ts', 'editor/types.ts', 'editor/core.gen.ts', 'lib/ops.ts',
  'editor/backend-tauri.ts',
  'editor/harness/main.tsx', 'editor/harness/mock-core.ts', 'editor/harness/contract.ts', 'editor/harness/contract.gen.ts', 'editor/harness/tests',
  'material/TemplateDialog.tsx', 'editor/harness/template-main.tsx', 'editor/harness/template-media.ts', 'editor/harness/fake-app.tsx', 'editor/harness/template-items.gen.ts',
];

function files(rel: string, out: string[]) {
  const abs = join(SRC, rel);
  if (statSync(abs).isFile()) { if (/\.tsx?$/.test(rel) && !rel.endsWith('.test.ts')) out.push(rel); return; }
  for (const name of readdirSync(abs)) if (name !== 'node_modules' && name !== 'realcore') files(`${rel}/${name}`, out);
}

export function sources(): { roots: string[]; hash: string } {
  const list: string[] = [];
  for (const r of ROOTS) files(r, list);
  list.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  let h = 0xcbf29ce484222325n;
  const eat = (bytes: Uint8Array) => { for (const b of bytes) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn; };
  for (const f of list) { eat(new TextEncoder().encode(f)); eat(new Uint8Array([0])); eat(readFileSync(join(SRC, f))); eat(new Uint8Array([0])); }
  return { roots: ROOTS, hash: h.toString(16).padStart(16, '0') };
}
