import { useAppStore } from './appStore';
import { useConversationStore } from './conversationStore';
import { filterTerminalsForConversation, useTerminalStore } from './terminalStore';

/**
 * Toggle the Aux Pane Terminal tab for the active conversation.
 * Opens the Aux Pane directly on the 'terminal' tab (auto-spawning a shell if
 * the active conversation has no visible terminal yet), or closes the Aux Pane
 * if it is already open on the 'terminal' tab.
 */
export function toggleAuxTerminal(): void {
  const app = useAppStore.getState();
  if (app.artifactPaneOpen && app.artifactPaneTab === 'terminal') {
    app.setArtifactPaneOpen(false);
    return;
  }

  const convState = useConversationStore.getState();
  const convId = convState.activeConversationId;
  const termStore = useTerminalStore.getState();

  termStore.setActiveSurface('artifact');
  app.setArtifactPaneTab('terminal');
  app.setArtifactPaneOpen(true);

  const visible = filterTerminalsForConversation(
    termStore.terminals,
    termStore.terminalOwners,
    convId,
    termStore.activeTerminalId
  );
  if (visible.length === 0) {
    const cwd = convState.activeConversation?.workspace_path || app.activeWorkspace || undefined;
    void termStore.spawnTerminal(undefined, cwd, undefined, undefined, convId);
  }
}
