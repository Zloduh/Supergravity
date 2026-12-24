import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMockTauriEnv } from './mock_tauri.ts';

createMockTauriEnv();
const { AssistantActivityGroup } = await import('../../src/components/MainContent.tsx');

function toolStep(id: string, callId: string, name: string, args: string, createdAt: string) {
  return {
    id,
    role: 'assistant',
    content: '',
    created_at: createdAt,
    tool_calls: [{ id: callId, type: 'function', function: { name, arguments: args } }],
  } as any;
}

describe('AssistantActivityGroup live status and timestamp', () => {
  it('shows tool name while its result is still pending', () => {
    const steps = [
      toolStep(
        'r4',
        'tc-4',
        'read_file',
        '{"Path":"/tmp/progress.md"}',
        '2026-12-24T08:21:00Z'
      ),
    ];
    const html = renderToStaticMarkup(
      React.createElement(AssistantActivityGroup, {
        steps,
        toolResultsMap: new Map(),
        isLive: true,
        elapsedSec: 2,
        onPreviewArtifact: () => {},
      })
    );
    assert.match(html, /read_file/);
    assert.match(html, /2s/);
    assert.match(html, /dateTime="2026-12-24T08:21:00Z"/);
  });

  it('switches back to Thinking once all tool calls have results in toolResultsMap', () => {
    const steps = [
      toolStep(
        'r4',
        'tc-4',
        'read_file',
        '{"Path":"/tmp/progress.md"}',
        '2026-12-24T08:21:00Z'
      ),
    ];
    const toolResultsMap = new Map([
      [
        'tc-4',
        {
          id: 'tool-msg-4',
          role: 'tool',
          content: 'file contents',
          created_at: '2026-12-24T08:21:00Z',
          tool_call_id: 'tc-4',
          tool_name: 'read_file',
        } as any,
      ],
    ]);
    const html = renderToStaticMarkup(
      React.createElement(AssistantActivityGroup, {
        steps,
        toolResultsMap,
        isLive: true,
        elapsedSec: 0,
        onPreviewArtifact: () => {},
      })
    );
    assert.match(html, />Thinking</);
    assert.equal(html.includes('read_file'), false);
    assert.match(html, /dateTime="2026-12-24T08:21:00Z"/);
  });
});
