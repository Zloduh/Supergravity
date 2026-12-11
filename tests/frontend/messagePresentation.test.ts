import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  formatMessageDayLabel,
  formatMessageTimestamp,
  getActivitySpeaker,
  getMessageDayKey,
} from '../../src/utils/messagePresentation.ts';

describe('message presentation', () => {
  it('formats valid timestamps as local 24-hour time and ignores invalid timestamps', () => {
    assert.match(formatMessageTimestamp('2026-12-11T08:27:00Z'), /^\d{2}:\d{2}$/);
    assert.equal(formatMessageTimestamp('not-a-date'), '');
    assert.equal(formatMessageTimestamp(undefined), '');
  });

  it('labels calendar-day boundaries as Today, Yesterday, or a full date', () => {
    const now = new Date(2026, 11, 11, 12);
    const dateAtLocalNoon = (year: number, month: number, day: number) =>
      new Date(year, month, day, 12).toISOString();

    assert.equal(
      formatMessageDayLabel(dateAtLocalNoon(2026, 11, 11), now),
      'Today'
    );
    assert.equal(
      formatMessageDayLabel(dateAtLocalNoon(2026, 11, 10), now),
      'Yesterday'
    );
    assert.equal(
      formatMessageDayLabel(dateAtLocalNoon(2026, 11, 5), now),
      'Saturday 5th December 2026'
    );
    assert.equal(getMessageDayKey('invalid-date'), null);
  });

  it('uses explicit subagent roles for activity and falls back to Assistant', () => {
    assert.equal(getActivitySpeaker([]), 'Assistant');
    assert.equal(
      getActivitySpeaker([
        {
          id: 'tool-call',
          role: 'assistant',
          content: '',
          created_at: '2026-12-11T08:27:00Z',
          tool_calls: [
            {
              id: 'call-1',
              type: 'function',
              function: {
                name: 'invoke_subagent',
                arguments: '{"Role":"Coder"}',
              },
            },
          ],
        },
      ]),
      'Coder'
    );
    assert.equal(
      getActivitySpeaker([
        {
          id: 'tool-call',
          role: 'assistant',
          content: '',
          created_at: '2026-12-11T08:27:00Z',
          tool_calls: [
            {
              id: 'call-1',
              type: 'function',
              function: {
                name: 'invoke_subagent',
                arguments: '{"Role":"Observer"}',
              },
            },
            {
              id: 'call-2',
              type: 'function',
              function: {
                name: 'invoke_subagent',
                arguments: '{"Role":"Tester"}',
              },
            },
          ],
        },
      ]),
      'Observer + Tester'
    );
  });
});
