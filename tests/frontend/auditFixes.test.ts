import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { useAppStore } from '../../src/stores/appStore';
import { useConversationStore } from '../../src/stores/conversationStore';
import { filterTerminalsForConversation } from '../../src/stores/terminalStore';

describe('Audit fixes: cross-conversation isolation & cleanup', () => {
  it('setActiveConversation clears activeTaskId and isStopping when switching chats', () => {
    useConversationStore.setState({
      conversations: [
        { id: 'c1', title: 'C1', created_at: '', updated_at: '', messages: [] } as never,
        { id: 'c2', title: 'C2', created_at: '', updated_at: '', messages: [] } as never,
      ],
      activeConversationId: 'c1',
      activeTaskId: 'task-1',
      isStopping: true,
    });

    useConversationStore.getState().setActiveConversation('c2');
    assert.equal(useConversationStore.getState().activeConversationId, 'c2');
    assert.equal(useConversationStore.getState().activeTaskId, null);
    assert.equal(useConversationStore.getState().isStopping, false);
  });

  it('deleteConversation prunes pending approvals, questions, plan reviews, and references', async () => {
    useConversationStore.setState({
      conversations: [
        { id: 'del-1', title: 'Delete Me', created_at: '', updated_at: '', messages: [] } as never,
        { id: 'keep-2', title: 'Keep', created_at: '', updated_at: '', messages: [] } as never,
      ],
      activeConversationId: 'del-1',
      activeTaskId: 'task-del',
      pendingApprovals: [
        { approval_id: 'a1', conversation_id: 'del-1', command: 'rm -rf x', summary: 'x' } as never,
        { approval_id: 'a2', conversation_id: 'keep-2', command: 'ls', summary: 'ls' } as never,
      ],
      pendingQuestions: [
        { question_id: 'q1', conversation_id: 'del-1', questions: [] } as never,
      ],
      pendingPlanReviews: [
        { review_id: 'r1', conversation_id: 'del-1', title: 'Plan', plan: 'p' } as never,
      ],
      pendingReferencesByConversation: {
        'del-1': [{ conversation_id: 'keep-2', title: 'Keep' }],
        'keep-2': [{ conversation_id: 'other', title: 'Other' }],
      },
    });

    await useConversationStore.getState().deleteConversation('del-1');
    const state = useConversationStore.getState();
    assert.equal(state.activeTaskId, null);
    assert.deepEqual(
      state.pendingApprovals.map((a) => a.approval_id),
      ['a2']
    );
    assert.equal(state.pendingQuestions.length, 0);
    assert.equal(state.pendingPlanReviews.length, 0);
    assert.equal(state.pendingReferencesByConversation['del-1'], undefined);
    assert.equal(state.pendingReferencesByConversation['keep-2']?.length, 1);
  });

  it('filterTerminalsForConversation does not leak activeTerminalId across conversations', () => {
    const terminals = [
      {
        id: 't-a',
        conversation_id: 'conv-a',
        pid: 1,
        shell: '/bin/zsh',
        args: [],
        cwd: '/tmp',
        cols: 80,
        rows: 24,
        status: 'running',
        created_at: '',
        last_activity: '',
      },
    ] as never;
    const owners = new Map([['t-a', 'conv-a']]);

    const visibleInB = filterTerminalsForConversation(terminals, owners, 'conv-b');
    assert.equal(visibleInB.length, 0);
  });

  it('syncConversationContext clears stale artifacts and activeArtifact on chat switch', () => {
    useConversationStore.setState({ activeConversationId: 'art-a' });
    useAppStore.setState({
      artifacts: [{ name: 'old.md', path: '/tmp/old.md', updated_at: '1' } as never],
      activeArtifact: { title: 'old.md', path: '/tmp/old.md', content: 'hi' },
    });

    useConversationStore.setState({ activeConversationId: 'art-b' });
    assert.deepEqual(useAppStore.getState().artifacts, []);
    assert.equal(useAppStore.getState().activeArtifact, null);
  });
});
