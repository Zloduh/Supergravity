import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
// zustand 5 renders getInitialState() during SSR; read live state instead.
(React as any).useSyncExternalStore = (_sub: unknown, getSnapshot: () => unknown) => getSnapshot();

const { Sidebar } = await import('../../src/components/Sidebar.tsx');
const { MainContent } = await import('../../src/components/MainContent.tsx');
const { useConversationStore } = await import('../../src/stores/conversationStore.ts');

const convX = {
  id: 'conv-x',
  title: 'Conv X',
  messages: [],
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

const convY = {
  id: 'conv-y',
  title: 'Conv Y',
  messages: [],
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

function findButtonTag(html: string, ariaLabel: string): string {
  const escaped = ariaLabel.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = html.match(new RegExp(`<button[^>]*aria-label="${escaped}"[^>]*>`));
  assert.ok(match, `Expected button with aria-label="${ariaLabel}"`);
  return match[0];
}

describe('Sidebar quote-in-current-chat & pending reference chips', () => {
  beforeEach(() => {
    env.reset();
    useConversationStore.setState({
      conversations: [convX, convY],
      activeConversationId: null,
      activeConversation: null,
      pendingReferencesByConversation: {},
    });
  });

  it('disables the quote button when no conversation is active', () => {
    const html = renderToStaticMarkup(
      React.createElement(Sidebar, { isOpen: true, onClose: () => {} })
    );
    const quoteY = findButtonTag(html, 'Quote conversation Conv Y in current chat');
    assert.match(quoteY, /\bdisabled=""|\bdisabled(?=[ >])/);
    assert.match(quoteY, /title="Open a chat to quote this conversation"/);
  });

  it('enables quoting another conversation into the active chat and disables self-quoting', () => {
    useConversationStore.setState({
      activeConversationId: 'conv-x',
      activeConversation: convX,
    });

    const html = renderToStaticMarkup(
      React.createElement(Sidebar, { isOpen: true, onClose: () => {} })
    );
    const quoteY = findButtonTag(html, 'Quote conversation Conv Y in current chat');
    assert.equal(/\bdisabled=""|\bdisabled(?=[ >])/.test(quoteY), false);
    assert.match(quoteY, /title="Quote in current chat"/);

    const quoteX = findButtonTag(html, 'Quote conversation Conv X in current chat');
    assert.match(quoteX, /\bdisabled=""|\bdisabled(?=[ >])/);
    assert.match(quoteX, /title="Cannot quote the current conversation"/);
  });

  it('renders pending reference chip in MainContent and removes it via removeReferencedConversation', () => {
    useConversationStore.setState({
      activeConversationId: 'conv-x',
      activeConversation: convX,
    });

    useConversationStore.getState().addReferencedConversation('conv-x', {
      conversation_id: 'conv-y',
      title: 'Conv Y',
    });

    const htmlWithChip = renderToStaticMarkup(React.createElement(MainContent));
    assert.match(htmlWithChip, /aria-label="Remove referenced conversation Conv Y"/);
    assert.match(htmlWithChip, /Conv Y/);

    useConversationStore.getState().removeReferencedConversation('conv-x', 'conv-y');
    const htmlWithoutChip = renderToStaticMarkup(React.createElement(MainContent));
    assert.equal(
      htmlWithoutChip.includes('aria-label="Remove referenced conversation Conv Y"'),
      false
    );
  });
});
