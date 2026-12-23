import { defineConfig } from 'vitest/config';
import { sveltekit } from '@sveltejs/kit/vite';

export default defineConfig({
  plugins: [sveltekit()],
  ssr: {
    noExternal: ['svelte'],
  },
  resolve: {
    conditions: ['browser'],
  },
  define: {
    'import.meta.env.SSR': 'false',
  },
  test: {
    environment: 'happy-dom',
    globals: true,
    setupFiles: ['./vitest-setup.ts'],
    server: {
      deps: {
        inline: ['svelte'],
      },
    },
  },
});
