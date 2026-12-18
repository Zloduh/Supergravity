import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { BrowserViewport } from '../../src/components/BrowserViewport';
import { useAppStore } from '../../src/stores/appStore';
import { useBrowserStore } from '../../src/stores/browserStore';

test('BrowserViewport renders non-shrinking navigation toolbar and clipped container without transform animation', () => {
  useAppStore.setState({
    artifactPaneOpen: true,
    artifactPaneTab: 'browser',
  });
  useBrowserStore.setState({
    sessions: [
      {
        id: 'b-1',
        conversation_id: null,
        url: 'https://example.com',
        title: 'Example Domain',
        is_loading: false,
        can_go_back: false,
        can_go_forward: false,
        visible: true,
        bounds: { x: 0, y: 100, width: 420, height: 500 },
        created_at: new Date().toISOString(),
      },
    ],
    sessionOwners: new Map([['b-1', '__default__']]),
    activeSessionByConversation: { __default__: 'b-1' },
    error: null,
  });

  const html = renderToStaticMarkup(React.createElement(BrowserViewport));
  assert.match(html, /class="flex flex-col h-full min-h-0 overflow-hidden"/);
  assert.doesNotMatch(html, /flex flex-col h-full animate-fade-in/);
  assert.match(html, /<form class="flex-shrink-0 flex items-center gap-1\.5/);
  assert.match(html, /data-testid="browser-viewport-host"/);
});

test('ArtifactPane disables scroll overflow when browser or terminal tab is active', () => {
  const source = fs.readFileSync(
    path.resolve(process.cwd(), 'src/components/ArtifactPane.tsx'),
    'utf8'
  );
  assert.match(
    source,
    /tab === 'browser' \|\| tab === 'terminal'\s*\?\s*'overflow-hidden/
  );
});
