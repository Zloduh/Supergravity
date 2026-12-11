import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

const {
  appendTerminalSelectionToDraft,
  writeBackTerminalSelection,
} = await import('../../src/utils/terminalSelection.ts');

describe('terminal selection composer insertion', () => {
  it('appends a fenced terminal selection without replacing the draft or sending it', () => {
    const draft = 'Why is this failing?';
    const selection = 'ERROR: bad config\n  ```yaml\n';
    const result = appendTerminalSelectionToDraft(draft, 'term-1', selection);

    assert.ok(result.startsWith(`${draft}\n\n`));
    assert.ok(result.includes('**Terminal selection** — terminal `term-1`'));
    assert.ok(result.includes('````text\n'));
    assert.ok(result.includes(selection));
    assert.ok(result.endsWith('````'));
  });

  it('leaves the draft unchanged when selection is empty', () => {
    const draft = 'Existing question';
    assert.equal(
      appendTerminalSelectionToDraft(draft, 'term-1', ''),
      draft
    );
  });

  it('infers JSON and diff fences and caps large composer excerpts', () => {
    const json = appendTerminalSelectionToDraft('', 'term-1', '{"ready": false}');
    assert.ok(json.includes('```json\n'));

    const diff = appendTerminalSelectionToDraft('', 'term-1', '--- old\n+++ new\n-a\n+b');
    assert.ok(diff.includes('```diff\n'));

    const large = appendTerminalSelectionToDraft('', 'term-1', 'x'.repeat(16_001));
    assert.ok(large.includes('[Excerpt capped at 16000 characters.]'));
    assert.equal(large.includes('x'.repeat(16_001)), false);
  });

  it('stages replacement in an empty draft, replaces only a unique excerpt, or appends', () => {
    const emptyDraftReplacement = writeBackTerminalSelection(
      '',
      'term-1',
      '/bin/zsh',
      'bad-value',
      'good-value',
      'replace_draft'
    );
    assert.equal(emptyDraftReplacement.status, 'applied');
    assert.ok(emptyDraftReplacement.draft.includes('good-value'));

    const draft = appendTerminalSelectionToDraft(
      'Check this',
      'term-1',
      'bad-value',
      '/bin/zsh'
    );
    const replacement = writeBackTerminalSelection(
      draft,
      'term-1',
      '/bin/zsh',
      'bad-value',
      'good-value',
      'replace_draft'
    );
    assert.equal(replacement.status, 'applied');
    assert.ok(replacement.draft.startsWith('Check this\n\n'));
    assert.ok(replacement.draft.includes('Agent-proposed terminal replacement'));
    assert.ok(replacement.draft.includes('good-value'));
    assert.equal(replacement.draft.includes('bad-value'), false);

    const appended = writeBackTerminalSelection(
      draft,
      'term-1',
      '/bin/zsh',
      'bad-value',
      'new suggestion',
      'append'
    );
    assert.equal(appended.status, 'applied');
    assert.ok(appended.draft.startsWith(draft));

    const notInserted = writeBackTerminalSelection(
      'unrelated draft',
      'term-1',
      '/bin/zsh',
      'bad-value',
      'new suggestion',
      'replace_draft'
    );
    assert.equal(notInserted.status, 'not_inserted');
    assert.equal(notInserted.draft, 'unrelated draft');
  });
});
