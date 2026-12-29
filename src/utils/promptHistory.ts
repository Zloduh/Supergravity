import type { ConversationMessage } from '../types';

export function userPrompts(messages: ConversationMessage[]): string[] {
  return messages.filter((m) => m.role === 'user' && m.content.trim()).map((m) => m.content).reverse();
}

// index -1 is the user's own draft; 0 is the newest prompt.
export function stepHistory(prompts: string[], index: number, key: 'ArrowUp' | 'ArrowDown'): number {
  return key === 'ArrowUp' ? Math.min(index + 1, prompts.length - 1) : Math.max(index - 1, -1);
}

export function isFailedTurn(messages: ConversationMessage[], isStreaming: boolean): boolean {
  return !isStreaming && messages[messages.length - 1]?.role === 'user';
}
