import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();
const { useConversationStore } = await import('../../src/stores/conversationStore.ts');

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
      pendingQuestions: [],
      pendingApprovals: [],
      loading: false,
      error: null,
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
    assert.equal(useConversationStore.getState().streamingContent, 'Hello world');
    assert.equal(useConversationStore.getState().streamingReasoning, 'Think 1...');
    assert.equal(useConversationStore.getState().streamingMessageId, 'msg-1');

    // New message_id resets stream buffer instead of bleeding across turns
    env.emitEvent('agent-stream-delta', {
      conversation_id: 'conv-a',
      message_id: 'msg-2',
      content_delta: 'Next turn',
      reasoning_delta: 'Think 2',
    });
    assert.equal(useConversationStore.getState().streamingContent, 'Next turn');
    assert.equal(useConversationStore.getState().streamingReasoning, 'Think 2');
    assert.equal(useConversationStore.getState().streamingMessageId, 'msg-2');

    // Background conversation update does not clear active stream
    env.emitEvent('agent-conversation-update', convB);
    assert.equal(useConversationStore.getState().streamingContent, 'Next turn');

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
});
