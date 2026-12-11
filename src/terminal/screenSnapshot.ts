import type {
  TerminalSelectionSnapshot,
  TerminalScreenSnapshot,
  TerminalDraftWritebackResult,
  TerminalStateRequestEvent,
  TerminalStateResponse,
} from '../types';

interface TerminalScreenLine {
  translateToString(trimRight?: boolean): string;
}

interface TerminalScreenBuffer {
  viewportY: number;
  cursorX: number;
  cursorY: number;
  type: string;
  getLine(index: number): TerminalScreenLine | undefined;
}

export interface TerminalScreenSource {
  cols: number;
  rows: number;
  buffer: { active: TerminalScreenBuffer };
  getSelection(): string;
}

function unavailable(
  request: TerminalStateRequestEvent,
  reason: string
): TerminalScreenSnapshot {
  return {
    status: 'unavailable',
    bridge_reached: false,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    rows: 0,
    cols: 0,
    viewport_text: '',
    cursor_x: null,
    cursor_y: null,
    selection: null,
    active_buffer: null,
    truncated: false,
    reason,
  };
}

function unavailableSelection(
  request: TerminalStateRequestEvent,
  reason: string
): TerminalSelectionSnapshot {
  return {
    status: 'unavailable',
    bridge_reached: false,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    terminal_shell: request.terminal_shell ?? null,
    selection: null,
    has_selection: null,
    truncated: false,
    reason,
  };
}

export function unavailableTerminalState(
  request: TerminalStateRequestEvent,
  reason: string
): TerminalStateResponse {
  if (request.request_type === 'screen') {
    return { kind: 'screen', snapshot: unavailable(request, reason) };
  }
  if (request.request_type === 'selection') {
    return { kind: 'selection', selection: unavailableSelection(request, reason) };
  }
  const result: TerminalDraftWritebackResult = {
    terminal_id: request.terminal_id,
    bridge_reached: false,
    status: 'unavailable',
    resolution: 'missing',
    candidates: [],
    mode: request.writeback_mode ?? null,
    reason,
  };
  return { kind: 'draft_writeback', result };
}

export function buildTerminalScreenSnapshot(
  request: TerminalStateRequestEvent,
  source: TerminalScreenSource | null,
  outputTruncated: boolean
): TerminalScreenSnapshot {
  if (!source) {
    return unavailable(request, 'The live xterm instance is not available');
  }
  if (outputTruncated) {
    return unavailable(
      request,
      'The xterm instance started after output history had already been truncated'
    );
  }

  const buffer = source.buffer.active;
  const lines: string[] = [];
  for (let row = 0; row < source.rows; row += 1) {
    lines.push(
      buffer.getLine(buffer.viewportY + row)?.translateToString(false) ?? ''
    );
  }

  const chars = Array.from(lines.join('\n'));
  const maxChars = Math.max(1, Math.min(request.max_chars, 40_000));
  const truncated = chars.length > maxChars;
  const selection = source.getSelection();

  return {
    status: 'available',
    bridge_reached: true,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    rows: source.rows,
    cols: source.cols,
    viewport_text: chars.slice(0, maxChars).join(''),
    cursor_x: buffer.cursorX,
    cursor_y: buffer.cursorY,
    selection: selection || null,
    active_buffer: buffer.type,
    truncated,
    reason: null,
  };
}

export function buildTerminalSelectionSnapshot(
  request: TerminalStateRequestEvent,
  source: TerminalScreenSource | null,
  outputTruncated: boolean
): TerminalSelectionSnapshot {
  if (!source) {
    return unavailableSelection(request, 'The live xterm instance is not available');
  }
  if (outputTruncated) {
    return unavailableSelection(
      request,
      'The xterm instance started after output history had already been truncated'
    );
  }

  const chars = Array.from(source.getSelection());
  const maxChars = Math.max(1, Math.min(request.max_chars, 16_000));
  const truncated = chars.length > maxChars;
  const selection = chars.slice(0, maxChars).join('');

  return {
    status: 'available',
    bridge_reached: true,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    terminal_shell: request.terminal_shell ?? null,
    selection,
    has_selection: selection.length > 0,
    truncated,
    reason: null,
  };
}
