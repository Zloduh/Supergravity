import { useEffect, useRef, useState } from 'react';
import type { Terminal as XTermApi } from 'xterm';
import type { CanvasAddon as CanvasAddonApi } from 'xterm-addon-canvas';
import { logFrontend } from '../ipc/terminal';
import { detectRenderer, loadCanvasRenderer, type RendererReporter } from '../terminal/rendererDiagnostics';
import type { FitAddon as FitAddonApi } from 'xterm-addon-fit';
import {
  useTerminalStore,
  isTerminalAlive,
  type TerminalSurface,
} from '../stores/terminalStore';
import { useAppStore } from '../stores/appStore';
import { useConversationStore } from '../stores/conversationStore';
import {
  onTerminalFastSync,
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
  computeScreenFingerprintFromLines,
  unavailableTerminalState,
  type CachedScreenFrame,
} from '../terminal/screenSnapshot';
import { renderTerminalScreenToImage } from '../terminal/screenImage';
import {
  createScreenChangeScheduler,
  SCREEN_CHANGE_DEBOUNCE_MS,
  SCREEN_CHANGE_MAX_WAIT_MS,
  type ScreenChangeScheduler,
} from '../terminal/screenChangeScheduler';
import { formatTauriError, isTauri, openExternal } from '../utils/tauri';
import {
  appendTerminalScreenContextToDraft,
  writeBackTerminalSelection,
} from '../utils/terminalSelection';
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
  canvasAddon: CanvasAddonApi | null;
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
  screenChangeScheduler: ScreenChangeScheduler | null;
  fastSyncActive: boolean;
  lastScreenFingerprint: string | null;
  screenChangeTimestamps: number[];
  screenChangeSeq: number;
  screenLinesCache: Map<string, CachedScreenFrame>;
}

const entries = new Map<string, ViewportEntry>();
let selectedSurface: TerminalSurface | null = null;
let selectedTerminalId: string | null = null;
const MAX_FIT_RETRIES = 30;
const FONT_LOAD_TIMEOUT_MS = 1500;

function computeScreenFingerprint(term: XTermApi): string {
  const buffer = term.buffer.active;
  const lines: string[] = [];
  for (let row = 0; row < term.rows; row += 1) {
    lines.push(buffer.getLine(buffer.viewportY + row)?.translateToString(false) ?? '');
  }
  return computeScreenFingerprintFromLines(lines, buffer.cursorX, buffer.cursorY);
}

/**
 * Captures the live terminal screen + selection + buffer/mode metadata from
 * the active xterm instance and stages it in the unsent chat composer.
 * Triggered by the "Ask screen" button or Cmd/Ctrl+Shift+L inside xterm.
 */
export function sendTerminalScreenToChat(terminalId: string | null): boolean {
  if (!terminalId) return false;
  const entry = entries.get(terminalId);
  const term = entry?.term;
  const store = useTerminalStore.getState();
  const terminal = store.terminals.find((candidate) => candidate.id === terminalId);
  const shell = terminal?.shell ?? 'terminal';

  let viewportText = '';
  let rows = terminal?.rows ?? 24;
  let cols = terminal?.cols ?? 80;
  let activeBuffer = 'normal';
  let applicationCursorKeys = false;
  let selection = store.terminalSelections.get(terminalId) ?? '';

  if (term) {
    const buffer = term.buffer.active;
    const lines: string[] = [];
    for (let row = 0; row < term.rows; row += 1) {
      lines.push(buffer.getLine(buffer.viewportY + row)?.translateToString(false) ?? '');
    }
    viewportText = lines.join('\n');
    rows = term.rows;
    cols = term.cols;
    activeBuffer = buffer.type;
    applicationCursorKeys = Boolean(term.modes?.applicationCursorKeysMode);
    selection = term.getSelection() || selection;
  } else {
    viewportText = store.output.get(terminalId) ?? '';
  }

  const composer = useAppStore.getState();
  const nextDraft = appendTerminalScreenContextToDraft(composer.composerDraft, {
    terminalId,
    shell,
    rows,
    cols,
    activeBuffer,
    applicationCursorKeys,
    selection,
    viewportText,
  });
  if (nextDraft === composer.composerDraft) return false;
  composer.setComposerDraft(nextDraft);
  if (typeof document !== 'undefined') {
    document.getElementById('chat-composer')?.focus();
  }
  return true;
}

function cancelScreenChangeTimer(entry: ViewportEntry) {
  entry.screenChangeScheduler?.cancel();
}

function flushScreenChangeReport(entry: ViewportEntry) {
  if (entry.disposed || !entry.term) return;
  const fingerprint = computeScreenFingerprint(entry.term);
  if (fingerprint === entry.lastScreenFingerprint) return;
  const conversationId =
    useTerminalStore.getState().terminalOwners.get(entry.terminalId) ?? '';
  if (!conversationId) return;
  // Only mark the fingerprint as seen once the change was actually reported,
  // so an unowned change is not suppressed for the next owner.
  const nowMs = Date.now();
  entry.lastScreenFingerprint = fingerprint;
  entry.screenChangeSeq += 1;
  entry.screenChangeTimestamps.push(nowMs);
  if (entry.screenChangeTimestamps.length > 16) {
    entry.screenChangeTimestamps.shift();
  }
  void reportTerminalScreenChange({
    terminal_id: entry.terminalId,
    conversation_id: conversationId,
    fingerprint,
    changed_at_ms: nowMs,
  }).catch(() => {
    // The bridge is best-effort; a failed report simply means the agent
    // falls back to read_terminal or a screen poll.
  });
}

function scheduleScreenChangeReport(entry: ViewportEntry) {
  if (entry.disposed) return;
  if (!entry.screenChangeScheduler) {
    entry.screenChangeScheduler = createScreenChangeScheduler(
      () => flushScreenChangeReport(entry),
      {
        debounceMs: SCREEN_CHANGE_DEBOUNCE_MS,
        maxWaitMs: SCREEN_CHANGE_MAX_WAIT_MS,
      }
    );
    entry.screenChangeScheduler.setFastMode(entry.fastSyncActive);
  }
  entry.screenChangeScheduler.schedule();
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

const reportRenderer: RendererReporter = (level, message) => {
  const line = `[terminal] ${message}`;
  if (level === 'error') console.error(line);
  else console.info(line);
  void logFrontend(level, line).catch(() => {});
};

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
      const canvasAddon = entry.canvasAddon;
      if (canvasAddon && !loadCanvasRenderer(() => term.loadAddon(canvasAddon), reportRenderer)) {
        entry.canvasAddon = null;
      }
      reportRenderer('info', `terminal ${entry.terminalId} renderer: ${detectRenderer(term.element)}`);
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
    canvasAddon: null,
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
    screenChangeScheduler: null,
    fastSyncActive: false,
    lastScreenFingerprint: null,
    screenChangeTimestamps: [],
    screenChangeSeq: 0,
    screenLinesCache: new Map(),
  };
  entries.set(terminalId, entry);

  entry.ready = (async () => {
    const [{ Terminal: XTerm }, { FitAddon }, { WebLinksAddon }, { CanvasAddon }] = await Promise.all([
      import('xterm'),
      import('xterm-addon-fit'),
      import('xterm-addon-web-links'),
      import('xterm-addon-canvas'),
    ]);
    if (entry.disposed) return;

    const term = new XTerm({
      cursorBlink: true,
      fontSize: 13,
      fontFamily: '"JetBrains Mono NL", "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace',
      // Draw block/shade/box glyphs with xterm's built-in vector renderer
      // instead of relying on font glyph coverage, so TUI logos and
      // progress bars render identically regardless of installed fonts.
      customGlyphs: true,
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
    entry.canvasAddon = new CanvasAddon();

    entry.dataSubscription = term.onData((data: string) => {
      void useTerminalStore.getState().writeToTerminal(terminalId, data);
    });
    term.attachCustomKeyEventHandler((event: KeyboardEvent) => {
      if (
        event.type === 'keydown' &&
        (event.metaKey || event.ctrlKey) &&
        event.shiftKey &&
        event.key.toLowerCase() === 'l'
      ) {
        event.preventDefault();
        sendTerminalScreenToChat(terminalId);
        return false;
      }
      return true;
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
      entry.screenChangeTimestamps = [];
      entry.screenLinesCache.clear();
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
      let timer: ReturnType<typeof setTimeout> | null = null;
      const fontLoad =
        typeof document.fonts.load === 'function'
          ? Promise.all([
              document.fonts.load('400 13px "JetBrains Mono NL"'),
              document.fonts.load('700 13px "JetBrains Mono NL"'),
            ]).catch(() => undefined)
          : document.fonts.ready.catch(() => undefined);
      const timedOut = new Promise<void>((resolve) => {
        timer = setTimeout(resolve, FONT_LOAD_TIMEOUT_MS);
      });
      void Promise.race([fontLoad, timedOut]).finally(() => {
        if (timer !== null) clearTimeout(timer);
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
  entry.screenChangeTimestamps = [];
  entry.screenLinesCache.clear();
  entry.outputUnsubscribe?.();
  entry.clearUnsubscribe?.();
  entry.dataSubscription?.dispose();
  entry.selectionSubscription?.dispose();
  useTerminalStore.getState().setTerminalSelection(entry.terminalId, '');
  entry.canvasAddon = null;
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
    activeSurface === 'artifact' &&
    artifactPaneOpen &&
    artifactPaneTab === 'terminal';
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
    let unlistenFastSync: (() => void) | null = null;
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
                entry.initiallyTruncated,
                entry.screenLinesCache,
                {
                  changeTimestamps: entry.screenChangeTimestamps,
                  changeSeq: entry.screenChangeSeq,
                }
              ),
            };
          } else if (request.request_type === 'image') {
            // Ensure the bundled terminal font is loaded before canvas drawing
            // so captured PNGs use the same glyphs as the live viewport.
            if (typeof document !== 'undefined' && document.fonts) {
              await Promise.all([
                document.fonts.load('13px "JetBrains Mono NL"'),
                document.fonts.load('bold 13px "JetBrains Mono NL"'),
                document.fonts.load('13px "JetBrains Mono"'),
                document.fonts.load('bold 13px "JetBrains Mono"'),
              ]).catch(() => undefined);
            }
            response = {
              kind: 'image',
              image: renderTerminalScreenToImage(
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

    void onTerminalFastSync((event) => {
      const entry = entries.get(event.terminal_id);
      if (!entry || entry.disposed) return;
      entry.fastSyncActive = Boolean(event.fast);
      entry.screenChangeScheduler?.setFastMode(entry.fastSyncActive);
    }).then(
      (stopListening) => {
        if (disposed) {
          stopListening();
        } else {
          unlistenFastSync = stopListening;
        }
      },
      reportError
    );

    return () => {
      disposed = true;
      unlisten?.();
      unlistenFastSync?.();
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
  const terminalMeta = useTerminalStore((state) =>
    state.terminals.find((t) => t.id === terminalId)
  );
  const hudEvent = useTerminalStore((state) => state.agentInputHud.get(terminalId) ?? null);
  const highlight = useTerminalStore(
    (state) => state.terminalHighlights.get(terminalId) ?? null
  );
  const [outputWasTruncated, setOutputWasTruncated] = useState(false);
  const isSelectedSurface = activeSurface === surface;
  const isSelectedTerminal = activeTerminalId === terminalId;
  const totalRows = Math.max(1, terminalMeta?.rows ?? 24);
  const totalCols = Math.max(1, terminalMeta?.cols ?? 80);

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
      {isActive && isSelectedSurface && highlight && (() => {
        const palettes: Record<
          string,
          { stroke: string; border: string; bg: string; glow: string; badge: string }
        > = {
          amber: {
            stroke: '#fbbf24',
            border: 'rgba(251, 191, 36, 0.85)',
            bg: 'rgba(251, 191, 36, 0.15)',
            glow: 'rgba(251, 191, 36, 0.28)',
            badge: 'rgba(245, 158, 11, 0.95)',
          },
          orange: {
            stroke: '#fb923c',
            border: 'rgba(251, 146, 60, 0.9)',
            bg: 'rgba(251, 146, 60, 0.15)',
            glow: 'rgba(251, 146, 60, 0.32)',
            badge: 'rgba(249, 115, 22, 0.95)',
          },
          cyan: {
            stroke: '#22d3ee',
            border: 'rgba(34, 211, 238, 0.85)',
            bg: 'rgba(34, 211, 238, 0.15)',
            glow: 'rgba(34, 211, 238, 0.28)',
            badge: 'rgba(6, 182, 212, 0.95)',
          },
          green: {
            stroke: '#4ade80',
            border: 'rgba(74, 222, 128, 0.85)',
            bg: 'rgba(74, 222, 128, 0.15)',
            glow: 'rgba(74, 222, 128, 0.28)',
            badge: 'rgba(34, 197, 94, 0.95)',
          },
          red: {
            stroke: '#f87171',
            border: 'rgba(248, 113, 113, 0.85)',
            bg: 'rgba(248, 113, 113, 0.15)',
            glow: 'rgba(248, 113, 113, 0.28)',
            badge: 'rgba(239, 68, 68, 0.95)',
          },
        };
        const hasPath = Array.isArray(highlight.path) && highlight.path.length >= 2;
        const palette =
          palettes[(highlight.color ?? (hasPath ? 'orange' : 'amber')).toLowerCase()] ??
          palettes.amber;

        if (hasPath) {
          const pts = highlight.path!.map((p) => ({
            row: Math.max(0, Math.min(totalRows - 1, p.row)),
            col: Math.max(0, Math.min(totalCols - 1, p.col)),
          }));
          const polyPoints = pts
            .map((p) => `${(p.col + 0.5).toFixed(2)},${(p.row + 0.5).toFixed(2)}`)
            .join(' ');
          const start = pts[0];
          const end = pts[pts.length - 1];
          const toPctX = (col: number) => `${((col + 0.5) / totalCols) * 100}%`;
          const toPctY = (row: number) => `${((row + 0.5) / totalRows) * 100}%`;

          return (
            <div
              aria-live="polite"
              data-testid={`terminal-highlight-${terminalId}`}
              className="pointer-events-none absolute inset-x-2 inset-y-1 z-10 overflow-hidden"
            >
              <svg
                data-testid={`terminal-highlight-path-${terminalId}`}
                viewBox={`0 0 ${totalCols} ${totalRows}`}
                preserveAspectRatio="none"
                className="h-full w-full overflow-visible"
              >
                <polyline
                  points={polyPoints}
                  fill="none"
                  stroke={palette.stroke}
                  strokeOpacity={0.28}
                  strokeWidth={8}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  vectorEffect="non-scaling-stroke"
                />
                <polyline
                  points={polyPoints}
                  fill="none"
                  stroke={palette.stroke}
                  strokeOpacity={0.95}
                  strokeWidth={2.75}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  vectorEffect="non-scaling-stroke"
                />
              </svg>
              <span
                style={{
                  left: toPctX(start.col),
                  top: toPctY(start.row),
                  backgroundColor: palette.stroke,
                  boxShadow: `0 0 8px ${palette.stroke}`,
                }}
                className="absolute h-2 w-2 -translate-x-1/2 -translate-y-1/2 rounded-full"
              />
              <span
                style={{
                  left: toPctX(end.col),
                  top: toPctY(end.row),
                  borderColor: palette.stroke,
                  boxShadow: `0 0 10px ${palette.stroke}`,
                }}
                className="absolute h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 bg-gray-950/70"
              />
              {highlight.label && (
                <span
                  style={{
                    left: toPctX(end.col),
                    top: toPctY(end.row),
                    backgroundColor: palette.badge,
                  }}
                  className={`absolute whitespace-nowrap rounded px-1.5 py-0.5 text-[10px] font-medium text-gray-950 shadow ${
                    end.row === 0
                      ? 'translate-y-2.5 -translate-x-1/2'
                      : '-translate-y-6 -translate-x-1/2'
                  }`}
                >
                  {highlight.label}
                </span>
              )}
            </div>
          );
        }

        return (
          <div
            aria-live="polite"
            data-testid={`terminal-highlight-${terminalId}`}
            className="pointer-events-none absolute inset-x-2 inset-y-1 z-10 overflow-hidden"
          >
            <div
              style={{
                top: `${(Math.min(highlight.row_start, totalRows - 1) / totalRows) * 100}%`,
                height: `${(Math.max(1, Math.min(highlight.row_end, totalRows - 1) - Math.min(highlight.row_start, totalRows - 1) + 1) / totalRows) * 100}%`,
                left:
                  highlight.col_start !== null && highlight.col_start !== undefined
                    ? `${(Math.min(highlight.col_start, totalCols - 1) / totalCols) * 100}%`
                    : '0%',
                width:
                  highlight.col_start !== null &&
                  highlight.col_start !== undefined &&
                  highlight.col_end !== null &&
                  highlight.col_end !== undefined
                    ? `${(Math.max(1, Math.min(highlight.col_end, totalCols - 1) - Math.min(highlight.col_start, totalCols - 1) + 1) / totalCols) * 100}%`
                    : '100%',
                borderColor: palette.border,
                backgroundColor: palette.bg,
                boxShadow: `0 0 12px ${palette.glow}`,
              }}
              className="absolute rounded border transition-all duration-150"
            >
              {highlight.label && (
                <span
                  style={{ backgroundColor: palette.badge }}
                  className="absolute -top-5 right-1 rounded px-1.5 py-0.5 text-[10px] font-medium text-gray-950 shadow"
                >
                  {highlight.label}
                </span>
              )}
            </div>
          </div>
        );
      })()}
      {isActive && isSelectedSurface && hudEvent && (
        <div
          aria-live="polite"
          data-testid={`terminal-agent-hud-${terminalId}`}
          className="pointer-events-none absolute bottom-2 right-3 z-20 flex items-center gap-1.5 rounded-md border border-blue-400/40 bg-gray-950/90 px-2.5 py-1 text-[11px] font-mono text-blue-200 shadow-lg backdrop-blur-sm"
        >
          <span className="inline-block h-1.5 w-1.5 rounded-full bg-blue-400" />
          <span className="text-gray-400">Agent →</span>
          <span className="font-semibold text-white">{hudEvent.summary}</span>
        </div>
      )}
      {isActive && !isSelectedSurface && (
        <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-center text-xs text-gray-400">
          <span>
            {activeSurface
              ? 'This terminal is displayed in the Artifact Pane.'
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
