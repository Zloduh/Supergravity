import { create } from 'zustand';
import { getVersion } from '@tauri-apps/api/app';
import { relaunch } from '@tauri-apps/plugin-process';
import { check as checkUpdater } from '@tauri-apps/plugin-updater';
import {
  DEFAULT_APP_CONFIG,
  type AppConfig,
  type LLMProviderConfig,
  type MCPServerConfig,
  type ProjectConfig,
  type ProjectFolder,
  type ProjectSettings,
  type ThemeMode,
} from '../types/config';
import type { LLMModel, LLMProvider } from '../types/llm';
import type { MCPServer, MCPTool } from '../types/mcp';
import type { SkillInfo, SkillSchema } from '../types/skills';
import type { ArtifactItem } from '../types/agent';
import type { DirEntry } from '../types/fs';
import * as llmIpc from '../ipc/llm';
import * as mcpIpc from '../ipc/mcp';
import * as skillsIpc from '../ipc/skills';
import * as configIpc from '../ipc/config';
import * as agentIpc from '../ipc/agent';
import * as fsIpc from '../ipc/fs';
import { formatTauriError, isTauri } from '../utils/tauri';

const selfUpdaterDisabled = import.meta.env?.VITE_DISABLE_SELF_UPDATER === 'true';

export type { LLMModel, LLMProvider, SkillInfo, MCPTool, MCPServer, ArtifactItem };

export interface ActionStatus {
  type: 'idle' | 'loading' | 'success' | 'error';
  message: string;
}

export interface AppNotification {
  id: string;
  type: 'info' | 'success' | 'warning' | 'error';
  message: string;
  createdAt: string;
}

export type PartialAppConfig = {
  [K in keyof AppConfig]?: Partial<AppConfig[K]>;
};

export function resolveTheme(theme: ThemeMode): 'dark' | 'light' {
  if (theme === 'dark' || theme === 'light') return theme;
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }
  return 'dark';
}

export function applyThemeToDocument(theme: ThemeMode): 'dark' | 'light' {
  const resolved = resolveTheme(theme);
  if (typeof document !== 'undefined' && document.documentElement) {
    const root = document.documentElement;
    if (root.classList) {
      root.classList.toggle('dark', resolved === 'dark');
      root.classList.toggle('light', resolved === 'light');
    }
    if (root.dataset) {
      root.dataset.theme = resolved;
    }
    if (root.style) {
      root.style.colorScheme = resolved;
    }
  }
  return resolved;
}

function mergeAppConfig(base: AppConfig, patch: PartialAppConfig | AppConfig): AppConfig {
  return {
    llm: { ...base.llm, ...(patch.llm || {}) },
    mcp: { ...base.mcp, ...(patch.mcp || {}) },
    agent: { ...base.agent, ...(patch.agent || {}) },
    terminal: { ...base.terminal, ...(patch.terminal || {}) },
    ui: { ...base.ui, ...(patch.ui || {}) },
    skills: { ...base.skills, ...(patch.skills || {}) },
    workspace: { ...base.workspace, ...(patch.workspace || {}) },
  };
}

function cloneDefaultConfig(): AppConfig {
  return mergeAppConfig(DEFAULT_APP_CONFIG, {});
}

export type AuxTab = 'artifacts' | 'changes' | 'subagents' | 'tasks' | 'files' | 'terminal' | 'browser';

const UNASSIGNED_CONVERSATION_KEY = '__default__';

export function conversationContextKey(conversationId?: string | null): string {
  return conversationId && conversationId.trim().length > 0
    ? conversationId
    : UNASSIGNED_CONVERSATION_KEY;
}

export interface AuxPaneState {
  open: boolean;
  tab: AuxTab;
}

interface AppState {
  sidebarOpen: boolean;
  activeConversationKey: string;
  composerDraft: string;
  composerDrafts: Record<string, string>;
  commandPaletteOpen: boolean;
  settingsOpen: boolean;
  settingsTab: 'providers' | 'mcp' | 'skills';
  artifactPaneOpen: boolean;
  artifactPaneTab: AuxTab;
  auxPaneByConversation: Record<string, AuxPaneState>;
  activeArtifact: {
    title: string;
    content: string;
    path?: string;
    language?: string;
    content_base64?: string;
    is_binary?: boolean;
    mime?: string;
  } | null;
  artifacts: ArtifactItem[];
  theme: ThemeMode;
  activeWorkspace: string;
  workspaceFiles: DirEntry[];
  workspaceFilesLoading: boolean;
  config: AppConfig;
  configReloadRequired: boolean;
  providers: LLMProvider[];
  activeProviderId: string | null;
  models: LLMModel[];
  selectedModel: string;
  skills: SkillInfo[];
  mcpServers: MCPServer[];
  lastError: string | null;
  actionStatus: ActionStatus | null;
  isInstallingUpdate: boolean;
  updaterDisabled: boolean;
  notifications: AppNotification[];
  projectModalOpen: boolean;
  editingProjectId: string | null;

  setSidebarOpen: (open: boolean) => void;
  setComposerDraft: (draft: string) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setSettingsOpen: (open: boolean, tab?: 'providers' | 'mcp' | 'skills') => void;
  setProjectModalOpen: (open: boolean, projectId?: string | null) => void;
  setArtifactPaneOpen: (open: boolean) => void;
  setArtifactPaneTab: (tab: AuxTab) => void;
  syncConversationContext: (conversationId?: string | null) => void;
  clearConversationContext: (conversationId?: string | null) => void;
  setActiveArtifact: (
    artifact: {
      title: string;
      content: string;
      path?: string;
      language?: string;
      content_base64?: string;
      is_binary?: boolean;
      mime?: string;
    } | null
  ) => void;
  setTheme: (theme: ThemeMode) => void;
  setActiveWorkspace: (path: string) => void;
  setSelectedModel: (model: string) => void;
  toggleSidebar: () => void;
  toggleCommandPalette: () => void;
  toggleArtifactPane: () => void;

  clearError: () => void;
  clearActionStatus: () => void;
  addNotification: (type: AppNotification['type'], message: string) => void;
  dismissNotification: (id: string) => void;
  clearNotifications: () => void;

  fetchConfig: () => Promise<AppConfig>;
  markConfigReloadRequired: () => void;
  clearConfigReloadRequired: () => void;
  updateInfo: configIpc.UpdateCheckResult | null;
  checkForUpdates: (notifyIfLatest?: boolean) => Promise<configIpc.UpdateCheckResult | null>;
  installUpdate: () => Promise<void>;
  saveConfig: (partialOrFull: PartialAppConfig | AppConfig) => Promise<boolean>;
  resetConfig: () => Promise<boolean>;
  fetchWorkspaceFiles: (path?: string, recursive?: boolean) => Promise<DirEntry[]>;

  fetchProviders: () => Promise<void>;
  fetchModels: (providerId?: string) => Promise<void>;
  addProvider: (config: LLMProviderConfig) => Promise<LLMProvider | null>;
  removeProvider: (id: string) => Promise<boolean>;
  setActiveProvider: (id: string) => Promise<boolean>;
  refreshProviderModels: (providerId: string) => Promise<LLMModel[]>;

  fetchSkills: () => Promise<void>;
  loadSkill: (id: string) => Promise<SkillInfo | null>;
  unloadSkill: (id: string) => Promise<boolean>;
  reloadSkills: () => Promise<SkillInfo[]>;
  getSkillSchema: (id: string) => Promise<SkillSchema | null>;

  fetchMCPServers: () => Promise<void>;
  reloadMCPServers: () => Promise<MCPServer[]>;
  addServer: (config: MCPServerConfig) => Promise<MCPServer | null>;
  removeServer: (id: string) => Promise<boolean>;
  connectServer: (id: string) => Promise<MCPServer | null>;
  disconnectServer: (id: string) => Promise<MCPServer | null>;

  fetchArtifacts: (conversationId: string) => Promise<void>;

  createProject: (params: {
    name: string;
    description?: string;
    folders: Array<{ path: string; name?: string; createOnDisk?: boolean; sshHost?: string | null }>;
    settings?: Partial<ProjectSettings>;
  }) => Promise<ProjectConfig | null>;
  updateProject: (projectId: string, patch: Partial<ProjectConfig>) => Promise<boolean>;
  deleteProject: (projectId: string) => Promise<boolean>;
  setActiveProject: (projectId: string | null) => Promise<void>;
  addFolderToProject: (
    projectId: string,
    folder: { path: string; name?: string; createOnDisk?: boolean; sshHost?: string | null }
  ) => Promise<boolean>;
  removeFolderFromProject: (projectId: string, folderPath: string) => Promise<boolean>;
}

applyThemeToDocument(DEFAULT_APP_CONFIG.ui.theme);

let systemThemeListenerAttached = false;
function ensureSystemThemeListener() {
  if (systemThemeListenerAttached) return;
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
  const media = window.matchMedia('(prefers-color-scheme: dark)');
  if (typeof media?.addEventListener === 'function') {
    media.addEventListener('change', () => {
      if (useAppStore.getState().theme === 'system') {
        applyThemeToDocument('system');
      }
    });
    systemThemeListenerAttached = true;
  }
}

export const useAppStore = create<AppState>((set, get) => {
  ensureSystemThemeListener();

  let workspaceFilesGen = 0;
  let artifactsGen = 0;
  let activeArtifactsTargetId: string | null = null;
  let skillSchemaGen = 0;
  let activeSkillSchemaId: string | null = null;
  let modelsGen = 0;

  const notifyAndSetError = (err: unknown, context?: string): string => {
    const msg = formatTauriError(err);
    const fullMsg = context ? `${context}: ${msg}` : msg;
    set({
      lastError: fullMsg,
      actionStatus: { type: 'error', message: fullMsg },
    });
    return fullMsg;
  };

  return {
    sidebarOpen: true,
    activeConversationKey: UNASSIGNED_CONVERSATION_KEY,
    composerDraft: '',
    composerDrafts: {},
    commandPaletteOpen: false,
    settingsOpen: false,
    settingsTab: 'providers',
    artifactPaneOpen: false,
    artifactPaneTab: 'artifacts' as AuxTab,
    auxPaneByConversation: {},
    activeArtifact: null,
    artifacts: [],
    theme: 'dark',
    activeWorkspace: '.',
    workspaceFiles: [],
    workspaceFilesLoading: false,
    config: cloneDefaultConfig(),
    configReloadRequired: false,
    providers: [],
    activeProviderId: null,
    models: [],
    selectedModel: '',
    skills: [],
    mcpServers: [],
    lastError: null,
    actionStatus: null,
    isInstallingUpdate: false,
    updaterDisabled: selfUpdaterDisabled,
    notifications: [],
    projectModalOpen: false,
    editingProjectId: null,

    setSidebarOpen: (open) => set({ sidebarOpen: open }),
    setComposerDraft: (draft) =>
      set((state) => ({
        composerDraft: draft,
        composerDrafts: {
          ...state.composerDrafts,
          [state.activeConversationKey]: draft,
        },
      })),
    setCommandPaletteOpen: (open) => set({ commandPaletteOpen: open }),
    setSettingsOpen: (open, tab) =>
      set((s) => ({ settingsOpen: open, settingsTab: tab || s.settingsTab })),
    setProjectModalOpen: (open, projectId = null) =>
      set({ projectModalOpen: open, editingProjectId: open ? projectId ?? null : null }),
    setArtifactPaneOpen: (open) =>
      set((state) => ({
        artifactPaneOpen: open,
        auxPaneByConversation: {
          ...state.auxPaneByConversation,
          [state.activeConversationKey]: {
            open,
            tab: state.artifactPaneTab,
          },
        },
      })),
    setArtifactPaneTab: (tab) =>
      set((state) => ({
        artifactPaneTab: tab,
        auxPaneByConversation: {
          ...state.auxPaneByConversation,
          [state.activeConversationKey]: {
            open: state.artifactPaneOpen,
            tab,
          },
        },
      })),
    setActiveArtifact: (artifact) =>
      set((state) => {
        const nextOpen = !!artifact;
        const nextTab = artifact ? 'artifacts' : state.artifactPaneTab;
        return {
          activeArtifact: artifact,
          artifactPaneOpen: nextOpen,
          artifactPaneTab: nextTab,
          auxPaneByConversation: {
            ...state.auxPaneByConversation,
            [state.activeConversationKey]: {
              open: nextOpen,
              tab: nextTab,
            },
          },
        };
      }),
    syncConversationContext: (conversationId) =>
      set((state) => {
        const nextKey = conversationContextKey(conversationId);
        if (nextKey === state.activeConversationKey) return state;
        const savedAux = state.auxPaneByConversation[nextKey] ?? {
          open: false,
          tab: 'artifacts' as AuxTab,
        };
        return {
          activeConversationKey: nextKey,
          artifactPaneOpen: savedAux.open,
          artifactPaneTab: savedAux.tab,
          artifacts: [],
          activeArtifact: null,
          composerDraft: state.composerDrafts[nextKey] ?? '',
        };
      }),
    clearConversationContext: (conversationId) =>
      set((state) => {
        const key = conversationContextKey(conversationId);
        const nextDrafts = { ...state.composerDrafts };
        delete nextDrafts[key];
        const nextAux = { ...state.auxPaneByConversation };
        delete nextAux[key];
        const isCurrent = key === state.activeConversationKey;
        return {
          composerDrafts: nextDrafts,
          auxPaneByConversation: nextAux,
          ...(isCurrent
            ? {
                composerDraft: '',
                artifactPaneOpen: false,
                artifactPaneTab: 'artifacts' as AuxTab,
              }
            : {}),
        };
      }),
    setTheme: (theme) => {
      ensureSystemThemeListener();
      applyThemeToDocument(theme);
      set((state) => ({
        theme,
        config: {
          ...state.config,
          ui: { ...state.config.ui, theme },
        },
      }));
    },
    setActiveWorkspace: (path) => {
      workspaceFilesGen += 1;
      set({ activeWorkspace: path });
    },
    setSelectedModel: (model) => set({ selectedModel: model }),
    toggleSidebar: () => set((state) => ({ sidebarOpen: !state.sidebarOpen })),
    toggleCommandPalette: () =>
      set((state) => ({ commandPaletteOpen: !state.commandPaletteOpen })),
    toggleArtifactPane: () =>
      set((state) => {
        const nextOpen = !state.artifactPaneOpen;
        return {
          artifactPaneOpen: nextOpen,
          auxPaneByConversation: {
            ...state.auxPaneByConversation,
            [state.activeConversationKey]: {
              open: nextOpen,
              tab: state.artifactPaneTab,
            },
          },
        };
      }),

    clearError: () => set({ lastError: null }),
    clearActionStatus: () => set({ actionStatus: null }),
    addNotification: (type, message) =>
      set((state) => ({
        notifications: [
          ...state.notifications,
          {
            id: `notif-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
            type,
            message,
            createdAt: new Date().toISOString(),
          },
        ],
      })),
    dismissNotification: (id) =>
      set((state) => ({
        notifications: state.notifications.filter((n) => n.id !== id),
      })),
    clearNotifications: () => set({ notifications: [] }),
    updateInfo: null,

    checkForUpdates: async (notifyIfLatest = false) => {
      if (!isTauri() || get().updaterDisabled) return null;
      if (notifyIfLatest) {
        set({
          lastError: null,
          actionStatus: { type: 'loading', message: 'Checking for signed updates...' },
        });
      }

      try {
        const update = await checkUpdater();
        let res: configIpc.UpdateCheckResult;
        try {
          const currentVersion = update?.currentVersion ?? (await getVersion());
          const latestVersion = update?.version ?? currentVersion;
          res = {
            current_version: currentVersion,
            latest_version: latestVersion,
            update_available: Boolean(update),
            release_url: update
              ? `https://github.com/Zloduh/Supergravity/releases/tag/v${update.version}`
              : 'https://github.com/Zloduh/Supergravity/releases/latest',
            notes: update?.body ?? null,
          };
        } finally {
          if (update) await update.close();
        }

        set({ updateInfo: res });
        if (res.update_available && res.latest_version) {
          get().addNotification(
            'info',
            `Supergravity v${res.latest_version} is ready to install from Settings`
          );
          if (notifyIfLatest) {
            set({
              actionStatus: {
                type: 'success',
                message: `Signed update v${res.latest_version} is available`,
              },
            });
          }
        } else if (notifyIfLatest) {
          set({
            actionStatus: {
              type: 'success',
              message: `You are on the latest version (v${res.current_version})`,
            },
          });
          get().addNotification(
            'success',
            `You are on the latest version (v${res.current_version})`
          );
        }
        return res;
      } catch (error) {
        if (notifyIfLatest) {
          notifyAndSetError(error, 'Update check failed');
        }
        return null;
      }
    },

    installUpdate: async () => {
      if (!isTauri() || get().updaterDisabled || get().isInstallingUpdate) return;

      set({
        isInstallingUpdate: true,
        lastError: null,
        actionStatus: { type: 'loading', message: 'Checking for a signed update...' },
      });

      let update: Awaited<ReturnType<typeof checkUpdater>> = null;
      try {
        const availableUpdate = await checkUpdater();
        update = availableUpdate;
        if (!availableUpdate) {
          const currentVersion = await getVersion();
          set({
            updateInfo: {
              current_version: currentVersion,
              latest_version: currentVersion,
              update_available: false,
              release_url: 'https://github.com/Zloduh/Supergravity/releases/latest',
              notes: null,
            },
            actionStatus: {
              type: 'success',
              message: `You are on the latest version (v${currentVersion})`,
            },
          });
          return;
        }

        set({
          updateInfo: {
            current_version: availableUpdate.currentVersion,
            latest_version: availableUpdate.version,
            update_available: true,
            release_url: `https://github.com/Zloduh/Supergravity/releases/tag/v${availableUpdate.version}`,
            notes: availableUpdate.body ?? null,
          },
          actionStatus: {
            type: 'loading',
            message: `Downloading Supergravity v${availableUpdate.version}...`,
          },
        });

        let downloadedBytes = 0;
        let contentLength: number | undefined;
        await availableUpdate.downloadAndInstall((event) => {
          if (event.event === 'Started') {
            contentLength = event.data.contentLength;
            set({
              actionStatus: {
                type: 'loading',
                message: contentLength
                  ? `Downloading Supergravity v${availableUpdate.version} (0%)...`
                  : `Downloading Supergravity v${availableUpdate.version}...`,
              },
            });
          } else if (event.event === 'Progress') {
            downloadedBytes += event.data.chunkLength;
            const progress =
              contentLength && contentLength > 0
                ? ` (${Math.min(100, Math.floor((downloadedBytes / contentLength) * 100))}%)`
                : '';
            set({
              actionStatus: {
                type: 'loading',
                message: `Downloading Supergravity v${availableUpdate.version}${progress}...`,
              },
            });
          } else {
            set({
              actionStatus: {
                type: 'loading',
                message: `Installing Supergravity v${availableUpdate.version}...`,
              },
            });
          }
        });
        set({
          actionStatus: {
            type: 'loading',
            message: 'Restarting Supergravity to finish the update...',
          },
        });
        await relaunch();
      } catch (error) {
        let message = formatTauriError(error);
        if (update) {
          try {
            await update.close();
          } catch (closeError) {
            message = `${message}; updater cleanup also failed: ${formatTauriError(closeError)}`;
          }
        }
        notifyAndSetError(message, 'Update installation failed');
      } finally {
        set({ isInstallingUpdate: false });
      }
    },

    fetchConfig: async () => {
      if (!isTauri()) return get().config;
      try {
        const cfg = await configIpc.getConfig();
        const theme = cfg.ui?.theme || 'dark';
        applyThemeToDocument(theme);
        set((state) => {
          const activeProj = (cfg.workspace?.projects || []).find(
            (p) => p.id === cfg.workspace?.active_project_id
          );
          const projFirstFolder = activeProj?.folders?.[0]?.path;
          return {
            config: cfg,
            theme,
            activeProviderId: cfg.llm?.active_provider ?? state.activeProviderId,
            selectedModel: state.selectedModel || cfg.llm?.default_model || '',
            activeWorkspace:
              state.activeWorkspace === '.' && (projFirstFolder || cfg.workspace?.default_path)
                ? projFirstFolder || cfg.workspace?.default_path || '.'
                : state.activeWorkspace,
          };
        });
        return cfg;
      } catch (err) {
        notifyAndSetError(err, 'Failed to load config');
        return get().config;
      }
    },

    markConfigReloadRequired: () => set({ configReloadRequired: true }),
    clearConfigReloadRequired: () => set({ configReloadRequired: false }),

    saveConfig: async (partialOrFull) => {
      if (get().configReloadRequired) {
        notifyAndSetError(
          'External config.toml changes were loaded. Reload Settings before saving to avoid overwriting them.'
        );
        return false;
      }
      set({ actionStatus: { type: 'loading', message: 'Saving settings...' }, lastError: null });
      try {
        // Merge onto the latest backend config so backend-mutated fields
        // (providers, MCP servers, command allowlist) are never clobbered by a
        // stale UI snapshot.
        const baseConfig = isTauri()
          ? await configIpc.getConfig().catch(() => get().config)
          : get().config;
        const next = mergeAppConfig(baseConfig, partialOrFull);
        if (isTauri()) {
          await configIpc.setConfig(next);
        }
        applyThemeToDocument(next.ui.theme);
        set({
          config: next,
          theme: next.ui.theme,
          actionStatus: { type: 'success', message: 'Settings saved' },
        });
        return true;
      } catch (err) {
        const message = notifyAndSetError(err, 'Failed to save config');
        if (message.includes('config.toml changed outside Supergravity')) {
          set({ configReloadRequired: true });
          void get().fetchConfig();
        }
        return false;
      }
    },

    resetConfig: async () => {
      set({ actionStatus: { type: 'loading', message: 'Resetting settings...' }, lastError: null });
      try {
        if (isTauri()) {
          await configIpc.resetConfig();
          await Promise.all([
            get().fetchConfig(),
            get().fetchProviders(),
            get().fetchMCPServers(),
            get().fetchSkills(),
          ]);
          set({ configReloadRequired: false });
        } else {
          const def = cloneDefaultConfig();
          applyThemeToDocument(def.ui.theme);
          set({
            config: def,
            theme: def.ui.theme,
            providers: [],
            activeProviderId: null,
          });
        }
        set({ actionStatus: { type: 'success', message: 'Settings reset to defaults' } });
        return true;
      } catch (err) {
        notifyAndSetError(err, 'Failed to reset config');
        return false;
      }
    },

    fetchWorkspaceFiles: async (path, recursive = false) => {
      const targetPath = path || get().activeWorkspace || '.';
      const gen = ++workspaceFilesGen;
      if (!isTauri()) {
        set({ workspaceFiles: [], workspaceFilesLoading: false });
        return [];
      }
      set({ workspaceFilesLoading: true, lastError: null });
      try {
        const res = await fsIpc.listDir({
          path: targetPath,
          recursive,
          ignore_patterns: get().config.workspace.ignored_patterns,
        });
        if (gen !== workspaceFilesGen || (!path && get().activeWorkspace !== targetPath)) {
          if (gen === workspaceFilesGen) {
            set({ workspaceFilesLoading: false });
          }
          return get().workspaceFiles;
        }
        set({ workspaceFiles: res.entries, workspaceFilesLoading: false });
        return res.entries;
      } catch (err) {
        if (gen !== workspaceFilesGen) {
          return get().workspaceFiles;
        }
        set({ workspaceFilesLoading: false });
        notifyAndSetError(err, 'Failed to list workspace files');
        return [];
      }
    },

    fetchProviders: async () => {
      if (!isTauri()) return;
      try {
        const [providers, cfg] = await Promise.all([
          llmIpc.listProviders(),
          configIpc.getConfig().catch(() => null),
        ]);
        if (cfg) {
          const theme = cfg.ui?.theme || 'dark';
          applyThemeToDocument(theme);
          set({ config: cfg, theme });
        }
        if (providers.length === 0) {
          modelsGen += 1;
          set({
            providers: [],
            activeProviderId: null,
            models: [],
            selectedModel: '',
          });
          return;
        }
        const cfgActive = cfg?.llm?.active_provider;
        const activeId =
          providers.find((p) => p.id === cfgActive)?.id ||
          providers[0]?.id;
        set({ providers, activeProviderId: activeId });
        await get().fetchModels(activeId);
      } catch (err) {
        notifyAndSetError(err, 'Failed to load providers');
      }
    },

    fetchModels: async (providerId) => {
      if (!isTauri()) return;
      const targetProviderId = providerId ?? get().activeProviderId;
      const gen = ++modelsGen;
      if (!targetProviderId) {
        set({ models: [], selectedModel: '' });
        return;
      }
      try {
        const models = await llmIpc.listModels(targetProviderId);
        if (
          gen !== modelsGen ||
          (providerId === undefined && get().activeProviderId !== targetProviderId)
        ) {
          return;
        }
        set((s) => {
          if (models.length === 0) {
            return { models: [], selectedModel: '' };
          }
          const stillValid = models.some((m) => m.id === s.selectedModel);
          return {
            models,
            selectedModel: stillValid ? s.selectedModel : models[0].id,
          };
        });
      } catch (err) {
        if (gen !== modelsGen) return;
        notifyAndSetError(err, 'Failed to load models');
      }
    },

    addProvider: async (config) => {
      set({ actionStatus: { type: 'loading', message: 'Adding provider...' }, lastError: null });
      if (!isTauri()) {
        const demoProvider: LLMProvider = {
          id: config.id,
          name: config.name,
          provider_type: config.provider_type,
          base_url: config.base_url,
          api_key: config.api_key ?? undefined,
          models: [],
          enabled: config.enabled,
          headers: config.headers ?? {},
          status: 'unknown',
        };
        set((state) => ({
          providers: [...state.providers, demoProvider],
          actionStatus: { type: 'success', message: `Added provider ${config.name}` },
        }));
        return demoProvider;
      }
      try {
        const created = await llmIpc.addProvider(config);
        await get().fetchProviders();
        set({ actionStatus: { type: 'success', message: `Added provider ${created.name}` } });
        return created;
      } catch (err) {
        notifyAndSetError(err, 'Failed to add provider');
        return null;
      }
    },

    removeProvider: async (id) => {
      set({ lastError: null });
      if (!isTauri()) {
        set((state) => ({
          providers: state.providers.filter((p) => p.id !== id),
          activeProviderId:
            state.activeProviderId === id
              ? state.providers.find((p) => p.id !== id)?.id ?? null
              : state.activeProviderId,
        }));
        return true;
      }
      try {
        await llmIpc.removeProvider(id);
        await get().fetchProviders();
        set({ actionStatus: { type: 'success', message: 'Provider removed' } });
        return true;
      } catch (err) {
        notifyAndSetError(err, 'Failed to remove provider');
        return false;
      }
    },

    setActiveProvider: async (id) => {
      set({ lastError: null });
      if (!isTauri()) {
        set((s) => {
          const provider = s.providers.find((p) => p.id === id);
          const nextModels = provider?.models ?? [];
          const stillValid = nextModels.some((m) => m.id === s.selectedModel);
          return {
            activeProviderId: id,
            models: nextModels,
            selectedModel:
              nextModels.length === 0 ? '' : stillValid ? s.selectedModel : nextModels[0].id,
          };
        });
        return true;
      }
      try {
        await llmIpc.setActiveProvider(id);
        await get().fetchProviders();
        set((s) => ({
          activeProviderId: s.providers.some((p) => p.id === id) ? id : s.activeProviderId,
        }));
        await get().fetchModels(id);
        set({ actionStatus: { type: 'success', message: 'Active provider updated' } });
        return true;
      } catch (err) {
        notifyAndSetError(err, 'Failed to set active provider');
        return false;
      }
    },

    refreshProviderModels: async (providerId) => {
      set({ lastError: null });
      if (!isTauri()) return [];
      try {
        const models = await llmIpc.refreshProviderModels(providerId);
        set((state) => ({
          providers: state.providers.map((p) =>
            p.id === providerId ? { ...p, models } : p
          ),
          models: state.activeProviderId === providerId ? models : state.models,
          actionStatus: {
            type: 'success',
            message: `Discovered ${models.length} model(s)`,
          },
        }));
        return models;
      } catch (err) {
        notifyAndSetError(err, 'Failed to refresh provider models');
        return [];
      }
    },

    fetchSkills: async () => {
      if (!isTauri()) return;
      try {
        const skills = await skillsIpc.listSkills();
        set({ skills });
      } catch (err) {
        notifyAndSetError(err, 'Failed to load skills');
      }
    },

    loadSkill: async (id) => {
      set({ lastError: null });
      if (!isTauri()) return null;
      try {
        const skill = await skillsIpc.loadSkill(id);
        set((state) => ({
          skills: state.skills.some((s) => s.id === skill.id)
            ? state.skills.map((s) => (s.id === skill.id ? skill : s))
            : [...state.skills, skill],
          actionStatus: { type: 'success', message: `Loaded skill ${skill.name}` },
        }));
        return skill;
      } catch (err) {
        notifyAndSetError(err, 'Failed to load skill');
        return null;
      }
    },

    unloadSkill: async (id) => {
      set({ lastError: null });
      if (!isTauri()) return false;
      try {
        await skillsIpc.unloadSkill(id);
        set((state) => ({
          skills: state.skills.map((s) => (s.id === id ? { ...s, loaded: false } : s)),
          actionStatus: { type: 'success', message: 'Skill unloaded' },
        }));
        return true;
      } catch (err) {
        notifyAndSetError(err, 'Failed to unload skill');
        return false;
      }
    },

    reloadSkills: async () => {
      set({ lastError: null });
      if (!isTauri()) return [];
      try {
        const skills = await skillsIpc.reloadSkills();
        set({
          skills,
          actionStatus: { type: 'success', message: `Reloaded ${skills.length} skill(s)` },
        });
        return skills;
      } catch (err) {
        notifyAndSetError(err, 'Failed to reload skills');
        return [];
      }
    },

    getSkillSchema: async (id) => {
      if (!isTauri()) return null;
      const gen = ++skillSchemaGen;
      activeSkillSchemaId = id;
      try {
        const schema = await skillsIpc.getSkillSchema(id);
        if (gen !== skillSchemaGen || activeSkillSchemaId !== id) {
          return null;
        }
        return schema;
      } catch (err) {
        if (gen !== skillSchemaGen) return null;
        notifyAndSetError(err, 'Failed to inspect skill schema');
        return null;
      }
    },

    fetchMCPServers: async () => {
      if (!isTauri()) return;
      try {
        const mcpServers = await mcpIpc.listServers();
        set({ mcpServers });
      } catch (err) {
        notifyAndSetError(err, 'Failed to load MCP servers');
      }
    },

    reloadMCPServers: async () => {
      if (!isTauri()) return get().mcpServers;
      try {
        const mcpServers = await mcpIpc.reloadServers();
        set({ mcpServers });
        return mcpServers;
      } catch (err) {
        notifyAndSetError(err, 'Failed to reload MCP servers');
        return get().mcpServers;
      }
    },

    addServer: async (config) => {
      set({ lastError: null });
      if (!isTauri()) {
        const server: MCPServer = {
          id: config.id,
          name: config.name,
          transport: config.transport,
          enabled: config.enabled,
          auto_start: config.auto_start,
          status: 'disconnected',
          tools: [],
        };
        set((state) => ({
          mcpServers: [...state.mcpServers, server],
          actionStatus: { type: 'success', message: `Added MCP server ${config.name}` },
        }));
        return server;
      }
      try {
        const server = await mcpIpc.addServer(config);
        await get().fetchMCPServers();
        set({ actionStatus: { type: 'success', message: `Added MCP server ${server.name}` } });
        return server;
      } catch (err) {
        notifyAndSetError(err, 'Failed to add MCP server');
        return null;
      }
    },

    removeServer: async (id) => {
      set({ lastError: null });
      if (!isTauri()) {
        set((state) => ({
          mcpServers: state.mcpServers.filter((s) => s.id !== id),
        }));
        return true;
      }
      try {
        await mcpIpc.removeServer(id);
        await get().fetchMCPServers();
        set({ actionStatus: { type: 'success', message: 'MCP server removed' } });
        return true;
      } catch (err) {
        notifyAndSetError(err, 'Failed to remove MCP server');
        return false;
      }
    },

    connectServer: async (id) => {
      set({ lastError: null });
      if (!isTauri()) return null;
      try {
        const server = await mcpIpc.connectServer(id);
        set((state) => ({
          mcpServers: state.mcpServers.map((s) => (s.id === id ? server : s)),
          actionStatus: { type: 'success', message: `Connected ${server.name}` },
        }));
        return server;
      } catch (err) {
        notifyAndSetError(err, 'Failed to connect MCP server');
        await get().fetchMCPServers().catch(() => {});
        return null;
      }
    },

    disconnectServer: async (id) => {
      set({ lastError: null });
      if (!isTauri()) return null;
      try {
        const server = await mcpIpc.disconnectServer(id);
        set((state) => ({
          mcpServers: state.mcpServers.map((s) => (s.id === id ? server : s)),
          actionStatus: { type: 'success', message: `Disconnected ${server.name}` },
        }));
        return server;
      } catch (err) {
        notifyAndSetError(err, 'Failed to disconnect MCP server');
        return null;
      }
    },

    fetchArtifacts: async (conversationId) => {
      if (!isTauri() || !conversationId) return;
      const gen = ++artifactsGen;
      activeArtifactsTargetId = conversationId;
      try {
        const artifacts = await agentIpc.listArtifacts(conversationId);
        if (gen !== artifactsGen || activeArtifactsTargetId !== conversationId) {
          return;
        }
        set({ artifacts });
      } catch (err) {
        if (gen !== artifactsGen) return;
        notifyAndSetError(err, 'Failed to load artifacts');
      }
    },

    createProject: async (params) => {
      const now = new Date().toISOString();
      const builtFolders: ProjectFolder[] = [];

      for (const f of params.folders) {
        const cleanPath = f.path.trim();
        if (!cleanPath) continue;
        if (f.createOnDisk && isTauri() && !f.sshHost) {
          try {
            await fsIpc.createDir({ path: cleanPath, recursive: true });
          } catch (err) {
            notifyAndSetError(err, `Failed to create folder ${cleanPath}`);
            return null;
          }
        }
        const baseName =
          f.name?.trim() ||
          cleanPath.replace(/\/+$/, '').split('/').filter(Boolean).pop() ||
          cleanPath;
        let isGit = false;
        let gitBranch: string | null = null;
        if (isTauri() && !f.sshHost) {
          try {
            const headRes = await fsIpc.readFile({
              path: `${cleanPath.replace(/\/+$/, '')}/.git/HEAD`,
            });
            if (headRes && typeof headRes.content === 'string') {
              isGit = true;
              const trimmed = headRes.content.trim();
              gitBranch = trimmed.startsWith('ref: refs/heads/')
                ? trimmed.slice('ref: refs/heads/'.length)
                : trimmed.slice(0, 7);
            }
          } catch {
            isGit = false;
          }
        }
        builtFolders.push({
          path: cleanPath,
          name: baseName,
          is_git: isGit,
          git_branch: gitBranch,
          ssh_host: f.sshHost || null,
        });
      }

      const newProj: ProjectConfig = {
        id: `proj-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
        name: params.name.trim() || 'Untitled Project',
        description: params.description?.trim() || null,
        folders: builtFolders,
        settings: {
          permission_preset: params.settings?.permission_preset || 'inherit_global',
          default_worktree_mode: params.settings?.default_worktree_mode || 'local',
          system_prompt: params.settings?.system_prompt ?? null,
          require_command_approval: params.settings?.require_command_approval ?? null,
          allowed_paths: params.settings?.allowed_paths || [],
        },
        created_at: now,
        updated_at: now,
      };

      const prevWs = get().config.workspace;
      const existingProjects = prevWs.projects || [];
      const firstPath = builtFolders[0]?.path;
      const recentPaths = firstPath
        ? [firstPath, ...(prevWs.recent_paths || []).filter((p) => p !== firstPath)].slice(
            0,
            prevWs.max_recent || 20
          )
        : prevWs.recent_paths || [];

      const ok = await get().saveConfig({
        workspace: {
          projects: [newProj, ...existingProjects],
          active_project_id: newProj.id,
          default_path: firstPath || prevWs.default_path || null,
          recent_paths: recentPaths,
        },
      });
      if (!ok) return null;

      if (firstPath) {
        get().setActiveWorkspace(firstPath);
        void get().fetchWorkspaceFiles(firstPath);
      }
      // Refresh config from backend so Rust-inspected git branches sync back
      if (isTauri()) {
        await get().fetchConfig();
      }
      set({
        actionStatus: { type: 'success', message: `Created project "${newProj.name}"` },
      });
      return (
        (get().config.workspace.projects || []).find((p) => p.id === newProj.id) || newProj
      );
    },

    updateProject: async (projectId, patch) => {
      const prevWs = get().config.workspace;
      const projects = (prevWs.projects || []).map((p) => {
        if (p.id !== projectId) return p;
        const mergedSettings: ProjectSettings = patch.settings
          ? { ...p.settings, ...patch.settings }
          : p.settings;
        // The permission preset is the source of truth for command approval. A
        // stored require_command_approval only means something under 'always_ask';
        // leaving a stale true behind after a preset change makes config.toml claim
        // a rule the agent never applies.
        if (mergedSettings.permission_preset !== 'always_ask') {
          mergedSettings.require_command_approval = null;
        }
        return {
          ...p,
          ...patch,
          settings: mergedSettings,
          updated_at: new Date().toISOString(),
        };
      });
      const ok = await get().saveConfig({
        workspace: {
          projects,
        },
      });
      if (ok && isTauri()) {
        await get().fetchConfig();
      }
      return ok;
    },

    deleteProject: async (projectId) => {
      const prevWs = get().config.workspace;
      const remaining = (prevWs.projects || []).filter((p) => p.id !== projectId);
      const nextActiveId =
        prevWs.active_project_id === projectId
          ? remaining[0]?.id || null
          : prevWs.active_project_id || null;
      const ok = await get().saveConfig({
        workspace: {
          projects: remaining,
          active_project_id: nextActiveId,
        },
      });
      if (ok && nextActiveId) {
        const nextProj = remaining.find((p) => p.id === nextActiveId);
        if (nextProj?.folders?.[0]?.path) {
          get().setActiveWorkspace(nextProj.folders[0].path);
          void get().fetchWorkspaceFiles(nextProj.folders[0].path);
        }
      }
      return ok;
    },

    setActiveProject: async (projectId) => {
      const prevWs = get().config.workspace;
      const proj = (prevWs.projects || []).find((p) => p.id === projectId) || null;
      const firstFolder = proj?.folders?.[0]?.path;
      await get().saveConfig({
        workspace: {
          active_project_id: projectId,
          default_path: firstFolder || prevWs.default_path || null,
        },
      });
      if (firstFolder) {
        get().setActiveWorkspace(firstFolder);
        void get().fetchWorkspaceFiles(firstFolder);
      }
    },

    addFolderToProject: async (projectId, folder) => {
      const cleanPath = folder.path.trim();
      if (!cleanPath) return false;
      const proj = (get().config.workspace.projects || []).find((p) => p.id === projectId);
      if (!proj) return false;

      if (folder.createOnDisk && isTauri() && !folder.sshHost) {
        try {
          await fsIpc.createDir({ path: cleanPath, recursive: true });
        } catch (err) {
          notifyAndSetError(err, `Failed to create folder ${cleanPath}`);
          return false;
        }
      }

      const baseName =
        folder.name?.trim() ||
        cleanPath.replace(/\/+$/, '').split('/').filter(Boolean).pop() ||
        cleanPath;
      let isGit = false;
      let gitBranch: string | null = null;
      if (isTauri() && !folder.sshHost) {
        try {
          const headRes = await fsIpc.readFile({
            path: `${cleanPath.replace(/\/+$/, '')}/.git/HEAD`,
          });
          if (headRes && typeof headRes.content === 'string') {
            isGit = true;
            const trimmed = headRes.content.trim();
            gitBranch = trimmed.startsWith('ref: refs/heads/')
              ? trimmed.slice('ref: refs/heads/'.length)
              : trimmed.slice(0, 7);
          }
        } catch {
          isGit = false;
        }
      }

      const exists = proj.folders.some(
        (f) => f.path === cleanPath && (f.ssh_host || null) === (folder.sshHost || null)
      );
      if (exists) return true;

      const nextFolders: ProjectFolder[] = [
        ...proj.folders,
        {
          path: cleanPath,
          name: baseName,
          is_git: isGit,
          git_branch: gitBranch,
          ssh_host: folder.sshHost || null,
        },
      ];
      return get().updateProject(projectId, { folders: nextFolders });
    },

    removeFolderFromProject: async (projectId, folderPath) => {
      const proj = (get().config.workspace.projects || []).find((p) => p.id === projectId);
      if (!proj) return false;
      const nextFolders = proj.folders.filter((f) => f.path !== folderPath);
      return get().updateProject(projectId, { folders: nextFolders });
    },
  };
});
