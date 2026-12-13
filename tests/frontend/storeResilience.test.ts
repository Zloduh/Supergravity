import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
const { useConversationStore } = await import('../../src/stores/conversationStore.ts');
const { useTerminalStore } = await import('../../src/stores/terminalStore.ts');

function delay(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function conv(id: string, title: string) {
  return {
    id,
    title,
    messages: [],
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  };
}

describe('store resilience (backlog entry 26)', () => {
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
      pendingQuestions: [],
      pendingApprovals: [],
      pendingPlanReviews: [],
      thinkingBubbles: [],
      error: null,
    });
    useTerminalStore.setState({
      terminals: [],
      output: new Map(),
      outputTruncated: new Set(),
      closedTerminalIds: new Set(),
      error: null,
    });
  });

  it('keeps streamingContent when a conversation update arrives mid-stream', async () => {
    const convA = conv('conv-a', 'A');
    useConversationStore.setState({
      conversations: [convA],
      activeConversationId: 'conv-a',
      activeConversation: convA,
      isStreaming: true,
      streamingMessageId: 'msg-1',
    });

    const cleanup = await useConversationStore.getState().initListeners();
    env.emitEvent('agent-stream-delta', {
      conversation_id: 'conv-a',
      message_id: 'msg-1',
      content_delta: 'partial ',
      reasoning_delta: '',
    });
    await delay(75);
    assert.equal(useConversationStore.getState().streamingContent, 'partial ');

    env.emitEvent('agent-conversation-update', {
      ...convA,
      title: 'A renamed',
    });
    assert.equal(useConversationStore.getState().streamingContent, 'partial ');
    assert.equal(useConversationStore.getState().isStreaming, true);
    cleanup();
  });

  it('restores the approval card and sets error when approve IPC fails', async () => {
    env.setReject('approve_command', 'backend down');
    const approval = {
      approval_id: 'ap-1',
      conversation_id: 'conv-a',
      command: 'rm -rf build',
      summary: 'remove build dir',
    };
    useConversationStore.setState({ pendingApprovals: [approval] });

    await useConversationStore.getState().approveCommand('ap-1', true);
    const state = useConversationStore.getState();
    assert.deepEqual(state.pendingApprovals, [approval]);
    assert.match(state.error ?? '', /backend down/);
  });

  it('restores the question card when answer IPC fails', async () => {
    env.setReject('answer_question', 'no bridge');
    const question = {
      question_id: 'q-1',
      conversation_id: 'conv-a',
      questions: [{ question: 'Pick one', options: ['a', 'b'] }],
    };
    useConversationStore.setState({ pendingQuestions: [question] });

    await useConversationStore.getState().answerQuestion('q-1', { 'Pick one': ['a'] });
    const state = useConversationStore.getState();
    assert.deepEqual(state.pendingQuestions, [question]);
    assert.match(state.error ?? '', /no bridge/);
  });

  it('restores the plan review card when review IPC fails', async () => {
    env.setReject('answer_question', 'no bridge');
    const review = {
      review_id: 'pr-1',
      conversation_id: 'conv-a',
      path: 'PLAN.md',
      summary: 'plan',
      content: '# plan',
    };
    useConversationStore.setState({ pendingPlanReviews: [review] });

    await useConversationStore.getState().submitPlanReview('pr-1', true);
    const state = useConversationStore.getState();
    assert.deepEqual(state.pendingPlanReviews, [review]);
    assert.match(state.error ?? '', /no bridge/);
  });

  it('ignores failures for tasks in a non-active conversation', async () => {
    const convA = conv('conv-a', 'A');
    useConversationStore.setState({
      conversations: [convA],
      activeConversationId: 'conv-a',
      activeConversation: convA,
      activeTaskId: 'task-a',
    });

    const cleanup = await useConversationStore.getState().initListeners();
    env.emitEvent('agent-task-update', {
      id: 'task-b',
      conversation_id: 'conv-b',
      prompt: 'hi',
      status: 'failed',
      error: 'kaput',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      iterations: 1,
      max_iterations: 10,
    });
    await delay(10);
    assert.equal(useConversationStore.getState().error, null);
    cleanup();
  });

  it('batches terminal output into the reactive store but forwards chunks immediately', async () => {
    const chunks: string[] = [];
    const unsubscribe = useTerminalStore.getState().subscribeOutput('term-batch', (c) => {
      chunks.push(c);
    });

    useTerminalStore.getState().appendOutput('term-batch', 'hello ');
    useTerminalStore.getState().appendOutput('term-batch', 'world');
    assert.deepEqual(chunks, ['hello ', 'world']);
    assert.equal(useTerminalStore.getState().output.get('term-batch') ?? '', '');

    await delay(150);
    assert.equal(useTerminalStore.getState().output.get('term-batch'), 'hello world');
    unsubscribe();
  });

  it('repairs a split surrogate pair when truncating terminal output', async () => {
    useTerminalStore
      .getState()
      .appendOutput('term-surrogate', 'x'.repeat(499_000) + '\uD83D');
    useTerminalStore
      .getState()
      .appendOutput('term-surrogate', '\uDE00' + 'y'.repeat(499_999));

    const output = useTerminalStore.getState().output.get('term-surrogate') ?? '';
    assert.equal(output.length, 499_999);
    assert.equal(output.charCodeAt(0), 'y'.charCodeAt(0));
    assert.ok(useTerminalStore.getState().outputTruncated.has('term-surrogate'));
  });
});