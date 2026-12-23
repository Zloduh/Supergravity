import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
(React as any).useSyncExternalStore = (_sub: unknown, getSnapshot: () => unknown) => getSnapshot();

const { MainContent } = await import('../../src/components/MainContent.tsx');
const { useAppStore } = await import('../../src/stores/appStore.ts');

describe('Composer model refresh button', () => {
  beforeEach(() => {
    env.reset();
    useAppStore.setState({
      activeProviderId: null,
      providers: [],
      models: [],
      selectedModel: '',
    });
  });

  it('renders the refresh button only when an active provider exists', () => {
    let html = renderToStaticMarkup(React.createElement(MainContent));
    assert.equal(html.includes('aria-label="Refresh model list"'), false);

    useAppStore.setState({
      activeProviderId: 'prov-1',
      providers: [{ id: 'prov-1', name: 'Local', models: [] }],
      models: [{ id: 'm1', name: 'M1' }],
    });
    html = renderToStaticMarkup(React.createElement(MainContent));
    assert.match(html, /aria-label="Refresh model list"/);
  });
});
