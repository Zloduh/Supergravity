import { create } from 'zustand';
import {
  formatTerminalStatus,
  getTerminalExitCode,
  isTerminalAlive,
  type Terminal,
  type TerminalAgentInputEvent,
  type TerminalCoopMode,
  type TerminalHighlightEvent,
  type TerminalResizeResult,
  type TerminalStatus,
} from '../types/terminal';
import * as terminalIpc from '../ipc/terminal';
import { formatTauriError, isTauri, type UnlistenFn } from '../utils/tauri';

export type { Terminal, TerminalStatus };
export { formatTerminalStatus, getTerminalExitCode, isTerminalAlive };

const MAX_OUTPUT_CHARS = 500_000;

export type TerminalSurface = 'artifact';

const UNASSIGNED_TERMINAL_OWNER = '__default__';

export function terminalOwnerKey(conversationId?: string | null): string {
  return conversationId && conversationId.trim().length > 0
    ? conversationId
    : UNASSIGNED_TERMINAL_OWNER;
}

export interface ActiveTerminalHighlight extends TerminalHighlightEvent {
  expires_at: number;
}

interface TerminalState {
  terminals: Terminal[];
  activeTerminalId: string | null;
  activeTerminalByConversation: Record<string, string>;
  activeSurface: TerminalSurface | null;
  terminalOwners: Map<string, string>;
  terminalSelections: Map<string, string>;
  agentInputHud: Map<string, TerminalAgentInputEvent>;
  terminalHighlights: Map<string, ActiveTerminalHighlight>;
  watchingTerminals: Set<string>;
  output: Map<string, string>;
  outputTruncated: Set<string>;
  closedTerminalIds: Set<string>;
  loading: boolean;
  error: string | null;
  initListeners: () => Promise<() => void>;
  fetchTerminals: () => Promise<void>;
  spawnTerminal: (
    shell?: string,
    cwd?: string,
    cols?: number,
    rows?: number,
    conversationId?: string | null
  ) => Promise<Terminal | null>;
  writeToTerminal: (terminalId: string, data: string) => Promise<void>;
  setTerminalCoopMode: (terminalId: string, mode: TerminalCoopMode) => Promise<void>;
  setTerminalMcpShared: (terminalId: string, shared: boolean) => Promise<void>;
  setAgentInputHud: (event: TerminalAgentInputEvent) => void;
  setTerminalHighlight: (event: TerminalHighlightEvent) => void;
  clearTerminalHighlight: (terminalId: string) => void;
  setTerminalWatching: (terminalId: string, watching: boolean) => void;
  resizeTerminal: (
    terminalId: string,
    cols: number,
    rows: number
  ) => Promise<TerminalResizeResult | null>;
  killTerminal: (terminalId: string) => Promise<void>;
  selectTerminal: (terminalId: string | null, conversationId?: string | null) => void;
  syncUiFocusedTerminal: (
    terminalId: string | null,
    conversationId?: string | null
  ) => Promise<void>;
  setActiveTerminal: (
    terminalId: string | null,
    conversationId?: string | null
  ) => Promise<void>;
  setActiveSurface: (surface: TerminalSurface | null) => void;
  registerTerminal: (terminal: Terminal, conversationId?: string, activate?: boolean) => void;
  setTerminalSelection: (terminalId: string, selection: string) => void;
  appendOutput: (terminalId: string, data: string) => void;
  clearOutput: (terminalId: string) => void;
  clearError: () => void;
  subscribeOutput: (terminalId: string, cb: (chunk: string) => void) => () => void;
  subscribeClear: (terminalId: string, cb: () => void) => () => void;
}

const outputSubscribers = new Map<string, Set<(chunk: string) => void>>();
const clearSubscribers = new Map<string, Set<() => void>>();
const hudExpiryTimers = new Map<string, ReturnType<typeof setTimeout>>();
const highlightExpiryTimers = new Map<string, ReturnType<typeof setTimeout>>();
const AGENT_INPUT_HUD_DURATION_MS = 1_800;

// Chunks are buffered here and flushed into the reactive store in batches:
// copying the accumulated string into zustand state per ~4KB chunk is O(n²)
// on chatty output. xterm still gets every chunk immediately via subscribers.
const pendingOutputChunks = new Map<string, string[]>();
const pendingOutputChars = new Map<string, number>();
let outputFlushTimer: ReturnType<typeof setTimeout> | null = null;
const OUTPUT_FLUSH_CHARS = 128_000;
const OUTPUT_FLUSH_MS = 100;

function flushPendingOutput() {
  if (outputFlushTimer !== null) {
    clearTimeout(outputFlushTimer);
    outputFlushTimer = null;
  }
  if (pendingOutputChunks.size === 0) return;
  const batches = [...pendingOutputChunks.entries()];
  pendingOutputChunks.clear();
  pendingOutputChars.clear();
  const closed = useTerminalStore.getState().closedTerminalIds;
  useTerminalStore.setState((state) => {
    const nextOutput = new Map(state.output);
    const nextTruncated = new Set(state.outputTruncated);
    let changed = false;
    for (const [terminalId, chunks] of batches) {
      if (closed.has(terminalId)) continue;
      changed = true;
      const combined = (nextOutput.get(terminalId) || '') + chunks.join('');
      if (combined.length > MAX_OUTPUT_CHARS) {
        let bounded = combined.slice(combined.length - MAX_OUTPUT_CHARS);
        // Drop a lone low surrogate created by the cut so the tail stays valid.
        const first = bounded.charCodeAt(0);
        if (first >= 0xdc00 && first <= 0xdfff) bounded = bounded.slice(1);
        nextOutput.set(terminalId, bounded);
        nextTruncated.add(terminalId);
      } else {
        nextOutput.set(terminalId, combined);
      }
    }
    return changed ? { output: nextOutput, outputTruncated: nextTruncated } : {};
  });
}

let listenerRefCount = 0;
let activeUnlistens: UnlistenFn[] = [];
let listenerInitPromise: Promise<void> | null = null;
let demoTerminalSeq = 0;

// Focus IPC deduplication & monotonic generation guard.
// `undefined` means no focus state has been synced yet (or tracking was reset).
const CLEARED_FOCUS_KEY = '__cleared__';
let syncedFocusKey: string | undefined = undefined;
let inFlightFocusKey: string | undefined = undefined;
let focusSyncGeneration = 0;

function focusKeyFor(
  terminalId: string | null,
  conversationId?: string | null
): string {
  return terminalId && conversationId ? `${terminalId}\0${conversationId}` : CLEARED_FOCUS_KEY;
}

function resetFocusSyncTracking(invalidateInFlight = true) {
  syncedFocusKey = undefined;
  inFlightFocusKey = undefined;
  if (invalidateInFlight) {
    focusSyncGeneration += 1;
  }
}

function areTerminalStatusesEqual(a: TerminalStatus, b: TerminalStatus): boolean {
  if (a === b) return true;
  if (
    typeof a === 'object' &&
    a !== null &&
    'exited' in a &&
    typeof b === 'object' &&
    b !== null &&
    'exited' in b
  ) {
    return a.exited === b.exited;
  }
  return false;
}

function areTerminalsEqual(a: Terminal, b: Terminal): boolean {
  if (a === b) return true;
  return (
    a.id === b.id &&
    (a.conversation_id ?? null) === (b.conversation_id ?? null) &&
    (a.pid ?? null) === (b.pid ?? null) &&
    a.shell === b.shell &&
    (a.cwd ?? null) === (b.cwd ?? null) &&
    a.cols === b.cols &&
    a.rows === b.rows &&
    a.created_at === b.created_at &&
    a.last_activity === b.last_activity &&
    (a.coop_mode ?? 'drive') === (b.coop_mode ?? 'drive') &&
    areTerminalStatusesEqual(a.status, b.status) &&
    a.args.length === b.args.length &&
    a.args.every((arg, index) => arg === b.args[index])
  );
}

export function filterTerminalsForConversation(
  terminals: Terminal[],
  terminalOwners: Map<string, string>,
  conversationId: string | null,
  activeTerminalId?: string | null
): Terminal[] {
  return terminals.filter((terminal) => {
    if (!isTerminalAlive(terminal.status)) return false;
    const owner = terminalOwners.get(terminal.id);
    return (
      owner === undefined ||
      owner === conversationId ||
      terminal.id === activeTerminalId
    );
  });
}

function notifyOutputSubscribers(terminalId: string, data: string) {
  const subs = outputSubscribers.get(terminalId);
  if (!subs) return;
  for (const cb of subs) {
    try {
      cb(data);
    } catch {
      // ignore subscriber callback error
    }
  }
}

function notifyClearSubscribers(terminalId: string) {
  const subs = clearSubscribers.get(terminalId);
  if (!subs) return;
  for (const cb of subs) {
    try {
      cb();
    } catch {
      // ignore subscriber callback error
    }
  }
}

export const useTerminalStore = create<TerminalState>((set, get) => ({
  terminals: [],
  activeTerminalId: null,
  activeTerminalByConversation: {},
  activeSurface: null,
  terminalOwners: new Map(),
  terminalSelections: new Map(),
  agentInputHud: new Map(),
  terminalHighlights: new Map(),
  watchingTerminals: new Set(),
  output: new Map(),
  outputTruncated: new Set(),
  closedTerminalIds: new Set(),
  loading: false,
  error: null,

  initListeners: async () => {
    if (!isTauri()) {
      return () => {};
    }

    listenerRefCount += 1;

    if (listenerRefCount === 1 && !listenerInitPromise) {
      listenerInitPromise = (async () => {
        const registered: UnlistenFn[] = [];
        try {
          const [unOutput, unStatus, unCoopMode, unAgentInput, unHighlight, unWatchState] =
            await Promise.all([
              terminalIpc
                .onTerminalOutput((payload) => {
                  get().appendOutput(payload.terminal_id, payload.data);
                })
                .then((u) => {
                  registered.push(u);
                  return u;
                }),
              terminalIpc
                .onTerminalStatus((payload) => {
                  const now = new Date().toISOString();
                  set((state) => ({
                    terminals: state.terminals.map((t) =>
                      t.id === payload.terminal_id
                        ? { ...t, status: payload.status, last_activity: now }
                        : t
                    ),
                  }));
                })
                .then((u) => {
                  registered.push(u);
                  return u;
                }),
              terminalIpc
                .onTerminalCoopMode((payload) => {
                  set((state) => ({
                    terminals: state.terminals.map((t) =>
                      t.id === payload.terminal_id
                        ? { ...t, coop_mode: payload.coop_mode }
                        : t
                    ),
                  }));
                })
                .then((u) => {
                  registered.push(u);
                  return u;
                }),
              terminalIpc
                .onTerminalMcpShared((payload) => {
                  set((state) => ({
                    terminals: state.terminals.map((t) =>
                      t.id === payload.terminal_id
                        ? { ...t, mcp_shared: payload.mcp_shared }
                        : t
                    ),
                  }));
                })
                .then((u) => {
                  registered.push(u);
                  return u;
                }),
              terminalIpc
                .onTerminalAgentInput((payload) => {
                  get().setAgentInputHud(payload);
                })
                .then((u) => {
                  registered.push(u);
                  return u;
                }),
              terminalIpc
                .onTerminalHighlight((payload) => {
                  get().setTerminalHighlight(payload);
                })
                .then((u) => {
                  registered.push(u);
                  return u;
                }),
              terminalIpc
                .onTerminalWatchState((payload) => {
                  get().setTerminalWatching(payload.terminal_id, payload.watching);
                })
                .then((u) => {
                  registered.push(u);
                  return u;
                }),
            ]);
          activeUnlistens = [
            unOutput,
            unStatus,
            unCoopMode,
            unAgentInput,
            unHighlight,
            unWatchState,
          ];
        } catch (err) {
          for (const fn of registered) {
            try {
              fn();
            } catch {
              // ignore cleanup failure
            }
          }
          activeUnlistens = [];
          throw err;
        }
      })().finally(() => {
        listenerInitPromise = null;
      });
    }

    if (listenerInitPromise) {
      try {
        await listenerInitPromise;
      } catch (err) {
        listenerRefCount = Math.max(0, listenerRefCount - 1);
        throw err;
      }
    }

    let cleaned = false;
    return () => {
      if (cleaned) return;
      cleaned = true;
      listenerRefCount = Math.max(0, listenerRefCount - 1);
      if (listenerRefCount === 0) {
        const fns = activeUnlistens;
        activeUnlistens = [];
        for (const fn of fns) {
          try {
            fn();
          } catch {
            // ignore unlisten failure
          }
        }
      }
    };
  },

  fetchTerminals: async () => {
    if (!isTauri()) return;
    set({ loading: true, error: null });
    try {
      const terminals = await terminalIpc.listTerminals();
      // After a page reload the store is empty but the PTYs live on; replay their saved output.
      const history = new Map<string, string>();
      await Promise.all(
        terminals.map(async (t) => {
          const data = await terminalIpc.getTerminalOutput(t.id).catch(() => null);
          if (data) history.set(t.id, data);
        })
      );
      set((state) => {
        const terminalIds = new Set(terminals.map((terminal) => terminal.id));
        const terminalOwners = new Map<string, string>();
        for (const terminal of terminals) {
          if (terminal.conversation_id) {
            terminalOwners.set(terminal.id, terminal.conversation_id);
          }
        }
        const terminalSelections = new Map(
          [...state.terminalSelections].filter(([terminalId]) =>
            terminalIds.has(terminalId)
          )
        );
        const output = new Map(
          [...state.output].filter(([terminalId]) => terminalIds.has(terminalId))
        );
        for (const [terminalId, data] of history) {
          const live = output.get(terminalId) ?? '';
          // Keep live output only if it already holds more than the snapshot.
          if (!live || data.endsWith(live) || data.length >= live.length) output.set(terminalId, data);
        }
        const outputTruncated = new Set(
          [...state.outputTruncated].filter((terminalId) => terminalIds.has(terminalId))
        );
        const agentInputHud = new Map(
          [...state.agentInputHud].filter(([terminalId]) => terminalIds.has(terminalId))
        );
        const terminalHighlights = new Map(
          [...state.terminalHighlights].filter(([terminalId]) => terminalIds.has(terminalId))
        );
        const watchingTerminals = new Set(
          [...state.watchingTerminals].filter((terminalId) => terminalIds.has(terminalId))
        );
        for (const [terminalId, timer] of hudExpiryTimers) {
          if (!terminalIds.has(terminalId)) {
            clearTimeout(timer);
            hudExpiryTimers.delete(terminalId);
          }
        }
        for (const [terminalId, timer] of highlightExpiryTimers) {
          if (!terminalIds.has(terminalId)) {
            clearTimeout(timer);
            highlightExpiryTimers.delete(terminalId);
          }
        }
        for (const terminalId of pendingOutputChunks.keys()) {
          if (!terminalIds.has(terminalId)) {
            pendingOutputChunks.delete(terminalId);
            pendingOutputChars.delete(terminalId);
          }
        }
        return {
          terminals,
          terminalOwners,
          terminalSelections,
          output,
          outputTruncated,
          agentInputHud,
          terminalHighlights,
          watchingTerminals,
          activeTerminalId:
            state.activeTerminalId && terminalIds.has(state.activeTerminalId)
              ? state.activeTerminalId
              : terminals[0]?.id ?? null,
          loading: false,
        };
      });
    } catch (error) {
      set({ error: formatTauriError(error), loading: false });
    }
  },

  spawnTerminal: async (shell, cwd, cols, rows, conversationId) => {
    if (!isTauri()) {
      const now = new Date().toISOString();
      const id = `demo-term-${Date.now()}-${++demoTerminalSeq}`;
      const terminal: Terminal = {
        id,
        conversation_id: conversationId ?? null,
        pid: null,
        shell: shell || '/bin/bash',
        args: [],
        cwd: cwd || '.',
        cols: cols ?? 80,
        rows: rows ?? 24,
        status: 'running',
        created_at: now,
        last_activity: now,
      };
      set((state) => ({
        terminals: [...state.terminals, terminal],
        activeTerminalId: id,
        terminalOwners: conversationId
          ? new Map(state.terminalOwners).set(id, conversationId)
          : state.terminalOwners,
        loading: false,
        error: null,
      }));
      get().appendOutput(
        id,
        '\x1b[36mSupergravity Demo Terminal\x1b[0m (browser preview — run Tauri desktop for live PTY)\r\n$ '
      );
      return terminal;
    }

    set({ loading: true, error: null });
    try {
      const terminal = await terminalIpc.spawnTerminal({
        shell: shell || null,
        cwd: cwd || null,
        cols: cols ?? null,
        rows: rows ?? null,
      }, conversationId);
      set((state) => {
        const exists = state.terminals.some((t) => t.id === terminal.id);
        const terminalOwners = new Map(state.terminalOwners);
        if (conversationId) {
          terminalOwners.set(terminal.id, conversationId);
        }
        return {
          terminals: exists
            ? state.terminals.map((t) => (t.id === terminal.id ? terminal : t))
            : [...state.terminals, terminal],
          activeTerminalId: terminal.id,
          terminalOwners,
          loading: false,
        };
      });
      return terminal;
    } catch (error) {
      set({ error: formatTauriError(error), loading: false });
      return null;
    }
  },

  writeToTerminal: async (terminalId, data) => {
    if (!isTauri()) {
      if (data === '\r' || data === '\n') {
        get().appendOutput(terminalId, '\r\n$ ');
      } else if (data === '\x7f' || data === '\b') {
        get().appendOutput(terminalId, '\b \b');
      } else {
        get().appendOutput(terminalId, data);
      }
      return;
    }

    try {
      await terminalIpc.writeTerminal({ terminal_id: terminalId, data });
    } catch (error) {
      set({ error: formatTauriError(error) });
    }
  },

  setTerminalCoopMode: async (terminalId, mode) => {
    set((state) => ({
      terminals: state.terminals.map((t) =>
        t.id === terminalId ? { ...t, coop_mode: mode } : t
      ),
    }));
    if (!isTauri()) return;
    try {
      const updated = await terminalIpc.setTerminalCoopMode(terminalId, mode);
      set((state) => ({
        terminals: state.terminals.map((t) =>
          t.id === updated.id ? { ...t, coop_mode: updated.coop_mode ?? mode } : t
        ),
      }));
    } catch (error) {
      set({ error: formatTauriError(error) });
    }
  },

  setTerminalMcpShared: async (terminalId, shared) => {
    set((state) => ({
      terminals: state.terminals.map((t) =>
        t.id === terminalId ? { ...t, mcp_shared: shared } : t
      ),
    }));
    if (!isTauri()) return;
    try {
      const updated = await terminalIpc.setTerminalMcpShared(terminalId, shared);
      set((state) => ({
        terminals: state.terminals.map((t) =>
          t.id === updated.id
            ? { ...t, mcp_shared: updated.mcp_shared ?? shared }
            : t
        ),
      }));
    } catch (error) {
      set({ error: formatTauriError(error) });
    }
  },

  setAgentInputHud: (event) => {
    const existing = hudExpiryTimers.get(event.terminal_id);
    if (existing) clearTimeout(existing);
    set((state) => {
      const next = new Map(state.agentInputHud);
      next.set(event.terminal_id, event);
      return { agentInputHud: next };
    });
    const timer = setTimeout(() => {
      hudExpiryTimers.delete(event.terminal_id);
      set((state) => {
        if (!state.agentInputHud.has(event.terminal_id)) return state;
        const next = new Map(state.agentInputHud);
        next.delete(event.terminal_id);
        return { agentInputHud: next };
      });
    }, AGENT_INPUT_HUD_DURATION_MS);
    hudExpiryTimers.set(event.terminal_id, timer);
  },

  setTerminalHighlight: (event) => {
    const existing = highlightExpiryTimers.get(event.terminal_id);
    if (existing) clearTimeout(existing);
    const duration = Math.max(500, Math.min(30_000, event.duration_ms || 6_000));
    set((state) => {
      const next = new Map(state.terminalHighlights);
      next.set(event.terminal_id, { ...event, expires_at: Date.now() + duration });
      return { terminalHighlights: next };
    });
    const timer = setTimeout(() => {
      highlightExpiryTimers.delete(event.terminal_id);
      get().clearTerminalHighlight(event.terminal_id);
    }, duration);
    highlightExpiryTimers.set(event.terminal_id, timer);
  },

  clearTerminalHighlight: (terminalId) => {
    const existing = highlightExpiryTimers.get(terminalId);
    if (existing) {
      clearTimeout(existing);
      highlightExpiryTimers.delete(terminalId);
    }
    set((state) => {
      if (!state.terminalHighlights.has(terminalId)) return state;
      const next = new Map(state.terminalHighlights);
      next.delete(terminalId);
      return { terminalHighlights: next };
    });
  },

  setTerminalWatching: (terminalId, watching) => {
    set((state) => {
      const has = state.watchingTerminals.has(terminalId);
      if (has === watching) return state;
      const next = new Set(state.watchingTerminals);
      if (watching) next.add(terminalId);
      else next.delete(terminalId);
      return { watchingTerminals: next };
    });
  },

  resizeTerminal: async (terminalId, cols, rows) => {
    if (!Number.isFinite(cols) || !Number.isFinite(rows) || cols < 1 || rows < 1) {
      return null;
    }
    const normCols = Math.floor(cols);
    const normRows = Math.floor(rows);
    if (!isTauri()) {
      set((state) => ({
        terminals: state.terminals.map((t) =>
          t.id === terminalId ? { ...t, cols: normCols, rows: normRows } : t
        ),
      }));
      return {
        terminal_id: terminalId,
        requested_cols: normCols,
        requested_rows: normRows,
        actual_cols: null,
        actual_rows: null,
      };
    }
    try {
      const result = await terminalIpc.resizeTerminal({
        terminal_id: terminalId,
        cols: normCols,
        rows: normRows,
      });
      set((state) => ({
        terminals: state.terminals.map((t) =>
          t.id === terminalId
            ? {
                ...t,
                cols: result.actual_cols ?? normCols,
                rows: result.actual_rows ?? normRows,
              }
            : t
        ),
      }));
      return result;
    } catch (error) {
      set({ error: formatTauriError(error) });
      return null;
    }
  },

  killTerminal: async (terminalId) => {
    pendingOutputChunks.delete(terminalId);
    pendingOutputChars.delete(terminalId);
    if (isTauri()) {
      try {
        await terminalIpc.killTerminal(terminalId);
      } catch (error) {
        set({ error: formatTauriError(error) });
        return;
      }
    }
    if (
      syncedFocusKey?.startsWith(`${terminalId}\0`) ||
      inFlightFocusKey?.startsWith(`${terminalId}\0`)
    ) {
      resetFocusSyncTracking();
    }
    set((state) => {
      const remaining = state.terminals.filter((t) => t.id !== terminalId);
      const nextOutput = new Map(state.output);
      nextOutput.delete(terminalId);
      const nextTruncated = new Set(state.outputTruncated);
      nextTruncated.delete(terminalId);
      const nextOwners = new Map(state.terminalOwners);
      nextOwners.delete(terminalId);
      const nextSelections = new Map(state.terminalSelections);
      nextSelections.delete(terminalId);
      const nextHud = new Map(state.agentInputHud);
      nextHud.delete(terminalId);
      const nextHighlights = new Map(state.terminalHighlights);
      nextHighlights.delete(terminalId);
      const nextWatching = new Set(state.watchingTerminals);
      nextWatching.delete(terminalId);
      const hudTimer = hudExpiryTimers.get(terminalId);
      if (hudTimer) {
        clearTimeout(hudTimer);
        hudExpiryTimers.delete(terminalId);
      }
      const hlTimer = highlightExpiryTimers.get(terminalId);
      if (hlTimer) {
        clearTimeout(hlTimer);
        highlightExpiryTimers.delete(terminalId);
      }
      const nextClosed = new Set(state.closedTerminalIds);
      nextClosed.add(terminalId);
      if (nextClosed.size > 256) {
        const oldestClosedId = nextClosed.values().next().value;
        if (oldestClosedId) nextClosed.delete(oldestClosedId);
      }
      return {
        terminals: remaining,
        activeTerminalId:
          state.activeTerminalId === terminalId
            ? remaining[0]?.id ?? null
            : state.activeTerminalId,
        output: nextOutput,
        outputTruncated: nextTruncated,
        terminalOwners: nextOwners,
        terminalSelections: nextSelections,
        agentInputHud: nextHud,
        terminalHighlights: nextHighlights,
        watchingTerminals: nextWatching,
        closedTerminalIds: nextClosed,
      };
    });
  },

  selectTerminal: (terminalId, conversationId) => {
    set((state) => {
      const ownerKey =
        conversationId !== undefined
          ? terminalOwnerKey(conversationId)
          : terminalOwnerKey(terminalId ? state.terminalOwners.get(terminalId) : null);
      const nextByConv = { ...state.activeTerminalByConversation };
      if (terminalId) {
        nextByConv[ownerKey] = terminalId;
      } else {
        delete nextByConv[ownerKey];
      }
      if (state.activeTerminalId === terminalId && state.activeTerminalByConversation[ownerKey] === nextByConv[ownerKey]) {
        return state;
      }
      return {
        activeTerminalId: terminalId,
        activeTerminalByConversation: nextByConv,
      };
    });
  },

  syncUiFocusedTerminal: async (terminalId, conversationId) => {
    if (!isTauri()) return;

    const key = focusKeyFor(terminalId, conversationId);
    if (inFlightFocusKey === key || (inFlightFocusKey === undefined && syncedFocusKey === key)) {
      return;
    }

    const generation = ++focusSyncGeneration;
    inFlightFocusKey = key;

    if (!terminalId || !conversationId) {
      try {
        await terminalIpc.clearUiFocusedTerminal();
        if (generation !== focusSyncGeneration) return;
        syncedFocusKey = key;
        inFlightFocusKey = undefined;
      } catch (error) {
        if (generation === focusSyncGeneration) {
          resetFocusSyncTracking(false);
          set({ error: formatTauriError(error) });
        }
      }
      return;
    }

    try {
      const terminal = await terminalIpc.focusTerminalForConversation(
        terminalId,
        conversationId
      );
      if (generation !== focusSyncGeneration) return;
      syncedFocusKey = key;
      inFlightFocusKey = undefined;
      set((state) => {
        const existingIndex = state.terminals.findIndex(
          (candidate) => candidate.id === terminal.id
        );
        const terminalsChanged =
          existingIndex >= 0 && !areTerminalsEqual(state.terminals[existingIndex], terminal);
        const ownerChanged = state.terminalOwners.get(terminal.id) !== conversationId;
        if (!terminalsChanged && !ownerChanged) {
          return state;
        }
        const terminalOwners = ownerChanged
          ? new Map(state.terminalOwners).set(terminal.id, conversationId)
          : state.terminalOwners;
        const terminals = terminalsChanged
          ? state.terminals.map((candidate) =>
              candidate.id === terminal.id ? terminal : candidate
            )
          : state.terminals;
        return { terminals, terminalOwners };
      });
    } catch (error) {
      if (generation === focusSyncGeneration) {
        resetFocusSyncTracking(false);
        set({ error: formatTauriError(error) });
      }
    }
  },

  setActiveTerminal: async (terminalId, conversationId) => {
    if (get().activeTerminalId !== terminalId) {
      set({ activeTerminalId: terminalId });
    }
    await get().syncUiFocusedTerminal(terminalId, conversationId);
  },
  setActiveSurface: (surface) => set({ activeSurface: surface }),

  registerTerminal: (terminal, conversationId, activate = true) => {
    set((state) => {
      const exists = state.terminals.some((t) => t.id === terminal.id);
      const nextTerminals = exists
        ? state.terminals.map((t) => (t.id === terminal.id ? terminal : t))
        : [...state.terminals, terminal];
      const nextOutput = new Map(state.output);
      if (!nextOutput.has(terminal.id)) {
        nextOutput.set(terminal.id, '');
      }
      const nextOwners = new Map(state.terminalOwners);
      if (conversationId) {
        nextOwners.set(terminal.id, conversationId);
      }
      const nextClosed = new Set(state.closedTerminalIds);
      nextClosed.delete(terminal.id);
      const nextByConv = activate
        ? {
            ...state.activeTerminalByConversation,
            [terminalOwnerKey(conversationId ?? nextOwners.get(terminal.id))]: terminal.id,
          }
        : state.activeTerminalByConversation;
      return {
        terminals: nextTerminals,
        activeTerminalId: activate ? terminal.id : state.activeTerminalId,
        activeTerminalByConversation: nextByConv,
        output: nextOutput,
        terminalOwners: nextOwners,
        closedTerminalIds: nextClosed,
      };
    });
  },

  setTerminalSelection: (terminalId, selection) => {
    set((state) => {
      const terminalSelections = new Map(state.terminalSelections);
      if (selection.length === 0 || state.closedTerminalIds.has(terminalId)) {
        terminalSelections.delete(terminalId);
      } else {
        terminalSelections.set(terminalId, selection);
      }
      return { terminalSelections };
    });
  },

  appendOutput: (terminalId, data) => {
    if (!data) return;
    if (get().closedTerminalIds.has(terminalId)) return;
    notifyOutputSubscribers(terminalId, data);
    let chunks = pendingOutputChunks.get(terminalId);
    if (!chunks) {
      chunks = [];
      pendingOutputChunks.set(terminalId, chunks);
    }
    chunks.push(data);
    const pending = (pendingOutputChars.get(terminalId) || 0) + data.length;
    pendingOutputChars.set(terminalId, pending);
    if (pending >= OUTPUT_FLUSH_CHARS) {
      flushPendingOutput();
      return;
    }
    if (outputFlushTimer === null) {
      outputFlushTimer = setTimeout(flushPendingOutput, OUTPUT_FLUSH_MS);
    }
  },

  clearOutput: (terminalId) => {
    pendingOutputChunks.delete(terminalId);
    pendingOutputChars.delete(terminalId);
    set((state) => {
      const newOutput = new Map(state.output);
      newOutput.set(terminalId, '');
      const newTruncated = new Set(state.outputTruncated);
      newTruncated.delete(terminalId);
      const terminalSelections = new Map(state.terminalSelections);
      terminalSelections.delete(terminalId);
      const terminalHighlights = new Map(state.terminalHighlights);
      terminalHighlights.delete(terminalId);
      return {
        output: newOutput,
        outputTruncated: newTruncated,
        terminalSelections,
        terminalHighlights,
      };
    });
    notifyClearSubscribers(terminalId);
  },

  clearError: () => set({ error: null }),

  subscribeOutput: (terminalId, cb) => {
    let subs = outputSubscribers.get(terminalId);
    if (!subs) {
      subs = new Set();
      outputSubscribers.set(terminalId, subs);
    }
    subs.add(cb);
    return () => {
      const current = outputSubscribers.get(terminalId);
      if (!current) return;
      current.delete(cb);
      if (current.size === 0) {
        outputSubscribers.delete(terminalId);
      }
    };
  },

  subscribeClear: (terminalId, cb) => {
    let subs = clearSubscribers.get(terminalId);
    if (!subs) {
      subs = new Set();
      clearSubscribers.set(terminalId, subs);
    }
    subs.add(cb);
    return () => {
      const current = clearSubscribers.get(terminalId);
      if (!current) return;
      current.delete(cb);
      if (current.size === 0) {
        clearSubscribers.delete(terminalId);
      }
    };
  },
}));

useTerminalStore.subscribe((state, prevState) => {
  if (
    state.terminals !== prevState.terminals &&
    state.terminals.length === 0 &&
    state.activeTerminalId === null &&
    state.terminalOwners.size === 0
  ) {
    resetFocusSyncTracking();
  }
});
