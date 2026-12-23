import { render, screen } from '@testing-library/svelte';
import { describe, it, expect, vi } from 'vitest';
import Page from './+page.svelte';

// Mock Tauri APIs
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn().mockResolvedValue(vi.fn()),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: vi.fn(),
  revealItemInDir: vi.fn(),
  openPath: vi.fn(),
}));

// Mock SvelteKit's $page store
vi.mock('$app/stores', () => ({
  page: {
    subscribe: (fn) => {
      fn({ params: { id: 'test-chat-id' } });
      return () => {};
    },
  },
}));

vi.mock('$app/environment', () => ({
  browser: true,
}));

describe('Chat Page Rendering', () => {
  it('shows the empty state when no messages are loaded', async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    (invoke as any).mockImplementation((cmd) => {
      if (cmd === 'load_chat') return Promise.resolve([]);
      if (cmd === 'load_sender') return Promise.resolve('TestUser');
      return Promise.resolve();
    });

    render(Page);
    expect(screen.getByText(/No messages loaded yet.../i)).toBeInTheDocument();
  });

  it('renders messages when allMessages is populated', async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    (invoke as any).mockImplementation((cmd) => {
      if (cmd === 'load_chat') return Promise.resolve([
        {
          sender: 'Alice',
          timestamp: new Date().toISOString(),
          text: 'Hello world',
          type: 'text',
        },
      ]);
      if (cmd === 'load_sender') return Promise.resolve('TestUser');
      return Promise.resolve();
    });

    render(Page);

    // Use findByText for async rendering
    const message = await screen.findByText('Hello world');
    expect(message).toBeInTheDocument();
    expect(screen.queryByText(/No messages loaded yet.../i)).not.toBeInTheDocument();
  });

  it('does not show messages when debugMode is enabled (shows debug view instead)', async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    (invoke as any).mockImplementation((cmd) => {
      if (cmd === 'load_chat') return Promise.resolve([
        {
          sender: 'Alice',
          timestamp: new Date().toISOString(),
          text: 'Hello world',
          type: 'text',
        },
      ]);
      if (cmd === 'load_sender') return Promise.resolve('TestUser');
      return Promise.resolve();
    });

    render(Page);

    // Toggle debug mode
    const debugToggle = screen.getByLabelText(/Debug Mode/i);
    await debugToggle.click();

    // In debug mode, the formatted message should be gone
    expect(screen.queryByText('Hello world')).not.toBeInTheDocument();
    // And the JSON start should be visible
    expect(await screen.findByText(/\[\s*\{/)).toBeInTheDocument();
  });
});
