import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
(React as any).useSyncExternalStore = (_sub: unknown, getSnapshot: () => unknown) => getSnapshot();

const { MainContent } = await import('../../src/components/MainContent.tsx');
const { useAppStore } = await import('../../src/stores/appStore.ts');
const { useConversationStore } = await import('../../src/stores/conversationStore.ts');

describe('Composer thinking level select', () => {
  beforeEach(() => {
    env.reset();
    useAppStore.setState({
      activeProviderId: 'prov-1',
      providers: [{ id: 'prov-1', name: 'Local', models: [] }],
      models: [],
      selectedModel: '',
    });
    useConversationStore.setState({
      activeConversationId: 'conv-1',
      activeConversation: { id: 'conv-1', title: 'T', messages: [] },
    });
  });

  it('renders only when the selected model supports reasoning', () => {
    let html = renderToStaticMarkup(React.createElement(MainContent));
    assert.equal(html.includes('aria-label="Thinking level"'), false);

    useAppStore.setState({
      selectedModel: 'reasoner',
      models: [{ id: 'reasoner', name: 'Reasoner', supports_reasoning: true }],
    });
    html = renderToStaticMarkup(React.createElement(MainContent));
    assert.match(html, /aria-label="Thinking level"/);
    assert.match(html, />High<\/option>/);

    useAppStore.setState({
      models: [{ id: 'reasoner', name: 'Reasoner', supports_reasoning: false }],
    });
    html = renderToStaticMarkup(React.createElement(MainContent));
    assert.equal(html.includes('aria-label="Thinking level"'), false);
  });
});
