import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
const { useTerminalStore, formatTerminalStatus, filterTerminalsForConversation } = await import(
  '../../src/stores/terminalStore.ts'
);
const { onTerminalStateRequest, respondTerminalState } = await import(
  '../../src/ipc/terminal.ts'
);

function delay(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

describe('terminalStore', () => {
  beforeEach(() => {
    env.reset();
    useTerminalStore.setState({
      terminals: [],
      activeTerminalId: null,
      activeSurface: null,
      terminalOwners: new Map(),
      terminalSelections: new Map(),
      output: new Map(),
      outputTruncated: new Set(),
      closedTerminalIds: new Set(),
      loading: false,
      error: null,
    });
  });

  it('spawns, writes, resizes, kills terminals with snake_case IPC args', async () => {
    env.setHandler('spawn_terminal', (args) => {
      const req = (args as { request: Record<string, unknown> }).request;
      return {
        id: 'term-1',
        pid: 1234,
        shell: (req.shell as string) || '/bin/bash',
        args: [],
        cwd: (req.cwd as string) || '/workspace',
        cols: (req.cols as number) || 80,
        rows: (req.rows as number) || 24,
        status: 'starting',
        created_at: '2026-01-01T00:00:00Z',
        last_activity: '2026-01-01T00:00:00Z',
      };
    });
    env.setHandler('write_terminal', () => null);
    env.setHandler('resize_terminal', () => ({
      terminal_id: 'term-1',
      requested_cols: 120,
      requested_rows: 40,
      actual_cols: 120,
      actual_rows: 40,
    }));
    env.setHandler('kill_terminal', () => null);

    const term = await useTerminalStore
      .getState()
      .spawnTerminal(undefined, '/workspace', 100, 30, 'conv-a');
    assert.equal(term?.id, 'term-1');
    assert.equal(useTerminalStore.getState().activeTerminalId, 'term-1');

    const spawnCall = env.invocations.find((i) => i.cmd === 'spawn_terminal');
    assert.deepEqual(spawnCall?.args, {
      request: { shell: null, cwd: '/workspace', cols: 100, rows: 30 },
      conversation_id: 'conv-a',
    });
    assert.equal(useTerminalStore.getState().terminalOwners.get('term-1'), 'conv-a');

    env.setHandler('focus_terminal_for_conversation', () => ({
      ...term,
      conversation_id: 'conv-a',
    }));
    await useTerminalStore.getState().setActiveTerminal('term-1', 'conv-a');
    assert.equal(useTerminalStore.getState().terminals[0].conversation_id, 'conv-a');
    assert.deepEqual(
      env.invocations.find((invocation) => invocation.cmd === 'focus_terminal_for_conversation')
        ?.args,
      { terminal_id: 'term-1', conversation_id: 'conv-a' }
    );
    env.setHandler('clear_ui_focused_terminal', () => null);
    await useTerminalStore.getState().setActiveTerminal(null, 'conv-a');
    assert.ok(
      env.invocations.some(
        (invocation) => invocation.cmd === 'clear_ui_focused_terminal'
      )
    );

    await useTerminalStore.getState().writeToTerminal('term-1', 'ls -la\n');
    const writeCall = env.invocations.find((i) => i.cmd === 'write_terminal');
    assert.deepEqual(writeCall?.args, {
      request: { terminal_id: 'term-1', data: 'ls -la\n' },
    });

    const resizeResult = await useTerminalStore.getState().resizeTerminal('term-1', 120, 40);
    const resizeCall = env.invocations.find((i) => i.cmd === 'resize_terminal');
    assert.deepEqual(resizeCall?.args, {
      request: { terminal_id: 'term-1', cols: 120, rows: 40 },
    });
    assert.equal(useTerminalStore.getState().terminals[0].cols, 120);
    assert.deepEqual(resizeResult, {
      terminal_id: 'term-1',
      requested_cols: 120,
      requested_rows: 40,
      actual_cols: 120,
      actual_rows: 40,
    });

    useTerminalStore.getState().setTerminalSelection('term-1', 'process row');
    await useTerminalStore.getState().killTerminal('term-1');
    const killCall = env.invocations.find((i) => i.cmd === 'kill_terminal');
    assert.deepEqual(killCall?.args, { terminal_id: 'term-1' });
    assert.equal(useTerminalStore.getState().terminals.length, 0);
    assert.equal(useTerminalStore.getState().activeTerminalId, null);
    assert.equal(useTerminalStore.getState().terminalSelections.has('term-1'), false);
    useTerminalStore.getState().appendOutput('term-1', 'late output');
    assert.equal(useTerminalStore.getState().output.has('term-1'), false);
  });

  it('handles terminal-output, terminal-status transitions, chunk subscriptions, and clearOutput', async () => {
    useTerminalStore.setState({
      terminals: [
        {
          id: 'term-2',
          shell: '/bin/bash',
          args: [],
          cwd: '/tmp',
          cols: 80,
          rows: 24,
          status: 'starting',
          created_at: '2026-01-01T00:00:00Z',
          last_activity: '2026-01-01T00:00:00Z',
        },
      ],
      activeTerminalId: 'term-2',
    });

    const cleanup = await useTerminalStore.getState().initListeners();
    const cleanupSecond = await useTerminalStore.getState().initListeners();
    assert.equal(env.listenerCount('terminal-output'), 1);
    assert.equal(env.listenerCount('terminal-status'), 1);

    const chunks: string[] = [];
    let clearedCount = 0;
    const unsubChunk = useTerminalStore.getState().subscribeOutput('term-2', (c) => chunks.push(c));
    const unsubClear = useTerminalStore.getState().subscribeClear('term-2', () => {
      clearedCount += 1;
    });

    env.emitEvent('terminal-status', { terminal_id: 'term-2', status: 'running' });
    assert.equal(useTerminalStore.getState().terminals[0].status, 'running');

    env.emitEvent('terminal-output', { terminal_id: 'term-2', data: 'hello ' });
    env.emitEvent('terminal-output', { terminal_id: 'term-2', data: 'pty\r\n' });
    // Reactive store output is batched; subscribers above already saw every chunk.
    await delay(150);
    assert.equal(useTerminalStore.getState().output.get('term-2'), 'hello pty\r\n');
    assert.deepEqual(chunks, ['hello ', 'pty\r\n']);

    env.emitEvent('terminal-status', { terminal_id: 'term-2', status: { exited: 1 } });
    assert.deepEqual(useTerminalStore.getState().terminals[0].status, { exited: 1 });
    assert.equal(
      formatTerminalStatus(useTerminalStore.getState().terminals[0].status).label,
      'exited (1)'
    );

    useTerminalStore.getState().clearOutput('term-2');
    assert.equal(useTerminalStore.getState().output.get('term-2'), '');
    assert.equal(clearedCount, 1);

    unsubChunk();
    unsubClear();
    cleanup();
    assert.equal(env.listenerCount('terminal-output'), 1);
    cleanupSecond();
    assert.equal(env.listenerCount('terminal-output'), 0);
    assert.equal(env.listenerCount('terminal-status'), 0);
  });

  it('keeps agent terminals scoped to their conversation and reports truncated output', () => {
    const now = '2026-01-01T00:00:00Z';
    const terminal = (id: string) => ({
      id,
      pid: 1234,
      shell: '/bin/bash',
      args: [],
      cwd: '/tmp',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      created_at: now,
      last_activity: now,
    });

    useTerminalStore.getState().registerTerminal(terminal('conv-a-term'), 'conv-a');
    useTerminalStore.getState().registerTerminal(terminal('conv-b-term'), 'conv-b', false);

    const state = useTerminalStore.getState();
    assert.deepEqual(
      filterTerminalsForConversation(state.terminals, state.terminalOwners, 'conv-a').map(
        (item) => item.id
      ),
      ['conv-a-term']
    );
    assert.deepEqual(filterTerminalsForConversation(state.terminals, state.terminalOwners, null), []);
    assert.equal(state.activeTerminalId, 'conv-a-term');

    useTerminalStore.getState().appendOutput('conv-a-term', 'x'.repeat(500_001));
    assert.equal(useTerminalStore.getState().output.get('conv-a-term')?.length, 500_000);
    assert.equal(useTerminalStore.getState().outputTruncated.has('conv-a-term'), true);

    useTerminalStore.getState().clearOutput('conv-a-term');
    assert.equal(useTerminalStore.getState().outputTruncated.has('conv-a-term'), false);
  });

  it('keeps selection text isolated by terminal and clears only the matching terminal', () => {
    const now = '2026-01-01T00:00:00Z';
    const terminal = (id: string) => ({
      id,
      shell: '/bin/bash',
      args: [],
      cwd: '/tmp',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      created_at: now,
      last_activity: now,
    });

    useTerminalStore.getState().registerTerminal(terminal('term-a'), 'conv-a');
    useTerminalStore.getState().registerTerminal(terminal('term-b'), 'conv-a', false);
    useTerminalStore.getState().setTerminalSelection('term-a', 'error from A');
    useTerminalStore.getState().setTerminalSelection('term-b', 'pod from B');
    useTerminalStore.getState().setActiveTerminal('term-b');

    assert.equal(useTerminalStore.getState().terminalSelections.get('term-a'), 'error from A');
    assert.equal(useTerminalStore.getState().terminalSelections.get('term-b'), 'pod from B');

    useTerminalStore.getState().setTerminalSelection('term-a', '');
    assert.equal(useTerminalStore.getState().terminalSelections.has('term-a'), false);
    assert.equal(useTerminalStore.getState().terminalSelections.get('term-b'), 'pod from B');
  });

  it('keeps the terminal-state bridge alive after a tab closes', async () => {
    const now = '2026-01-01T00:00:00Z';
    const terminal = (id: string) => ({
      id,
      conversation_id: 'conv-a',
      shell: '/bin/bash',
      args: [],
      cwd: '/tmp',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      created_at: now,
      last_activity: now,
    });
    useTerminalStore.setState({
      terminals: [terminal('term-1'), terminal('term-2')],
      terminalOwners: new Map([
        ['term-1', 'conv-a'],
        ['term-2', 'conv-a'],
      ]),
    });
    env.setHandler('kill_terminal', () => null);

    let received: unknown;
    const unlisten = await onTerminalStateRequest((payload) => {
      received = payload;
    });
    await useTerminalStore.getState().killTerminal('term-1');
    assert.equal(useTerminalStore.getState().terminals[0].id, 'term-2');
    assert.equal(env.listenerCount('terminal-state-request'), 1);

    const request = {
      request_id: 'request-1',
      conversation_id: 'conv-a',
      terminal_id: 'term-1',
      request_type: 'selection',
      max_chars: 1200,
    };
    env.emitEvent('terminal-state-request', request);
    assert.deepEqual(received, request);

    const response = {
      kind: 'selection' as const,
      selection: {
        status: 'available' as const,
        bridge_reached: true,
        terminal_id: 'term-1',
        resolution: 'focused' as const,
        candidates: [],
        captured_at: '2026-01-01T00:00:00Z',
        terminal_shell: '/bin/bash',
        selection: 'selected process row',
        has_selection: true,
        truncated: false,
        reason: null,
      },
    };
    env.setHandler('respond_terminal_state', () => true);
    assert.equal(
      await respondTerminalState(request.request_id, response),
      true
    );
    assert.deepEqual(
      env.invocations.find((invocation) => invocation.cmd === 'respond_terminal_state')?.args,
      { request_id: request.request_id, response }
    );

    const writebackRequest = {
      request_id: 'request-2',
      conversation_id: 'conv-a',
      terminal_id: 'term-1',
      terminal_shell: '/bin/bash',
      request_type: 'draft_writeback',
      max_chars: 16000,
      selected_text: 'old value',
      replacement_text: 'new value',
      writeback_mode: 'replace_draft',
    };
    env.emitEvent('terminal-state-request', writebackRequest);
    assert.deepEqual(received, writebackRequest);
    const writebackResponse = {
      kind: 'draft_writeback' as const,
      result: {
        terminal_id: 'term-1',
        bridge_reached: true,
        status: 'applied' as const,
        resolution: 'focused' as const,
        candidates: [],
        mode: 'replace_draft' as const,
        reason: null,
      },
    };
    assert.equal(
      await respondTerminalState(writebackRequest.request_id, writebackResponse),
      true
    );

    unlisten();
    assert.equal(env.listenerCount('terminal-state-request'), 0);
  });

  it('surfaces IPC errors and supports browser demo mode when !isTauri()', async () => {
    env.setReject('spawn_terminal', 'pty allocation failed');
    const failed = await useTerminalStore.getState().spawnTerminal();
    assert.equal(failed, null);
    assert.match(useTerminalStore.getState().error || '', /pty allocation failed/);
    useTerminalStore.getState().clearError();
    assert.equal(useTerminalStore.getState().error, null);

    env.uninstallTauri();
    const demo = await useTerminalStore.getState().spawnTerminal(undefined, '/demo');
    assert.ok(demo && demo.id.startsWith('demo-term-'));
    await useTerminalStore.getState().writeToTerminal(demo.id, 'echo hi\r');
    await delay(150);
    assert.match(useTerminalStore.getState().output.get(demo.id) || '', /Supergravity Demo Terminal/);
  });

  it('deduplicates repeated focus IPCs and preserves terminals/terminalOwners references when unchanged', async () => {
    const now = '2026-01-01T00:00:00Z';
    const term1 = {
      id: 'term-1',
      conversation_id: 'conv-a',
      pid: 1234,
      shell: '/bin/zsh',
      args: [],
      cwd: '/workspace',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      created_at: now,
      last_activity: now,
    };
    useTerminalStore.setState({
      terminals: [term1],
      terminalOwners: new Map([['term-1', 'conv-a']]),
      activeTerminalId: 'term-1',
    });

    env.setHandler('focus_terminal_for_conversation', () => ({ ...term1 }));
    env.setHandler('clear_ui_focused_terminal', () => null);

    const initialTerminalsRef = useTerminalStore.getState().terminals;
    const initialOwnersRef = useTerminalStore.getState().terminalOwners;

    // First call invokes once; returned terminal is identical so refs stay intact.
    await useTerminalStore.getState().setActiveTerminal('term-1', 'conv-a');
    // Subsequent identical calls are deduplicated (even concurrent or repeated).
    await Promise.all([
      useTerminalStore.getState().setActiveTerminal('term-1', 'conv-a'),
      useTerminalStore.getState().syncUiFocusedTerminal('term-1', 'conv-a'),
    ]);
    await useTerminalStore.getState().setActiveTerminal('term-1', 'conv-a');

    assert.equal(
      env.invocations.filter((i) => i.cmd === 'focus_terminal_for_conversation').length,
      1
    );
    assert.equal(useTerminalStore.getState().terminals, initialTerminalsRef);
    assert.equal(useTerminalStore.getState().terminalOwners, initialOwnersRef);

    // syncUiFocusedTerminal(null, ...) clears Rust focus once without wiping activeTerminalId.
    await useTerminalStore.getState().syncUiFocusedTerminal(null, 'conv-a');
    await useTerminalStore.getState().syncUiFocusedTerminal(null, 'conv-a');
    assert.equal(
      env.invocations.filter((i) => i.cmd === 'clear_ui_focused_terminal').length,
      1
    );
    assert.equal(useTerminalStore.getState().activeTerminalId, 'term-1');

    // Switching back invokes focus_terminal_for_conversation again.
    await useTerminalStore.getState().setActiveTerminal('term-1', 'conv-a');
    assert.equal(
      env.invocations.filter((i) => i.cmd === 'focus_terminal_for_conversation').length,
      2
    );

    // IPC error resets the dedupe guard so a retry is not suppressed.
    env.setReject('clear_ui_focused_terminal', 'transient failure');
    await useTerminalStore.getState().syncUiFocusedTerminal(null, 'conv-a');
    assert.match(useTerminalStore.getState().error || '', /transient failure/);
    useTerminalStore.getState().clearError();
    env.setHandler('clear_ui_focused_terminal', () => null);
    await useTerminalStore.getState().syncUiFocusedTerminal(null, 'conv-a');
    assert.equal(
      env.invocations.filter((i) => i.cmd === 'clear_ui_focused_terminal').length,
      3
    );
  });

  it('ignores stale out-of-order focus_terminal_for_conversation responses', async () => {
    const now = '2026-01-01T00:00:00Z';
    const makeTerm = (id: string) => ({
      id,
      conversation_id: 'conv-a',
      pid: 100,
      shell: '/bin/zsh',
      args: [],
      cwd: '/workspace',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      created_at: now,
      last_activity: now,
    });
    const termA = makeTerm('term-a');
    const termB = makeTerm('term-b');

    useTerminalStore.setState({
      terminals: [termA, termB],
      terminalOwners: new Map([
        ['term-a', 'conv-a'],
        ['term-b', 'conv-a'],
      ]),
    });

    let resolveFirst!: (val: unknown) => void;
    let callCount = 0;
    env.setHandler('focus_terminal_for_conversation', () => {
      callCount += 1;
      if (callCount === 1) {
        return new Promise((resolve) => {
          resolveFirst = resolve;
        });
      }
      return { ...termB, cols: 120 };
    });

    const firstPromise = useTerminalStore.getState().setActiveTerminal('term-a', 'conv-a');
    const secondPromise = useTerminalStore.getState().setActiveTerminal('term-b', 'conv-a');
    await secondPromise;

    // Now resolve the stale first response with mutated fields; it must be ignored.
    resolveFirst({ ...termA, cols: 999 });
    await firstPromise;

    const state = useTerminalStore.getState();
    assert.equal(state.activeTerminalId, 'term-b');
    assert.equal(state.terminals.find((t) => t.id === 'term-a')?.cols, 80);
    assert.equal(state.terminals.find((t) => t.id === 'term-b')?.cols, 120);
  });

  it('manages co-op mode, keystroke HUD, visual highlight, and watch badge with cleanup on kill', async () => {
    const now = '2026-01-01T00:00:00Z';
    const term = {
      id: 'term-coop',
      conversation_id: 'conv-a',
      pid: 42,
      shell: '/bin/zsh',
      args: [],
      cwd: '/workspace',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      coop_mode: 'drive' as const,
      created_at: now,
      last_activity: now,
    };
    useTerminalStore.setState({ terminals: [term], activeTerminalId: 'term-coop' });
    env.setHandler('set_terminal_coop_mode', (args: { terminal_id: string; mode: string }) => ({
      ...term,
      coop_mode: args.mode,
    }));
    env.setHandler('kill_terminal', () => null);

    await useTerminalStore.getState().setTerminalCoopMode('term-coop', 'watch');
    assert.equal(
      useTerminalStore.getState().terminals.find((t) => t.id === 'term-coop')?.coop_mode,
      'watch'
    );
    assert.deepEqual(
      env.invocations.find((i) => i.cmd === 'set_terminal_coop_mode')?.args,
      { terminal_id: 'term-coop', mode: 'watch' }
    );

    useTerminalStore.getState().setAgentInputHud({
      terminal_id: 'term-coop',
      summary: '↑ ↵',
      bytes_written: 4,
      timestamp_ms: 1000,
    });
    assert.equal(useTerminalStore.getState().agentInputHud.get('term-coop')?.summary, '↑ ↵');

    useTerminalStore.getState().setTerminalHighlight({
      terminal_id: 'term-coop',
      row_start: 2,
      row_end: 4,
      path: [
        { row: 2, col: 4 },
        { row: 2, col: 18 },
        { row: 4, col: 18 },
      ],
      color: 'orange',
      label: 'Planned route',
      duration_ms: 5000,
    });
    const storedHighlight = useTerminalStore.getState().terminalHighlights.get('term-coop');
    assert.equal(storedHighlight?.label, 'Planned route');
    assert.equal(storedHighlight?.color, 'orange');
    assert.equal(storedHighlight?.path?.length, 3);

    useTerminalStore.getState().setTerminalWatching('term-coop', true);
    assert.equal(useTerminalStore.getState().watchingTerminals.has('term-coop'), true);

    await useTerminalStore.getState().killTerminal('term-coop');
    assert.equal(useTerminalStore.getState().agentInputHud.has('term-coop'), false);
    assert.equal(useTerminalStore.getState().terminalHighlights.has('term-coop'), false);
    assert.equal(useTerminalStore.getState().watchingTerminals.has('term-coop'), false);
  });

  it('toggles per-tab mcp_shared via IPC command and updates on backend event', async () => {
    const now = '2026-01-01T00:00:00Z';
    const term = {
      id: 'term-mcp',
      conversation_id: 'conv-a',
      pid: 77,
      shell: '/bin/zsh',
      args: [],
      cwd: '/workspace',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      coop_mode: 'drive' as const,
      mcp_shared: false,
      created_at: now,
      last_activity: now,
    };
    useTerminalStore.setState({ terminals: [term], activeTerminalId: 'term-mcp' });
    env.setHandler('set_terminal_mcp_shared', (args: { terminal_id: string; shared: boolean }) => ({
      ...term,
      mcp_shared: args.shared,
    }));

    await useTerminalStore.getState().setTerminalMcpShared('term-mcp', true);
    assert.equal(
      useTerminalStore.getState().terminals.find((t) => t.id === 'term-mcp')?.mcp_shared,
      true
    );
    assert.deepEqual(
      env.invocations.find((i) => i.cmd === 'set_terminal_mcp_shared')?.args,
      { terminal_id: 'term-mcp', shared: true }
    );

    // Backend-initiated unshare updates store state directly as well.
    const cleanup = await useTerminalStore.getState().initListeners();
    try {
      env.emitEvent('terminal-mcp-shared', {
        terminal_id: 'term-mcp',
        mcp_shared: false,
      });
      assert.equal(
        useTerminalStore.getState().terminals.find((t) => t.id === 'term-mcp')?.mcp_shared,
        false
      );
    } finally {
      cleanup();
    }
  });
});
