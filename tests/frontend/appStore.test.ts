import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
const { useAppStore } = await import('../../src/stores/appStore.ts');
const {
  DEFAULT_APP_CONFIG,
  DEFAULT_MAX_ITERATIONS,
  MAX_AGENT_ITERATIONS,
  normalizeMaxIterations,
} = await import('../../src/types/config.ts');

describe('appStore', () => {
  beforeEach(() => {
    env.reset();
    useAppStore.setState({
      theme: 'dark',
      composerDraft: '',
      config: structuredClone(DEFAULT_APP_CONFIG),
      configReloadRequired: false,
      providers: [],
      activeProviderId: null,
      models: [],
      selectedModel: '',
      skills: [],
      mcpServers: [],
      workspaceFiles: [],
      lastError: null,
      actionStatus: null,
      updateInfo: null,
      isInstallingUpdate: false,
      updaterDisabled: false,
      notifications: [],
    });
  });

  it('has no providers by default', () => {
    const { providers, activeProviderId, config } = useAppStore.getState();
    assert.equal(activeProviderId, null);
    assert.equal(providers.length, 0);
    assert.equal(config.llm.default_model, null);
    assert.equal(config.ui.display_name, 'User');
  });

  it('uses the aligned Max Iterations default and enforces the 1–1000 range', () => {
    assert.equal(DEFAULT_APP_CONFIG.agent.max_iterations, DEFAULT_MAX_ITERATIONS);
    assert.equal(DEFAULT_MAX_ITERATIONS, 50);
    assert.equal(normalizeMaxIterations(0), 1);
    assert.equal(normalizeMaxIterations(-10), 1);
    assert.equal(normalizeMaxIterations(200), 200);
    assert.equal(normalizeMaxIterations(1000), MAX_AGENT_ITERATIONS);
    assert.equal(normalizeMaxIterations(1001), MAX_AGENT_ITERATIONS);
    assert.equal(normalizeMaxIterations(Number.NaN), DEFAULT_MAX_ITERATIONS);
  });

  it('blocks stale settings saves after an external config change until reload', async () => {
    env.setHandler('set_config', () => null);
    useAppStore.setState({ configReloadRequired: true });

    const saved = await useAppStore.getState().saveConfig({
      ui: { theme: 'light' },
    });

    assert.equal(saved, false);
    assert.equal(
      env.invocations.some((invocation) => invocation.cmd === 'set_config'),
      false
    );
    assert.match(useAppStore.getState().lastError || '', /Reload Settings/);
  });

  it('applies dark, light, and system themes to documentElement and persists config', async () => {
    env.setHandler('set_config', () => null);
    env.setHandler('get_config', () => structuredClone(DEFAULT_APP_CONFIG));
    env.setHandler('list_providers', () => []);
    env.setHandler('list_servers', () => []);
    env.setHandler('list_skills', () => []);

    useAppStore.getState().setTheme('light');
    assert.equal(env.documentRoot.classList.contains('light'), true);
    assert.equal(env.documentRoot.classList.contains('dark'), false);
    assert.equal(env.documentRoot.dataset.theme, 'light');
    assert.equal(env.documentRoot.style.colorScheme, 'light');

    useAppStore.getState().setTheme('system');
    env.setPrefersDark(true);
    assert.equal(env.documentRoot.dataset.theme, 'dark');
    env.setPrefersDark(false);
    assert.equal(env.documentRoot.dataset.theme, 'light');

    const saved = await useAppStore.getState().saveConfig({
      ui: { theme: 'dark' },
    });
    assert.equal(saved, true);
    assert.equal(useAppStore.getState().theme, 'dark');
    assert.equal(env.documentRoot.dataset.theme, 'dark');

    env.setHandler('reset_config', () => null);
    const resetOk = await useAppStore.getState().resetConfig();
    assert.equal(resetOk, true);
    assert.ok(env.invocations.some((i) => i.cmd === 'reset_config'));
  });

  it('checks signed updater metadata and installs before requesting a restart', async () => {
    const updateMetadata = {
      rid: 42,
      currentVersion: '0.1.16',
      version: '0.1.17',
      body: 'Updater release',
      rawJson: {},
    };
    env.setHandler('plugin:updater|check', () => updateMetadata);
    env.setHandler('plugin:updater|download_and_install', () => null);
    env.setHandler('plugin:resources|close', () => null);
    env.setHandler('plugin:process|restart', () => null);

    const checked = await useAppStore.getState().checkForUpdates();
    assert.equal(checked?.current_version, '0.1.16');
    assert.equal(checked?.latest_version, '0.1.17');
    assert.equal(checked?.update_available, true);

    await useAppStore.getState().installUpdate();
    assert.equal(useAppStore.getState().isInstallingUpdate, false);
    assert.equal(
      env.invocations.some((invocation) => invocation.cmd === 'plugin:updater|download_and_install'),
      true
    );
    assert.equal(
      env.invocations.some((invocation) => invocation.cmd === 'plugin:process|restart'),
      true
    );
  });

  it('surfaces updater installation errors to settings', async () => {
    env.setHandler('plugin:updater|check', () => ({
      rid: 43,
      currentVersion: '0.1.16',
      version: '0.1.17',
      body: 'Updater release',
      rawJson: {},
    }));
    env.setHandler('plugin:updater|download_and_install', () => {
      throw new Error('Update signature verification failed');
    });
    env.setHandler('plugin:resources|close', () => null);

    await useAppStore.getState().installUpdate();

    assert.equal(useAppStore.getState().isInstallingUpdate, false);
    assert.match(useAppStore.getState().lastError || '', /signature verification failed/);
    assert.equal(useAppStore.getState().actionStatus?.type, 'error');
  });

  it('leaves package-managed builds on their system package manager', async () => {
    useAppStore.setState({ updaterDisabled: true });

    assert.equal(await useAppStore.getState().checkForUpdates(true), null);
    await useAppStore.getState().installUpdate();
    assert.equal(
      env.invocations.some((invocation) => invocation.cmd.startsWith('plugin:updater|')),
      false
    );
  });

  it('executes Provider, MCP, and Skills CRUD and surfaces IPC errors to lastError', async () => {
    const addedProvider = {
      id: 'custom-1',
      name: 'Custom',
      provider_type: 'custom',
      base_url: 'http://127.0.0.1:11434/v1',
      models: [],
      enabled: true,
      headers: {},
      status: 'connected',
    };
    env.setHandler('add_provider', () => addedProvider);
    env.setHandler('list_providers', () => [addedProvider]);
    env.setHandler('get_config', () => structuredClone(DEFAULT_APP_CONFIG));
    env.setHandler('list_models', () => [
      {
        id: 'qwen2.5-coder',
        name: 'Qwen 2.5 Coder',
        supports_streaming: true,
        supports_tools: true,
        supports_vision: false,
      },
    ]);
    env.setHandler('set_active_provider', () => null);
    env.setHandler('refresh_provider_models', () => [
      {
        id: 'qwen2.5-coder',
        name: 'Qwen 2.5 Coder',
        supports_streaming: true,
        supports_tools: true,
        supports_vision: false,
      },
    ]);
    env.setHandler('remove_provider', () => null);

    const p = await useAppStore.getState().addProvider({
      id: 'custom-1',
      name: 'Custom',
      provider_type: 'custom',
      base_url: 'http://127.0.0.1:11434/v1',
      api_key: null,
      models: [],
      enabled: true,
      headers: null,
    });
    assert.equal(p?.id, 'custom-1');

    await useAppStore.getState().setActiveProvider('custom-1');
    const models = await useAppStore.getState().refreshProviderModels('custom-1');
    assert.equal(models.length, 1);
    assert.equal(await useAppStore.getState().removeProvider('custom-1'), true);

    const server = {
      id: 'mcp-1',
      name: 'Filesystem',
      transport: { type: 'stdio', command: 'npx', args: [] },
      enabled: true,
      auto_start: false,
      status: 'disconnected',
      tools: [],
    };
    env.setHandler('add_server', () => server);
    env.setHandler('list_servers', () => [server]);
    env.setHandler('connect_server', () => ({ ...server, status: 'connected' }));
    env.setHandler('disconnect_server', () => ({ ...server, status: 'disconnected' }));
    env.setHandler('remove_server', () => null);

    await useAppStore.getState().addServer({
      id: 'mcp-1',
      name: 'Filesystem',
      transport: { type: 'stdio', command: 'npx', args: [] },
      enabled: true,
      auto_start: false,
    });
    const connected = await useAppStore.getState().connectServer('mcp-1');
    assert.equal(connected?.status, 'connected');
    const disconnected = await useAppStore.getState().disconnectServer('mcp-1');
    assert.equal(disconnected?.status, 'disconnected');
    assert.equal(await useAppStore.getState().removeServer('mcp-1'), true);

    const skill = {
      id: 'skill-1',
      name: 'chrome-devtools',
      description: 'Browser debugging',
      version: '1.0.0',
      path: '/skills/chrome-devtools/SKILL.md',
      skill_type: 'user',
      loaded: true,
      source: 'agentsskills',
    };
    env.setHandler('load_skill', () => skill);
    env.setHandler('unload_skill', () => null);
    env.setHandler('reload_skills', () => [skill]);

    const loadedSkill = await useAppStore.getState().loadSkill('skill-1');
    assert.equal(loadedSkill?.loaded, true);
    assert.equal(await useAppStore.getState().unloadSkill('skill-1'), true);
    assert.equal((await useAppStore.getState().reloadSkills()).length, 1);

    env.setReject('connect_server', 'connection refused');
    const failedConnect = await useAppStore.getState().connectServer('mcp-1');
    assert.equal(failedConnect, null);
    assert.match(useAppStore.getState().lastError || '', /connection refused/);
    useAppStore.getState().clearError();
    assert.equal(useAppStore.getState().lastError, null);
  });

  it('creates multi-folder Projects (create on drive, existing Git checkout, SSH host), updates settings, and deletes', async () => {
    let savedConfig = structuredClone(DEFAULT_APP_CONFIG);
    env.setHandler('create_dir', () => null);
    env.setHandler('read_file', (args) => {
      if (String(args?.request?.path || '').includes('/existing-repo/.git/HEAD')) {
        return { content: 'ref: refs/heads/main\n', is_binary: false };
      }
      throw new Error('not a git repo');
    });
    env.setHandler('list_dir', () => ({ entries: [] }));
    env.setHandler('set_config', (args) => {
      savedConfig = structuredClone(args.config);
      return null;
    });
    env.setHandler('get_config', () => savedConfig);

    const created = await useAppStore.getState().createProject({
      name: 'Multi-Folder Project',
      description: 'Frontend + Backend + Remote SSH',
      folders: [
        { path: '/workspace/new-drive-folder', createOnDisk: true },
        { path: '/workspace/existing-repo', createOnDisk: false },
        { path: '/srv/remote-repo', createOnDisk: false, sshHost: 'dev@10.0.0.5' },
      ],
      settings: {
        permission_preset: 'default',
        default_worktree_mode: 'new_worktree',
        system_prompt: 'Project specific instructions',
        allowed_paths: ['/tmp/shared'],
      },
    });

    assert.ok(created);
    assert.equal(created?.name, 'Multi-Folder Project');
    assert.equal(created?.folders.length, 3);
    assert.equal(created?.folders[0].is_git, false);
    assert.equal(created?.folders[1].is_git, true);
    assert.equal(created?.folders[1].git_branch, 'main');
    assert.equal(created?.folders[2].ssh_host, 'dev@10.0.0.5');
    assert.equal(created?.settings.permission_preset, 'default');
    assert.equal(created?.settings.default_worktree_mode, 'new_worktree');
    assert.ok(env.invocations.some((i) => i.cmd === 'create_dir'));

    await useAppStore.getState().addFolderToProject(created!.id, {
      path: '/workspace/extra-folder',
      createOnDisk: true,
    });
    const afterAdd = (useAppStore.getState().config.workspace.projects || []).find(
      (p) => p.id === created!.id
    );
    assert.equal(afterAdd?.folders.length, 4);

    await useAppStore
      .getState()
      .removeFolderFromProject(created!.id, '/workspace/extra-folder');
    const afterRemove = (useAppStore.getState().config.workspace.projects || []).find(
      (p) => p.id === created!.id
    );
    assert.equal(afterRemove?.folders.length, 3);

    await useAppStore.getState().deleteProject(created!.id);
    assert.equal((useAppStore.getState().config.workspace.projects || []).length, 0);
  });

  it('drops a stale command approval override when the preset leaves Always Ask', async () => {
    let savedConfig = structuredClone(DEFAULT_APP_CONFIG);
    env.setHandler('set_config', (args) => {
      savedConfig = structuredClone(args.config);
      return null;
    });
    env.setHandler('get_config', () => savedConfig);

    useAppStore.setState({
      config: {
        ...structuredClone(DEFAULT_APP_CONFIG),
        workspace: {
          ...structuredClone(DEFAULT_APP_CONFIG.workspace),
          projects: [
            {
              id: 'proj-stale',
              name: 'Stale Override',
              description: null,
              folders: [{ path: '/workspace/stale', name: 'stale' }],
              settings: {
                permission_preset: 'always_ask',
                default_worktree_mode: 'local',
                system_prompt: null,
                require_command_approval: true,
                allowed_paths: [],
              },
              created_at: '2026-01-01T00:00:00Z',
              updated_at: '2026-01-01T00:00:00Z',
            },
          ],
        },
      },
    });

    // Always Ask keeps the override, since that preset is what reads it.
    await useAppStore
      .getState()
      .updateProject('proj-stale', { settings: { permission_preset: 'always_ask' } });
    assert.equal(
      (useAppStore.getState().config.workspace.projects || [])[0]?.settings
        .require_command_approval,
      true
    );

    // Moving off Always Ask must clear it, otherwise config.toml keeps claiming a
    // rule the agent never applies.
    await useAppStore
      .getState()
      .updateProject('proj-stale', { settings: { permission_preset: 'inherit_global' } });
    const afterPresetChange = (useAppStore.getState().config.workspace.projects || [])[0];
    assert.equal(afterPresetChange?.settings.permission_preset, 'inherit_global');
    assert.equal(afterPresetChange?.settings.require_command_approval, null);

    // A patch that does not touch settings still clears the stale override.
    await useAppStore.getState().updateProject('proj-stale', { name: 'Renamed' });
    const afterRename = (useAppStore.getState().config.workspace.projects || [])[0];
    assert.equal(afterRename?.name, 'Renamed');
    assert.equal(afterRename?.settings.require_command_approval, null);
  });

  it('preserves backend-mutated config fields when saveConfig saves an unrelated partial update', async () => {
    const backendConfig = structuredClone(DEFAULT_APP_CONFIG);
    backendConfig.mcp.servers = [
      {
        id: 'mcp-chrome',
        name: 'chrome-devtools',
        transport: { type: 'stdio', command: 'npx', args: ['-y', 'chrome-devtools-mcp@latest'] },
        enabled: true,
        auto_start: true,
      },
    ];
    backendConfig.agent.command_allowlist = ['git status'];

    let writtenConfig: typeof DEFAULT_APP_CONFIG | null = null;
    env.setHandler('get_config', () => structuredClone(backendConfig));
    env.setHandler('set_config', (args) => {
      writtenConfig = structuredClone(args.config);
      return null;
    });

    // Frontend still holds stale DEFAULT_APP_CONFIG (empty mcp.servers & allowlist).
    assert.equal(useAppStore.getState().config.mcp.servers.length, 0);
    const saved = await useAppStore.getState().saveConfig({
      ui: { theme: 'light' },
    });

    assert.equal(saved, true);
    assert.equal(writtenConfig?.ui.theme, 'light');
    assert.equal(writtenConfig?.mcp.servers.length, 1);
    assert.equal(writtenConfig?.mcp.servers[0].id, 'mcp-chrome');
    assert.deepEqual(writtenConfig?.agent.command_allowlist, ['git status']);
  });
});

describe('appStore setActiveArtifact tab handling', () => {
  const file = { title: 'a.ts', path: '/w/a.ts', content: 'x' };

  it('keeps the Workspace Files tab when opening a file from it', () => {
    useAppStore.setState({ artifactPaneTab: 'files', activeArtifact: null, artifactPaneOpen: true });
    useAppStore.getState().setActiveArtifact(file);
    assert.equal(useAppStore.getState().artifactPaneTab, 'files');
    assert.equal(useAppStore.getState().activeArtifact?.path, '/w/a.ts');
  });

  it('opens Artifacts for chat artifact cards even from the Files tab', () => {
    useAppStore.setState({ artifactPaneTab: 'files', activeArtifact: null });
    useAppStore.getState().setActiveArtifact({ title: 'plan.md', content: '#' }, 'artifacts');
    assert.equal(useAppStore.getState().artifactPaneTab, 'artifacts');
  });

  it('switches to Artifacts from other tabs by default, and null keeps the tab', () => {
    useAppStore.setState({ artifactPaneTab: 'terminal', activeArtifact: null });
    useAppStore.getState().setActiveArtifact(file);
    assert.equal(useAppStore.getState().artifactPaneTab, 'artifacts');
    useAppStore.setState({ artifactPaneTab: 'files' });
    useAppStore.getState().setActiveArtifact(null);
    assert.equal(useAppStore.getState().artifactPaneTab, 'files');
  });
});
