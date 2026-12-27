// L'interface de Strata Display. `npm run dev` : avec strata-display lancé à côté (DISPLAY, sinon
// http://127.0.0.1:8114). `npm run build` : dist/, embarqué dans le binaire strata-display.
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const display = process.env.DISPLAY ?? 'http://127.0.0.1:8114';

export default defineConfig({
  plugins: [react()],
  resolve: { dedupe: ['react', 'react-dom', 'zustand', 'lucide-react'] },
  build: { assetsDir: 'assets' },
  server: { proxy: { '/api': display, '/p/api': display } },
});
