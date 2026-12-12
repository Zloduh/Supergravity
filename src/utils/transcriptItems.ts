import type { ConversationMessage } from '../types/agent';
import { getMessageDayKey } from './messagePresentation';

export type TranscriptRenderItem =
  | { kind: 'day-separator'; id: string; createdAt: string }
  | { kind: 'user'; message: ConversationMessage }
  | {
      kind: 'activity';
      id: string;
      steps: ConversationMessage[];
      isLive: boolean;
    }
  | {
      kind: 'assistant';
      message: ConversationMessage;
      isLastAssistant: boolean;
      thinking: string;
      body: string;
    };

export function extractThinkBlocks(
  content: string,
  reasoningContent?: string
): { thinking: string; body: string } {
  let thinking = reasoningContent || '';
  let body = content || '';
  const regex = /<think>([\s\S]*?)<\/think>/gi;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(content)) !== null) {
    thinking += (thinking ? '\n\n' : '') + match[1].trim();
  }
  body = body.replace(regex, '').trim();
  const openIdx = body.toLowerCase().indexOf('<think>');
  if (openIdx !== -1) {
    thinking += (thinking ? '\n\n' : '') + body.slice(openIdx + 7).trim();
    body = body.slice(0, openIdx).trim();
  }
  return { thinking: thinking.trim(), body };
}

export function buildTranscriptItems(
  visibleMessages: ConversationMessage[],
  isStreaming: boolean
): TranscriptRenderItem[] {
  const items: TranscriptRenderItem[] = [];
  let activitySteps: ConversationMessage[] = [];
  let previousDayKey: string | null = null;

  const flushActivity = (isLive: boolean) => {
    if (activitySteps.length === 0) return;
    items.push({
      kind: 'activity',
      id: `activity-${activitySteps[0].id}`,
      steps: activitySteps,
      isLive,
    });
    activitySteps = [];
  };

  for (let i = 0; i < visibleMessages.length; i++) {
    const message = visibleMessages[i];
    const dayKey = getMessageDayKey(message.created_at);
    if (dayKey && dayKey !== previousDayKey) {
      flushActivity(false);
      items.push({
        kind: 'day-separator',
        id: `day-${dayKey}-${message.id}`,
        createdAt: message.created_at,
      });
      previousDayKey = dayKey;
    }

    if (message.role === 'user') {
      flushActivity(false);
      items.push({ kind: 'user', message });
      continue;
    }

    const { thinking, body } = extractThinkBlocks(
      message.content,
      message.reasoning_content
    );
    const hasTools = Boolean(message.tool_calls?.length);
    const nextIsAssistant =
      i + 1 < visibleMessages.length && visibleMessages[i + 1].role === 'assistant';
    const isLastMessage = i === visibleMessages.length - 1;

    if (hasTools && body.trim()) {
      items.push({
        kind: 'assistant',
        message,
        isLastAssistant: false,
        thinking: '',
        body,
      });
      activitySteps.push({
        ...message,
        content: '',
        reasoning_content: thinking || undefined,
      });
      continue;
    }

    if (hasTools || !body.trim() || nextIsAssistant) {
      activitySteps.push(message);
      if (isLastMessage && body.trim() && !hasTools) {
        activitySteps.pop();
        flushActivity(false);
        items.push({
          kind: 'assistant',
          message,
          isLastAssistant: true,
          thinking,
          body,
        });
      }
    } else {
      flushActivity(false);
      items.push({
        kind: 'assistant',
        message,
        isLastAssistant: isLastMessage,
        thinking,
        body,
      });
    }
  }

  flushActivity(isStreaming);
  return items;
}
