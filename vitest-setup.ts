import '@testing-library/jest-dom';
import { vi } from 'vitest';

globalThis.window = globalThis.window || {};
(globalThis.window as any).svelte_browser = true;

vi.mock('$app/environment', () => ({
  browser: true,
}));

vi.mock('$app/stores', () => ({
  page: {
    subscribe: (fn: any) => {
      fn({ params: { id: 'test-chat' } });
      return () => {};
    },
  },
}));



