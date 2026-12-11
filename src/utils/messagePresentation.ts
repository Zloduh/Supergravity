import type { ConversationMessage } from '../types/agent';

export function getMessageDayKey(createdAt: string | null | undefined): string | null {
  if (!createdAt) return null;
  const date = new Date(createdAt);
  if (!Number.isFinite(date.getTime())) return null;

  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

export function formatMessageTimestamp(createdAt: string | null | undefined): string {
  if (!createdAt) return '';
  const date = new Date(createdAt);
  if (!Number.isFinite(date.getTime())) return '';

  return new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  }).format(date);
}

export function formatMessageDayLabel(
  createdAt: string | null | undefined,
  now = new Date()
): string {
  if (!createdAt) return '';
  const date = new Date(createdAt);
  if (!Number.isFinite(date.getTime())) return '';

  const dayKey = getMessageDayKey(createdAt);
  const todayKey = getMessageDayKey(now.toISOString());
  const yesterdayKey = getMessageDayKey(
    new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1).toISOString()
  );
  if (dayKey === todayKey) return 'Today';
  if (dayKey === yesterdayKey) return 'Yesterday';

  const day = date.getDate();
  const lastTwoDigits = day % 100;
  const suffix =
    lastTwoDigits >= 11 && lastTwoDigits <= 13
      ? 'th'
      : day % 10 === 1
        ? 'st'
        : day % 10 === 2
          ? 'nd'
          : day % 10 === 3
            ? 'rd'
            : 'th';
  const parts = new Intl.DateTimeFormat('en-GB', {
    weekday: 'long',
    month: 'long',
    year: 'numeric',
  }).formatToParts(date);
  const weekday = parts.find((part) => part.type === 'weekday')?.value || '';
  const month = parts.find((part) => part.type === 'month')?.value || '';
  const year = parts.find((part) => part.type === 'year')?.value || '';
  return `${weekday} ${day}${suffix} ${month} ${year}`;
}

export function getActivitySpeaker(steps: readonly ConversationMessage[]): string {
  const roles = new Set<string>();

  for (const step of steps) {
    for (const toolCall of step.tool_calls || []) {
      if (toolCall.function?.name !== 'invoke_subagent') continue;
      try {
        const parsed: unknown = JSON.parse(toolCall.function.arguments);
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) continue;
        const args = parsed as Record<string, unknown>;
        const role = args.Role ?? args.role;
        if (typeof role === 'string' && role.trim()) {
          roles.add(role.trim().replace(/\s+/g, ' ').slice(0, 40));
        }
      } catch {
        continue;
      }
    }
  }

  return roles.size > 0 ? [...roles].join(' + ') : 'Assistant';
}
