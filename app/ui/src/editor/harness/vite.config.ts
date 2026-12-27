import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { fileURLToPath } from 'node:url';

const nm = fileURLToPath(new URL('./node_modules/', import.meta.url));
export default defineConfig({
  plugins: [react()],
  resolve: { alias: [
    { find: /^(react|react-dom|lucide-react|@tauri-apps\/api)(\/.*)?$/, replacement: `${nm}$1$2` },
    { find: /^\.\.\/App$/, replacement: fileURLToPath(new URL('./fake-app.tsx', import.meta.url)) },
  ] },
  server: { fs: { allow: ['../..'] }, hmr: process.env.YUNXIN_TEST !== '1', watch: process.env.YUNXIN_TEST === '1' ? null : undefined },
});
