import { create } from 'zustand';
import * as browserIpc from '../ipc/browser';
import type {
  BrowserAgentActivity,
  BrowserConsoleEntry,
  BrowserSession,
  LogicalBounds,
} from '../types/browser';
import { formatTauriError, isTauri, type UnlistenFn } from '../utils/tauri';

const MAX_CONSOLE_ENTRIES = 200;
const UNASSIGNED_KEY = '__default__';

export function browserOwnerKey(conversationId?: string | null): string {
  return conversationId && conversationId.trim().length > 0 ? conversationId : UNASSIGNED_KEY;
}

export function filterBrowserSessionsForConversation(
  sessions: readonly BrowserSession[],
  sessionOwners: ReadonlyMap<string, string>,
  conversationId?: string | null
): BrowserSession[] {
  const target = browserOwnerKey(conversationId);
  return sessions.filter((s) => {
    const owner = sessionOwners.get(s.id) ?? browserOwnerKey(s.conversation_id);
    return owner === target;
  });
}

function normalizeUrlForFallback(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  if (/^(https?:\/\/|about:blank)/i.test(trimmed)) return trimmed;
  const hostPart = trimmed.split('/')[0] || trimmed;
  const hostOnly = hostPart.split(':')[0] || hostPart;
  const isLocal =
    hostOnly.toLowerCase() === 'localhost' ||
    hostOnly === '127.0.0.1' ||
    hostOnly === '[::1]' ||
    hostOnly.toLowerCase().endsWith('.local');
  return `${isLocal ? 'http' : 'https'}://${trimmed}`;
}

interface BrowserState {
  sessions: BrowserSession[];
  sessionOwners: Map<string, string>;
  activeSessionByConversation: Record<string, string>;
  consoleLogs: Map<string, BrowserConsoleEntry[]>;
  agentActivityHud: Map<string, BrowserAgentActivity>;
  loading: boolean;
  error: string | null;

  initListeners: () => Promise<() => void>;
  fetchSessions: (conversationId?: string | null) => Promise<void>;
  openSession: (params: {
    url: string;
    conversationId?: string | null;
    bounds?: LogicalBounds;
    visible?: boolean;
  }) => Promise<BrowserSession | null>;
  navigate: (sessionId: string, url: string) => Promise<BrowserSession | null>;
  goBack: (sessionId: string) => Promise<void>;
  goForward: (sessionId: string) => Promise<void>;
  reload: (sessionId: string) => Promise<void>;
  setBounds: (sessionId: string, bounds: LogicalBounds) => Promise<void>;
  setVisible: (sessionId: string, visible: boolean) => Promise<void>;
  closeSession: (sessionId: string) => Promise<void>;
  selectSession: (sessionId: string | null, conversationId?: string | null) => void;
  registerSession: (
    session: BrowserSession,
    conversationId?: string | null,
    activate?: boolean
  ) => void;
  fetchConsoleLogs: (sessionId: string) => Promise<void>;
  clearError: () => void;
}

let listenerRefCount = 0;
let activeUnlistens: UnlistenFn[] = [];
let listenerInitPromise: Promise<void> | null = null;
let demoBrowserSeq = 0;
const hudTimers = new Map<string, ReturnType<typeof setTimeout>>();

export const useBrowserStore = create<BrowserState>((set, get) => ({
  sessions: [],
  sessionOwners: new Map(),
  activeSessionByConversation: {},
  consoleLogs: new Map(),
  agentActivityHud: new Map(),
  loading: false,
  error: null,

  initListeners: async () => {
    if (!isTauri()) return () => {};
    listenerRefCount += 1;
    if (!listenerInitPromise) {
      listenerInitPromise = (async () => {
        const unlistens: UnlistenFn[] = [];
        try {
          unlistens.push(
            await browserIpc.onBrowserStateChanged((session) => {
              get().registerSession(session, session.conversation_id ?? null, false);
            })
          );
          unlistens.push(
            await browserIpc.onBrowserSessionClosed(({ session_id }) => {
              set((state) => {
                const nextOwners = new Map(state.sessionOwners);
                const owner = nextOwners.get(session_id);
                nextOwners.delete(session_id);
                const nextConsole = new Map(state.consoleLogs);
                nextConsole.delete(session_id);
                const nextSessions = state.sessions.filter((s) => s.id !== session_id);
                const nextActive = { ...state.activeSessionByConversation };
                if (owner && nextActive[owner] === session_id) {
                  const replacement = nextSessions.find(
                    (s) => (nextOwners.get(s.id) ?? browserOwnerKey(s.conversation_id)) === owner
                  );
                  if (replacement) nextActive[owner] = replacement.id;
                  else delete nextActive[owner];
                }
                return {
                  sessions: nextSessions,
                  sessionOwners: nextOwners,
                  consoleLogs: nextConsole,
                  activeSessionByConversation: nextActive,
                };
              });
            })
          );
          unlistens.push(
            await browserIpc.onBrowserAgentActivity((ev) => {
              set((state) => {
                const next = new Map(state.agentActivityHud);
                next.set(ev.session_id, ev);
                return { agentActivityHud: next };
              });
              const prevTimer = hudTimers.get(ev.session_id);
              if (prevTimer) clearTimeout(prevTimer);
              hudTimers.set(
                ev.session_id,
                setTimeout(() => {
                  hudTimers.delete(ev.session_id);
                  set((state) => {
                    const next = new Map(state.agentActivityHud);
                    next.delete(ev.session_id);
                    return { agentActivityHud: next };
                  });
                }, 2200)
              );
            })
          );
          activeUnlistens = unlistens;
        } catch (err) {
          for (const u of unlistens) u();
          throw err;
        }
      })().catch((err) => {
        listenerInitPromise = null;
        throw err;
      });
    }

    try {
      await listenerInitPromise;
    } catch (err) {
      listenerRefCount = Math.max(0, listenerRefCount - 1);
      throw err;
    }

    let cleaned = false;
    return () => {
      if (cleaned) return;
      cleaned = true;
      listenerRefCount = Math.max(0, listenerRefCount - 1);
      if (listenerRefCount === 0) {
        const list = activeUnlistens;
        activeUnlistens = [];
        listenerInitPromise = null;
        for (const u of list) u();
      }
    };
  },

  fetchSessions: async (conversationId) => {
    if (!isTauri()) return;
    set({ loading: true, error: null });
    try {
      const list = await browserIpc.browserList(conversationId);
      for (const s of list) {
        get().registerSession(s, s.conversation_id ?? conversationId ?? null, false);
      }
      set({ loading: false });
    } catch (err) {
      set({ loading: false, error: formatTauriError(err) });
    }
  },

  openSession: async ({ url, conversationId, bounds, visible = true }) => {
    if (!isTauri()) {
      const normalized = normalizeUrlForFallback(url);
      if (!normalized) return null;
      const session: BrowserSession = {
        id: `demo-browser-${++demoBrowserSeq}`,
        conversation_id: conversationId ?? null,
        url: normalized,
        title: normalized,
        is_loading: false,
        can_go_back: false,
        can_go_forward: false,
        visible,
        bounds: bounds ?? { x: 0, y: 0, width: 420, height: 600 },
        created_at: new Date().toISOString(),
      };
      get().registerSession(session, conversationId ?? null, true);
      return session;
    }

    set({ loading: true, error: null });
    try {
      const session = await browserIpc.browserOpen({
        url,
        conversationId,
        bounds,
        visible,
      });
      get().registerSession(session, conversationId ?? null, true);
      set({ loading: false });
      return session;
    } catch (err) {
      set({ loading: false, error: formatTauriError(err) });
      return null;
    }
  },

  navigate: async (sessionId, url) => {
    if (!isTauri()) {
      const normalized = normalizeUrlForFallback(url);
      if (!normalized) return null;
      let updated: BrowserSession | null = null;
      set((state) => ({
        sessions: state.sessions.map((s) => {
          if (s.id !== sessionId) return s;
          updated = { ...s, url: normalized, title: normalized, can_go_back: true };
          return updated;
        }),
      }));
      return updated;
    }

    set({ error: null });
    try {
      const session = await browserIpc.browserNavigate(sessionId, url);
      get().registerSession(session, session.conversation_id ?? null, false);
      return session;
    } catch (err) {
      set({ error: formatTauriError(err) });
      return null;
    }
  },

  goBack: async (sessionId) => {
    if (!isTauri()) return;
    try {
      const session = await browserIpc.browserBack(sessionId);
      get().registerSession(session, session.conversation_id ?? null, false);
    } catch (err) {
      set({ error: formatTauriError(err) });
    }
  },

  goForward: async (sessionId) => {
    if (!isTauri()) return;
    try {
      const session = await browserIpc.browserForward(sessionId);
      get().registerSession(session, session.conversation_id ?? null, false);
    } catch (err) {
      set({ error: formatTauriError(err) });
    }
  },

  reload: async (sessionId) => {
    if (!isTauri()) return;
    try {
      const session = await browserIpc.browserReload(sessionId);
      get().registerSession(session, session.conversation_id ?? null, false);
    } catch (err) {
      set({ error: formatTauriError(err) });
    }
  },

  setBounds: async (sessionId, bounds) => {
    if (!isTauri()) return;
    try {
      await browserIpc.browserSetBounds(sessionId, bounds);
    } catch {
      // Ignore transient resize errors
    }
  },

  setVisible: async (sessionId, visible) => {
    if (!isTauri()) return;
    try {
      await browserIpc.browserSetVisible(sessionId, visible);
    } catch {
      // Ignore transient visibility errors
    }
  },

  closeSession: async (sessionId) => {
    if (isTauri()) {
      try {
        await browserIpc.browserClose(sessionId);
      } catch (err) {
        set({ error: formatTauriError(err) });
      }
    }
    set((state) => {
      const nextOwners = new Map(state.sessionOwners);
      const owner = nextOwners.get(sessionId);
      nextOwners.delete(sessionId);
      const nextConsole = new Map(state.consoleLogs);
      nextConsole.delete(sessionId);
      const nextSessions = state.sessions.filter((s) => s.id !== sessionId);
      const nextActive = { ...state.activeSessionByConversation };
      if (owner && nextActive[owner] === sessionId) {
        const replacement = nextSessions.find(
          (s) => (nextOwners.get(s.id) ?? browserOwnerKey(s.conversation_id)) === owner
        );
        if (replacement) nextActive[owner] = replacement.id;
        else delete nextActive[owner];
      }
      return {
        sessions: nextSessions,
        sessionOwners: nextOwners,
        consoleLogs: nextConsole,
        activeSessionByConversation: nextActive,
      };
    });
  },

  selectSession: (sessionId, conversationId) => {
    const owner = browserOwnerKey(conversationId);
    set((state) => {
      const nextActive = { ...state.activeSessionByConversation };
      if (sessionId) nextActive[owner] = sessionId;
      else delete nextActive[owner];
      return { activeSessionByConversation: nextActive };
    });
  },

  registerSession: (session, conversationId, activate = false) => {
    set((state) => {
      const owner = browserOwnerKey(conversationId ?? session.conversation_id);
      const nextOwners = new Map(state.sessionOwners);
      nextOwners.set(session.id, owner);

      const exists = state.sessions.some((s) => s.id === session.id);
      const nextSessions = exists
        ? state.sessions.map((s) => (s.id === session.id ? session : s))
        : [...state.sessions, session];

      const nextActive = { ...state.activeSessionByConversation };
      if (activate || !nextActive[owner]) {
        nextActive[owner] = session.id;
      }

      return {
        sessions: nextSessions,
        sessionOwners: nextOwners,
        activeSessionByConversation: nextActive,
      };
    });
  },

  fetchConsoleLogs: async (sessionId) => {
    if (!isTauri()) return;
    try {
      const entries = await browserIpc.browserGetConsoleLogs(sessionId, {
        limit: MAX_CONSOLE_ENTRIES,
      });
      set((state) => {
        const next = new Map(state.consoleLogs);
        next.set(sessionId, entries);
        return { consoleLogs: next };
      });
    } catch {
      // Ignore transient console fetch errors
    }
  },

  clearError: () => set({ error: null }),
}));
