import type { KeyboardShortcut } from '../hooks/useKeyboardShortcuts';
import type { KeyboardShortcutBinding } from '../types/config';
import type { PendingApproval } from '../types/agent';

export function keyboardShortcutFromEvent(
  event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>
): KeyboardShortcutBinding | null {
  if (['Control', 'Alt', 'Shift', 'Meta'].includes(event.key)) return null;
  return {
    key: event.key,
    mod: false,
    ctrl: event.ctrlKey,
    meta: event.metaKey,
    shift: event.shiftKey,
    alt: event.altKey,
  };
}

export function sameKeyboardShortcut(
  left: KeyboardShortcutBinding,
  right: KeyboardShortcutBinding
): boolean {
  return (
    left.key.toLowerCase() === right.key.toLowerCase() &&
    left.mod === right.mod &&
    left.ctrl === right.ctrl &&
    left.meta === right.meta &&
    left.shift === right.shift &&
    left.alt === right.alt
  );
}

export function formatKeyboardShortcut(binding: KeyboardShortcutBinding): string {
  const modifiers = [
    binding.mod ? 'Ctrl/Cmd' : null,
    !binding.mod && binding.ctrl ? 'Ctrl' : null,
    !binding.mod && binding.meta ? 'Cmd' : null,
    binding.alt ? 'Alt' : null,
    binding.shift ? 'Shift' : null,
  ].filter(Boolean);
  const key = binding.key === ' ' ? 'Space' : binding.key;
  return [...modifiers, key].join('+');
}

export function shouldBlurComposerForApprovalEscape(
  key: string,
  slashPickerOpen: boolean,
  pendingCount: number
): boolean {
  return key === 'Escape' && !slashPickerOpen && pendingCount > 0;
}

export function buildApprovalShortcuts(
  pending: readonly PendingApproval[],
  settingsOpen: boolean,
  approveKey: KeyboardShortcutBinding,
  denyKey: KeyboardShortcutBinding,
  decide: (approvalId: string, approved: boolean) => void
): KeyboardShortcut[] {
  const oldest = pending[0];
  if (!oldest) return [];

  const enabled = !settingsOpen;
  return [
    {
      ...approveKey,
      enabled,
      handler: () => decide(oldest.approval_id, true),
    },
    {
      ...denyKey,
      enabled,
      handler: () => decide(oldest.approval_id, false),
    },
  ];
}
