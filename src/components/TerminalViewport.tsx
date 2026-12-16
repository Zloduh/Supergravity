import { useEffect, useRef, useState } from 'react';
import type { Terminal as XTermApi } from 'xterm';
import type { FitAddon as FitAddonApi } from 'xterm-addon-fit';
import {
  useTerminalStore,
  isTerminalAlive,
  type TerminalSurface,
} from '../stores/terminalStore';
import { useAppStore } from '../stores/appStore';
import { useConversationStore } from '../stores/conversationStore';
import {
  onTerminalStateRequest,
  respondTerminalState,
  reportTerminalScreenChange,
} from '../ipc/terminal';
import type {
  TerminalStateRequestEvent,
  TerminalStateResponse,
} from '../types';
import {
  buildTerminalScreenSnapshot,
  buildTerminalSelectionSnapshot,
  unavailableTerminalState,
} from '../terminal/screenSnapshot';
import { formatTauriError, isTauri, openExternal } from '../utils/tauri';
import { writeBackTerminalSelection } from '../utils/terminalSelection';
import 'xterm/css/xterm.css';

interface ViewportEntry {
  terminalId: string;
  hosts: Map<
    TerminalSurface,
    {
      element: HTMLDivElement;
      active: boolean;
      onFallback: () => void;
      onTruncation: (truncated: boolean) => void;
    }
  >;
  term: XTermApi | null;
  fitAddon: FitAddonApi | null;
  outputUnsubscribe: (() => void) | null;
  clearUnsubscribe: (() => void) | null;
  dataSubscription: { dispose: () => void } | null;
  selectionSubscription: { dispose: () => void } | null;
  resizeObserver: ResizeObserver | null;
  observedHost: HTMLElement | null;
  animationFrame: number | null;
  opened: boolean;
  fontsReady: boolean;
  initiallyTruncated: boolean;
  failed: boolean;
  disposed: boolean;
  lastResizeRequest: string | null;
  resizeInFlight: boolean;
  ready: Promise<void>;
  screenChangeTimer: ReturnType<typeof setTimeout> | null;
  lastScreenFingerprint: string | null;
}

const entries = new Map<string, ViewportEntry>();
let selectedSurface: TerminalSurface | null = null;
let selectedTerminalId: string | null = null;
const MAX_FIT_RETRIES = 30;
const SCREEN_CHANGE_DEBOUNCE_MS = 150;

// FNV-1a over the UTF-16 code units of the active buffer text plus the
// cursor position. Cheap and synchronous; it only has to distinguish
// "screen content changed" from "screen content identical", not be
// cryptographic.
function computeScreenFingerprint(term: XTermApi): string {
  const buffer = term.buffer.active;
  const lines: string[] = [];
  for (let row = 0; row < term.rows; row += 1) {
    lines.push(buffer.getLine(buffer.viewportY + row)?.translateToString(false) ?? '');
  }
  const text = lines.join('\n');
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return `${hash.toString(16)}:${buffer.cursorX}:${buffer.cursorY}`;
}

function cancelScreenChangeTimer(entry: ViewportEntry) {
  if (entry.screenChangeTimer !== null) {
    clearTimeout(entry.screenChangeTimer);
    entry.screenChangeTimer = null;
  }
}

function scheduleScreenChangeReport(entry: ViewportEntry) {
  if (entry.disposed) return;
  cancelScreenChangeTimer(entry);
  entry.screenChangeTimer = setTimeout(() => {
    entry.screenChangeTimer = null;
    if (entry.disposed || !entry.term) return;
    const fingerprint = computeScreenFingerprint(entry.term);
    if (fingerprint === entry.lastScreenFingerprint) return;
    const conversationId =
      useTerminalStore.getState().terminalOwners.get(entry.terminalId) ?? '';
    if (!conversationId) return;
    // Only mark the fingerprint as seen once the change was actually reported,
    // so an unowned change is not suppressed for the next owner.
    entry.lastScreenFingerprint = fingerprint;
    void reportTerminalScreenChange({
      terminal_id: entry.terminalId,
      conversation_id: conversationId,
      fingerprint,
      changed_at_ms: Date.now(),
    }).catch(() => {
      // The bridge is best-effort; a failed report simply means the agent
      // falls back to read_terminal or a screen poll.
    });
  }, SCREEN_CHANGE_DEBOUNCE_MS);
}

async function waitForEntryReady(
  entry: ViewportEntry,
  timeoutMs: number
): Promise<boolean> {
  if (entry.disposed) return false;
  if (entry.term) return true;

  let timer: ReturnType<typeof setTimeout> | null = null;
  const timedOut = new Promise<boolean>((resolve) => {
    timer = setTimeout(() => resolve(false), timeoutMs);
  });
  const ready = await Promise.race([
    entry.ready.then(() => true),
    timedOut,
  ]);
  if (timer !== null) clearTimeout(timer);
  return ready && !entry.disposed && entry.term !== null;
}

function cancelScheduledFit(entry: ViewportEntry) {
  if (entry.animationFrame !== null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(entry.animationFrame);
  }
  entry.animationFrame = null;
}

function notifyFallback(entry: ViewportEntry) {
  for (const host of entry.hosts.values()) {
    host.onFallback();
  }
}

function fitAndSync(entry: ViewportEntry, host: HTMLElement, retry = 0) {
  const { term, fitAddon } = entry;
  if (entry.disposed || !term || !fitAddon || !entry.opened || !entry.fontsReady || entry.observedHost !== host) {
    return;
  }
  if (host.clientWidth === 0 || host.clientHeight === 0) return;

  try {
    const dimensions = fitAddon.proposeDimensions();
    if (!dimensions || dimensions.cols < 1 || dimensions.rows < 1) {
      if (retry < MAX_FIT_RETRIES && typeof requestAnimationFrame === 'function') {
        entry.animationFrame = requestAnimationFrame(() => {
          entry.animationFrame = null;
          fitAndSync(entry, host, retry + 1);
        });
      } else if (!useTerminalStore.getState().error) {
        useTerminalStore.setState({
          error: `Terminal ${entry.terminalId} could not measure character-cell dimensions.`,
        });
      }
      return;
    }

    fitAddon.fit();
    term.refresh(0, term.rows - 1);

    const terminal = useTerminalStore
      .getState()
      .terminals.find((candidate) => candidate.id === entry.terminalId);
    const requestedKey = `${term.cols}x${term.rows}`;
    if (
      terminal &&
      isTerminalAlive(terminal.status) &&
      !entry.resizeInFlight &&
      entry.lastResizeRequest !== requestedKey
    ) {
      entry.lastResizeRequest = requestedKey;
      entry.resizeInFlight = true;
      void useTerminalStore
        .getState()
        .resizeTerminal(entry.terminalId, term.cols, term.rows)
        .then((result) => {
          entry.resizeInFlight = false;
          if (entry.disposed) return;
          if (
            result &&
            result.actual_cols !== null &&
            result.actual_rows !== null &&
            (result.actual_cols !== result.requested_cols ||
              result.actual_rows !== result.requested_rows) &&
            !useTerminalStore.getState().error
          ) {
            useTerminalStore.setState({
              error: `PTY size mismatch for terminal ${entry.terminalId}: requested ${result.requested_cols}x${result.requested_rows}, actual ${result.actual_cols}x${result.actual_rows}.`,
            });
          }

          if (
            entry.term &&
            `${entry.term.cols}x${entry.term.rows}` !== requestedKey &&
            entry.observedHost
          ) {
            scheduleFit(entry, entry.observedHost);
          }
        });
    }
  } catch {
    return;
  }
}

function scheduleFit(entry: ViewportEntry, host: HTMLElement) {
  cancelScheduledFit(entry);
  if (typeof requestAnimationFrame === 'function') {
    entry.animationFrame = requestAnimationFrame(() => {
      entry.animationFrame = null;
      fitAndSync(entry, host);
    });
  } else {
    fitAndSync(entry, host);
  }
}

function attachSelectedHost(entry: ViewportEntry) {
  const { term, fitAddon } = entry;
  const selectedHost =
    selectedTerminalId === entry.terminalId && selectedSurface
      ? entry.hosts.get(selectedSurface)
      : undefined;
  const host = selectedHost?.active ? selectedHost.element : null;

  if (!term || !fitAddon || !entry.fontsReady || entry.disposed) return;
  const hostChanged = entry.observedHost !== host;
  if (hostChanged) {
    entry.resizeObserver?.disconnect();
    entry.resizeObserver = null;
    entry.observedHost = host;
    cancelScheduledFit(entry);

    if (!host) {
      term.blur();
      return;
    }

    if (typeof ResizeObserver !== 'undefined') {
      entry.resizeObserver = new ResizeObserver(() => attachSelectedHost(entry));
      entry.resizeObserver.observe(host);
    }
  }

  if (!host || host.clientWidth === 0 || host.clientHeight === 0) return;

  try {
    const shouldFocus = !entry.opened || hostChanged;
    if (!entry.opened) {
      term.open(host);
      entry.opened = true;
    } else if (term.element?.parentElement !== host && term.element) {
      host.appendChild(term.element);
    }
    scheduleFit(entry, host);
    if (shouldFocus && selectedTerminalId === entry.terminalId) {
      term.focus();
    }
  } catch {
    entry.failed = true;
    notifyFallback(entry);
  }
}

function createEntry(terminalId: string): ViewportEntry {
  const entry: ViewportEntry = {
    terminalId,
    hosts: new Map(),
    term: null,
    fitAddon: null,
    outputUnsubscribe: null,
    clearUnsubscribe: null,
    dataSubscription: null,
    selectionSubscription: null,
    resizeObserver: null,
    observedHost: null,
    animationFrame: null,
    opened: false,
    fontsReady: typeof document === 'undefined' || !document.fonts,
    initiallyTruncated: false,
    failed: false,
    disposed: false,
    lastResizeRequest: null,
    resizeInFlight: false,
    ready: Promise.resolve(),
    screenChangeTimer: null,
    lastScreenFingerprint: null,
  };
  entries.set(terminalId, entry);

  entry.ready = (async () => {
    const [{ Terminal: XTerm }, { FitAddon }, { WebLinksAddon }] = await Promise.all([
      import('xterm'),
      import('xterm-addon-fit'),
      import('xterm-addon-web-links'),
    ]);
    if (entry.disposed) return;

    const term = new XTerm({
      cursorBlink: true,
      fontSize: 13,
      fontFamily: 'JetBrains Mono, Fira Code, ui-monospace, SFMono-Regular, monospace',
      scrollback: useAppStore.getState().config.terminal.scrollback ?? 5000,
      convertEol: false,
      theme: {
        background: '#0b0f17',
        foreground: '#e5e7eb',
        cursor: '#60a5fa',
        selectionBackground: 'rgba(59, 130, 246, 0.35)',
      },
    });
    const fitAddon = new FitAddon();
    const webLinksAddon = new WebLinksAddon((_event, uri) => {
      if (/^https?:\/\//i.test(uri)) {
        void openExternal(uri);
      }
    });
    term.loadAddon(fitAddon);
    term.loadAddon(webLinksAddon);
    entry.term = term;
    entry.fitAddon = fitAddon;

    entry.dataSubscription = term.onData((data: string) => {
      void useTerminalStore.getState().writeToTerminal(terminalId, data);
    });
    entry.selectionSubscription = term.onSelectionChange(() => {
      useTerminalStore
        .getState()
        .setTerminalSelection(terminalId, term.getSelection());
    });
    useTerminalStore
      .getState()
      .setTerminalSelection(terminalId, term.getSelection());

    const store = useTerminalStore.getState();
    entry.outputUnsubscribe = store.subscribeOutput(terminalId, (chunk) => {
      term.write(chunk);
      scheduleScreenChangeReport(entry);
    });
    entry.clearUnsubscribe = store.subscribeClear(terminalId, () => {
      term.clear();
      useTerminalStore.getState().setTerminalSelection(terminalId, '');
      entry.initiallyTruncated = false;
      cancelScreenChangeTimer(entry);
      entry.lastScreenFingerprint = null;
      for (const host of entry.hosts.values()) {
        host.onTruncation(false);
      }
    });
    const currentStore = useTerminalStore.getState();
    entry.initiallyTruncated = currentStore.outputTruncated.has(terminalId);
    const existingOutput = currentStore.output.get(terminalId) || '';
    if (existingOutput) term.write(existingOutput);

    for (const host of entry.hosts.values()) {
      host.onTruncation(entry.initiallyTruncated);
    }
    if (!entry.fontsReady) {
      void document.fonts.ready.then(() => {
        if (entry.disposed) return;
        entry.fontsReady = true;
        attachSelectedHost(entry);
      });
    } else {
      attachSelectedHost(entry);
    }
  })().catch(() => {
    if (!entry.disposed) {
      entry.failed = true;
      notifyFallback(entry);
    }
  });

  return entry;
}

function ensureEntry(terminalId: string): ViewportEntry {
  return entries.get(terminalId) || createEntry(terminalId);
}

function disposeEntry(entry: ViewportEntry) {
  entry.disposed = true;
  entry.resizeObserver?.disconnect();
  cancelScheduledFit(entry);
  cancelScreenChangeTimer(entry);
  entry.outputUnsubscribe?.();
  entry.clearUnsubscribe?.();
  entry.dataSubscription?.dispose();
  entry.selectionSubscription?.dispose();
  useTerminalStore.getState().setTerminalSelection(entry.terminalId, '');
  entry.term?.dispose();
  entry.hosts.clear();
}

function registerHost(
  terminalId: string,
  surface: TerminalSurface,
  host: HTMLDivElement,
  active: boolean,
  onFallback: () => void,
  onTruncation: (truncated: boolean) => void
) {
  const entry = ensureEntry(terminalId);
  const hostRegistration = { element: host, active, onFallback, onTruncation };
  entry.hosts.set(surface, hostRegistration);
  if (entry.failed) {
    onFallback();
  } else if (entry.term) {
    onTruncation(entry.initiallyTruncated);
    attachSelectedHost(entry);
  } else {
    void entry.ready.then(() => {
      if (entry.hosts.get(surface) === hostRegistration) {
        onTruncation(entry.initiallyTruncated);
      }
    });
  }

  return () => {
    if (entry.hosts.get(surface) !== hostRegistration) return;
    entry.hosts.delete(surface);
    attachSelectedHost(entry);
  };
}

function updateHostActive(
  terminalId: string,
  surface: TerminalSurface,
  active: boolean
) {
  const entry = entries.get(terminalId);
  const host = entry?.hosts.get(surface);
  if (!entry || !host || host.active === active) return;
  host.active = active;
  attachSelectedHost(entry);
}

function setSelection(surface: TerminalSurface | null, terminalId: string | null) {
  selectedSurface = surface;
  selectedTerminalId = terminalId;
  for (const entry of entries.values()) {
    attachSelectedHost(entry);
  }
}

function reconcileEntries(terminalIds: Set<string>) {
  for (const [terminalId, entry] of entries) {
    if (terminalIds.has(terminalId)) continue;
    disposeEntry(entry);
    entries.delete(terminalId);
  }
  for (const terminalId of terminalIds) ensureEntry(terminalId);
}

function disposeAllEntries() {
  for (const entry of entries.values()) disposeEntry(entry);
  entries.clear();
}

export function TerminalViewportManager() {
  const terminals = useTerminalStore((state) => state.terminals);
  const terminalOwners = useTerminalStore((state) => state.terminalOwners);
  const activeSurface = useTerminalStore((state) => state.activeSurface);
  const activeTerminalId = useTerminalStore((state) => state.activeTerminalId);
  const activeConversationId = useConversationStore(
    (state) => state.activeConversationId
  );
  const terminalOpen = useAppStore((state) => state.terminalOpen);
  const artifactPaneOpen = useAppStore((state) => state.artifactPaneOpen);
  const artifactPaneTab = useAppStore((state) => state.artifactPaneTab);

  const terminalIdsKey = terminals.map((terminal) => terminal.id).join('\0');

  useEffect(() => {
    reconcileEntries(new Set(terminals.map((terminal) => terminal.id)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [terminalIdsKey]);

  useEffect(() => {
    setSelection(activeSurface, activeTerminalId);
  }, [activeSurface, activeTerminalId]);

  const terminalSurfaceVisible =
    (activeSurface === 'drawer' && terminalOpen) ||
    (activeSurface === 'artifact' &&
      artifactPaneOpen &&
      artifactPaneTab === 'terminal');
  const focusedTerminalId = terminalSurfaceVisible ? activeTerminalId : null;
  const focusedOwnerId =
    (focusedTerminalId && terminalOwners.get(focusedTerminalId)) ||
    activeConversationId;

  useEffect(() => {
    void useTerminalStore
      .getState()
      .syncUiFocusedTerminal(focusedTerminalId, focusedOwnerId);
  }, [focusedTerminalId, focusedOwnerId]);

  useEffect(() => {
    if (!isTauri()) return;

    let disposed = false;
    let unlisten: (() => void) | null = null;
    const reportError = (error: unknown) => {
      useTerminalStore.setState({
        error: `Terminal state bridge failed: ${formatTauriError(error)}`,
      });
    };
    const handleStateRequest = async (request: TerminalStateRequestEvent) => {
      const state = useTerminalStore.getState();
      const owner = state.terminalOwners.get(request.terminal_id);
      let response: TerminalStateResponse;
      if (
        owner &&
        owner !== request.conversation_id
      ) {
        response = unavailableTerminalState(
          request,
          'Terminal is not attached to the requesting conversation'
        );
      } else if (
        request.request_type === 'draft_writeback' &&
        useConversationStore.getState().activeConversationId !==
          request.conversation_id
      ) {
        response = unavailableTerminalState(
          request,
          'The requesting conversation is not active, so its composer draft cannot be changed'
        );
      } else {
        let entry = entries.get(request.terminal_id);
        if (
          !entry &&
          state.terminals.some((terminal) => terminal.id === request.terminal_id)
        ) {
          entry = ensureEntry(request.terminal_id);
        }
        try {
          const ready = entry ? await waitForEntryReady(entry, 700) : false;
          if (!ready || !entry?.term) {
            response = unavailableTerminalState(
              request,
              entry
                ? 'The xterm instance was not ready before the bridge deadline'
                : 'No live xterm instance is registered for this terminal'
            );
          } else if (request.request_type === 'screen') {
            response = {
              kind: 'screen',
              snapshot: buildTerminalScreenSnapshot(
                request,
                entry.term,
                entry.initiallyTruncated
              ),
            };
          } else if (request.request_type === 'selection') {
            response = {
              kind: 'selection',
              selection: buildTerminalSelectionSnapshot(
                request,
                entry.term,
                entry.initiallyTruncated
              ),
            };
          } else {
            const selectedText = request.selected_text ?? '';
            const replacementText = request.replacement_text;
            const mode = request.writeback_mode;
            if (entry.initiallyTruncated) {
              response = unavailableTerminalState(
                request,
                'The xterm instance started after output history had already been truncated'
              );
            } else if (!selectedText || entry.term.getSelection() !== selectedText) {
              response = {
                kind: 'draft_writeback',
                result: {
                  terminal_id: request.terminal_id,
                  bridge_reached: true,
                  status: 'stale_selection',
                  resolution: 'missing',
                  candidates: [],
                  mode: mode ?? null,
                  reason: 'The current terminal selection changed before write-back.',
                },
              };
            } else if (
              replacementText === undefined ||
              replacementText === null ||
              mode === undefined ||
              mode === null
            ) {
              response = unavailableTerminalState(
                request,
                'The terminal draft write-back request is incomplete'
              );
            } else {
              const composer = useAppStore.getState();
              const result = writeBackTerminalSelection(
                composer.composerDraft,
                request.terminal_id,
                request.terminal_shell ?? 'terminal',
                selectedText,
                replacementText,
                mode
              );
              if (result.status === 'applied') {
                composer.setComposerDraft(result.draft);
                document.getElementById('chat-composer')?.focus();
              }
              response = {
                kind: 'draft_writeback',
                result: {
                  terminal_id: request.terminal_id,
                  bridge_reached: true,
                  status: result.status,
                  resolution: 'missing',
                  candidates: [],
                  mode,
                  reason: result.reason,
                },
              };
            }
          }
        } catch (error) {
          reportError(error);
          response = unavailableTerminalState(
            request,
            `Could not read the active xterm buffer: ${formatTauriError(error)}`
          );
        }
      }

      try {
        await respondTerminalState(request.request_id, response);
      } catch (error) {
        reportError(error);
      }
    };

    void onTerminalStateRequest((request) => {
      void handleStateRequest(request).catch(reportError);
    }).then(
      (stopListening) => {
        if (disposed) {
          stopListening();
        } else {
          unlisten = stopListening;
        }
      },
      reportError
    );

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => disposeAllEntries, []);

  return null;
}

export function TerminalViewport({
  terminalId,
  surface,
  isActive,
  onFallback,
}: {
  terminalId: string;
  surface: TerminalSurface;
  isActive: boolean;
  onFallback: () => void;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const activeSurface = useTerminalStore((state) => state.activeSurface);
  const activeTerminalId = useTerminalStore((state) => state.activeTerminalId);
  const setActiveSurface = useTerminalStore((state) => state.setActiveSurface);
  const [outputWasTruncated, setOutputWasTruncated] = useState(false);
  const isSelectedSurface = activeSurface === surface;
  const isSelectedTerminal = activeTerminalId === terminalId;

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    return registerHost(
      terminalId,
      surface,
      container,
      isActive,
      onFallback,
      setOutputWasTruncated
    );
  }, [terminalId, surface, isActive, onFallback]);

  useEffect(() => {
    updateHostActive(terminalId, surface, isActive);
  }, [terminalId, surface, isActive]);

  useEffect(() => {
    setSelection(activeSurface, activeTerminalId);
  }, [activeSurface, activeTerminalId]);

  return (
    <div
      className={isActive ? 'relative h-full w-full px-2 py-1' : 'hidden'}
      data-testid={`terminal-viewport-${surface}-${terminalId}`}
    >
      <div
        ref={containerRef}
        className={isSelectedSurface && isSelectedTerminal ? 'h-full w-full' : 'hidden'}
        data-testid={`xterm-container-${terminalId}`}
      />
      {isActive && !isSelectedSurface && (
        <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-center text-xs text-gray-400">
          <span>
            {activeSurface
              ? `This terminal is displayed in the ${activeSurface === 'drawer' ? 'drawer' : 'Artifact Pane'}.`
              : 'No terminal renderer surface is active.'}
          </span>
          <button
            type="button"
            onClick={() => setActiveSurface(surface)}
            className="rounded bg-gray-800 px-2.5 py-1 text-gray-200 hover:bg-gray-700"
          >
            Show terminal here
          </button>
        </div>
      )}
      {isActive && isSelectedSurface && isSelectedTerminal && outputWasTruncated && (
        <div className="pointer-events-none absolute left-3 right-3 top-2 rounded bg-amber-950/90 px-2 py-1 text-[11px] text-amber-200">
          Earlier terminal output was truncated before the renderer attached; a full-screen app may need to redraw.
        </div>
      )}
    </div>
  );
}
