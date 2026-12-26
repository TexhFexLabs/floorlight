import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  // Relative paths so both root `/` and HA Ingress `<base href="/api/hassio_ingress/.../">` work.
  base: './',
  plugins: [svelte()],
  build: {
    target: 'es2022',
    sourcemap: false,
    cssCodeSplit: true,
    minify: 'esbuild',
    rollupOptions: {
      output: {
        entryFileNames: 'assets/[name]-[hash].js',
        chunkFileNames: 'assets/[name]-[hash].js',
        assetFileNames: 'assets/[name]-[hash][extname]',
        manualChunks(id) {
          if (id.includes('node_modules/three')) {
            return 'three';
          }
          if (id.includes('node_modules/svelte')) {
            return 'svelte';
          }
        },
      },
    },
  },
  server: {
    port: 5173,
    proxy: {
      '/ws': {
        target: 'http://127.0.0.1:7420',
        ws: true,
      },
      '/api': 'http://127.0.0.1:7420',
      '/fonts': 'http://127.0.0.1:7420',
      '/auth': 'http://127.0.0.1:7420',
    },
  },
  test: {
    include: ['src/**/*.test.ts'],
  },
});
