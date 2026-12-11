import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import type { ConversationMessage } from '../../src/types/agent.ts';
import { buildTranscriptItems } from '../../src/utils/transcriptItems.ts';

const toolCall = {
  id: 'tool-1',
  type: 'function' as const,
  function: { name: 'search_files', arguments: '{"pattern":"src"}' },
};

function assistantMessage(
  id: string,
  content: string,
  toolCalls?: ConversationMessage['tool_calls']
): ConversationMessage {
  return {
    id,
    role: 'assistant',
    content,
    created_at: '2026-12-11T12:00:00Z',
    tool_calls: toolCalls,
  };
}

describe('transcript render items', () => {
  it('promotes tool-turn body text and keeps only tools and reasoning in activity', () => {
    const message = {
      ...assistantMessage(
        'assistant-1',
        'I am searching the files now.',
        [toolCall]
      ),
      reasoning_content: 'I should inspect the workspace first.',
    };

    const items = buildTranscriptItems([message], false);
    assert.equal(items.filter((item) => item.kind === 'assistant').length, 1);
    assert.equal(items.filter((item) => item.kind === 'activity').length, 1);
    assert.deepEqual(
      items.filter((item) => item.kind !== 'day-separator').map((item) => item.kind),
      ['assistant', 'activity']
    );

    const card = items.find((item) => item.kind === 'assistant');
    const activity = items.find((item) => item.kind === 'activity');
    assert.equal(card?.kind === 'assistant' ? card.body : null, 'I am searching the files now.');
    assert.equal(
      activity?.kind === 'activity' ? activity.steps[0].content : null,
      ''
    );
    assert.equal(
      activity?.kind === 'activity'
        ? activity.steps[0].reasoning_content
        : null,
      'I should inspect the workspace first.'
    );
  });

  it('keeps empty-body tool turns and body-only assistant turns unchanged', () => {
    const toolOnly = assistantMessage('tool-only', '', [toolCall]);
    const bodyOnly = assistantMessage('body-only', 'The result is ready.');

    assert.deepEqual(
      buildTranscriptItems([toolOnly], false)
        .filter((item) => item.kind !== 'day-separator')
        .map((item) => item.kind),
      ['activity']
    );
    const bodyOnlyItems = buildTranscriptItems([bodyOnly], false).filter(
      (item) => item.kind !== 'day-separator'
    );
    assert.equal(bodyOnlyItems.length, 1);
    assert.equal(bodyOnlyItems[0].kind, 'assistant');
  });

  it('renders multiple tool-turn bodies in order above the grouped activity', () => {
    const items = buildTranscriptItems(
      [
        assistantMessage('first', 'Checking config.', [toolCall]),
        assistantMessage('second', 'Now checking tests.', [
          { ...toolCall, id: 'tool-2' },
        ]),
      ],
      false
    ).filter((item) => item.kind !== 'day-separator');

    assert.deepEqual(
      items.map((item) => (item.kind === 'assistant' ? item.body : item.kind)),
      ['Checking config.', 'Now checking tests.', 'activity']
    );
    assert.equal(
      items.find((item) => item.kind === 'activity')?.kind === 'activity'
        ? items.find((item) => item.kind === 'activity')?.steps.length
        : 0,
      2
    );
  });
});
