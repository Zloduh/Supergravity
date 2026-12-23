import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  X,
  FileText,
  Code,
  RefreshCw,
  Copy,
  Check,
  Save,
  Folder,
  Eye,
  FileCode,
  Image,
  AlertCircle,
  AlertTriangle,
  GitCompare,
  Bot,
  Terminal,
  ExternalLink,
  Maximize2,
  Minimize2,
  Plus,
  Globe,
} from 'lucide-react';
import { useAppStore } from '../stores/appStore';
import { toggleAuxTerminal } from '../stores/terminalActions';
import { useConversationStore } from '../stores/conversationStore';
import {
  useTerminalStore,
  terminalOwnerKey,
  formatTerminalStatus,
  isTerminalAlive,
  filterTerminalsForConversation,
} from '../stores/terminalStore';
import { MarkdownRenderer } from './MarkdownRenderer';
import { DiffViewer } from './DiffViewer';
import { ArtifactList } from './ArtifactList';
import { TerminalViewport } from './TerminalViewport';
import { BrowserViewport } from './BrowserViewport';
import { InsertTerminalSelectionButton } from './InsertTerminalSelectionButton';
import { TerminalCoopControls } from './TerminalCoopControls';
import * as fsIpc from '../ipc/fs';
import * as agentIpc from '../ipc/agent';
import { formatTauriError, isTauri } from '../utils/tauri';
import { cn } from '../utils/cn';
import type { ArtifactInfo } from '../types/agent';

/** Narrowest the auxiliary pane may be dragged to. */
const MIN_PANE_WIDTH = 280;
/** Widest the pane may grow, as a fraction of the window width. */
const MAX_PANE_RATIO = 0.5;
/** Default width when no persisted width exists. */
const DEFAULT_PANE_WIDTH = 420;
/** Fallback ceiling when no window is available (SSR / first paint). */
const MAX_PANE_WIDTH_FALLBACK = 980;
const FILE_NAVIGATOR_WIDTH = 160;
const MIN_FILE_NAVIGATOR_WIDTH = 120;

const IMAGE_EXTS = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg']);

function mimeFor(name: string): string {
  const ext = name.split('.').pop()?.toLowerCase() ?? '';
  if (IMAGE_EXTS.has(ext)) return `image/${ext === 'svg' ? 'svg+xml' : ext}`;
  if (ext === 'pdf') return 'application/pdf';
  return 'application/octet-stream';
}

function TerminalTabDot({
  status,
}: {
  status: ReturnType<typeof formatTerminalStatus>;
}) {
  const dotClass =
    status.kind === 'starting'
      ? 'bg-amber-400 animate-pulse'
      : status.kind === 'running'
        ? 'bg-emerald-400'
        : status.kind === 'exited'
          ? status.exitCode === 0
            ? 'bg-gray-400'
            : 'bg-red-500'
          : 'bg-gray-600';

  return (
    <span
      className={cn('inline-block w-2 h-2 rounded-full flex-shrink-0', dotClass)}
      title={status.label}
      aria-label={`Terminal status: ${status.label}`}
    />
  );
}

function HeadlessTerminalFallback({
  activeTerminalId,
  activeAlive,
  onSend,
}: {
  activeTerminalId: string | null;
  activeAlive: boolean;
  onSend: (terminalId: string, data: string) => Promise<void>;
}) {
  const outputText = useTerminalStore((s) =>
    activeTerminalId ? s.output.get(activeTerminalId) || '' : ''
  );
  const [fallbackInput, setFallbackInput] = useState<string>('');

  const handleFallbackSend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeTerminalId) return;
    await onSend(activeTerminalId, fallbackInput + '\r');
    setFallbackInput('');
  };

  return (
    <div className="flex flex-col h-full p-2 gap-2">
      <pre
        data-testid="terminal-fallback-output"
        className="flex-1 overflow-y-auto font-mono text-xs text-gray-200 whitespace-pre-wrap select-text"
      >
        {outputText}
      </pre>
      <form onSubmit={handleFallbackSend} className="flex gap-2">
        <input
          value={fallbackInput}
          onChange={(e) => setFallbackInput(e.target.value)}
          disabled={!activeTerminalId || !activeAlive}
          placeholder={activeAlive ? 'Type command...' : 'Terminal exited'}
          className="flex-1 px-2.5 py-1 bg-gray-900 border border-gray-700 rounded text-xs text-white font-mono focus:outline-none focus:border-blue-500"
        />
        <button
          type="submit"
          disabled={!activeTerminalId || !activeAlive}
          className="px-3 py-1 bg-blue-600 hover:bg-blue-500 disabled:opacity-50 text-white text-xs rounded"
        >
          Send
        </button>
      </form>
    </div>
  );
}

export function ArtifactPane() {
  const {
    artifactPaneOpen,
    setArtifactPaneOpen,
    artifactPaneTab: tab,
    setArtifactPaneTab: setTab,
    activeArtifact,
    setActiveArtifact,
    clearActiveArtifact,
    artifacts,
    fetchArtifacts,
    activeWorkspace,
    config,
    workspaceFiles,
    workspaceFilesLoading,
    fetchWorkspaceFiles,
  } = useAppStore();
  const { activeConversationId, activeConversation, setActiveConversation } =
    useConversationStore();

  const terminals = useTerminalStore((s) => s.terminals);
  const terminalOwners = useTerminalStore((s) => s.terminalOwners);
  const activeTerminalId = useTerminalStore((s) => s.activeTerminalId);
  const activeTerminalByConversation = useTerminalStore((s) => s.activeTerminalByConversation);
  const writeToTerminal = useTerminalStore((s) => s.writeToTerminal);
  const killTerminal = useTerminalStore((s) => s.killTerminal);
  const selectTerminal = useTerminalStore((s) => s.selectTerminal);
  const setActiveSurface = useTerminalStore((s) => s.setActiveSurface);
  const spawnTerminal = useTerminalStore((s) => s.spawnTerminal);
  const savedTerminalId = activeTerminalByConversation[terminalOwnerKey(activeConversationId)];
  const visibleTerminals = useMemo(
    () =>
      filterTerminalsForConversation(
        terminals,
        terminalOwners,
        activeConversationId,
        savedTerminalId
      ),
    [terminals, terminalOwners, activeConversationId, savedTerminalId]
  );

  const projects = config.workspace?.projects || [];
  const convProject = activeConversation
    ? projects.find((p) => p.id === activeConversation.project_id) || null
    : projects.find((p) => p.id === config.workspace?.active_project_id) || null;
  const effectiveWorkspace = activeConversation
    ? activeConversation.workspace_path || convProject?.folders?.[0]?.path || null
    : convProject?.folders?.[0]?.path || (activeWorkspace !== '.' ? activeWorkspace : null);

  const [browsingDir, setBrowsingDir] = useState<string | null>(null);
  const [viewMode, setViewMode] = useState<'rendered' | 'source'>('rendered');
  const [copied, setCopied] = useState(false);
  const [saving, setSaving] = useState(false);
  const [paneError, setPaneError] = useState<string | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  const [headlessFallback, setHeadlessFallback] = useState<boolean>(false);
  const [widgetModalOpen, setWidgetModalOpen] = useState<boolean>(false);
  const handleTerminalFallback = useCallback(() => setHeadlessFallback(true), []);
  const [paneWidth, setPaneWidth] = useState<number>(() => {
    if (typeof window === 'undefined') return DEFAULT_PANE_WIDTH;
    const saved = Number(window.localStorage.getItem('supergravity.artifactPaneWidth'));
    return Number.isFinite(saved) && saved >= MIN_PANE_WIDTH ? saved : DEFAULT_PANE_WIDTH;
  });

  const clampPaneWidth = (w: number) => {
    const maxW =
      typeof window !== 'undefined'
        ? Math.max(MIN_PANE_WIDTH, Math.floor(window.innerWidth * MAX_PANE_RATIO))
        : MAX_PANE_WIDTH_FALLBACK;
    return Math.max(MIN_PANE_WIDTH, Math.min(maxW, w));
  };

  const persistPaneWidth = (w: number) => {
    setPaneWidth(w);
    try {
      window.localStorage.setItem('supergravity.artifactPaneWidth', String(w));
    } catch {
      // ignore storage errors
    }
  };

  /** Double-click the resize handle: snap the pane to half the window width. */
  const snapToHalfWidth = () => {
    if (typeof window === 'undefined') return;
    persistPaneWidth(clampPaneWidth(Math.floor(window.innerWidth * MAX_PANE_RATIO)));
  };

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = clampPaneWidth(paneWidth);
    const onMove = (ev: MouseEvent) => {
      persistPaneWidth(clampPaneWidth(startW + (startX - ev.clientX)));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const openFileGenRef = useRef(0);
  useEffect(() => {
    openFileGenRef.current += 1;
    setBrowsingDir(null);
    clearActiveArtifact();
  }, [effectiveWorkspace, activeConversationId, clearActiveArtifact]);

  // Keep the pane within the half-window ceiling when the window is resized,
  // so a pane widened on a large monitor does not overflow a smaller one.
  useEffect(() => {
    if (typeof window === 'undefined') return;
    const onWindowResize = () => {
      setPaneWidth((current) => clampPaneWidth(current));
    };
    window.addEventListener('resize', onWindowResize);
    return () => window.removeEventListener('resize', onWindowResize);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (artifactPaneOpen && tab === 'terminal') {
      setActiveSurface('artifact');
    } else if (useTerminalStore.getState().activeSurface === 'artifact') {
      setActiveSurface(null);
    }
  }, [artifactPaneOpen, tab, setActiveSurface]);

  const fallbackTerminalId =
    (savedTerminalId && visibleTerminals.some((t) => t.id === savedTerminalId)
      ? savedTerminalId
      : null) ??
    (visibleTerminals.some((terminal) => terminal.id === activeTerminalId)
      ? activeTerminalId
      : visibleTerminals[0]?.id ?? null);

  useEffect(() => {
    if (
      !artifactPaneOpen ||
      tab !== 'terminal' ||
      fallbackTerminalId === activeTerminalId
    ) {
      return;
    }
    selectTerminal(fallbackTerminalId, activeConversationId);
  }, [artifactPaneOpen, tab, activeTerminalId, fallbackTerminalId, activeConversationId, selectTerminal]);

  useEffect(() => {
    if (!artifactPaneOpen) return;
    if (activeConversationId) {
      fetchArtifacts(activeConversationId);
    }
    const targetDir = browsingDir || effectiveWorkspace;
    if (targetDir) {
      fetchWorkspaceFiles(targetDir, false);
    } else {
      useAppStore.setState({ workspaceFiles: [], workspaceFilesLoading: false });
    }
  }, [
    artifactPaneOpen,
    activeConversationId,
    effectiveWorkspace,
    browsingDir,
    activeConversation?.messages.length,
    activeConversation?.files_changed?.length,
    fetchArtifacts,
    fetchWorkspaceFiles,
  ]);

  const lastArtifactStampRef = useRef<Record<string, string>>({});

  // Auto-select the first artifact when artifacts populate, and auto-refresh the active artifact when updated on disk
  useEffect(() => {
    if (!artifactPaneOpen || tab !== 'artifacts' || artifacts.length === 0) return;
    if (!activeArtifact) {
      const first = artifacts[0];
      lastArtifactStampRef.current[first.name] = `${first.path}:${first.updated_at}`;
      void openFile(first.path, first.name);
      return;
    }
    const matching = artifacts.find(
      (a) => a.path === activeArtifact.path || a.name === activeArtifact.title
    );
    if (matching) {
      const stamp = `${matching.path}:${matching.updated_at}`;
      if (lastArtifactStampRef.current[matching.name] !== stamp) {
        lastArtifactStampRef.current[matching.name] = stamp;
        void openFile(matching.path, matching.name);
      }
    }
  }, [artifactPaneOpen, tab, artifacts, activeArtifact]);

  if (!artifactPaneOpen) return null;

  const filesChanged = activeConversation?.files_changed || [];
  const subagents = activeConversation?.subagents || [];
  const bgTasks = activeConversation?.background_tasks || [];
  const activeTerminal = visibleTerminals.find((t) => t.id === activeTerminalId) || null;

  const openFile = async (path: string, name: string) => {
    const gen = ++openFileGenRef.current;
    setPaneError(null);
    if (!isTauri()) {
      setActiveArtifact({
        title: name,
        path,
        content: `# ${name}\n\nPreviewing \`${path}\``,
        language: name.endsWith('.md') ? 'markdown' : 'text',
      });
      return;
    }
    try {
      const res = await fsIpc.readFile({ path });
      if (gen !== openFileGenRef.current) return;
      const mime = mimeFor(name);
      setActiveArtifact({
        title: name,
        path,
        content: res.is_binary ? `[Binary file (${res.size} bytes)]` : res.content,
        language: name.endsWith('.md') ? 'markdown' : 'text',
        content_base64: res.content_base64,
        is_binary: res.is_binary,
        mime,
      });
    } catch (e) {
      if (gen !== openFileGenRef.current) return;
      setPaneError(formatTauriError(e));
    }
  };

  const handleCopy = () => {
    if (!activeArtifact) return;
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(activeArtifact.content).catch(() => {});
    }
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };

  const handleSave = async () => {
    if (!activeArtifact) return;
    setPaneError(null);
    setSaving(true);
    try {
      const targetPath =
        activeArtifact.path ||
        `${activeWorkspace === '.' ? '' : activeWorkspace + '/'}${activeArtifact.title || 'artifact.md'}`;
      if (isTauri()) {
        await fsIpc.writeFile({
          path: targetPath,
          content: activeArtifact.content,
          create_dirs: true,
        });
      }
      if (activeConversationId) {
        await fetchArtifacts(activeConversationId);
      }
    } catch (e) {
      setPaneError(formatTauriError(e));
    } finally {
      setSaving(false);
    }
  };

  const handleRefresh = () => {
    setPaneError(null);
    setListError(null);
    if (activeConversationId) {
      fetchArtifacts(activeConversationId);
    }
    const targetDir = browsingDir || effectiveWorkspace;
    if (targetDir) {
      fetchWorkspaceFiles(targetDir, false);
    }
  };

  const handleTrashArtifact = async (artifact: ArtifactInfo) => {
    if (!activeConversationId) return;
    setListError(null);
    try {
      await agentIpc.moveArtifactToTrash(activeConversationId, artifact.path);
      if (activeConversationId) {
        await fetchArtifacts(activeConversationId);
      }
    } catch (err) {
      setListError(formatTauriError(err));
    }
  };

  const handleRestoreArtifact = async (artifact: ArtifactInfo) => {
    if (!activeConversationId) return;
    setListError(null);
    try {
      await agentIpc.restoreArtifact(activeConversationId, artifact.path);
      if (activeConversationId) {
        await fetchArtifacts(activeConversationId);
      }
    } catch (err) {
      setListError(formatTauriError(err));
    }
  };

  const handleEmptyTrash = async () => {
    if (!activeConversationId) return;
    setListError(null);
    try {
      await agentIpc.emptyTrash(activeConversationId);
      if (activeConversationId) {
        await fetchArtifacts(activeConversationId);
      }
    } catch (err) {
      setListError(formatTauriError(err));
    }
  };

  const isMarkdown =
    activeArtifact?.title.toLowerCase().endsWith('.md') ||
    activeArtifact?.language === 'markdown';
  const isHtmlWidget =
    activeArtifact?.title.toLowerCase().endsWith('.html') ||
    activeArtifact?.language === 'html-widget';

  const showWorkspaceNavigator = tab === 'files';
  const effectiveWidth = clampPaneWidth(paneWidth);

  return (
    <aside
      aria-label="Artifact and Files Pane"
      style={{ width: `${effectiveWidth}px` }}
      className="relative flex-shrink-0 border-l border-gray-800/80 bg-[#0d121c] flex flex-col h-full min-w-[280px] max-w-[50vw]"
    >
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize Auxiliary Pane"
        title="Drag to resize (double-click to snap to half the window)"
        onMouseDown={startResize}
        onDoubleClick={snapToHalfWidth}
        className="absolute left-0 top-0 bottom-0 w-1.5 -ml-0.5 cursor-col-resize hover:bg-blue-500/50 active:bg-blue-500/70 transition-colors z-30"
      />
      {/* Header */}
      <div className="flex items-center justify-between px-3.5 py-2.5 border-b border-gray-800/80 gap-2 animate-fade-in">
        <div className="flex items-center gap-2 min-w-0">
          <FileText className="w-4 h-4 text-blue-400 flex-shrink-0 animate-pulse-subtle" />
          <span className="text-xs font-semibold text-white truncate">
            {activeArtifact ? activeArtifact.title : 'Auxiliary Pane'}
          </span>
        </div>
        <div className="flex items-center gap-1 flex-shrink-0">
          {activeArtifact && (tab === 'artifacts' || tab === 'files') && (
            <>
              <button
                type="button"
                onClick={() => setViewMode(viewMode === 'rendered' ? 'source' : 'rendered')}
                className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors"
                aria-label={viewMode === 'rendered' ? 'View raw source' : 'View rendered preview'}
                title={viewMode === 'rendered' ? 'View source' : 'View rendered'}
              >
                {viewMode === 'rendered' ? (
                  <FileCode className="w-3.5 h-3.5" />
                ) : (
                  <Eye className="w-3.5 h-3.5" />
                )}
              </button>
              <button
                type="button"
                onClick={handleCopy}
                className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors"
                aria-label="Copy artifact content"
                title="Copy content"
              >
                {copied ? (
                  <Check className="w-3.5 h-3.5 text-emerald-400" />
                ) : (
                  <Copy className="w-3.5 h-3.5" />
                )}
              </button>
              <button
                type="button"
                onClick={handleSave}
                disabled={saving}
                className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors"
                aria-label="Save artifact"
                title="Save to disk"
              >
                <Save className="w-3.5 h-3.5" />
              </button>
            </>
          )}
          <button
            type="button"
            onClick={() => {
              const next =
                effectiveWidth >= 600
                  ? clampPaneWidth(DEFAULT_PANE_WIDTH)
                  : clampPaneWidth(Math.floor((typeof window !== 'undefined' ? window.innerWidth : 1440) * 0.75));
              persistPaneWidth(next);
            }}
            className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors"
            aria-label={effectiveWidth >= 600 ? 'Restore pane width' : 'Widen pane'}
            title={effectiveWidth >= 600 ? 'Restore width' : 'Widen pane'}
          >
            {effectiveWidth >= 600 ? (
              <Minimize2 className="w-3.5 h-3.5" />
            ) : (
              <Maximize2 className="w-3.5 h-3.5" />
            )}
          </button>
          {isHtmlWidget && (
            <button
              type="button"
              onClick={() => setWidgetModalOpen(true)}
              className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors"
              aria-label="Open widget in full-height modal"
              title="Maximize widget"
            >
              <Maximize2 className="w-3.5 h-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={handleRefresh}
            className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors"
            aria-label="Refresh artifacts"
            title="Refresh artifacts & files"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setArtifactPaneOpen(false)}
            className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors"
            aria-label="Close pane"
            title="Close pane"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* 6-Tab Auxiliary Navigation */}
      <div className="flex items-center border-b border-gray-800/80 px-2 bg-gray-950/40 text-[11px] overflow-x-auto">
        <button
          type="button"
          onClick={() => setTab('artifacts')}
          className={cn(
            'py-2 px-2 font-medium border-b-2 whitespace-nowrap transition-colors animate-fade-in',
            tab === 'artifacts'
              ? 'border-blue-500 text-white'
              : 'border-transparent text-gray-400 hover:text-gray-200'
          )}
        >
          Artifacts ({artifacts.length})
        </button>
        <button
          type="button"
          onClick={() => setTab('changes')}
          className={cn(
            'py-2 px-2 font-medium border-b-2 whitespace-nowrap transition-colors animate-fade-in',
            tab === 'changes'
              ? 'border-blue-500 text-white'
              : 'border-transparent text-gray-400 hover:text-gray-200'
          )}
        >
          Diffs ({filesChanged.length})
        </button>
        <button
          type="button"
          onClick={() => setTab('subagents')}
          className={cn(
            'py-2 px-2 font-medium border-b-2 whitespace-nowrap transition-colors animate-fade-in',
            tab === 'subagents'
              ? 'border-blue-500 text-white'
              : 'border-transparent text-gray-400 hover:text-gray-200'
          )}
        >
          Subagents ({subagents.length})
        </button>
        <button
          type="button"
          onClick={() => setTab('tasks')}
          className={cn(
            'py-2 px-2 font-medium border-b-2 whitespace-nowrap transition-colors animate-fade-in',
            tab === 'tasks'
              ? 'border-blue-500 text-white'
              : 'border-transparent text-gray-400 hover:text-gray-200'
          )}
        >
          Tasks ({bgTasks.length})
        </button>
        <button
          type="button"
          onClick={() => {
            setTab('terminal');
            setActiveSurface('artifact');
          }}
          className={cn(
            'py-2 px-2 font-medium border-b-2 whitespace-nowrap transition-colors animate-fade-in',
            tab === 'terminal'
              ? 'border-blue-500 text-white'
              : 'border-transparent text-gray-400 hover:text-gray-200'
          )}
        >
          Terminal ({visibleTerminals.length})
        </button>
        <button
          type="button"
          onClick={() => setTab('files')}
          className={cn(
            'py-2 px-2 font-medium border-b-2 whitespace-nowrap transition-colors animate-fade-in',
            tab === 'files'
              ? 'border-blue-500 text-white'
              : 'border-transparent text-gray-400 hover:text-gray-200'
          )}
        >
          Workspace Files ({workspaceFiles.length})
        </button>
        <button
          type="button"
          onClick={() => setTab('browser')}
          className={cn(
            'py-2 px-2 font-medium border-b-2 whitespace-nowrap transition-colors animate-fade-in flex items-center gap-1',
            tab === 'browser'
              ? 'border-blue-500 text-white'
              : 'border-transparent text-gray-400 hover:text-gray-200'
          )}
        >
          <Globe className="w-3 h-3" />
          Browser
        </button>
      </div>

      {/* Error Banner */}
      {paneError && (
        <div className="px-3 py-2 bg-red-950/50 border-b border-red-500/30 flex items-center justify-between gap-2 text-xs text-red-300">
          <span className="flex items-center gap-1.5 truncate">
            <AlertCircle className="w-3.5 h-3.5 text-red-400 flex-shrink-0" />
            <span className="truncate">{paneError}</span>
          </span>
          <button
            type="button"
            onClick={() => setPaneError(null)}
            className="text-red-300 hover:text-white"
            aria-label="Dismiss artifact error"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {listError && (
        <div className="px-3 py-2 bg-red-950/50 border-b border-red-500/30 flex items-center justify-between gap-2 text-xs text-red-300">
          <span className="flex items-center gap-1.5 truncate">
            <AlertTriangle className="w-3 h-3 text-red-400 flex-shrink-0" />
            <span className="truncate">{listError}</span>
          </span>
          <button
            type="button"
            onClick={() => setListError(null)}
            className="text-red-300 hover:text-white"
            aria-label="Dismiss artifact list error"
          >
            <X className="w-3 h-3" />
          </button>
        </div>
      )}

      <div className="flex flex-1 min-h-0 min-w-0">
        {/* Left column: artifact list (artifacts tab) or workspace navigator (files tab) */}
        <div
          className={cn(
            'min-h-0 overflow-y-auto border-r border-gray-800/80 bg-gray-950/30 p-2 space-y-0.5 animate-fade-in',
            tab === 'artifacts' ? 'w-80 shrink-0' : `w-[${FILE_NAVIGATOR_WIDTH}px] min-w-[${MIN_FILE_NAVIGATOR_WIDTH}px]`
          )}
        >
          {tab === 'artifacts' ? (
            <ArtifactList
              artifacts={artifacts}
              conversationId={activeConversationId || ''}
              onOpen={(artifact) => {
                void openFile(artifact.path, artifact.name);
              }}
              onTrash={handleTrashArtifact}
              onRestore={handleRestoreArtifact}
              onEmptyTrash={handleEmptyTrash}
            />
          ) : showWorkspaceNavigator ? (
            <nav aria-label="Workspace file navigator">
              <div className="flex items-center justify-between px-2 py-0.5 text-[10px] text-gray-500">
                <span
                  className="truncate font-mono"
                  title={browsingDir || effectiveWorkspace || 'Standalone brain'}
                >
                  {browsingDir || effectiveWorkspace || 'Standalone conversation (no project folder)'}
                </span>
                {browsingDir && (
                  <button
                    type="button"
                    onClick={() => setBrowsingDir(null)}
                    className="text-blue-400 hover:text-blue-300 ml-2 flex-shrink-0"
                  >
                    Root
                  </button>
                )}
              </div>
              {workspaceFilesLoading ? (
                <p className="text-xs text-gray-500 px-2 py-1 animate-fade-in">Loading workspace files…</p>
              ) : workspaceFiles.length === 0 ? (
                <p className="text-xs text-gray-500 px-2 py-1 animate-fade-in">
                  {browsingDir || effectiveWorkspace
                    ? `No files listed in ${browsingDir || effectiveWorkspace}`
                    : 'No workspace folder attached. Move this conversation into a project to browse project files.'}
                </p>
              ) : (
                workspaceFiles.map((entry, idx) => (
                  <button
                    key={entry.path}
                    type="button"
                    onClick={() => {
                      if (entry.is_dir) {
                        setBrowsingDir(entry.path);
                      } else {
                        openFile(entry.path, entry.name);
                      }
                    }}
                    className={cn(
                      'w-full flex items-center gap-2 px-2 py-1 rounded text-xs text-left transition-colors animate-fade-in',
                      activeArtifact?.path === entry.path
                        ? 'bg-blue-600/20 text-blue-300'
                        : 'text-gray-300 hover:bg-gray-800/70'
                    )}
                    style={{ animationDelay: `${idx * 20}ms` }}
                  >
                    {entry.is_dir ? (
                      <Folder className="w-3.5 h-3.5 text-amber-400 flex-shrink-0 animate-pulse-subtle" />
                    ) : (
                      <FileText className="w-3.5 h-3.5 text-gray-400 flex-shrink-0" />
                    )}
                    <span className="truncate flex-1">{entry.name}</span>
                  </button>
                ))
              )}
            </nav>
          ) : null}
        </div>

        {/* Right column: preview pane */}
        <div
          className={cn(
            'flex-1 min-w-0 min-h-0 select-text',
            tab === 'browser' || tab === 'terminal'
              ? 'overflow-hidden p-2 flex flex-col'
              : 'overflow-y-auto p-3.5 space-y-3'
          )}
        >
        {tab === 'changes' &&
          (filesChanged.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
              <GitCompare className="w-9 h-9 mb-2.5 opacity-40 animate-pulse-subtle" />
              <p className="text-sm font-medium text-gray-400">No files modified yet</p>
              <p className="text-xs mt-1">
                Every file written or edited by the agent is snapshotted here with red/green diffs
                and one-click revert.
              </p>
            </div>
          ) : (
            filesChanged.map((change, idx) => (
              <DiffViewer key={change.path} change={change} style={{ animationDelay: `${idx * 40}ms` }} />
            ))
          ))}

        {tab === 'subagents' &&
          (subagents.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
              <Bot className="w-9 h-9 mb-2.5 opacity-40 animate-pulse-subtle" />
              <p className="text-sm font-medium text-gray-400">No subagents spawned</p>
              <p className="text-xs mt-1">
                Child agents invoked via <code>invoke_subagent</code> or <code>/teamwork</code>{' '}
                appear here with live status and transcript links.
              </p>
            </div>
          ) : (
            subagents.map((sa, idx) => (
              <div
                key={sa.conversation_id}
                className="p-3 rounded-xl border border-gray-800 bg-gray-900/60 space-y-2 text-xs animate-fade-in"
                style={{ animationDelay: `${idx * 40}ms` }}
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <Bot className="w-4 h-4 text-purple-400 flex-shrink-0 animate-pulse-subtle" />
                    <span className="font-semibold text-white truncate">{sa.role}</span>
                  </div>
                  <span
                    className={cn(
                      'px-2 py-0.5 rounded text-[10px] font-medium uppercase',
                      sa.status === 'running'
                        ? 'bg-blue-500/20 text-blue-300'
                        : 'bg-emerald-500/20 text-emerald-300'
                    )}
                  >
                    {sa.status}
                  </span>
                </div>
                <div className="text-[11px] text-gray-400 flex items-center justify-between">
                  <span>Type: {sa.type_name}</span>
                  <button
                    type="button"
                    onClick={() => setActiveConversation(sa.conversation_id)}
                    className="flex items-center gap-1 text-blue-400 hover:text-blue-300"
                  >
                    <span>Inspect Transcript</span>
                    <ExternalLink className="w-3 h-3" />
                  </button>
                </div>
              </div>
            ))
          ))}

        {tab === 'tasks' &&
          (bgTasks.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
              <Terminal className="w-9 h-9 mb-2.5 opacity-40 animate-pulse-subtle" />
              <p className="text-sm font-medium text-gray-400">No background tasks</p>
              <p className="text-xs mt-1">
                Long-running shell commands, daemons, and dev servers started by the agent appear
                here.
              </p>
              <button
                type="button"
                onClick={toggleAuxTerminal}
                className="mt-3 px-3 py-1.5 rounded-lg bg-gray-800 hover:bg-gray-700 text-xs text-gray-200"
              >
                Open Terminal
              </button>
            </div>
          ) : (
            bgTasks.map((t, idx) => (
              <div
                key={t.task_id}
                className="p-3 rounded-xl border border-gray-800 bg-gray-900/60 space-y-2 text-xs animate-fade-in"
                style={{ animationDelay: `${idx * 40}ms` }}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-mono text-gray-200 truncate">{t.command}</span>
                  <span
                    className={cn(
                      'px-2 py-0.5 rounded text-[10px] font-medium uppercase',
                      t.status === 'running'
                        ? 'bg-amber-500/20 text-amber-300'
                        : 'bg-gray-800 text-gray-300'
                    )}
                  >
                    {t.status}
                    {t.exit_code !== undefined && t.exit_code !== null ? ` (${t.exit_code})` : ''}
                  </span>
                </div>
                <div className="text-[11px] text-gray-500 font-mono truncate">cwd: {t.cwd}</div>
                {t.output_preview && (
                  <pre className="p-2 rounded bg-gray-950 border border-gray-800 text-[11px] font-mono text-gray-300 max-h-32 overflow-auto whitespace-pre-wrap animate-fade-in">
                    {t.output_preview}
                  </pre>
                )}
              </div>
            ))
          ))}

        {tab === 'terminal' && (
          <div className="flex flex-col h-full min-h-0">
            {visibleTerminals.length === 0 ? (
              <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
                <Terminal className="w-9 h-9 mb-2.5 opacity-40 animate-pulse-subtle" />
                <p className="text-sm font-medium text-gray-400">No terminal sessions</p>
                <p className="text-xs mt-1">
                  Spawn a terminal to run commands, REPLs, or dev servers alongside your agent.
                </p>
                <button
                  type="button"
                  onClick={() => {
                    setActiveSurface('artifact');
                    void spawnTerminal(
                      undefined,
                      effectiveWorkspace || undefined,
                      undefined,
                      undefined,
                      activeConversationId
                    );
                  }}
                  className="mt-3 px-3 py-1.5 rounded-lg bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium transition-colors"
                >
                  Start Terminal
                </button>
              </div>
            ) : (
              <>
                {/* Terminal tabs within the pane */}
                <div className="flex items-center gap-1 px-1 py-1 border-b border-gray-800 bg-gray-900/50 overflow-x-auto flex-shrink-0 animate-fade-in">
                  {visibleTerminals.map((terminal) => {
                    const parsed = formatTerminalStatus(terminal.status);
                    const isSelected = activeTerminalId === terminal.id;
                    return (
                      <div
                        key={terminal.id}
                        onClick={() => {
                          setActiveSurface('artifact');
                          selectTerminal(terminal.id, activeConversationId);
                        }}
                        className={cn(
                          'flex items-center gap-2 px-2.5 py-1 rounded-md text-xs transition-colors cursor-pointer flex-shrink-0',
                          isSelected
                            ? 'bg-blue-600/20 text-blue-300 border border-blue-500/40'
                            : 'text-gray-400 hover:text-white hover:bg-gray-800 border border-transparent'
                        )}
                      >
                        <TerminalTabDot status={parsed} />
                        <span className="truncate max-w-[140px] font-mono">{terminal.shell}</span>
                        {(parsed.kind === 'exited' || parsed.kind === 'closed') && (
                          <span className="text-[10px] px-1 rounded bg-gray-800 text-gray-400">
                            {parsed.label}
                          </span>
                        )}
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            killTerminal(terminal.id);
                          }}
                          className="p-0.5 text-gray-500 hover:text-red-400 rounded hover:bg-red-500/20"
                          aria-label={`Close ${terminal.shell}`}
                          title="Kill terminal"
                        >
                          <X className="w-3 h-3" />
                        </button>
                      </div>
                    );
                  })}

                  <button
                    type="button"
                    onClick={() => {
                      setActiveSurface('artifact');
                      void spawnTerminal(
                        undefined,
                        effectiveWorkspace || undefined,
                        undefined,
                        undefined,
                        activeConversationId
                      );
                    }}
                    className="flex items-center gap-1 px-2 py-1 text-xs text-gray-400 hover:text-white hover:bg-gray-800 rounded transition-colors flex-shrink-0"
                    aria-label="New terminal"
                    title="Spawn new terminal in active workspace"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    <span>New</span>
                  </button>
                  <InsertTerminalSelectionButton terminalId={activeTerminalId} />
                  <TerminalCoopControls terminalId={activeTerminalId} />
                </div>

                {/* Terminal Viewport */}
                <div className="flex-1 min-h-0 overflow-hidden bg-[#0b0f17] relative">
                  {headlessFallback ? (
                    <HeadlessTerminalFallback
                      activeTerminalId={activeTerminalId}
                      activeAlive={activeTerminal ? isTerminalAlive(activeTerminal.status) : false}
                      onSend={writeToTerminal}
                    />
                  ) : (
                    visibleTerminals.map((terminal) => (
                      <TerminalViewport
                        key={terminal.id}
                        terminalId={terminal.id}
                        surface="artifact"
                        isActive={terminal.id === activeTerminalId}
                        onFallback={handleTerminalFallback}
                      />
                    ))
                  )}
                </div>
              </>
            )}
          </div>
        )}

        {tab === 'browser' && <BrowserViewport />}

        {tab === 'files' ? (
          activeArtifact ? (
            viewMode === 'rendered' && isHtmlWidget ? (
              <iframe
                title={activeArtifact.title}
                sandbox="allow-scripts"
                srcDoc={activeArtifact.content}
                className="w-full h-96 rounded-xl border border-gray-800 bg-white animate-fade-in"
              />
            ) : viewMode === 'rendered' && isMarkdown ? (
              <MarkdownRenderer content={activeArtifact.content} className="animate-fade-in" />
            ) : (
              <pre className="text-xs font-mono text-gray-200 whitespace-pre-wrap bg-gray-950 p-3 rounded-lg border border-gray-800 overflow-x-auto animate-fade-in">
                {activeArtifact.content}
              </pre>
            )
          ) : (
            <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
              <Code className="w-10 h-10 mb-3 opacity-40 animate-pulse-subtle" />
              <p className="text-sm font-medium text-gray-400">No artifact selected</p>
              <p className="text-xs mt-1">
                Plans, tool outputs, diffs, and workspace files for the active conversation appear
                here.
              </p>
            </div>
          ))
        : tab === 'artifacts' ? (
          activeArtifact ? (
            activeArtifact.is_binary && activeArtifact.content_base64 ? (
              <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
                <Image className="w-12 h-12 mb-3 opacity-40 animate-pulse-subtle" />
                <p className="text-sm font-medium text-gray-400">{activeArtifact.title}</p>
                <p className="text-xs mt-1 text-gray-500">
                  {activeArtifact.mime ?? 'application/octet-stream'} ·{' '}
                  {activeArtifact.content_base64.length} bytes
                </p>
                {activeArtifact.mime?.startsWith('image/') ? (
                  <img
                    src={`data:${activeArtifact.mime};base64,${activeArtifact.content_base64}`}
                    alt={activeArtifact.title}
                    className="max-w-full max-h-[60vh] rounded-xl border border-gray-800 bg-gray-950 animate-fade-in"
                  />
                ) : activeArtifact.mime === 'application/pdf' ? (
                  <embed
                    src={`data:${activeArtifact.mime};base64,${activeArtifact.content_base64}`}
                    type="application/pdf"
                    className="w-full h-[60vh] rounded-xl border border-gray-800 bg-white animate-fade-in"
                  />
                ) : (
                  <pre className="text-xs font-mono text-gray-200 whitespace-pre-wrap bg-gray-950 p-3 rounded-lg border border-gray-800 overflow-x-auto animate-fade-in">
                    {activeArtifact.content}
                  </pre>
                )}
              </div>
            ) : viewMode === 'rendered' && isHtmlWidget ? (
              <iframe
                title={activeArtifact.title}
                sandbox="allow-scripts"
                srcDoc={activeArtifact.content}
                className="w-full h-[60vh] rounded-xl border border-gray-800 bg-white animate-fade-in"
              />
            ) : viewMode === 'rendered' && isMarkdown ? (
              <MarkdownRenderer content={activeArtifact.content} className="animate-fade-in" />
            ) : (
              <pre className="text-xs font-mono text-gray-200 whitespace-pre-wrap bg-gray-950 p-3 rounded-lg border border-gray-800 overflow-x-auto animate-fade-in">
                {activeArtifact.content}
              </pre>
            )
          ) : (
            <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
              <Code className="w-10 h-10 mb-3 opacity-40 animate-pulse-subtle" />
              <p className="text-sm font-medium text-gray-400">No artifact selected</p>
              <p className="text-xs mt-1">
                Select an artifact from the list to preview it here.
              </p>
            </div>
          )
        ) : null}
      </div>
      </div>

      {/* Full-height HTML widget modal */}
      {widgetModalOpen && activeArtifact && isHtmlWidget && (
        <div
          className="fixed inset-0 z-50 flex flex-col bg-gray-950/95 backdrop-blur-sm animate-fade-in"
          role="dialog"
          aria-modal="true"
          aria-label="Widget preview"
        >
          <div className="flex items-center justify-between px-4 py-2 border-b border-gray-800 bg-gray-900/80 shrink-0">
            <span className="text-sm font-medium text-white truncate flex-1">
              {activeArtifact.title}
            </span>
            <button
              type="button"
              onClick={() => setWidgetModalOpen(false)}
              className="p-1.5 text-gray-400 hover:text-white hover:bg-gray-800 rounded"
              aria-label="Close widget modal"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
          <div className="flex-1 min-h-0 overflow-hidden">
            <iframe
              title={activeArtifact.title}
              sandbox="allow-scripts"
              srcDoc={activeArtifact.content}
              className="w-full h-full"
            />
          </div>
        </div>
      )}
    </aside>
  );
}
