import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  appendThinkingBubble,
  dismissThinkingBubble,
  isBubbleClickDismissible,
  listenForWindowBlur,
  shouldShowInlineThinking,
  shouldShowThinkingBubbles,
  type ThinkingBubble,
} from '../../src/utils/thinkingBubbles.ts';

describe('thinking bubbles', () => {
  it('updates one bubble per turn and evicts the oldest beyond the five-bubble cap', () => {
    let bubbles: ThinkingBubble[] = [];
    for (let turn = 1; turn <= 5; turn++) {
      bubbles = appendThinkingBubble(
        bubbles,
        `turn-${turn}`,
        'conversation-a',
        `thought ${turn}`
      );
    }
    bubbles = appendThinkingBubble(
      bubbles,
      'turn-5',
      'conversation-a',
      ' continued'
    );
    assert.equal(bubbles.length, 5);
    assert.equal(bubbles[4].content, 'thought 5 continued');

    bubbles = appendThinkingBubble(
      bubbles,
      'turn-6',
      'conversation-a',
      'thought 6'
    );
    assert.deepEqual(
      bubbles.map((bubble) => bubble.id),
      ['turn-2', 'turn-3', 'turn-4', 'turn-5', 'turn-6']
    );
  });

  it('does not dismiss on text selection or immediately after wheel scrolling', () => {
    assert.equal(isBubbleClickDismissible(true, 0, 500), false);
    assert.equal(isBubbleClickDismissible(false, 450, 600), false);
    assert.equal(isBubbleClickDismissible(false, 0, 500), true);
    assert.deepEqual(
      dismissThinkingBubble(
        [
          { id: 'keep', conversation_id: 'a', content: 'keep me' },
          { id: 'dismiss', conversation_id: 'a', content: 'dismiss me' },
        ],
        'dismiss'
      ).map((bubble) => bubble.id),
      ['keep']
    );
  });

  it('supports inline, bubbles, and combined display modes', () => {
    assert.equal(shouldShowInlineThinking('inline'), true);
    assert.equal(shouldShowThinkingBubbles('inline'), false);
    assert.equal(shouldShowInlineThinking('bubbles'), false);
    assert.equal(shouldShowThinkingBubbles('bubbles'), true);
    assert.equal(shouldShowInlineThinking('both'), true);
    assert.equal(shouldShowThinkingBubbles('both'), true);
  });

  it('clears live bubbles on window blur and unregisters the listener', () => {
    const target = new EventTarget();
    let cleared = 0;
    const unlisten = listenForWindowBlur(() => {
      cleared += 1;
    }, target as Window);

    target.dispatchEvent(new Event('blur'));
    assert.equal(cleared, 1);
    unlisten();
    target.dispatchEvent(new Event('blur'));
    assert.equal(cleared, 1);
  });
});
