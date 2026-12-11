import { useAppStore } from '../stores/appStore';
import { useTerminalStore } from '../stores/terminalStore';
import { appendTerminalSelectionToDraft } from '../utils/terminalSelection';

export function InsertTerminalSelectionButton({
  terminalId,
}: {
  terminalId: string | null;
}) {
  const selection = useTerminalStore((state) =>
    terminalId ? state.terminalSelections.get(terminalId) ?? '' : ''
  );
  const shell = useTerminalStore(
    (state) =>
      (terminalId
        ? state.terminals.find((terminal) => terminal.id === terminalId)?.shell
        : null) ?? 'terminal'
  );

  if (!terminalId) return null;

  return (
    <button
      type="button"
      disabled={!selection}
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => {
        if (!selection) return;
        const composer = useAppStore.getState();
        composer.setComposerDraft(
          appendTerminalSelectionToDraft(
            composer.composerDraft,
            terminalId,
            selection,
            shell
          )
        );
        document.getElementById('chat-composer')?.focus();
      }}
      className="flex items-center gap-1 px-2 py-1 text-xs text-blue-300 hover:text-blue-200 hover:bg-gray-800 disabled:cursor-not-allowed disabled:opacity-40 rounded transition-colors flex-shrink-0"
      aria-label="Insert selection into chat"
      title="Insert selected terminal text into chat"
    >
      Insert selection into chat
    </button>
  );
}
