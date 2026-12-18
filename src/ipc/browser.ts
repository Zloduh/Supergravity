import { safeInvoke, safeListen, type UnlistenFn } from '../utils/tauri';
import type {
  BrowserAgentActivity,
  BrowserConsoleEntry,
  BrowserSession,
  LogicalBounds,
} from '../types/browser';

export async function browserOpen(params: {
  url: string;
  conversationId?: string | null;
  sessionId?: string | null;
  bounds?: LogicalBounds;
  visible?: boolean;
}): Promise<BrowserSession> {
  return safeInvoke<BrowserSession>('browser_open', {
    url: params.url,
    conversation_id: params.conversationId ?? null,
    session_id: params.sessionId ?? null,
    bounds: params.bounds ?? null,
    visible: params.visible ?? true,
  });
}

export async function browserNavigate(
  sessionId: string,
  url: string
): Promise<BrowserSession> {
  return safeInvoke<BrowserSession>('browser_navigate', {
    session_id: sessionId,
    url,
  });
}

export async function browserBack(sessionId: string): Promise<BrowserSession> {
  return safeInvoke<BrowserSession>('browser_back', { session_id: sessionId });
}

export async function browserForward(sessionId: string): Promise<BrowserSession> {
  return safeInvoke<BrowserSession>('browser_forward', { session_id: sessionId });
}

export async function browserReload(sessionId: string): Promise<BrowserSession> {
  return safeInvoke<BrowserSession>('browser_reload', { session_id: sessionId });
}

export async function browserSetBounds(
  sessionId: string,
  bounds: LogicalBounds
): Promise<void> {
  return safeInvoke<void>('browser_set_bounds', {
    session_id: sessionId,
    bounds,
  });
}

export async function browserSetVisible(
  sessionId: string,
  visible: boolean
): Promise<void> {
  return safeInvoke<void>('browser_set_visible', {
    session_id: sessionId,
    visible,
  });
}

export async function browserClose(sessionId: string): Promise<void> {
  return safeInvoke<void>('browser_close', { session_id: sessionId });
}

export async function browserList(
  conversationId?: string | null
): Promise<BrowserSession[]> {
  return safeInvoke<BrowserSession[]>('browser_list', {
    conversation_id: conversationId ?? null,
  });
}

export async function browserGetConsoleLogs(
  sessionId: string,
  options?: { level?: string; clear?: boolean; limit?: number }
): Promise<BrowserConsoleEntry[]> {
  return safeInvoke<BrowserConsoleEntry[]>('browser_get_console_logs', {
    session_id: sessionId,
    level: options?.level ?? null,
    clear: options?.clear ?? false,
    limit: options?.limit ?? 100,
  });
}

export async function browserTakeScreenshot(
  sessionId: string,
  filePath?: string | null
): Promise<string> {
  return safeInvoke<string>('browser_take_screenshot', {
    session_id: sessionId,
    file_path: filePath ?? null,
  });
}

export async function browserPopOut(url: string): Promise<void> {
  return safeInvoke<void>('browser_pop_out', { url });
}

export function onBrowserStateChanged(
  handler: (session: BrowserSession) => void
): Promise<UnlistenFn> {
  return safeListen<BrowserSession>('browser:state-changed', handler);
}

export function onBrowserSessionClosed(
  handler: (payload: { session_id: string }) => void
): Promise<UnlistenFn> {
  return safeListen<{ session_id: string }>('browser:session-closed', handler);
}

export function onBrowserAgentActivity(
  handler: (payload: BrowserAgentActivity) => void
): Promise<UnlistenFn> {
  return safeListen<BrowserAgentActivity>('browser:agent-activity', handler);
}
