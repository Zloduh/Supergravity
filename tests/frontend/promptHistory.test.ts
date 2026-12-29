import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
const { userPrompts, stepHistory, isFailedTurn } = await import('../../src/utils/promptHistory.ts');
const msg = (role: string, content: string) => ({ id: content, role, content, created_at: '' }) as any;

describe('promptHistory', () => {
  it('lists user prompts newest first, skipping blanks', () => {
    assert.deepEqual(userPrompts([msg('user', 'a'), msg('assistant', 'x'), msg('user', ' '), msg('user', 'b')]), ['b', 'a']);
  });
  it('steps up to the oldest and back down to the draft', () => {
    assert.equal(stepHistory(['b', 'a'], -1, 'ArrowUp'), 0);
    assert.equal(stepHistory(['b', 'a'], 1, 'ArrowUp'), 1);
    assert.equal(stepHistory(['b', 'a'], 0, 'ArrowDown'), -1);
    assert.equal(stepHistory(['b', 'a'], -1, 'ArrowDown'), -1);
    assert.equal(stepHistory([], -1, 'ArrowUp'), -1);
  });
  it('detects a turn with no reply', () => {
    assert.equal(isFailedTurn([msg('user', 'a')], false), true);
    assert.equal(isFailedTurn([msg('user', 'a')], true), false);
    assert.equal(isFailedTurn([msg('user', 'a'), msg('assistant', 'b')], false), false);
  });
});
