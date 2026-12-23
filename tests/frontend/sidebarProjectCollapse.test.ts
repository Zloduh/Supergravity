import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
(React as any).useSyncExternalStore = (_sub: unknown, getSnapshot: () => unknown) => getSnapshot();

const { Sidebar } = await import('../../src/components/Sidebar.tsx');
const { useConversationStore } = await import('../../src/stores/conversationStore.ts');
const { useAppStore } = await import('../../src/stores/appStore.ts');

const convA = {
  id: 'conv-a',
  title: 'Conv A',
  project_id: 'proj-active',
  messages: [],
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};
const convB = {
  id: 'conv-b',
  title: 'Conv B',
  project_id: 'proj-other',
  messages: [],
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

function projectButton(html: string, name: string): string {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = html.match(
    new RegExp(`<button[^>]*aria-label="Select and expand or collapse project ${escaped}"[^>]*>`)
  );
  assert.ok(match, `Expected project button for ${name}`);
  return match[0];
}

describe('Sidebar per-project collapse/expand', () => {
  beforeEach(() => {
    env.reset();
    useConversationStore.setState({
      conversations: [convA, convB],
      activeConversationId: null,
      activeConversation: null,
    });
    useAppStore.setState({
      config: {
        ...useAppStore.getState().config,
        workspace: {
          ...useAppStore.getState().config.workspace,
          active_project_id: 'proj-active',
          projects: [
            { id: 'proj-active', name: 'Active Proj', folders: [], settings: {} },
            { id: 'proj-other', name: 'Other Proj', folders: [], settings: {} },
          ],
        },
      },
    });
  });

  it('expands the active project by default and collapses inactive ones', () => {
    const html = renderToStaticMarkup(
      React.createElement(Sidebar, { isOpen: true, onClose: () => {} })
    );
    assert.match(projectButton(html, 'Active Proj'), /aria-expanded="true"/);
    assert.match(projectButton(html, 'Other Proj'), /aria-expanded="false"/);
    assert.match(html, /Conv A/);
    assert.equal(html.includes('Conv B'), false);
  });
});
