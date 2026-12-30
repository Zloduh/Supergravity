import { safeInvoke, safeListen, type UnlistenFn } from '../utils/tauri';
import type {
  ResizeTerminalRequest,
  SpawnTerminalRequest,
  Terminal,
  TerminalAgentInputEvent,
  TerminalCoopMode,
  TerminalCoopModeEvent,
  TerminalMcpSharedEvent,
  TerminalFastSyncEvent,
  TerminalHighlightEvent,
  TerminalOutputEvent,
  TerminalResizeResult,
  TerminalScreenChangeEvent,
  TerminalStateRequestEvent,
  TerminalStateResponse,
  TerminalStatusEvent,
  TerminalWatchStateEvent,
  WriteTerminalRequest,
} from '../types';

export function spawnTerminal(
  request: SpawnTerminalRequest = {},
  conversationId?: string | null
): Promise<Terminal> {
  return safeInvoke<Terminal>('spawn_terminal', {
    request,
    conversation_id: conversationId ?? null,
  });
}

export function writeTerminal(request: WriteTerminalRequest): Promise<void> {
  return safeInvoke<void>('write_terminal', { request });
}

export function setTerminalCoopMode(
  terminalId: string,
  mode: TerminalCoopMode
): Promise<Terminal> {
  return safeInvoke<Terminal>('set_terminal_coop_mode', {
    terminal_id: terminalId,
    mode,
  });
}

export function setTerminalMcpShared(
  terminalId: string,
  shared: boolean
): Promise<Terminal> {
  return safeInvoke<Terminal>('set_terminal_mcp_shared', {
    terminal_id: terminalId,
    shared,
  });
}

export function resizeTerminal(request: ResizeTerminalRequest): Promise<TerminalResizeResult> {
  return safeInvoke<TerminalResizeResult>('resize_terminal', { request });
}

export function killTerminal(terminalId: string): Promise<void> {
  return safeInvoke<void>('kill_terminal', { terminal_id: terminalId });
}

export function listTerminals(): Promise<Terminal[]> {
  return safeInvoke<Terminal[]>('list_terminals');
}

export function getTerminalOutput(terminalId: string): Promise<string | null> {
  return safeInvoke<string | null>('get_terminal_output', { terminal_id: terminalId });
}

export function focusTerminalForConversation(
  terminalId: string,
  conversationId: string
): Promise<Terminal> {
  return safeInvoke<Terminal>('focus_terminal_for_conversation', {
    terminal_id: terminalId,
    conversation_id: conversationId,
  });
}

export function clearUiFocusedTerminal(): Promise<void> {
  return safeInvoke<void>('clear_ui_focused_terminal');
}

export function onTerminalOutput(
  handler: (payload: TerminalOutputEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalOutputEvent>('terminal-output', handler);
}

export function onTerminalStatus(
  handler: (payload: TerminalStatusEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalStatusEvent>('terminal-status', handler);
}

export function onTerminalStateRequest(
  handler: (payload: TerminalStateRequestEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalStateRequestEvent>('terminal-state-request', handler);
}

export function respondTerminalState(
  requestId: string,
  response: TerminalStateResponse
): Promise<boolean> {
  return safeInvoke<boolean>('respond_terminal_state', {
    request_id: requestId,
    response,
  });
}

export function reportTerminalScreenChange(
  event: TerminalScreenChangeEvent
): Promise<boolean> {
  return safeInvoke<boolean>('report_terminal_screen_change', { event });
}

export function onTerminalCoopMode(
  handler: (payload: TerminalCoopModeEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalCoopModeEvent>('terminal-coop-mode', handler);
}

export function onTerminalMcpShared(
  handler: (payload: TerminalMcpSharedEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalMcpSharedEvent>('terminal-mcp-shared', handler);
}

export function onTerminalAgentInput(
  handler: (payload: TerminalAgentInputEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalAgentInputEvent>('terminal-agent-input', handler);
}

export function onTerminalHighlight(
  handler: (payload: TerminalHighlightEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalHighlightEvent>('terminal-highlight', handler);
}

export function onTerminalWatchState(
  handler: (payload: TerminalWatchStateEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalWatchStateEvent>('terminal-watch-state', handler);
}

export function onTerminalFastSync(
  handler: (payload: TerminalFastSyncEvent) => void
): Promise<UnlistenFn> {
  return safeListen<TerminalFastSyncEvent>('terminal-fast-sync', handler);
}

export function logFrontend(level: 'info' | 'error', message: string): Promise<void> {
  return safeInvoke<void>('log_frontend', { level, message });
}
