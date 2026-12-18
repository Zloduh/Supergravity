import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  ExternalLink,
  Globe,
  Lock,
  MessageSquarePlus,
  PictureInPicture2,
  Plus,
  RefreshCw,
  Server,
  Terminal as TerminalIcon,
  X,
} from 'lucide-react';
import { open as shellOpen } from '@tauri-apps/plugin-shell';
import { useAppStore } from '../stores/appStore';
import { useConversationStore } from '../stores/conversationStore';
import {
  browserOwnerKey,
  filterBrowserSessionsForConversation,
  useBrowserStore,
} from '../stores/browserStore';
import * as browserIpc from '../ipc/browser';
import { formatTauriError, isTauri } from '../utils/tauri';
import { cn } from '../utils/cn';
import type { BrowserSession, LogicalBounds } from '../types/browser';

function ProtocolBadge({ url }: { url: string }) {
  const lower = url.toLowerCase();
  if (lower.startsWith('https://')) {
    return (
      <span title="HTTPS (Encrypted)">
        <Lock className="w-3.5 h-3.5 text-emerald-400 flex-shrink-0" />
      </span>
    );
  }
  if (
    lower.startsWith('http://localhost') ||
    lower.startsWith('http://127.0.0.1') ||
    lower.startsWith('http://[::1]')
  ) {
    return (
      <span title="Local development server">
        <Server className="w-3.5 h-3.5 text-blue-400 flex-shrink-0" />
      </span>
    );
  }
  if (lower.startsWith('http://')) {
    return (
      <span title="Insecure HTTP">
        <AlertTriangle className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" />
      </span>
    );
  }
  return <Globe className="w-3.5 h-3.5 text-gray-500 flex-shrink-0" />;
}

export function BrowserViewport() {
  const {
    artifactPaneOpen,
    artifactPaneTab,
    settingsOpen,
    commandPaletteOpen,
    projectModalOpen,
    composerDraft,
    setComposerDraft,
  } = useAppStore();
  const { activeConversationId } = useConversationStore();

  const sessions = useBrowserStore((s) => s.sessions);
  const sessionOwners = useBrowserStore((s) => s.sessionOwners);
  const activeSessionByConversation = useBrowserStore((s) => s.activeSessionByConversation);
  const consoleLogs = useBrowserStore((s) => s.consoleLogs);
  const agentActivityHud = useBrowserStore((s) => s.agentActivityHud);
  const browserError = useBrowserStore((s) => s.error);
  const initListeners = useBrowserStore((s) => s.initListeners);
  const openSession = useBrowserStore((s) => s.openSession);
  const navigate = useBrowserStore((s) => s.navigate);
  const goBack = useBrowserStore((s) => s.goBack);
  const goForward = useBrowserStore((s) => s.goForward);
  const reload = useBrowserStore((s) => s.reload);
  const setBounds = useBrowserStore((s) => s.setBounds);
  const setVisible = useBrowserStore((s) => s.setVisible);
  const closeSession = useBrowserStore((s) => s.closeSession);
  const selectSession = useBrowserStore((s) => s.selectSession);
  const fetchConsoleLogs = useBrowserStore((s) => s.fetchConsoleLogs);
  const clearError = useBrowserStore((s) => s.clearError);

  const visibleSessions = useMemo(
    () =>
      filterBrowserSessionsForConversation(
        sessions,
        sessionOwners,
        activeConversationId
      ),
    [sessions, sessionOwners, activeConversationId]
  );

  const ownerKey = browserOwnerKey(activeConversationId);
  const activeSessionId = activeSessionByConversation[ownerKey] ?? null;
  const activeSession: BrowserSession | null =
    visibleSessions.find((s) => s.id === activeSessionId) ??
    visibleSessions[0] ??
    null;

  const [inputUrl, setInputUrl] = useState(activeSession?.url || '');
  const [consoleOpen, setConsoleOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const rafRef = useRef<number | null>(null);
  const lastVisibleIdRef = useRef<string | null>(null);
  const lastBoundsRef = useRef<LogicalBounds | null>(null);

  const activeHud = activeSession ? agentActivityHud.get(activeSession.id) : undefined;

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    void initListeners().then((fn) => {
      cleanup = fn;
    });
    return () => {
      cleanup?.();
    };
  }, [initListeners]);

  useEffect(() => {
    setInputUrl(activeSession?.url || '');
  }, [activeSession?.id, activeSession?.url]);

  const shouldShowNativeView =
    isTauri() &&
    artifactPaneOpen &&
    artifactPaneTab === 'browser' &&
    !settingsOpen &&
    !commandPaletteOpen &&
    !projectModalOpen;

  const measureBounds = useCallback((): LogicalBounds | null => {
    const el = viewportRef.current;
    if (!el) return null;
    const rect = el.getBoundingClientRect();
    if (rect.width < 2 || rect.height < 2) return null;
    return {
      x: Math.round(rect.left),
      y: Math.round(rect.top),
      width: Math.round(rect.width),
      height: Math.round(rect.height),
    };
  }, []);

  // Sync native child webview visibility & active session switching
  useEffect(() => {
    if (!isTauri()) return;
    let cancelled = false;
    const targetId = shouldShowNativeView && activeSession ? activeSession.id : null;
    const prevId = lastVisibleIdRef.current;
    if (prevId && prevId !== targetId) {
      lastBoundsRef.current = null;
      void setVisible(prevId, false);
    }
    if (targetId) {
      const syncAndShow = async () => {
        const b = measureBounds();
        if (b) {
          lastBoundsRef.current = b;
          await setBounds(targetId, b);
        }
        if (!cancelled) {
          await setVisible(targetId, true);
        }
      };
      void syncAndShow();
    } else {
      lastBoundsRef.current = null;
    }
    lastVisibleIdRef.current = targetId;
    return () => {
      cancelled = true;
    };
  }, [shouldShowNativeView, activeSession?.id, measureBounds, setBounds, setVisible]);

  // Hide native child webview on unmount
  useEffect(() => {
    return () => {
      if (lastVisibleIdRef.current && isTauri()) {
        void setVisible(lastVisibleIdRef.current, false);
        lastVisibleIdRef.current = null;
        lastBoundsRef.current = null;
      }
    };
  }, [setVisible]);

  // ResizeObserver + layout/scroll sync for bounds synchronization
  useEffect(() => {
    if (!shouldShowNativeView || !activeSession) return;
    const el = viewportRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;

    const syncBounds = () => {
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
      rafRef.current = requestAnimationFrame(() => {
        rafRef.current = null;
        const b = measureBounds();
        if (!b) return;
        const prev = lastBoundsRef.current;
        if (
          prev &&
          prev.x === b.x &&
          prev.y === b.y &&
          prev.width === b.width &&
          prev.height === b.height
        ) {
          return;
        }
        lastBoundsRef.current = b;
        void setBounds(activeSession.id, b);
      });
    };

    const observer = new ResizeObserver(syncBounds);
    observer.observe(el);
    if (rootRef.current) observer.observe(rootRef.current);
    window.addEventListener('resize', syncBounds);
    window.addEventListener('scroll', syncBounds, true);
    syncBounds();

    return () => {
      observer.disconnect();
      window.removeEventListener('resize', syncBounds);
      window.removeEventListener('scroll', syncBounds, true);
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
    };
  }, [
    shouldShowNativeView,
    activeSession?.id,
    visibleSessions.length,
    Boolean(browserError),
    Boolean(activeHud),
    consoleOpen,
    measureBounds,
    setBounds,
  ]);

  // Refresh console logs periodically while Console drawer is open
  useEffect(() => {
    if (!consoleOpen || !activeSession || !isTauri()) return;
    void fetchConsoleLogs(activeSession.id);
    const timer = setInterval(() => {
      void fetchConsoleLogs(activeSession.id);
    }, 1500);
    return () => clearInterval(timer);
  }, [consoleOpen, activeSession?.id, fetchConsoleLogs]);

  const handleNavigateSubmit = async (raw: string) => {
    const target = raw.trim();
    if (!target) return;
    clearError();
    const bounds = measureBounds() ?? { x: 0, y: 0, width: 420, height: 600 };
    if (activeSession) {
      await navigate(activeSession.id, target);
    } else {
      await openSession({
        url: target,
        conversationId: activeConversationId,
        bounds,
        // Keep hidden until the tab strip mounts and useEffect syncs post-layout bounds.
        visible: isTauri() ? false : shouldShowNativeView,
      });
    }
  };

  const handleNewTab = async () => {
    clearError();
    const bounds = measureBounds() ?? { x: 0, y: 0, width: 420, height: 600 };
    await openSession({
      url: 'about:blank',
      conversationId: activeConversationId,
      bounds,
      visible: isTauri() && visibleSessions.length === 0 ? false : shouldShowNativeView,
    });
  };

  const handleOpenExternal = async () => {
    const url = activeSession?.url;
    if (!url || !/^https?:\/\//i.test(url)) {
      if (url) {
        useBrowserStore.setState({
          error: `Only http:// and https:// URLs can be opened externally (got "${url}").`,
        });
      }
      return;
    }
    try {
      if (isTauri()) {
        await shellOpen(url);
      } else {
        window.open(url, '_blank', 'noopener,noreferrer');
      }
    } catch (err) {
      useBrowserStore.setState({ error: formatTauriError(err) });
    }
  };

  const handlePopOut = async () => {
    const url = activeSession?.url;
    if (!url || !/^https?:\/\//i.test(url)) {
      if (url) {
        useBrowserStore.setState({
          error: `Only http:// and https:// URLs can be popped out (got "${url}").`,
        });
      }
      return;
    }
    try {
      if (isTauri()) {
        await browserIpc.browserPopOut(url);
      } else {
        window.open(url, '_blank', 'noopener,noreferrer');
      }
    } catch (err) {
      useBrowserStore.setState({ error: formatTauriError(err) });
    }
  };

  const activeLogs = activeSession ? consoleLogs.get(activeSession.id) || [] : [];
  const errorCount = activeLogs.filter((l) => l.level === 'error').length;

  const handleInsertLogsToChat = () => {
    if (activeLogs.length === 0) return;
    const formatted = activeLogs
      .slice(-30)
      .map((l) => `[${l.level}] ${l.message}${l.source ? ` (${l.source}:${l.line ?? ''})` : ''}`)
      .join('\n');
    const block = `Browser console (${activeSession?.url || 'page'}):\n\`\`\`\n${formatted}\n\`\`\``;
    setComposerDraft(composerDraft ? `${composerDraft}\n\n${block}` : block);
  };

  return (
    <div ref={rootRef} className="flex flex-col h-full min-h-0 overflow-hidden">
      {/* Multi-tab strip */}
      {visibleSessions.length > 0 && (
        <div className="flex-shrink-0 flex items-center gap-1 px-2 py-1.5 border-b border-gray-800/80 bg-gray-950/60 overflow-x-auto">
          {visibleSessions.map((session) => {
            const isSelected = activeSession?.id === session.id;
            return (
              <div
                key={session.id}
                onClick={() => selectSession(session.id, activeConversationId)}
                className={cn(
                  'flex items-center gap-1.5 px-2 py-1 rounded text-xs cursor-pointer flex-shrink-0 max-w-[170px]',
                  isSelected
                    ? 'bg-blue-600/20 text-blue-300 border border-blue-500/40'
                    : 'text-gray-400 hover:text-white hover:bg-gray-800 border border-transparent'
                )}
              >
                <span
                  className={cn(
                    'w-1.5 h-1.5 rounded-full flex-shrink-0',
                    session.is_loading ? 'bg-amber-400 animate-pulse' : 'bg-emerald-400'
                  )}
                />
                <span className="truncate">{session.title || session.url || 'New Tab'}</span>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    void closeSession(session.id);
                  }}
                  className="p-0.5 text-gray-500 hover:text-red-400 rounded"
                  aria-label="Close browser tab"
                >
                  <X className="w-3 h-3" />
                </button>
              </div>
            );
          })}
          <button
            type="button"
            onClick={() => void handleNewTab()}
            className="flex items-center gap-1 px-2 py-1 text-xs text-gray-400 hover:text-white hover:bg-gray-800 rounded flex-shrink-0"
            title="New browser tab"
            aria-label="New browser tab"
          >
            <Plus className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Navigation toolbar */}
      <form
        className="flex-shrink-0 flex items-center gap-1.5 px-2.5 py-2 border-b border-gray-800/80 bg-gray-950/40"
        onSubmit={(e) => {
          e.preventDefault();
          void handleNavigateSubmit(inputUrl);
        }}
      >
        <button
          type="button"
          onClick={() => activeSession && void goBack(activeSession.id)}
          disabled={!activeSession?.can_go_back}
          className="p-1 text-gray-400 hover:text-white disabled:opacity-30 rounded hover:bg-gray-800"
          title="Back"
          aria-label="Back"
        >
          <ArrowLeft className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => activeSession && void goForward(activeSession.id)}
          disabled={!activeSession?.can_go_forward}
          className="p-1 text-gray-400 hover:text-white disabled:opacity-30 rounded hover:bg-gray-800"
          title="Forward"
          aria-label="Forward"
        >
          <ArrowRight className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => activeSession && void reload(activeSession.id)}
          disabled={!activeSession}
          className="p-1 text-gray-400 hover:text-white disabled:opacity-30 rounded hover:bg-gray-800"
          title="Reload"
          aria-label="Reload"
        >
          <RefreshCw
            className={cn('w-3.5 h-3.5', activeSession?.is_loading && 'animate-spin')}
          />
        </button>

        <div className="flex-1 flex items-center gap-1.5 bg-gray-900 border border-gray-800 rounded px-2 py-1 focus-within:border-blue-500">
          <ProtocolBadge url={activeSession?.url || inputUrl} />
          <input
            type="text"
            value={inputUrl}
            onChange={(e) => setInputUrl(e.target.value)}
            placeholder="Enter URL (e.g. github.com or localhost:3000)..."
            className="flex-1 bg-transparent text-xs text-gray-200 placeholder-gray-600 focus:outline-none"
          />
        </div>

        <button
          type="submit"
          className="px-2 py-1 text-xs bg-blue-600 hover:bg-blue-500 text-white rounded transition-colors"
        >
          Go
        </button>
        <button
          type="button"
          onClick={() => setConsoleOpen((v) => !v)}
          disabled={!activeSession}
          className={cn(
            'flex items-center gap-1 px-2 py-1 text-xs rounded border transition-colors disabled:opacity-30',
            consoleOpen
              ? 'bg-gray-800 text-white border-gray-600'
              : 'text-gray-400 hover:text-white border-gray-800 hover:bg-gray-800'
          )}
          title="Toggle browser console"
        >
          <TerminalIcon className="w-3 h-3" />
          {errorCount > 0 && (
            <span className="px-1 rounded bg-red-500/20 text-red-300 text-[10px]">
              {errorCount}
            </span>
          )}
        </button>
        <button
          type="button"
          onClick={() => void handlePopOut()}
          disabled={!activeSession?.url}
          className="p-1 text-gray-400 hover:text-white disabled:opacity-30 rounded hover:bg-gray-800"
          title="Pop out to window"
          aria-label="Pop out to window"
        >
          <PictureInPicture2 className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => void handleOpenExternal()}
          disabled={!activeSession?.url}
          className="p-1 text-gray-400 hover:text-white disabled:opacity-30 rounded hover:bg-gray-800"
          title="Open in external browser"
          aria-label="Open in external browser"
        >
          <ExternalLink className="w-3.5 h-3.5" />
        </button>
      </form>

      {browserError && (
        <div className="flex-shrink-0 flex items-center justify-between px-3 py-1.5 bg-red-950/50 border-b border-red-800/60 text-xs text-red-300">
          <span className="truncate">{browserError}</span>
          <button
            type="button"
            onClick={clearError}
            className="text-red-400 hover:text-red-200 ml-2"
          >
            Dismiss
          </button>
        </div>
      )}

      {activeHud && (
        <div className="flex-shrink-0 flex items-center gap-2 px-3 py-1 bg-blue-950/60 border-b border-blue-800/50 text-[11px] text-blue-300">
          <span className="w-1.5 h-1.5 rounded-full bg-blue-400 animate-pulse" />
          <span className="font-medium">Agent {activeHud.action}:</span>
          <span className="truncate text-blue-200/80">{activeHud.detail}</span>
        </div>
      )}

      {/* Native child webview host container (or headless fallback in non-Tauri env) */}
      <div
        ref={viewportRef}
        data-testid="browser-viewport-host"
        className="flex-1 min-h-0 relative bg-gray-950"
      >
        {!activeSession ? (
          <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-6">
            <Globe className="w-10 h-10 mb-3 opacity-40" />
            <p className="text-sm font-medium text-gray-300">Embedded Browser</p>
            <p className="text-xs mt-1 max-w-xs text-gray-500">
              Enter any URL above (including localhost dev servers or sites that block iframes) or
              ask the agent with <code className="text-gray-300">/browser</code>.
            </p>
          </div>
        ) : !isTauri() ? (
          <div
            data-testid="browser-headless-fallback"
            className="flex flex-col items-center justify-center h-full text-center text-gray-400 px-6"
          >
            <Globe className="w-8 h-8 mb-2 text-blue-400 opacity-75" />
            <p className="text-xs font-mono text-gray-200">{activeSession.url}</p>
            <p className="text-[11px] text-gray-500 mt-1">
              Native child webview surface (preview mode)
            </p>
          </div>
        ) : !shouldShowNativeView ? (
          <div className="flex items-center justify-center h-full text-xs text-gray-500">
            Browser paused while overlay is open
          </div>
        ) : null}
      </div>

      {/* Collapsible Console Drawer */}
      {consoleOpen && activeSession && (
        <div className="flex-shrink-0 h-44 border-t border-gray-800 bg-gray-950 flex flex-col">
          <div className="flex items-center justify-between px-3 py-1 border-b border-gray-800/80 text-[11px] text-gray-400">
            <span>Console ({activeLogs.length})</span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={handleInsertLogsToChat}
                disabled={activeLogs.length === 0}
                className="flex items-center gap-1 px-1.5 py-0.5 rounded bg-gray-800 hover:bg-gray-700 text-gray-200 disabled:opacity-40"
              >
                <MessageSquarePlus className="w-3 h-3" />
                <span>Insert into Chat</span>
              </button>
              <button
                type="button"
                onClick={() => void fetchConsoleLogs(activeSession.id)}
                className="px-1.5 py-0.5 rounded hover:bg-gray-800 text-gray-400 hover:text-white"
              >
                Refresh
              </button>
            </div>
          </div>
          <div className="flex-1 overflow-y-auto p-2 font-mono text-[11px] space-y-1">
            {activeLogs.length === 0 ? (
              <p className="text-gray-600">No console messages captured yet.</p>
            ) : (
              activeLogs.map((entry, idx) => (
                <div
                  key={`${entry.timestamp}-${idx}`}
                  className={cn(
                    'whitespace-pre-wrap break-words',
                    entry.level === 'error'
                      ? 'text-red-400'
                      : entry.level === 'warn'
                        ? 'text-amber-300'
                        : 'text-gray-300'
                  )}
                >
                  <span className="text-gray-600 mr-1.5">[{entry.level}]</span>
                  {entry.message}
                </div>
              ))
            )}
          </div>
        </div>
      )}
    </div>
  );
}
