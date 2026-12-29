import { Eye, ShieldCheck, Zap, Sparkles, Radio, Plug } from 'lucide-react';
import { useTerminalStore } from '../stores/terminalStore';
import { sendTerminalScreenToChat } from './TerminalViewport';
import type { TerminalCoopMode } from '../types/terminal';
import { cn } from '../utils/cn';

const MODES: readonly {
  id: TerminalCoopMode;
  label: string;
  title: string;
  activeClass: string;
}[] = [
  {
    id: 'watch',
    label: 'Watch',
    title: 'Watch (read-only): agent can inspect and highlight, but cannot send keystrokes',
    activeClass: 'bg-amber-500/20 text-amber-300 border-amber-500/40',
  },
  {
    id: 'co_pilot',
    label: 'Co-pilot',
    title: 'Co-pilot: agent asks your approval before sending terminal keystrokes',
    activeClass: 'bg-blue-500/20 text-blue-300 border-blue-500/40',
  },
  {
    id: 'drive',
    label: 'Drive',
    title: 'Drive: agent can type freely, yielding immediately whenever you type',
    activeClass: 'bg-emerald-500/20 text-emerald-300 border-emerald-500/40',
  },
];

function ModeIcon({ mode }: { mode: TerminalCoopMode }) {
  if (mode === 'watch') return <Eye className="w-3 h-3" />;
  if (mode === 'co_pilot') return <ShieldCheck className="w-3 h-3" />;
  return <Zap className="w-3 h-3" />;
}

export function TerminalCoopControls({ terminalId }: { terminalId: string | null }) {
  const coopMode = useTerminalStore((state) => {
    if (!terminalId) return 'drive' as TerminalCoopMode;
    return state.terminals.find((t) => t.id === terminalId)?.coop_mode ?? 'drive';
  });
  const mcpShared = useTerminalStore((state) => {
    if (!terminalId) return false;
    return Boolean(state.terminals.find((t) => t.id === terminalId)?.mcp_shared);
  });
  const isWatching = useTerminalStore((state) =>
    terminalId ? state.watchingTerminals.has(terminalId) : false
  );
  const setTerminalCoopMode = useTerminalStore((state) => state.setTerminalCoopMode);
  const setTerminalMcpShared = useTerminalStore((state) => state.setTerminalMcpShared);

  if (!terminalId) return null;

  return (
    <div className="flex items-center gap-1.5 flex-shrink-0">
      <div
        role="group"
        aria-label="Terminal co-op control mode"
        className="flex items-center rounded-md border border-gray-800 bg-gray-950/70 p-0.5"
      >
        {MODES.map((entry) => {
          const active = coopMode === entry.id;
          return (
            <button
              key={entry.id}
              type="button"
              aria-pressed={active}
              title={entry.title}
              onClick={() => void setTerminalCoopMode(terminalId, entry.id)}
              className={cn(
                'flex items-center gap-1 px-1.5 py-0.5 rounded text-[11px] font-medium border transition-colors',
                active
                  ? entry.activeClass
                  : 'border-transparent text-gray-400 hover:text-gray-200 hover:bg-gray-800/70'
              )}
            >
              <ModeIcon mode={entry.id} />
              <span>{entry.label}</span>
            </button>
          );
        })}
      </div>

      <button
        type="button"
        aria-pressed={mcpShared}
        data-testid={`terminal-mcp-share-${terminalId}`}
        onClick={() => void setTerminalMcpShared(terminalId, !mcpShared)}
        title={
          mcpShared
            ? 'Shared with external MCP clients (click to unshare)'
            : 'Share this terminal tab with external MCP clients'
        }
        className={cn(
          'flex items-center gap-1 px-1.5 py-0.5 rounded text-[11px] font-medium border transition-colors flex-shrink-0',
          mcpShared
            ? 'bg-violet-500/20 text-violet-200 border-violet-500/45'
            : 'border-gray-800 bg-gray-950/60 text-gray-400 hover:text-gray-200 hover:bg-gray-800/70'
        )}
      >
        <Plug className="w-3 h-3" />
        <span>MCP</span>
      </button>

      {isWatching && (
        <span
          data-testid={`terminal-watching-badge-${terminalId}`}
          className="inline-flex items-center gap-1 rounded border border-cyan-500/40 bg-cyan-500/15 px-1.5 py-0.5 text-[10px] font-medium text-cyan-300"
          title="Agent is watching this terminal for a command exit or output pattern"
        >
          <Radio className="w-3 h-3 animate-pulse" />
          Watching
        </span>
      )}

      <button
        type="button"
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => sendTerminalScreenToChat(terminalId)}
        className="flex items-center gap-1 px-2 py-1 text-xs text-purple-300 hover:text-purple-200 hover:bg-gray-800 rounded transition-colors flex-shrink-0"
        aria-label="Ask agent about this terminal screen"
        title="Insert live terminal screen & selection into chat (Cmd/Ctrl+Shift+L)"
      >
        <Sparkles className="w-3.5 h-3.5" />
        <span>Ask screen</span>
      </button>
    </div>
  );
}
