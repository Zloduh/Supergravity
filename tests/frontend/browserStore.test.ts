import test from 'node:test';
import assert from 'node:assert/strict';
import {
  browserOwnerKey,
  filterBrowserSessionsForConversation,
  useBrowserStore,
} from '../../src/stores/browserStore.ts';

test('browserStore isolates sessions per conversation and normalizes URLs', async () => {
  useBrowserStore.setState({
    sessions: [],
    sessionOwners: new Map(),
    activeSessionByConversation: {},
    consoleLogs: new Map(),
    agentActivityHud: new Map(),
    loading: false,
    error: null,
  });

  const store = useBrowserStore.getState();
  const s1 = await store.openSession({
    url: 'github.com/servo/servo',
    conversationId: 'conv-1',
  });
  assert.ok(s1);
  assert.equal(s1.url, 'https://github.com/servo/servo');

  const s2 = await store.openSession({
    url: 'localhost:3000/app',
    conversationId: 'conv-2',
  });
  assert.ok(s2);
  assert.equal(s2.url, 'http://localhost:3000/app');

  const stateAfterOpen = useBrowserStore.getState();
  const conv1Sessions = filterBrowserSessionsForConversation(
    stateAfterOpen.sessions,
    stateAfterOpen.sessionOwners,
    'conv-1'
  );
  const conv2Sessions = filterBrowserSessionsForConversation(
    stateAfterOpen.sessions,
    stateAfterOpen.sessionOwners,
    'conv-2'
  );

  assert.equal(conv1Sessions.length, 1);
  assert.equal(conv1Sessions[0].id, s1.id);
  assert.equal(conv2Sessions.length, 1);
  assert.equal(conv2Sessions[0].id, s2.id);
  assert.equal(
    stateAfterOpen.activeSessionByConversation[browserOwnerKey('conv-1')],
    s1.id
  );

  await store.navigate(s1.id, 'news.ycombinator.com');
  const updated = useBrowserStore
    .getState()
    .sessions.find((s) => s.id === s1.id);
  assert.equal(updated?.url, 'https://news.ycombinator.com');
  assert.equal(updated?.can_go_back, true);

  await store.closeSession(s1.id);
  const afterClose = useBrowserStore.getState();
  assert.equal(
    afterClose.activeSessionByConversation[browserOwnerKey('conv-1')],
    undefined
  );
  assert.equal(afterClose.sessions.length, 1);
});
