import type { ThinkingDisplay } from '../types/config';

export interface ThinkingBubble {
  id: string;
  conversation_id: string;
  content: string;
}

export const MAX_THINKING_BUBBLES = 5;

export function dismissThinkingBubble(
  bubbles: ThinkingBubble[],
  id: string
): ThinkingBubble[] {
  return bubbles.filter((bubble) => bubble.id !== id);
}

export function appendThinkingBubble(
  bubbles: ThinkingBubble[],
  id: string,
  conversationId: string,
  delta: string
): ThinkingBubble[] {
  if (!delta) return bubbles;
  const index = bubbles.findIndex((bubble) => bubble.id === id);
  if (index >= 0) {
    return bubbles.map((bubble, currentIndex) =>
      currentIndex === index
        ? { ...bubble, conversation_id: conversationId, content: bubble.content + delta }
        : bubble
    );
  }
  return [
    ...bubbles,
    { id, conversation_id: conversationId, content: delta },
  ].slice(-MAX_THINKING_BUBBLES);
}

export function isBubbleClickDismissible(
  selectionIsInsideBubble: boolean,
  lastWheelAt: number,
  now: number
): boolean {
  return !selectionIsInsideBubble && now - lastWheelAt >= 200;
}

export function shouldShowInlineThinking(mode: ThinkingDisplay): boolean {
  return mode !== 'bubbles';
}

export function shouldShowThinkingBubbles(mode: ThinkingDisplay): boolean {
  return mode !== 'inline';
}

export function listenForWindowBlur(
  clear: () => void,
  target: Window | null =
    typeof window !== 'undefined' ? window : null
): () => void {
  if (!target) return () => {};
  target.addEventListener('blur', clear);
  return () => target.removeEventListener('blur', clear);
}
