import { render, screen } from '@testing-library/svelte';
import { describe, it, expect } from 'vitest';
import MessageView from './MessageView.svelte';

describe('MessageView Component', () => {
  const mockMessages = [
    {
      sender: 'Alice',
      timestamp: '2023-01-01T10:00:00Z',
      text: 'Hello world',
      type: 'text',
    },
    {
      sender: 'Bob',
      timestamp: '2023-01-01T10:01:00Z',
      text: 'Hi Alice!',
      type: 'text',
    },
  ];

  it('shows the empty state when no messages are provided', () => {
    render(MessageView, {
      props: {
        allMessages: [],
        debugMode: false,
      },
    });
    expect(screen.getByText(/No messages loaded yet.../i)).toBeInTheDocument();
  });

  it('renders messages correctly when provided', () => {
    render(MessageView, {
      props: {
        allMessages: mockMessages,
        debugMode: false,
        visibleCount: 50,
        parseMarkdown: (text) => text || '',
      },
    });
    expect(screen.getByText('Hello world')).toBeInTheDocument();
    expect(screen.getByText('Hi Alice!')).toBeInTheDocument();
    expect(screen.queryByText(/No messages loaded yet.../i)).not.toBeInTheDocument();
  });

  it('shows the debug view and hides messages when debugMode is true', () => {
    render(MessageView, {
      props: {
        allMessages: mockMessages,
        debugMode: true,
        visibleCount: 50,
        parseMarkdown: (text) => text || '',
      },
    });
    // Should show JSON stringified messages (lenient regex for whitespace)
    expect(screen.getByText(/\[\s*\{/)).toBeInTheDocument();
    // Should NOT show the formatted messages
    expect(screen.queryByText('Hello world')).not.toBeInTheDocument();
  });

  it('respects visibleCount by only rendering the last N messages', () => {
    const manyMessages = Array.from({ length: 100 }, (_, i) => ({
      sender: 'User',
      timestamp: new Date().toISOString(),
      text: `Message ${i}`,
      type: 'text' as const,
    }));

    render(MessageView, {
      props: {
        allMessages: manyMessages,
        debugMode: false,
        visibleCount: 10,
        parseMarkdown: (text) => text || '',
      },
    });

    // Message 99 should be visible (last one)
    expect(screen.getByText('Message 99')).toBeInTheDocument();
    // Message 0 should NOT be visible
    expect(screen.queryByText('Message 0')).not.toBeInTheDocument();
  });
});
