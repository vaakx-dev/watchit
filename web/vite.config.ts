import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import { precompress_assets } from './precompress.ts';

const server = process.env.WATCHIT_SERVER ?? 'http://127.0.0.1:7171';
const testing = Boolean(process.env.VITEST);

export default defineConfig({
  plugins: testing ? [] : [react(), precompress_assets()],
  build: {
    rolldownOptions: {
      output: { codeSplitting: { groups: [{ name: 'startup', tags: ['$initial'] }] } },
    },
  },
  resolve: {
    alias: {
      'hls.js': 'hls.js/light',
    },
  },
  server: { host: '0.0.0.0', proxy: { '/api': { target: server, changeOrigin: false, ws: true } } },
  preview: { host: '0.0.0.0', proxy: { '/api': { target: server, changeOrigin: false, ws: true } } },
  test: {
    include: ['src/**/*.test.ts'],
    pool: 'threads',
    maxWorkers: 2,
    isolate: false,
  },
});
