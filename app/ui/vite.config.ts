import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

declare const process: { env: Record<string, string | undefined> };
const port = Number(process.env.YUNXIN_DEV_PORT) || 5173;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  resolve: { dedupe: ['react', 'react-dom', 'lucide-react', '@tauri-apps/api'] },
  optimizeDeps: { entries: ['index.html'] },
  server: { port, strictPort: true, watch: { ignored: ['**/src/editor/harness/**'] } },
  build: { target: 'safari16', outDir: 'dist' },
});
