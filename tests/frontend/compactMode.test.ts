import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMockTauriEnv } from './mock_tauri.ts';

createMockTauriEnv();
const { AssistantActivityGroup } = await import('../../src/components/MainContent.tsx');

function toolStep(id: string, name: string) {
  return {
    id,
    role: 'assistant',
    content: null,
    reasoning_content: null,
    created_at: '2026-12-13T10:00:00Z',
    tool_calls: [{ id: `call-${id}`, function: { name, arguments: '{}' } }],
  } as any;
}

const steps = [toolStep('a', 'read_file'), toolStep('b', 'run_command')];
const toolResultsMap = new Map();
const props = {
  steps,
  toolResultsMap,
  isLive: false,
  onPreviewArtifact: () => {},
};

describe('compact_mode activity rendering', () => {
  it('renders the full collapsible card with speaker meta when compact is off', () => {
    const html = renderToStaticMarkup(
      React.createElement(AssistantActivityGroup, { ...props, compact: false })
    );
    assert.match(html, /Ran 2 steps/);
    // Non-compact card keeps the speaker/timestamp meta row above the toggle.
    assert.match(html, /text-\[11px\]/);
  });

  it('renders a minimal pill without the meta row when compact is on', () => {
    const html = renderToStaticMarkup(
      React.createElement(AssistantActivityGroup, { ...props, compact: true })
    );
    assert.match(html, /Ran 2 steps/);
    assert.equal(html.includes('text-[11px]'), false, 'compact mode must hide the speaker meta row');
    assert.match(html, /text-\[12px\] text-gray-500/);
  });
});