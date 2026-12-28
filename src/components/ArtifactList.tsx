import { useCallback, useMemo } from 'react';
import {
  Trash2,
  RotateCw,
  FileText,
  FileCode,
  Image,
  FileImage,
  FolderInput,
} from 'lucide-react';
import * as agentIpc from '../ipc/agent';
import { cn } from '../utils/cn';
import type { ArtifactInfo } from '../types/agent';

function iconFor(kind: string | undefined, name: string) {
  const lower = name.toLowerCase();
  if (kind === 'image' || /\.(png|jpe?g|gif|webp|svg)$/i.test(lower)) return <FileImage className="w-4 h-4" />;
  if (kind === 'code' || /\.(ts|tsx|js|jsx|rs|py|go|java|c|cpp|h|html|css|json|yaml|yml|toml|md)$/i.test(lower)) {
    return <FileCode className="w-4 h-4" />;
  }
  if (kind === 'markdown' || lower.endsWith('.md')) return <FileText className="w-4 h-4" />;
  return <FileText className="w-4 h-4 text-gray-400" />;
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${Math.round(kb)} KB`;
  return `${Math.round(kb / 1024)} MB`;
}

export function ArtifactList({
  artifacts,
  conversationId,
  onOpen,
  onMoveToWorkspace,
  canMoveToWorkspace = false,
  onTrash,
  onRestore,
  onEmptyTrash,
}: {
  artifacts: ArtifactInfo[];
  conversationId: string;
  onOpen: (artifact: ArtifactInfo) => void;
  onMoveToWorkspace?: (artifact: ArtifactInfo) => void;
  canMoveToWorkspace?: boolean;
  onTrash: (artifact: ArtifactInfo) => void;
  onRestore: (artifact: ArtifactInfo) => void;
  onEmptyTrash: () => void;
}) {
  const trashed = useMemo(() => artifacts.filter((a) => a.is_trashed), [artifacts]);
  const active = useMemo(() => artifacts.filter((a) => !a.is_trashed), [artifacts]);

  const handleTrash = useCallback(
    async (artifact: ArtifactInfo) => {
      try {
        await agentIpc.moveArtifactToTrash(conversationId, artifact.path);
        onTrash(artifact);
      } catch (err) {
        // Surface via the pane's error banner by re-throwing; caller handles UI.
        throw err;
      }
    },
    [conversationId, onTrash]
  );

  const handleRestore = useCallback(
    async (artifact: ArtifactInfo) => {
      try {
        await agentIpc.restoreArtifact(conversationId, artifact.path);
        onRestore(artifact);
      } catch (err) {
        throw err;
      }
    },
    [conversationId, onRestore]
  );

  const handleEmptyTrash = useCallback(async () => {
    try {
      await agentIpc.emptyTrash(conversationId);
      onEmptyTrash();
    } catch (err) {
      throw err;
    }
  }, [conversationId, onEmptyTrash]);

  if (artifacts.length === 0) {
    return (
      <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4 animate-fade-in">
        <FileText className="w-10 h-10 mb-3 opacity-40 animate-pulse-subtle" />
        <p className="text-sm font-medium text-gray-400">No artifacts</p>
        <p className="text-xs mt-1">
          Plans, tool outputs, and uploads for this conversation appear here.
        </p>
      </div>
    );
  }

  return (
    <div className="flex flex-col h-full min-h-0 overflow-y-auto p-2 space-y-1">
      {trashed.length > 0 && (
        <section className="border border-red-500/20 rounded-lg bg-red-950/10 p-2 animate-fade-in">
          <div className="flex items-center justify-between mb-2">
            <span className="text-xs font-semibold text-red-300 uppercase tracking-wider">
              Trash ({trashed.length})
            </span>
            <button
              type="button"
              onClick={handleEmptyTrash}
              className="text-xs text-red-400 hover:text-red-300 hover:underline"
              aria-label="Empty trash"
            >
              Empty trash
            </button>
          </div>
          {trashed.map((artifact) => (
            <button
              key={artifact.path}
              type="button"
              onClick={() => handleRestore(artifact).catch(() => {})}
              className="w-full flex items-center gap-2 px-2 py-1.5 rounded text-xs text-left transition-colors hover:bg-red-500/20 border border-transparent hover:border-red-500/40"
            >
              <RotateCw className="w-3 h-3 text-emerald-400 flex-shrink-0" />
              <span className="truncate flex-1 text-gray-300">{artifact.name}</span>
              <span className="text-[10px] text-gray-500 flex-shrink-0">{formatSize(artifact.size)}</span>
            </button>
          ))}
        </section>
      )}

      <section className="flex-1 min-h-0 overflow-y-auto">
        {active.length === 0 && (
          <div className="flex flex-col items-center justify-center h-full text-center text-gray-500 px-4">
            <p className="text-sm font-medium text-gray-400">No active artifacts</p>
          </div>
        )}
        {active.map((artifact) => (
          <button
            key={artifact.path}
            type="button"
            onClick={() => onOpen(artifact)}
            className={cn(
              'w-full flex items-center gap-2 px-2 py-1.5 rounded text-xs text-left transition-colors',
              'hover:bg-gray-800/70 border border-transparent hover:border-gray-700/50'
            )}
          >
            {iconFor(artifact.kind, artifact.name)}
            <span className="truncate flex-1 text-gray-300">{artifact.name}</span>
            {artifact.is_upload && (
              <span className="text-[10px] text-blue-400 flex-shrink-0" title="Upload">
                <Image className="w-3 h-3" /> up
              </span>
            )}
            <span className="text-[10px] text-gray-500 flex-shrink-0">{formatSize(artifact.size)}</span>
            {onMoveToWorkspace && (
              <button
                type="button"
                disabled={!canMoveToWorkspace}
                onClick={(e) => {
                  e.stopPropagation();
                  onMoveToWorkspace(artifact);
                }}
                className="p-1 text-gray-500 hover:text-blue-400 hover:bg-blue-500/10 disabled:opacity-35 rounded"
                title={
                  canMoveToWorkspace
                    ? 'Move to workspace'
                    : 'Attach a workspace folder to move artifacts'
                }
                aria-label={`Move ${artifact.name} to workspace`}
              >
                <FolderInput className="w-3 h-3" />
              </button>
            )}
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                handleTrash(artifact).catch(() => {});
              }}
              className="p-1 text-gray-500 hover:text-red-400 hover:bg-red-500/10 rounded"
              aria-label={`Move ${artifact.name} to trash`}
            >
              <Trash2 className="w-3 h-3" />
            </button>
          </button>
        ))}
      </section>
    </div>
  );
}
