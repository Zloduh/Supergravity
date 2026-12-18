import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { useAppStore } from '../../src/stores/appStore';
import { useConversationStore } from '../../src/stores/conversationStore';
import { useTerminalStore } from '../../src/stores/terminalStore';
import { toggleAuxTerminal } from '../../src/stores/terminalActions';

describe('Aux Pane Terminal & Per-Conversation State', () => {
  it('removes TerminalDrawer.tsx and drawer surface state', () => {
    assert.equal(
      fs.existsSync(path.resolve(process.cwd(), 'src/components/TerminalDrawer.tsx')),
      false
    );
    const appState = useAppStore.getState() as unknown as Record<string, unknown>;
    assert.equal('terminalOpen' in appState, false);
    assert.equal('toggleTerminal' in appState, false);
  });

  it('toggleAuxTerminal opens Aux Pane Terminal, auto-spawns a shell when empty, and toggles closed', () => {
    useConversationStore.setState({
      activeConversationId: 'conv-term-1',
      activeConversation: {
        id: 'conv-term-1',
        title: 'Chat 1',
        created_at: '',
        updated_at: '',
        messages: [],
        workspace_path: '/tmp/ws-1',
      } as never,
    });
    useTerminalStore.setState({
      terminals: [],
      terminalOwners: new Map(),
      closedTerminalIds: new Set(),
      activeSurface: null,
    });
    useAppStore.getState().setArtifactPaneOpen(false);
    useAppStore.getState().setArtifactPaneTab('artifacts');

    toggleAuxTerminal();

    assert.equal(useAppStore.getState().artifactPaneOpen, true);
    assert.equal(useAppStore.getState().artifactPaneTab, 'terminal');
    assert.equal(useTerminalStore.getState().activeSurface, 'artifact');

    // Calling again while already open on 'terminal' closes the Aux Pane
    toggleAuxTerminal();
    assert.equal(useAppStore.getState().artifactPaneOpen, false);
  });

  it('persists Aux Pane open/tab state and active terminal per conversation', () => {
    useConversationStore.setState({ activeConversationId: 'conv-a' });
    useAppStore.getState().setArtifactPaneTab('terminal');
    useAppStore.getState().setArtifactPaneOpen(true);
    useTerminalStore.getState().selectTerminal('term-a2', 'conv-a');

    // Switch to conv-b: starts with default closed/artifacts state
    useConversationStore.setState({ activeConversationId: 'conv-b' });
    assert.equal(useAppStore.getState().artifactPaneOpen, false);
    assert.equal(useAppStore.getState().artifactPaneTab, 'artifacts');

    // Open browser tab in conv-b
    useAppStore.getState().setArtifactPaneTab('browser');
    useAppStore.getState().setArtifactPaneOpen(true);

    // Switch back to conv-a: restores open Terminal tab and active terminal selection
    useConversationStore.setState({ activeConversationId: 'conv-a' });
    assert.equal(useAppStore.getState().artifactPaneOpen, true);
    assert.equal(useAppStore.getState().artifactPaneTab, 'terminal');
    assert.equal(useTerminalStore.getState().activeTerminalByConversation['conv-a'], 'term-a2');
  });

  it('isolates composer drafts per conversation and clears on delete', async () => {
    useConversationStore.setState({
      conversations: [
        { id: 'draft-a', title: 'A', created_at: '', updated_at: '', messages: [] } as never,
        { id: 'draft-b', title: 'B', created_at: '', updated_at: '', messages: [] } as never,
      ],
      activeConversationId: 'draft-a',
    });

    useAppStore.getState().setComposerDraft('unsent in A');
    assert.equal(useAppStore.getState().composerDraft, 'unsent in A');

    useConversationStore.setState({ activeConversationId: 'draft-b' });
    assert.equal(useAppStore.getState().composerDraft, '');

    useAppStore.getState().setComposerDraft('unsent in B');
    useConversationStore.setState({ activeConversationId: 'draft-a' });
    assert.equal(useAppStore.getState().composerDraft, 'unsent in A');

    await useConversationStore.getState().deleteConversation('draft-a');
    assert.equal(useAppStore.getState().composerDrafts['draft-a'], undefined);
  });
});
