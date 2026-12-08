import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// `npm run dev` proxies /rpc to the development bridge (`prismcodebook serve`, port 4893 by default), so the screens
// can be tried in a browser against the real engine. A Tauri build ignores the proxy.
export default defineConfig({
  base: './',
  plugins: [react()],
  build: { outDir: 'dist', sourcemap: false },
  clearScreen: false,
  server: {
    proxy: {
      '/rpc': { target: process.env.PRISMCODEBOOK_BRIDGE ?? 'http://127.0.0.1:4893', changeOrigin: false },
    },
  },
});
