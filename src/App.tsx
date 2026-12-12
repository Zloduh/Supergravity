import { useEffect, useState } from 'react';
import { Sidebar } from './components/Sidebar';
import { MainContent } from './components/MainContent';
import { TerminalDrawer } from './components/TerminalDrawer';
import { TerminalViewportManager } from './components/TerminalViewport';
import { CommandPalette } from './components/CommandPalette';
import { ArtifactPane } from './components/ArtifactPane';
import { SettingsModal } from './components/SettingsModal';
import { ProjectModal } from './components/ProjectModal';
import { useAppStore } from './stores/appStore';
import {
  filterPendingForConversation,
  useConversationStore,
} from './stores/conversationStore';
import { useTerminalStore } from './stores/terminalStore';
import { useKeyboardShortcuts } from './hooks/useKeyboardShortcuts';
import { safeListen } from './utils/tauri';
import { buildApprovalShortcuts } from './utils/approvalShortcuts';

function App() {
  const [initialized, setInitialized] = useState(false);
  const {
    sidebarOpen,
    terminalOpen,
    commandPaletteOpen,
    theme,
    config,
    settingsOpen,
    activeWorkspace,
    setSidebarOpen,
    setTerminalOpen,
    setCommandPaletteOpen,
    setSettingsOpen,
    toggleSidebar,
    toggleTerminal,
    toggleCommandPalette,
    toggleArtifactPane,
    fetchConfig,
    fetchProviders,
    fetchSkills,
    fetchMCPServers,
  } = useAppStore();

  const {
    initListeners,
    fetchConversations,
    createConversation,
    activeConversationId,
    pendingApprovals,
    approveCommand,
  } = useConversationStore();
  const visiblePendingApprovals = filterPendingForConversation(
    pendingApprovals,
    activeConversationId
  );
  const approvalShortcuts = buildApprovalShortcuts(
    visiblePendingApprovals,
    settingsOpen,
    config.ui.approve_key,
    config.ui.deny_key,
    (approvalId, approved) => void approveCommand(approvalId, approved)
  );

  useKeyboardShortcuts([
    {
      key: 'p',
      mod: true,
      shift: true,
      allowInInput: true,
      handler: () => toggleCommandPalette(),
    },
    {
      key: 'k',
      mod: true,
      allowInInput: true,
      handler: () => toggleCommandPalette(),
    },
    {
      key: '`',
      mod: true,
      allowInInput: true,
      handler: () => toggleTerminal(),
    },
    {
      key: ',',
      mod: true,
      allowInInput: true,
      handler: () => setSettingsOpen(true, 'providers'),
    },
    {
      key: 'b',
      mod: true,
      allowInInput: true,
      handler: () => toggleSidebar(),
    },
    {
      key: 'n',
      mod: true,
      allowInInput: true,
      handler: () => {
        const activeProjId = config.workspace?.active_project_id || null;
        const activeProj = (config.workspace?.projects || []).find(
          (p) => p.id === activeProjId
        );
        const wsPath = activeProj?.folders?.[0]?.path || activeWorkspace;
        createConversation(
          'New Conversation',
          undefined,
          wsPath,
          activeProjId,
          activeProj?.settings?.default_worktree_mode || 'local'
        );
      },
    },
    {
      key: 'a',
      mod: true,
      shift: true,
      allowInInput: true,
      handler: () => toggleArtifactPane(),
    },
    ...approvalShortcuts,
  ]);

  useEffect(() => {
    let cleanupListeners: (() => void) | undefined;
    let cleanupTerminalListeners: (() => void) | undefined;
    let cancelled = false;

    async function init() {
      try {
        const releaseConversationListeners = await initListeners();
        if (cancelled) {
          releaseConversationListeners();
          return;
        }
        cleanupListeners = releaseConversationListeners;

        const releaseTerminalListeners =
          await useTerminalStore.getState().initListeners();
        if (cancelled) {
          releaseTerminalListeners();
          cleanupListeners?.();
          cleanupListeners = undefined;
          return;
        }
        cleanupTerminalListeners = releaseTerminalListeners;

        await Promise.all([
          fetchConfig(),
          fetchConversations(),
          fetchProviders(),
          fetchSkills(),
          fetchMCPServers(),
        ]);
        if (cancelled) return;
        useAppStore.getState().checkForUpdates(false).catch(() => {});
      } catch (error) {
        if (!cancelled) {
          console.error('Failed to initialize app:', error);
        }
      } finally {
        if (!cancelled) setInitialized(true);
      }
    }

    init();

    const unlistenPromise = safeListen<string>('global-shortcut', (payload) => {
      if (payload === 'command-palette') {
        setCommandPaletteOpen(true);
      } else if (payload === 'toggle-terminal') {
        setTerminalOpen(!useAppStore.getState().terminalOpen);
      }
    });
    const configUpdatedUnlistenPromise = safeListen<void>('config-updated', () => {
      const store = useAppStore.getState();
      if (store.settingsOpen) store.markConfigReloadRequired();
      void store.fetchConfig();
    });
    const configErrorUnlistenPromise = safeListen<string>(
      'config-reload-error',
      (message) => {
        const fullMessage = `Could not reload external config.toml changes: ${message}`;
        useAppStore.setState({
          lastError: fullMessage,
          actionStatus: { type: 'error', message: fullMessage },
        });
      }
    );

    return () => {
      cancelled = true;
      cleanupListeners?.();
      cleanupTerminalListeners?.();
      unlistenPromise.then((fn) => fn());
      configUpdatedUnlistenPromise.then((fn) => fn());
      configErrorUnlistenPromise.then((fn) => fn());
    };
  }, [
    initListeners,
    fetchConfig,
    fetchConversations,
    fetchProviders,
    fetchSkills,
    fetchMCPServers,
    setCommandPaletteOpen,
    setTerminalOpen,
  ]);

  if (!initialized) {
    return (
      <div className="flex h-screen w-screen items-center justify-center bg-[#0b0f17]">
        <div className="flex flex-col items-center gap-4 text-white">
          <div className="w-10 h-10 border-3 border-blue-500 border-t-transparent rounded-full animate-spin" />
          <p className="text-sm font-medium text-gray-300 tracking-wide">Loading Supergravity…</p>
        </div>
      </div>
    );
  }

  return (
    <div
      data-theme={theme}
      style={{
        fontFamily: config.ui?.font_family || 'Inter, system-ui, sans-serif',
        fontSize: config.ui?.font_size ? `${config.ui.font_size}px` : undefined,
      }}
      className="flex h-screen w-screen bg-[#0b0f17] text-gray-100 overflow-hidden select-none"
    >
      <TerminalViewportManager />
      <Sidebar isOpen={sidebarOpen} onClose={() => setSidebarOpen(!sidebarOpen)} />
      <div className="flex-1 flex flex-col overflow-hidden min-w-0">
        <div className="flex-1 flex overflow-hidden min-h-0">
          <MainContent />
          <ArtifactPane />
        </div>
        <TerminalDrawer isOpen={terminalOpen} onClose={() => setTerminalOpen(false)} />
      </div>
      <CommandPalette isOpen={commandPaletteOpen} onClose={() => setCommandPaletteOpen(false)} />
      <SettingsModal />
      <ProjectModal />
    </div>
  );
}

export default App;
