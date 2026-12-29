import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
const {
  filterPendingForConversation,
  useConversationStore,
} = await import('../../src/stores/conversationStore.ts');
const { useTerminalStore, filterTerminalsForConversation } = await import(
  '../../src/stores/terminalStore.ts'
);
const { useAppStore } = await import('../../src/stores/appStore.ts');

function delay(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

describe('conversationStore', () => {
  beforeEach(() => {
    env.reset();
    useConversationStore.setState({
      conversations: [],
      activeConversationId: null,
      activeConversation: null,
      tasks: [],
      activeTaskId: null,
      streamingContent: '',
      streamingReasoning: '',
      streamingMessageId: null,
      isStreaming: false,
      tokenSpeedHistoryByConversation: {},
      pendingReferencesByConversation: {},
      pendingQuestions: [],
      pendingApprovals: [],
      pendingPlanReviews: [],
      thinkingBubbles: [],
      loading: false,
      error: null,
    });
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
    useAppStore.setState({
      artifactPaneOpen: false,
      artifactPaneTab: 'artifacts',
      composerDraft: '',
    });
  });

  it('routes agent-stream-delta by message_id and ignores non-active conversations', async () => {
    const convA = {
      id: 'conv-a',
      title: 'A',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    const convB = { ...convA, id: 'conv-b', title: 'B' };
    useConversationStore.setState({
      conversations: [convA, convB],
      activeConversationId: 'conv-a',
      activeConversation: convA,
    });

    const cleanup = await useConversationStore.getState().initListeners();
    let streamUpdates = 0;
    const unsubscribe = useConversationStore.subscribe(() => {
      streamUpdates++;
    });

    env.emitEvent('agent-stream-delta', {
      conversation_id: 'conv-b',
      message_id: 'msg-b1',
      content_delta: 'wrong conv',
      reasoning_delta: '',
    });
    assert.equal(useConversationStore.getState().streamingContent, '');

    env.emitEvent('agent-stream-delta', {
      conversation_id: 'conv-a',
      message_id: 'msg-1',
      content_delta: 'Hello ',
      reasoning_delta: 'Think 1',
    });
    env.emitEvent('agent-stream-delta', {
      conversation_id: 'conv-a',
      message_id: 'msg-1',
      content_delta: 'world',
      reasoning_delta: '...',
    });
    for (let i = 0; i < 100; i++) {
      env.emitEvent('agent-stream-delta', {
        conversation_id: 'conv-a',
        message_id: 'msg-1',
        content_delta: '!',
        reasoning_delta: '',
      });
    }
    assert.equal(useConversationStore.getState().streamingContent, '');
    assert.equal(streamUpdates, 0);
    await delay(75);
    assert.equal(
      useConversationStore.getState().streamingContent,
      `Hello world${'!'.repeat(100)}`
    );
    assert.equal(useConversationStore.getState().streamingReasoning, 'Think 1...');
    assert.equal(useConversationStore.getState().streamingMessageId, 'msg-1');
    assert.equal(streamUpdates, 1);

    // New message_id resets stream buffer instead of bleeding across turns
    env.emitEvent('agent-stream-delta', {
      conversation_id: 'conv-a',
      message_id: 'msg-2',
      content_delta: 'Next turn',
      reasoning_delta: 'Think 2',
    });
    await delay(75);
    assert.equal(useConversationStore.getState().streamingContent, 'Next turn');
    assert.equal(useConversationStore.getState().streamingReasoning, 'Think 2');
    assert.equal(useConversationStore.getState().streamingMessageId, 'msg-2');

    // Background conversation update does not clear active stream
    env.emitEvent('agent-conversation-update', convB);
    assert.equal(useConversationStore.getState().streamingContent, 'Next turn');

    cleanup();
    unsubscribe();
  });

  it('deduplicates pending actions and registers conversation listeners once', async () => {
    const cleanupFirst = await useConversationStore.getState().initListeners();
    const cleanupSecond = await useConversationStore.getState().initListeners();

    assert.equal(env.listenerCount('agent-ask-question'), 1);
    assert.equal(env.listenerCount('agent-command-approval'), 1);
    assert.equal(env.listenerCount('agent-plan-review'), 1);

    const question = {
      question_id: 'question-1',
      conversation_id: 'conv-a',
      questions: [{ question: 'Continue?', options: ['yes', 'no'] }],
    };
    const approval = {
      approval_id: 'approval-1',
      conversation_id: 'conv-a',
      command: 'npm test',
      summary: 'Run tests',
    };
    const review = {
      review_id: 'review-1',
      conversation_id: 'conv-a',
      path: '/workspace/plan.md',
      summary: 'Review the plan',
      content: '# Plan',
    };

    env.emitEvent('agent-ask-question', question);
    env.emitEvent('agent-ask-question', question);
    env.emitEvent('agent-command-approval', approval);
    env.emitEvent('agent-command-approval', approval);
    env.emitEvent('agent-plan-review', review);
    env.emitEvent('agent-plan-review', review);

    const state = useConversationStore.getState();
    assert.equal(state.pendingQuestions.length, 1);
    assert.equal(state.pendingApprovals.length, 1);
    assert.equal(state.pendingPlanReviews.length, 1);
    assert.deepEqual(
      filterPendingForConversation(
        [...state.pendingQuestions, { ...question, question_id: 'question-2', conversation_id: 'conv-b' }],
        'conv-a'
      ).map((item) => item.question_id),
      ['question-1']
    );
    assert.deepEqual(
      filterPendingForConversation(
        [
          ...state.pendingApprovals,
          { ...approval, approval_id: 'approval-2', conversation_id: 'conv-b' },
        ],
        'conv-a'
      ).map((item) => item.approval_id),
      ['approval-1']
    );
    assert.deepEqual(
      filterPendingForConversation(
        [
          ...state.pendingPlanReviews,
          { ...review, review_id: 'review-2', conversation_id: 'conv-b' },
        ],
        'conv-a'
      ).map((item) => item.review_id),
      ['review-1']
    );
    assert.deepEqual(filterPendingForConversation(state.pendingApprovals, null), []);

    cleanupFirst();
    assert.equal(env.listenerCount('agent-ask-question'), 1);
    cleanupSecond();
    assert.equal(env.listenerCount('agent-ask-question'), 0);
    assert.equal(env.listenerCount('agent-command-approval'), 0);
    assert.equal(env.listenerCount('agent-plan-review'), 0);
  });

  it('makes submissions for already-resolved pending actions no-ops', async () => {
    await useConversationStore.getState().answerQuestion('stale-question', {});
    await useConversationStore.getState().approveCommand('stale-approval', true);
    await useConversationStore
      .getState()
      .submitPlanReview('stale-review', true, 'Looks good');

    assert.equal(env.invocations.length, 0);
  });

  it('records background tasks without yanking the aux pane to the Tasks tab', async () => {
    const conv = {
      id: 'conv-bg',
      title: 'Bg',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      background_tasks: [],
    };
    useConversationStore.setState({
      conversations: [conv],
      activeConversationId: conv.id,
      activeConversation: conv,
    });
    useAppStore.setState({
      artifactPaneOpen: false,
      artifactPaneTab: 'browser',
    });

    const cleanup = await useConversationStore.getState().initListeners();
    env.emitEvent('agent-bg-task', {
      task_id: 'bg-1',
      conversation_id: conv.id,
      command: 'npm run dev',
      cwd: '/tmp',
      status: 'running',
      output_preview: 'listening on 3000',
    });

    // The task is recorded on the conversation...
    const recorded = useConversationStore
      .getState()
      .conversations.find((c) => c.id === conv.id);
    assert.equal(recorded?.background_tasks?.length, 1);
    assert.equal(recorded?.background_tasks?.[0].status, 'running');
    // ...but the aux pane stays exactly where the user left it.
    assert.equal(useAppStore.getState().artifactPaneOpen, false);
    assert.equal(useAppStore.getState().artifactPaneTab, 'browser');

    cleanup();
  });

  it('opens agent terminals without yanking the chat and hides exited tabs', async () => {
    const convA = {
      id: 'conv-a',
      title: 'A',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    const convB = { ...convA, id: 'conv-b', title: 'B' };
    useConversationStore.setState({
      conversations: [convA, convB],
      activeConversationId: convA.id,
      activeConversation: convA,
    });

    const cleanup = await useConversationStore.getState().initListeners();
    const terminal = (id: string) => ({
      id,
      pid: 1234,
      shell: '/bin/bash',
      args: [],
      cwd: '/tmp',
      cols: 80,
      rows: 24,
      status: 'running' as const,
      created_at: '2026-01-01T00:00:00Z',
      last_activity: '2026-01-01T00:00:00Z',
    });

    env.emitEvent('agent-open-terminal', {
      conversation_id: 'conv-b',
      terminal: terminal('term-b'),
    });
    assert.equal(useConversationStore.getState().activeConversationId, 'conv-a');
    assert.equal(useTerminalStore.getState().activeTerminalId, 'term-b');
    assert.deepEqual(
      filterTerminalsForConversation(
        useTerminalStore.getState().terminals,
        useTerminalStore.getState().terminalOwners,
        convA.id,
        'term-b'
      ).map((item) => item.id),
      ['term-b']
    );
    assert.equal(useAppStore.getState().artifactPaneOpen, true);
    assert.equal(useAppStore.getState().artifactPaneTab, 'terminal');

    env.emitEvent('agent-open-terminal', {
      conversation_id: convA.id,
      terminal: terminal('term-a'),
    });
    assert.equal(useConversationStore.getState().activeConversationId, 'conv-a');
    assert.equal(useTerminalStore.getState().activeTerminalId, 'term-a');
    assert.deepEqual(
      filterTerminalsForConversation(
        useTerminalStore.getState().terminals,
        useTerminalStore.getState().terminalOwners,
        convA.id
      ).map((item) => item.id),
      ['term-a']
    );
    assert.equal(useAppStore.getState().artifactPaneOpen, true);
    assert.equal(useAppStore.getState().artifactPaneTab, 'terminal');

    useTerminalStore.getState().registerTerminal({
      ...terminal('term-exited'),
      status: { exited: 0 },
    }, convA.id);
    assert.deepEqual(
      filterTerminalsForConversation(
        useTerminalStore.getState().terminals,
        useTerminalStore.getState().terminalOwners,
        convA.id
      ).map((item) => item.id),
      ['term-a']
    );
    cleanup();
  });

  it('sendMessage starts streaming and task update stops streaming on completion', async () => {
    const conv = {
      id: 'conv-poll',
      title: 'Poll',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    useConversationStore.setState({
      conversations: [conv],
      activeConversationId: 'conv-poll',
      activeConversation: conv,
    });

    env.setHandler('start_agent_task', () => ({
      id: 'task-1',
      conversation_id: 'conv-poll',
      prompt: 'hi',
      status: 'running',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 0,
      max_iterations: 10,
    }));

    await useConversationStore.getState().sendMessage('conv-poll', 'hi');
    assert.equal(useConversationStore.getState().isStreaming, true);
    assert.equal(useConversationStore.getState().activeTaskId, 'task-1');

    // Simulate the agent task completing via the Tauri event listener
    const cleanup = await useConversationStore.getState().initListeners();
    env.emitEvent('agent-stream-delta', {
      conversation_id: 'conv-poll',
      message_id: 'msg-final',
      content_delta: 'Final buffered output',
      reasoning_delta: '',
    });
    env.emitEvent('agent-task-update', {
      id: 'task-1',
      conversation_id: 'conv-poll',
      prompt: 'hi',
      status: 'completed',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 1,
      max_iterations: 10,
    });
    assert.equal(useConversationStore.getState().isStreaming, false);
    assert.equal(useConversationStore.getState().activeTaskId, null);
    assert.equal(useConversationStore.getState().streamingContent, 'Final buffered output');
    cleanup();
  });

  it('records one speed sample per completed response and keeps it while idle', async () => {
    const conv = {
      id: 'conv-speed',
      title: 'Speed',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    useConversationStore.setState({
      conversations: [conv],
      activeConversationId: conv.id,
      activeConversation: conv,
      tokenSpeedHistoryByConversation: {},
    });

    env.setHandler('start_agent_task', () => ({
      id: 'task-speed',
      conversation_id: conv.id,
      prompt: 'generate',
      status: 'running',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 0,
      max_iterations: 5,
    }));

    await useConversationStore.getState().sendMessage(conv.id, 'generate');
    const cleanup = await useConversationStore.getState().initListeners();
    env.emitEvent('agent-telemetry', {
      conversation_id: conv.id,
      model_state: 'generating',
      tokens_generated: 24,
      tokens_per_sec: 120,
      context_tokens: 100,
      context_limit: 1000,
    });
    env.emitEvent('agent-telemetry', {
      conversation_id: conv.id,
      model_state: 'ready',
      tokens_generated: 0,
      tokens_per_sec: 0,
      context_tokens: 100,
      context_limit: 1000,
    });
    env.emitEvent('agent-task-update', {
      id: 'task-speed',
      conversation_id: conv.id,
      prompt: 'generate',
      status: 'completed',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:01Z',
      iterations: 1,
      max_iterations: 5,
    });

    assert.deepEqual(
      useConversationStore.getState().tokenSpeedHistoryByConversation[conv.id],
      [120]
    );
    useConversationStore.getState().setActiveConversation(null);
    assert.deepEqual(
      useConversationStore.getState().tokenSpeedHistoryByConversation[conv.id],
      [120]
    );
    cleanup();
  });

  it('creates one reasoning bubble per streamed turn and clears them on chat switch', async () => {
    const convA = {
      id: 'conv-thinking-a',
      title: 'A',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    const convB = { ...convA, id: 'conv-thinking-b', title: 'B' };
    useConversationStore.setState({
      conversations: [convA, convB],
      activeConversationId: convA.id,
      activeConversation: convA,
    });

    const cleanup = await useConversationStore.getState().initListeners();
    env.emitEvent('agent-stream-delta', {
      conversation_id: convA.id,
      message_id: 'thinking-turn',
      content_delta: '',
      reasoning_delta: 'Thinking ',
    });
    env.emitEvent('agent-stream-delta', {
      conversation_id: convA.id,
      message_id: 'thinking-turn',
      content_delta: '',
      reasoning_delta: 'continues.',
    });
    await delay(75);

    assert.deepEqual(useConversationStore.getState().thinkingBubbles, [
      {
        id: 'thinking-turn',
        conversation_id: convA.id,
        content: 'Thinking continues.',
      },
    ]);

    useConversationStore.getState().dismissThinkingBubble('thinking-turn');
    env.emitEvent('agent-stream-delta', {
      conversation_id: convA.id,
      message_id: 'thinking-turn',
      content_delta: '',
      reasoning_delta: ' Resumed.',
    });
    await delay(75);
    assert.deepEqual(useConversationStore.getState().thinkingBubbles, [
      {
        id: 'thinking-turn',
        conversation_id: convA.id,
        content: ' Resumed.',
      },
    ]);

    useConversationStore.getState().setActiveConversation(convB.id);
    assert.deepEqual(useConversationStore.getState().thinkingBubbles, []);
    cleanup();
  });

  it('startAgentTask starts streaming and cancelAgentTask stops streaming', async () => {
    env.setHandler('start_agent_task', () => ({
      id: 'task-2',
      conversation_id: 'conv-2',
      prompt: 'run',
      status: 'running',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 0,
      max_iterations: 5,
    }));
    env.setHandler('cancel_agent_task', () => ({
      id: 'task-2',
      conversation_id: 'conv-2',
      prompt: 'run',
      status: 'cancelled',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 0,
      max_iterations: 5,
    }));

    const task = await useConversationStore.getState().startAgentTask('run');
    assert.equal(task?.id, 'task-2');
    assert.equal(useConversationStore.getState().isStreaming, true);

    await useConversationStore.getState().cancelAgentTask('task-2');
    assert.equal(useConversationStore.getState().isStreaming, false);
    assert.equal(useConversationStore.getState().activeTaskId, null);
  });

  it('surfaces IPC errors on answerQuestion/approveCommand and supports clearError + regenerateLastResponse', async () => {
    const conv = {
      id: 'conv-regen',
      title: 'Regen',
      messages: [
        {
          id: 'u-1',
          role: 'user',
          content: 'Explain Rust lifetimes',
          created_at: '2026-01-01T00:00:00Z',
        },
        {
          id: 'a-1',
          role: 'assistant',
          content: 'Old response',
          created_at: '2026-01-01T00:00:00Z',
        },
      ],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    useConversationStore.setState({
      conversations: [conv],
      activeConversationId: 'conv-regen',
      activeConversation: conv,
      pendingQuestions: [
        {
          question_id: 'q-9',
          conversation_id: 'conv-regen',
          questions: [{ question: 'Continue?', options: ['yes', 'no'] }],
        },
      ],
      pendingApprovals: [
        {
          approval_id: 'app-9',
          conversation_id: 'conv-regen',
          command: 'npm test',
          summary: 'Run tests',
        },
      ],
    });

    env.setReject('answer_question', 'question timeout');
    await useConversationStore.getState().answerQuestion('q-9', { q: ['opt'] });
    assert.match(useConversationStore.getState().error || '', /question timeout/);

    useConversationStore.getState().clearError();
    assert.equal(useConversationStore.getState().error, null);

    env.setReject('approve_command', 'approval failed');
    await useConversationStore.getState().approveCommand('app-9', true);
    assert.match(useConversationStore.getState().error || '', /approval failed/);
    useConversationStore.getState().clearError();

    env.setHandler('start_agent_task', () => ({
      id: 'task-regen',
      conversation_id: 'conv-regen',
      prompt: 'Explain Rust lifetimes',
      status: 'completed',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 1,
      max_iterations: 5,
    }));
    env.setHandler('get_conversation', () => conv);
    env.setHandler('get_agent_status', () => ({
      id: 'task-regen',
      conversation_id: 'conv-regen',
      prompt: 'Explain Rust lifetimes',
      status: 'completed',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 1,
      max_iterations: 5,
    }));

    await useConversationStore.getState().regenerateLastResponse();
    const startCall = env.invocations.find((i) => i.cmd === 'start_agent_task');
    assert.equal((startCall?.args as { request: { prompt: string } })?.request.prompt, 'Explain Rust lifetimes');
    // Stop any remaining poll timer via setActiveConversation
    useConversationStore.getState().setActiveConversation(null);
  });

  it('moves existing conversations into a Project and updates worktree_mode', async () => {
    const conv = {
      id: 'conv-move-1',
      title: 'Existing Conversation',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      project_id: null,
      worktree_mode: 'local' as const,
    };
    useConversationStore.setState({
      conversations: [conv],
      activeConversationId: 'conv-move-1',
      activeConversation: conv,
    });

    env.setHandler('create_conversation', (args) => ({
      ...conv,
      project_id: args.project_id || null,
      workspace_path: args.workspace_path || '/workspace/proj-alpha',
      worktree_mode: args.worktree_mode || 'new_worktree',
    }));

    const moved = await useConversationStore
      .getState()
      .moveConversationToProject(
        'conv-move-1',
        'proj-alpha',
        '/workspace/proj-alpha',
        'new_worktree'
      );
    assert.equal(moved?.project_id, 'proj-alpha');
    assert.equal(moved?.workspace_path, '/workspace/proj-alpha');
    assert.equal(moved?.worktree_mode, 'new_worktree');
    assert.equal(useConversationStore.getState().activeConversation?.project_id, 'proj-alpha');
  });

  it('retires pending approvals on agent-command-approval-resolved and terminal task updates', async () => {
    useConversationStore.setState({
      activeConversationId: 'conv-life',
      pendingApprovals: [],
      pendingQuestions: [],
      pendingPlanReviews: [],
    });

    const cleanup = await useConversationStore.getState().initListeners();
    try {
      env.emitEvent('agent-command-approval', {
        approval_id: 'ap-expire',
        conversation_id: 'conv-life',
        command: 'uptime',
        summary: 'Check uptime',
      });
      env.emitEvent('agent-command-approval', {
        approval_id: 'ap-live',
        conversation_id: 'conv-life',
        command: 'ps -o pid,comm',
        summary: 'List processes',
        allowlist_suggestion: 'ps',
      });
      env.emitEvent('agent-command-approval', {
        approval_id: 'ap-other',
        conversation_id: 'conv-other',
        command: 'ls',
        summary: 'List files',
      });
      assert.equal(useConversationStore.getState().pendingApprovals.length, 3);

      // Timeout/retirement removes only the expired card so keyboard shortcuts reach ap-live.
      env.emitEvent('agent-command-approval-resolved', {
        approval_id: 'ap-expire',
        conversation_id: 'conv-life',
        reason: 'timeout',
      });
      assert.deepEqual(
        useConversationStore.getState().pendingApprovals.map((a) => a.approval_id),
        ['ap-live', 'ap-other']
      );

      // Terminal task update clears remaining approvals for conv-life but preserves conv-other.
      env.emitEvent('agent-task-update', {
        id: 'task-life',
        conversation_id: 'conv-life',
        prompt: 'run',
        status: 'cancelled',
        created_at: '2026-01-01T00:00:00Z',
        updated_at: '2026-01-01T00:00:00Z',
        iterations: 1,
        max_iterations: 10,
      });
      assert.deepEqual(
        useConversationStore.getState().pendingApprovals.map((a) => a.approval_id),
        ['ap-other']
      );
    } finally {
      cleanup();
    }
  });

  it('passes always_allow_pattern on approveCommand and restores in place on transport error', async () => {
    const first = {
      approval_id: 'ap-1',
      conversation_id: 'conv-1',
      command: 'ps -o pid,comm',
      summary: 'List processes',
      allowlist_suggestion: 'ps',
    };
    const second = {
      approval_id: 'ap-2',
      conversation_id: 'conv-1',
      command: 'uptime',
      summary: 'Check uptime',
    };
    useConversationStore.setState({ pendingApprovals: [first, second] });

    env.setHandler('approve_command', () => undefined);
    await useConversationStore.getState().approveCommand('ap-1', true, 'ps');
    const call = env.invocations.find((i) => i.cmd === 'approve_command');
    assert.deepEqual(call?.args, {
      approval_id: 'ap-1',
      approved: true,
      always_allow_pattern: 'ps',
    });
    assert.deepEqual(
      useConversationStore.getState().pendingApprovals.map((a) => a.approval_id),
      ['ap-2']
    );

    // Transport error on index 0 restores at index 0 rather than rotating to the end.
    useConversationStore.setState({ pendingApprovals: [first, second] });
    env.setReject('approve_command', 'ipc bridge offline');
    await useConversationStore.getState().approveCommand('ap-1', true);
    assert.deepEqual(
      useConversationStore.getState().pendingApprovals.map((a) => a.approval_id),
      ['ap-1', 'ap-2']
    );
  });

  it('stopActiveConversation falls back to cancel_conversation_tasks when activeTaskId is null', async () => {
    useConversationStore.setState({
      activeConversationId: 'conv-stop',
      activeTaskId: null,
      isStreaming: true,
      pendingApprovals: [
        {
          approval_id: 'ap-stop',
          conversation_id: 'conv-stop',
          command: 'sleep 10',
          summary: 'Wait',
        },
      ],
    });
    env.setHandler('cancel_conversation_tasks', () => []);

    await useConversationStore.getState().stopActiveConversation('conv-stop');
    const cancelCall = env.invocations.find((i) => i.cmd === 'cancel_conversation_tasks');
    assert.deepEqual(cancelCall?.args, { conversation_id: 'conv-stop' });
    assert.equal(useConversationStore.getState().isStreaming, false);
    assert.equal(useConversationStore.getState().isStopping, false);
    assert.equal(useConversationStore.getState().pendingApprovals.length, 0);
  });

  it('sendMessage steers an active streaming task via steer_agent_task instead of blocking', async () => {
    const conv = {
      id: 'conv-steer',
      title: 'Live Co-op',
      messages: [],
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    useConversationStore.setState({
      conversations: [conv],
      activeConversationId: 'conv-steer',
      activeConversation: conv,
      activeTaskId: 'task-live-1',
      isStreaming: true,
      error: null,
    });
    env.setHandler('steer_agent_task', () => true);

    await useConversationStore
      .getState()
      .sendMessage('conv-steer', 'What is this pod error?');

    const steerCall = env.invocations.find((i) => i.cmd === 'steer_agent_task');
    assert.deepEqual(steerCall?.args, {
      conversation_id: 'conv-steer',
      prompt: 'What is this pod error?',
      images: [],
    });
    assert.equal(
      env.invocations.some((i) => i.cmd === 'start_agent_task'),
      false
    );
    assert.equal(useConversationStore.getState().error, null);
    assert.equal(useConversationStore.getState().isStreaming, true);
  });

  it('attaches and removes pending referenced conversations for the active chat and removes quoteConversationInNewChat', () => {
    const state = useConversationStore.getState();
    assert.equal('quoteConversationInNewChat' in state, false);

    state.addReferencedConversation('conv-x', {
      conversation_id: 'conv-y',
      title: 'Conversation Y',
    });
    // Deduplicates identical reference and ignores self-reference
    state.addReferencedConversation('conv-x', {
      conversation_id: 'conv-y',
      title: 'Conversation Y',
    });
    state.addReferencedConversation('conv-x', {
      conversation_id: 'conv-x',
      title: 'Conversation X',
    });
    state.addReferencedConversation('', {
      conversation_id: 'conv-y',
      title: 'Conversation Y',
    });

    assert.deepEqual(
      useConversationStore.getState().pendingReferencesByConversation['conv-x'],
      [{ conversation_id: 'conv-y', title: 'Conversation Y' }]
    );

    state.removeReferencedConversation('conv-x', 'conv-y');
    assert.deepEqual(
      useConversationStore.getState().pendingReferencesByConversation['conv-x'],
      []
    );
  });

  it('clears stream buffer on finalized mid-turn conversation update but preserves partial mid-stream updates', async () => {
    const conv = {
      id: 'conv-mid',
      title: 'Mid-turn',
      messages: [],
      created_at: '2026-12-24T08:17:00Z',
      updated_at: '2026-12-24T08:17:00Z',
    };
    useConversationStore.setState({
      conversations: [conv],
      activeConversationId: conv.id,
      activeConversation: conv,
      isStreaming: true,
    });

    const cleanup = await useConversationStore.getState().initListeners();

    // Stream Round 4 prose
    env.emitEvent('agent-stream-delta', {
      conversation_id: conv.id,
      message_id: 'msg-r4',
      content_delta: 'This is very rich.',
      reasoning_delta: 'Checking files.',
    });
    await delay(75);
    assert.equal(useConversationStore.getState().streamingContent, 'This is very rich.');
    assert.equal(useConversationStore.getState().streamingMessageId, 'msg-r4');

    // Mid-stream steering emits partial assistant message (no tool_calls) + user steering message:
    // stream buffer MUST be preserved so live tokens continue flowing.
    env.emitEvent('agent-conversation-update', {
      ...conv,
      messages: [
        {
          id: 'msg-r4',
          role: 'assistant',
          content: 'This is very',
          created_at: '2026-12-24T08:21:00Z',
        },
        {
          id: 'msg-steer',
          role: 'user',
          content: 'Also check configs',
          created_at: '2026-12-24T08:21:01Z',
        },
      ],
    });
    assert.equal(useConversationStore.getState().streamingContent, 'This is very rich.');
    assert.equal(useConversationStore.getState().streamingReasoning, 'Checking files.');
    assert.equal(useConversationStore.getState().streamingMessageId, 'msg-r4');

    // Finalized Round 4 emits assistant message with tool_calls (and optional tool result):
    // stream buffer MUST clear atomically with activeConversation update.
    env.emitEvent('agent-conversation-update', {
      ...conv,
      messages: [
        {
          id: 'msg-r4',
          role: 'assistant',
          content: 'This is very rich.',
          created_at: '2026-12-24T08:21:00Z',
          tool_calls: [
            {
              id: 'tc-4',
              type: 'function',
              function: { name: 'read_file', arguments: '{"Path":"/tmp/progress.md"}' },
            },
          ],
        },
        {
          id: 'msg-tool-4',
          role: 'tool',
          content: 'ok',
          created_at: '2026-12-24T08:21:00Z',
          tool_call_id: 'tc-4',
          tool_name: 'read_file',
        },
      ],
    });
    const afterFinalized = useConversationStore.getState();
    assert.equal(afterFinalized.streamingContent, '');
    assert.equal(afterFinalized.streamingReasoning, '');
    assert.equal(afterFinalized.streamingMessageId, null);
    assert.equal(afterFinalized.activeConversation?.messages.length, 2);

    cleanup();
  });
});

describe('retryLastPrompt', () => {
  const seed = (messages: any[]) => {
    const conv = { id: 'c1', title: 't', messages, created_at: '', updated_at: '' } as any;
    useConversationStore.setState({ conversations: [conv], activeConversationId: 'c1', activeConversation: conv, isStreaming: false, error: 'boom' });
  };
  const users = () => useConversationStore.getState().conversations[0].messages.filter((m: any) => m.role === 'user');
  it('resends a failed prompt without duplicating it', async () => {
    seed([{ id: 'u1', role: 'user', content: 'hi', created_at: '' }]);
    await useConversationStore.getState().retryLastPrompt();
    assert.deepEqual(users().map((m: any) => m.content), ['hi']);
  });
  it('regenerate drops the old reply and keeps one prompt', async () => {
    seed([{ id: 'u1', role: 'user', content: 'hi', created_at: '' }, { id: 'a1', role: 'assistant', content: 'old', created_at: '' }]);
    await useConversationStore.getState().regenerateLastResponse();
    const msgs = useConversationStore.getState().conversations[0].messages;
    assert.deepEqual(users().map((m: any) => m.content), ['hi']);
    assert.ok(!msgs.some((m: any) => m.content === 'old'));
  });
  it('tells the backend it is a retry', async () => {
    seed([{ id: 'u1', role: 'user', content: 'hi', created_at: '' }]);
    env.invocations.length = 0;
    await useConversationStore.getState().retryLastPrompt();
    const start = env.invocations.find((i: any) => i.cmd === 'start_agent_task');
    assert.ok(start, 'start_agent_task was not invoked');
    assert.equal(JSON.stringify(start.args).includes('"retry":true'), true);
  });
});
