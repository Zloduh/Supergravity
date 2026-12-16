import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { matchesShortcut } from '../../src/hooks/useKeyboardShortcuts.ts';
import {
  buildApprovalShortcuts,
  formatKeyboardShortcut,
  isStopIntentMessage,
  keyboardShortcutFromEvent,
  sameKeyboardShortcut,
  shouldBlurComposerForApprovalEscape,
} from '../../src/utils/approvalShortcuts.ts';
import type { PendingApproval } from '../../src/types/agent.ts';
import type { KeyboardShortcutBinding } from '../../src/types/config.ts';

const approveKey: KeyboardShortcutBinding = {
  key: 'y',
  mod: false,
  ctrl: false,
  meta: false,
  shift: false,
  alt: false,
};
const denyKey: KeyboardShortcutBinding = { ...approveKey, key: 'n' };

function keyEvent(key: string, target: EventTarget | null = null): KeyboardEvent {
  return {
    key,
    target,
    isComposing: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    altKey: false,
  } as KeyboardEvent;
}

describe('approval shortcuts', () => {
  it('resolves the oldest pending approval and leaves later approvals queued', () => {
    const pending: PendingApproval[] = [
      { approval_id: 'oldest', conversation_id: 'conv-a', command: 'a', summary: 'a' },
      { approval_id: 'later', conversation_id: 'conv-a', command: 'b', summary: 'b' },
    ];
    const decisions: Array<[string, boolean]> = [];
    const shortcuts = buildApprovalShortcuts(
      pending,
      false,
      approveKey,
      denyKey,
      (id, approved) => decisions.push([id, approved])
    );

    assert.equal(matchesShortcut(keyEvent('y'), shortcuts[0]), true);
    shortcuts[0].handler(keyEvent('y'));
    assert.deepEqual(decisions, [['oldest', true]]);

    const nextShortcuts = buildApprovalShortcuts(
      pending.slice(1),
      false,
      approveKey,
      denyKey,
      (id, approved) => decisions.push([id, approved])
    );
    nextShortcuts[1].handler(keyEvent('n'));
    assert.deepEqual(decisions, [
      ['oldest', true],
      ['later', false],
    ]);
  });

  it('does not arm when there are no approvals or Settings is open', () => {
    const decide = () => {};
    assert.deepEqual(
      buildApprovalShortcuts([], false, approveKey, denyKey, decide),
      []
    );
    const settingsShortcuts = buildApprovalShortcuts(
      [
        { approval_id: 'approval', conversation_id: 'conv', command: 'cmd', summary: 'cmd' },
      ],
      true,
      approveKey,
      denyKey,
      decide
    );
    assert.equal(matchesShortcut(keyEvent('y'), settingsShortcuts[0]), false);
  });

  it('does not fire bare approval keys while focus is in editable elements', () => {
    const input = { tagName: 'TEXTAREA' } as unknown as EventTarget;
    const [approve] = buildApprovalShortcuts(
      [
        { approval_id: 'approval', conversation_id: 'conv', command: 'cmd', summary: 'cmd' },
      ],
      false,
      approveKey,
      denyKey,
      () => {}
    );
    assert.equal(matchesShortcut(keyEvent('y', input), approve), false);
    assert.equal(matchesShortcut(keyEvent('y'), approve), true);
  });

  it('captures modifier combinations, labels them, and keeps approve/deny distinct', () => {
    const captured = keyboardShortcutFromEvent({
      key: 'Enter',
      ctrlKey: false,
      metaKey: true,
      shiftKey: true,
      altKey: false,
    });
    assert.deepEqual(captured, {
      key: 'Enter',
      mod: false,
      ctrl: false,
      meta: true,
      shift: true,
      alt: false,
    });
    assert.equal(formatKeyboardShortcut(captured!), 'Cmd+Shift+Enter');
    assert.equal(sameKeyboardShortcut(captured!, captured!), true);
    assert.equal(keyboardShortcutFromEvent({
      key: 'Control',
      ctrlKey: true,
      metaKey: false,
      shiftKey: false,
      altKey: false,
    }), null);
  });

  it('lets Escape dismiss the slash picker first, then blur the composer for approvals', () => {
    assert.equal(shouldBlurComposerForApprovalEscape('Escape', true, 1), false);
    assert.equal(shouldBlurComposerForApprovalEscape('Escape', false, 1), true);
    assert.equal(shouldBlurComposerForApprovalEscape('Escape', false, 0), false);
  });

  it('recognizes standalone mid-turn stop intents and ignores normal prompts', () => {
    for (const s of ['stop', 'STOP', 'Stop!', '/stop', '  abort  ', 'halt.', 'cancel']) {
      assert.equal(isStopIntentMessage(s), true, `expected ${JSON.stringify(s)} to be stop intent`);
    }
    for (const s of ['', '   ', 'stop the server', "don't stop", 'please stop asking', '/plan stop']) {
      assert.equal(isStopIntentMessage(s), false, `expected ${JSON.stringify(s)} not to be stop intent`);
    }
  });
});
