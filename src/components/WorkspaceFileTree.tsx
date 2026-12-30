import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useAppStore } from '../stores/appStore';
import { isMentioned, toggleMention } from '../utils/chatContext';
import {
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  ChevronDown,
  ChevronRight,
  Copy,
  Eye,
  EyeOff,
  FilePlus,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  FoldVertical,
  MessageSquarePlus,
  MoveRight,
  Pencil,
  RefreshCw,
  Search,
  Trash2,
  X,
} from 'lucide-react';
import * as fsIpc from '../ipc/fs';
import { formatTauriError, isTauri } from '../utils/tauri';
import { cn } from '../utils/cn';
import type { DirEntry } from '../types';
import {
  baseName,
  buildBreadcrumbs,
  buildDuplicatePath,
  createNavHistory,
  filterTreeEntries,
  goBackHistory,
  goForwardHistory,
  isHiddenOrIgnoredEntry,
  isSameOrDescendantPath,
  joinPath,
  normalizePath,
  parentDir,
  pushNavHistory,
  relativeToRoot,
  sortTreeEntries,
  validateEntryName,
  type NavHistoryState,
} from '../utils/workspaceTree';

export interface WorkspaceRootOption {
  label: string;
  path: string;
}

interface InlineCreateState {
  parentDir: string;
  kind: 'file' | 'folder';
  name: string;
}

interface InlineRenameState {
  entry: DirEntry;
  name: string;
}

interface InlineMoveState {
  entry: DirEntry;
  targetRelDir: string;
}

interface ContextMenuState {
  entry: DirEntry;
  x: number;
  y: number;
}

export function WorkspaceFileTree({
  workspaceRoots,
  activeRoot,
  onSelectRoot,
  activeFilePath,
  onOpenFile,
  onFileMoved,
  onFileDeleted,
  onError,
  externalRefreshToken,
  revealFilePath,
  onRevealHandled,
}: {
  workspaceRoots: WorkspaceRootOption[];
  activeRoot: string | null;
  onSelectRoot: (path: string) => void;
  activeFilePath: string | null;
  onOpenFile: (path: string, name: string) => void;
  onFileMoved?: (oldPath: string, newPath: string, newName: string) => void;
  onFileDeleted?: (deletedPath: string) => void;
  onError: (msg: string | null) => void;
  externalRefreshToken?: number;
  revealFilePath?: string | null;
  onRevealHandled?: () => void;
}) {
  const normRoot = activeRoot ? normalizePath(activeRoot) : '';
  const composerDraft = useAppStore((st) => st.composerDraft);
  const toggleInChat = (path: string) => {
    const st = useAppStore.getState();
    st.setComposerDraft(toggleMention(st.composerDraft, path));
  };

  const [navHistory, setNavHistory] = useState<NavHistoryState>(() => createNavHistory(normRoot));
  const [expandedDirs, setExpandedDirs] = useState<Set<string>>(() => new Set());
  const [dirCache, setDirCache] = useState<Record<string, DirEntry[]>>({});
  const [loadingDirs, setLoadingDirs] = useState<Set<string>>(() => new Set());
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [selectedIsDir, setSelectedIsDir] = useState<boolean>(false);
  const [showHidden, setShowHidden] = useState<boolean>(false);
  const [filterQuery, setFilterQuery] = useState<string>('');
  const [creating, setCreating] = useState<InlineCreateState | null>(null);
  const [renaming, setRenaming] = useState<InlineRenameState | null>(null);
  const [moving, setMoving] = useState<InlineMoveState | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<DirEntry | null>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [draggedEntry, setDraggedEntry] = useState<DirEntry | null>(null);
  const [dragOverDir, setDragOverDir] = useState<string | null>(null);
  const [busy, setBusy] = useState<boolean>(false);

  const focusedDir =
    (navHistory.index >= 0 ? navHistory.stack[navHistory.index] : '') || normRoot;

  // Parents often pass an inline onError; a ref keeps loadDirectory stable so the root-reset effect doesn't re-fire on every parent render.
  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  const loadDirectory = useCallback(
    async (dirPath: string) => {
      const target = normalizePath(dirPath);
      if (!target) return;
      if (!isTauri()) {
        setDirCache((prev) => (prev[target] ? prev : { ...prev, [target]: [] }));
        return;
      }
      setLoadingDirs((prev) => {
        const next = new Set(prev);
        next.add(target);
        return next;
      });
      try {
        const res = await fsIpc.listDir({ path: target, recursive: false });
        setDirCache((prev) => ({ ...prev, [target]: sortTreeEntries(res.entries) }));
      } catch (err) {
        onErrorRef.current(formatTauriError(err));
      } finally {
        setLoadingDirs((prev) => {
          const next = new Set(prev);
          next.delete(target);
          return next;
        });
      }
    },
    []
  );

  // Reset navigation state when workspace root changes.
  useEffect(() => {
    setNavHistory(createNavHistory(normRoot));
    setExpandedDirs(new Set());
    setDirCache({});
    setSelectedPath(null);
    setSelectedIsDir(false);
    setCreating(null);
    setRenaming(null);
    setMoving(null);
    setConfirmDelete(null);
    setContextMenu(null);
    if (normRoot) {
      void loadDirectory(normRoot);
    }
  }, [normRoot, loadDirectory]);

  // Load focused directory whenever Back/Forward/Breadcrumb changes it.
  useEffect(() => {
    if (focusedDir) {
      void loadDirectory(focusedDir);
    }
  }, [focusedDir, loadDirectory]);

  // Refresh focused and expanded directories when parent asks (e.g. header Refresh or after Move to workspace).
  const expandedRef = useRef<Set<string>>(expandedDirs);
  expandedRef.current = expandedDirs;
  const focusedRef = useRef<string>(focusedDir);
  focusedRef.current = focusedDir;

  const refreshVisibleDirs = useCallback(async () => {
    const targets = new Set<string>();
    if (focusedRef.current) targets.add(focusedRef.current);
    for (const dir of expandedRef.current) {
      targets.add(dir);
    }
    await Promise.all(Array.from(targets).map((d) => loadDirectory(d)));
  }, [loadDirectory]);

  useEffect(() => {
    if (externalRefreshToken && externalRefreshToken > 0) {
      void refreshVisibleDirs();
    }
  }, [externalRefreshToken, refreshVisibleDirs]);

  // Reveal a newly moved or requested file by expanding its ancestor directories inside the workspace.
  useEffect(() => {
    if (!revealFilePath || !normRoot) return;
    const normTarget = normalizePath(revealFilePath);
    if (!isSameOrDescendantPath(normTarget, normRoot)) {
      onRevealHandled?.();
      return;
    }
    const rel = relativeToRoot(normTarget, normRoot);
    const parts = rel.split('/').filter(Boolean);
    const ancestors: string[] = [normRoot];
    let acc = normRoot;
    for (let i = 0; i < parts.length - 1; i += 1) {
      acc = joinPath(acc, parts[i]);
      ancestors.push(acc);
    }
    setNavHistory((prev) => pushNavHistory(prev, normRoot));
    setExpandedDirs((prev) => {
      const next = new Set(prev);
      for (const a of ancestors.slice(1)) {
        next.add(a);
      }
      return next;
    });
    setSelectedPath(normTarget);
    setSelectedIsDir(false);
    void Promise.all(ancestors.map((a) => loadDirectory(a))).finally(() => {
      onRevealHandled?.();
    });
  }, [revealFilePath, normRoot, loadDirectory, onRevealHandled]);

  // Watch active workspace root for live filesystem updates.
  useEffect(() => {
    if (!normRoot || !isTauri()) return;
    let active = true;
    let unlisten: (() => void) | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;

    void fsIpc.watchPath(normRoot).catch(() => {});
    void fsIpc
      .onFsChange((evt) => {
        if (!active) return;
        if (!isSameOrDescendantPath(evt.path, normRoot)) return;
        if (timer) clearTimeout(timer);
        timer = setTimeout(() => {
          void refreshVisibleDirs();
        }, 250);
      })
      .then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      if (timer) clearTimeout(timer);
      if (unlisten) unlisten();
      void fsIpc.unwatchPath(normRoot).catch(() => {});
    };
  }, [normRoot, refreshVisibleDirs]);

  // Dismiss context menu on outside click or Escape.
  useEffect(() => {
    if (!contextMenu) return;
    const onClose = () => setContextMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setContextMenu(null);
    };
    window.addEventListener('click', onClose);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('click', onClose);
      window.removeEventListener('keydown', onKey);
    };
  }, [contextMenu]);

  const navigateToDir = useCallback(
    (dirPath: string) => {
      const norm = normalizePath(dirPath);
      if (!norm) return;
      setNavHistory((prev) => pushNavHistory(prev, norm));
      void loadDirectory(norm);
    },
    [loadDirectory]
  );

  const toggleExpand = useCallback(
    (dirPath: string) => {
      const norm = normalizePath(dirPath);
      setExpandedDirs((prev) => {
        const next = new Set(prev);
        if (next.has(norm)) {
          next.delete(norm);
        } else {
          next.add(norm);
          void loadDirectory(norm);
        }
        return next;
      });
    },
    [loadDirectory]
  );

  const targetParentForCreate = useCallback((): string => {
    if (selectedPath) {
      if (selectedIsDir) return normalizePath(selectedPath);
      const p = parentDir(selectedPath, normRoot);
      if (p) return p;
    }
    return focusedDir;
  }, [selectedPath, selectedIsDir, normRoot, focusedDir]);

  const beginCreate = (kind: 'file' | 'folder', explicitParent?: string) => {
    const parent = normalizePath(explicitParent || targetParentForCreate());
    if (!parent) return;
    setContextMenu(null);
    setRenaming(null);
    setMoving(null);
    setConfirmDelete(null);
    if (parent !== focusedDir) {
      setExpandedDirs((prev) => {
        const next = new Set(prev);
        next.add(parent);
        return next;
      });
      void loadDirectory(parent);
    }
    setCreating({ parentDir: parent, kind, name: '' });
  };

  const commitCreate = async () => {
    if (!creating) return;
    const err = validateEntryName(creating.name);
    if (err) {
      onError(err);
      return;
    }
    const targetPath = joinPath(creating.parentDir, creating.name.trim());
    setBusy(true);
    onError(null);
    try {
      if (creating.kind === 'folder') {
        await fsIpc.createDir({ path: targetPath, recursive: true });
      } else {
        await fsIpc.writeFile({ path: targetPath, content: '', create_dirs: true });
      }
      const createdKind = creating.kind;
      const createdName = creating.name.trim();
      const parent = creating.parentDir;
      setCreating(null);
      await loadDirectory(parent);
      setSelectedPath(targetPath);
      setSelectedIsDir(createdKind === 'folder');
      if (createdKind === 'file') {
        onOpenFile(targetPath, createdName);
      }
    } catch (e) {
      onError(formatTauriError(e));
    } finally {
      setBusy(false);
    }
  };

  const commitRename = async () => {
    if (!renaming) return;
    const err = validateEntryName(renaming.name);
    if (err) {
      onError(err);
      return;
    }
    const trimmed = renaming.name.trim();
    if (trimmed === renaming.entry.name) {
      setRenaming(null);
      return;
    }
    const parent = parentDir(renaming.entry.path);
    const destPath = parent ? joinPath(parent, trimmed) : trimmed;
    setBusy(true);
    onError(null);
    try {
      await fsIpc.movePath({ source: renaming.entry.path, destination: destPath });
      const oldPath = renaming.entry.path;
      setRenaming(null);
      if (parent) await loadDirectory(parent);
      else await refreshVisibleDirs();
      setSelectedPath(destPath);
      onFileMoved?.(oldPath, destPath, trimmed);
    } catch (e) {
      onError(formatTauriError(e));
    } finally {
      setBusy(false);
    }
  };

  const performMoveToDir = async (entry: DirEntry, destDir: string) => {
    const normDestDir = normalizePath(destDir);
    if (!normDestDir) return;
    const srcParent = parentDir(entry.path);
    if (srcParent && normalizePath(srcParent) === normDestDir) return;
    if (entry.is_dir && isSameOrDescendantPath(normDestDir, entry.path)) {
      onError('Cannot move a folder into itself.');
      return;
    }
    const destPath = joinPath(normDestDir, entry.name);
    setBusy(true);
    onError(null);
    try {
      await fsIpc.movePath({ source: entry.path, destination: destPath });
      setMoving(null);
      await Promise.all([
        srcParent ? loadDirectory(srcParent) : Promise.resolve(),
        loadDirectory(normDestDir),
      ]);
      setSelectedPath(destPath);
      onFileMoved?.(entry.path, destPath, entry.name);
    } catch (e) {
      onError(formatTauriError(e));
    } finally {
      setBusy(false);
    }
  };

  const commitInlineMove = async () => {
    if (!moving || !normRoot) return;
    const rel = moving.targetRelDir.trim().replace(/^[\\/]+|[\\/]+$/g, '');
    if (rel.split(/[\\/]/).some((seg) => seg === '..')) {
      onError('Destination folder must stay inside the workspace.');
      return;
    }
    const destDir = rel ? joinPath(normRoot, rel) : normRoot;
    await performMoveToDir(moving.entry, destDir);
  };

  const handleDuplicate = async (entry: DirEntry) => {
    setContextMenu(null);
    const destPath = buildDuplicatePath(entry.path, entry.is_dir);
    setBusy(true);
    onError(null);
    try {
      await fsIpc.copyPath({ source: entry.path, destination: destPath });
      const parent = parentDir(entry.path);
      if (parent) await loadDirectory(parent);
      else await refreshVisibleDirs();
    } catch (e) {
      onError(formatTauriError(e));
    } finally {
      setBusy(false);
    }
  };

  const commitDelete = async () => {
    if (!confirmDelete) return;
    const target = confirmDelete;
    setBusy(true);
    onError(null);
    try {
      await fsIpc.deletePath({ path: target.path, recursive: target.is_dir });
      setConfirmDelete(null);
      if (selectedPath === target.path) {
        setSelectedPath(null);
        setSelectedIsDir(false);
      }
      const parent = parentDir(target.path);
      if (parent) await loadDirectory(parent);
      else await refreshVisibleDirs();
      onFileDeleted?.(target.path);
    } catch (e) {
      onError(formatTauriError(e));
    } finally {
      setBusy(false);
    }
  };

  const handleCopyRelativePath = (entry: DirEntry) => {
    setContextMenu(null);
    const rel = normRoot ? relativeToRoot(entry.path, normRoot) || entry.name : entry.path;
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(rel).catch(() => {});
    }
  };

  const canGoBack = navHistory.index > 0;
  const canGoForward = navHistory.index >= 0 && navHistory.index < navHistory.stack.length - 1;
  const upDir = focusedDir && normRoot ? parentDir(focusedDir, normRoot) : null;
  const breadcrumbs = useMemo(
    () => (focusedDir && normRoot ? buildBreadcrumbs(focusedDir, normRoot) : []),
    [focusedDir, normRoot]
  );

  const renderInlineCreateInput = (depth: number) => {
    if (!creating) return null;
    return (
      <div
        style={{ paddingLeft: `${8 + depth * 14}px` }}
        className="flex items-center gap-1.5 py-1 pr-1.5"
      >
        {creating.kind === 'folder' ? (
          <FolderPlus className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" />
        ) : (
          <FilePlus className="w-3.5 h-3.5 text-blue-400 flex-shrink-0" />
        )}
        <input
          autoFocus
          value={creating.name}
          disabled={busy}
          placeholder={creating.kind === 'folder' ? 'folder-name' : 'file-name.ts'}
          onChange={(e) => setCreating({ ...creating, name: e.target.value })}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              void commitCreate();
            } else if (e.key === 'Escape') {
              setCreating(null);
            }
          }}
          onBlur={() => {
            if (!creating.name.trim()) setCreating(null);
          }}
          className="flex-1 min-w-0 px-1.5 py-0.5 text-xs bg-gray-900 border border-blue-500/70 rounded text-white focus:outline-none"
        />
      </div>
    );
  };

  const renderDirectoryEntries = (dirPath: string, depth: number) => {
    const normDir = normalizePath(dirPath);
    const rawEntries = dirCache[normDir] ?? [];
    const entries = filterTreeEntries(rawEntries, { showHidden, query: filterQuery });
    const isLoading = loadingDirs.has(normDir);
    const showCreateHere = creating && normalizePath(creating.parentDir) === normDir;

    return (
      <>
        {showCreateHere && renderInlineCreateInput(depth)}
        {isLoading && rawEntries.length === 0 ? (
          <p
            style={{ paddingLeft: `${12 + depth * 14}px` }}
            className="text-[11px] text-gray-500 py-1"
          >
            Loading…
          </p>
        ) : entries.length === 0 && !showCreateHere ? (
          depth === 0 ? (
            <p className="text-xs text-gray-500 px-2 py-2">
              {filterQuery.trim()
                ? `No matches for "${filterQuery.trim()}"`
                : 'Empty folder'}
            </p>
          ) : (
            <p
              style={{ paddingLeft: `${18 + depth * 14}px` }}
              className="text-[11px] text-gray-600 py-0.5 italic"
            >
              Empty
            </p>
          )
        ) : (
          entries.map((entry) => {
            const normEntry = normalizePath(entry.path);
            const isExpanded = entry.is_dir && expandedDirs.has(normEntry);
            const isActive = activeFilePath === entry.path;
            const isSelected = selectedPath === normEntry;
            const isRenamingThis = renaming?.entry.path === entry.path;
            const isHidden = isHiddenOrIgnoredEntry(entry.name);
            const isDragTarget = entry.is_dir && dragOverDir === normEntry;

            return (
              <div key={entry.path}>
                {isRenamingThis ? (
                  <div
                    style={{ paddingLeft: `${8 + depth * 14}px` }}
                    className="flex items-center gap-1.5 py-1 pr-1.5"
                  >
                    {entry.is_dir ? (
                      <Folder className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" />
                    ) : (
                      <FileText className="w-3.5 h-3.5 text-gray-400 flex-shrink-0" />
                    )}
                    <input
                      autoFocus
                      value={renaming.name}
                      disabled={busy}
                      onChange={(e) => setRenaming({ ...renaming, name: e.target.value })}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          e.preventDefault();
                          void commitRename();
                        } else if (e.key === 'Escape') {
                          setRenaming(null);
                        }
                      }}
                      onBlur={() => setRenaming(null)}
                      className="flex-1 min-w-0 px-1.5 py-0.5 text-xs bg-gray-900 border border-blue-500/70 rounded text-white focus:outline-none"
                    />
                  </div>
                ) : (
                  <div
                    draggable
                    onDragStart={(e) => {
                      setDraggedEntry(entry);
                      e.dataTransfer.effectAllowed = 'move';
                      e.dataTransfer.setData('text/plain', entry.path);
                      e.dataTransfer.setData('application/x-supergravity-path', entry.path);
                    }}
                    onDragEnd={() => {
                      setDraggedEntry(null);
                      setDragOverDir(null);
                    }}
                    onDragOver={(e) => {
                      if (!entry.is_dir || !draggedEntry || draggedEntry.path === entry.path) return;
                      e.preventDefault();
                      e.dataTransfer.dropEffect = 'move';
                      if (dragOverDir !== normEntry) setDragOverDir(normEntry);
                    }}
                    onDragLeave={() => {
                      if (dragOverDir === normEntry) setDragOverDir(null);
                    }}
                    onDrop={(e) => {
                      e.preventDefault();
                      setDragOverDir(null);
                      if (entry.is_dir && draggedEntry && draggedEntry.path !== entry.path) {
                        void performMoveToDir(draggedEntry, normEntry);
                      }
                      setDraggedEntry(null);
                    }}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      setSelectedPath(normEntry);
                      setSelectedIsDir(entry.is_dir);
                      setContextMenu({ entry, x: e.clientX, y: e.clientY });
                    }}
                    onClick={() => {
                      setSelectedPath(normEntry);
                      setSelectedIsDir(entry.is_dir);
                      if (entry.is_dir) {
                        toggleExpand(normEntry);
                      } else {
                        onOpenFile(entry.path, entry.name);
                      }
                    }}
                    onDoubleClick={() => {
                      if (entry.is_dir) {
                        navigateToDir(normEntry);
                      }
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'F2') {
                        e.preventDefault();
                        setRenaming({ entry, name: entry.name });
                      } else if (e.key === 'Enter') {
                        if (entry.is_dir) toggleExpand(normEntry);
                        else onOpenFile(entry.path, entry.name);
                      }
                    }}
                    role="treeitem"
                    tabIndex={0}
                    aria-expanded={entry.is_dir ? isExpanded : undefined}
                    aria-selected={isActive || isSelected}
                    style={{ paddingLeft: `${6 + depth * 14}px` }}
                    title={
                      entry.is_dir
                        ? `${entry.name} (click to expand, double-click to open folder)`
                        : entry.path
                    }
                    className={cn(
                      'group flex items-center gap-1 pr-1.5 py-1 rounded text-xs cursor-pointer select-none transition-colors',
                      isDragTarget
                        ? 'bg-amber-500/20 ring-1 ring-amber-400/70 text-amber-200'
                        : isActive
                          ? 'bg-blue-600/20 text-blue-300'
                          : isSelected
                            ? 'bg-gray-800/80 text-white'
                            : 'text-gray-300 hover:bg-gray-800/60',
                      isHidden && 'opacity-65'
                    )}
                  >
                    {entry.is_dir ? (
                      <span className="w-3.5 h-3.5 flex items-center justify-center text-gray-500 flex-shrink-0">
                        {isExpanded ? (
                          <ChevronDown className="w-3 h-3" />
                        ) : (
                          <ChevronRight className="w-3 h-3" />
                        )}
                      </span>
                    ) : (
                      <span className="w-3.5 flex-shrink-0" />
                    )}
                    {entry.is_dir ? (
                      isExpanded ? (
                        <FolderOpen className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" />
                      ) : (
                        <Folder className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" />
                      )
                    ) : (
                      <FileText className="w-3.5 h-3.5 text-gray-400 flex-shrink-0" />
                    )}
                    <span className="truncate flex-1">{entry.name}</span>
                    {!entry.is_dir && isMentioned(composerDraft, entry.path) && (
                      <span
                        className="w-1.5 h-1.5 rounded-full bg-blue-400 flex-shrink-0"
                        title="In chat"
                        aria-label="In chat"
                      />
                    )}
                    <span className="hidden group-hover:flex items-center gap-0.5 flex-shrink-0">
                      {!entry.is_dir && (
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            toggleInChat(entry.path);
                          }}
                          className="p-0.5 text-gray-500 hover:text-blue-300 hover:bg-gray-700 rounded"
                          title={isMentioned(composerDraft, entry.path) ? 'Remove from Chat' : 'Add to Chat'}
                          aria-label={`${isMentioned(composerDraft, entry.path) ? 'Remove' : 'Add'} ${entry.name} ${isMentioned(composerDraft, entry.path) ? 'from' : 'to'} chat`}
                        >
                          <MessageSquarePlus className="w-3 h-3" />
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          setRenaming({ entry, name: entry.name });
                        }}
                        className="p-0.5 text-gray-500 hover:text-white hover:bg-gray-700 rounded"
                        title="Rename (F2)"
                        aria-label={`Rename ${entry.name}`}
                      >
                        <Pencil className="w-3 h-3" />
                      </button>
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          setConfirmDelete(entry);
                        }}
                        className="p-0.5 text-gray-500 hover:text-red-400 hover:bg-red-500/15 rounded"
                        title="Delete"
                        aria-label={`Delete ${entry.name}`}
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </span>
                  </div>
                )}
                {entry.is_dir && isExpanded && (
                  <div role="group">{renderDirectoryEntries(normEntry, depth + 1)}</div>
                )}
              </div>
            );
          })
        )}
      </>
    );
  };

  if (!normRoot) {
    return (
      <p className="text-xs text-gray-500 px-2 py-2">
        No workspace folder attached. Move this conversation into a project to browse and manage
        project files.
      </p>
    );
  }

  return (
    <div className="flex flex-col h-full min-h-0 gap-1.5">
      {/* Multi-folder root switcher */}
      {workspaceRoots.length > 1 && (
        <select
          aria-label="Workspace root folder"
          value={normRoot}
          onChange={(e) => onSelectRoot(e.target.value)}
          className="w-full px-2 py-1 text-[11px] font-mono bg-gray-900 border border-gray-800 rounded text-gray-200 focus:outline-none focus:border-blue-500"
        >
          {workspaceRoots.map((root) => (
            <option key={root.path} value={normalizePath(root.path)}>
              {root.label}
            </option>
          ))}
        </select>
      )}

      {/* Navigation + action toolbar */}
      <div className="flex items-center justify-between gap-1 px-0.5">
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            disabled={!canGoBack}
            onClick={() => setNavHistory((prev) => goBackHistory(prev))}
            className="p-1 text-gray-400 hover:text-white hover:bg-gray-800 disabled:opacity-35 rounded"
            title="Back"
            aria-label="Navigate back"
          >
            <ArrowLeft className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            disabled={!canGoForward}
            onClick={() => setNavHistory((prev) => goForwardHistory(prev))}
            className="p-1 text-gray-400 hover:text-white hover:bg-gray-800 disabled:opacity-35 rounded"
            title="Forward"
            aria-label="Navigate forward"
          >
            <ArrowRight className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            disabled={!upDir}
            onClick={() => upDir && navigateToDir(upDir)}
            className="p-1 text-gray-400 hover:text-white hover:bg-gray-800 disabled:opacity-35 rounded"
            title="Parent folder"
            aria-label="Go to parent folder"
          >
            <ArrowUp className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => beginCreate('file')}
            className="p-1 text-gray-400 hover:text-white hover:bg-gray-800 rounded"
            title="New file"
            aria-label="New file"
          >
            <FilePlus className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => beginCreate('folder')}
            className="p-1 text-gray-400 hover:text-white hover:bg-gray-800 rounded"
            title="New folder"
            aria-label="New folder"
          >
            <FolderPlus className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setExpandedDirs(new Set())}
            className="p-1 text-gray-400 hover:text-white hover:bg-gray-800 rounded"
            title="Collapse all folders"
            aria-label="Collapse all folders"
          >
            <FoldVertical className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setShowHidden((v) => !v)}
            className={cn(
              'p-1 rounded',
              showHidden
                ? 'text-blue-300 bg-blue-500/15 hover:bg-blue-500/25'
                : 'text-gray-400 hover:text-white hover:bg-gray-800'
            )}
            title={showHidden ? 'Hide dotfiles & ignored folders' : 'Show dotfiles & ignored folders'}
            aria-label="Toggle hidden files"
          >
            {showHidden ? <Eye className="w-3.5 h-3.5" /> : <EyeOff className="w-3.5 h-3.5" />}
          </button>
          <button
            type="button"
            onClick={() => void refreshVisibleDirs()}
            className="p-1 text-gray-400 hover:text-white hover:bg-gray-800 rounded"
            title="Refresh tree"
            aria-label="Refresh tree"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Clickable breadcrumb trail (also drop targets for moving items up the tree) */}
      <div
        aria-label="Workspace breadcrumbs"
        className="flex items-center flex-wrap gap-0.5 px-1 py-0.5 text-[10px] font-mono text-gray-400 bg-gray-900/50 rounded border border-gray-800/70"
      >
        {breadcrumbs.map((crumb, idx) => {
          const isLast = idx === breadcrumbs.length - 1;
          const isDropTarget = dragOverDir === crumb.path;
          return (
            <span key={crumb.path} className="flex items-center gap-0.5 min-w-0">
              {idx > 0 && <span className="text-gray-600">/</span>}
              <button
                type="button"
                onClick={() => navigateToDir(crumb.path)}
                onDragOver={(e) => {
                  if (!draggedEntry) return;
                  e.preventDefault();
                  e.dataTransfer.dropEffect = 'move';
                  if (dragOverDir !== crumb.path) setDragOverDir(crumb.path);
                }}
                onDragLeave={() => {
                  if (dragOverDir === crumb.path) setDragOverDir(null);
                }}
                onDrop={(e) => {
                  e.preventDefault();
                  setDragOverDir(null);
                  if (draggedEntry) {
                    void performMoveToDir(draggedEntry, crumb.path);
                  }
                  setDraggedEntry(null);
                }}
                className={cn(
                  'px-1 py-0.5 rounded truncate max-w-[120px] transition-colors',
                  isDropTarget
                    ? 'bg-amber-500/25 text-amber-200 ring-1 ring-amber-400/70'
                    : isLast
                      ? 'text-gray-200 font-semibold'
                      : 'text-gray-400 hover:text-white hover:bg-gray-800'
                )}
                title={crumb.path}
              >
                {crumb.label}
              </button>
            </span>
          );
        })}
      </div>

      {/* Quick filter */}
      <div className="relative">
        <Search className="w-3 h-3 text-gray-500 absolute left-2 top-1/2 -translate-y-1/2 pointer-events-none" />
        <input
          type="text"
          value={filterQuery}
          onChange={(e) => setFilterQuery(e.target.value)}
          placeholder="Filter files…"
          aria-label="Filter workspace files"
          className="w-full pl-6 pr-6 py-1 text-[11px] bg-gray-900/70 border border-gray-800 rounded text-gray-200 placeholder-gray-500 focus:outline-none focus:border-blue-500"
        />
        {filterQuery && (
          <button
            type="button"
            onClick={() => setFilterQuery('')}
            className="absolute right-1.5 top-1/2 -translate-y-1/2 text-gray-500 hover:text-gray-200"
            aria-label="Clear filter"
          >
            <X className="w-3 h-3" />
          </button>
        )}
      </div>

      {/* Inline move destination bar */}
      {moving && (
        <div className="p-2 rounded bg-gray-900 border border-blue-500/40 space-y-1.5 text-[11px]">
          <div className="flex items-center justify-between text-gray-300">
            <span className="truncate font-medium">Move {moving.entry.name} to:</span>
            <button
              type="button"
              onClick={() => setMoving(null)}
              className="text-gray-500 hover:text-white"
              aria-label="Cancel move"
            >
              <X className="w-3 h-3" />
            </button>
          </div>
          <input
            autoFocus
            value={moving.targetRelDir}
            placeholder="subfolder (blank = root)"
            onChange={(e) => setMoving({ ...moving, targetRelDir: e.target.value })}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                void commitInlineMove();
              } else if (e.key === 'Escape') {
                setMoving(null);
              }
            }}
            className="w-full px-2 py-1 bg-gray-950 border border-gray-700 rounded text-xs font-mono text-white focus:outline-none focus:border-blue-500"
          />
          <div className="flex justify-end gap-1">
            <button
              type="button"
              onClick={() => setMoving(null)}
              className="px-2 py-0.5 text-gray-400 hover:text-white rounded"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => void commitInlineMove()}
              className="px-2 py-0.5 bg-blue-600 hover:bg-blue-500 text-white rounded"
            >
              Move
            </button>
          </div>
        </div>
      )}

      {/* Inline delete confirmation */}
      {confirmDelete && (
        <div className="p-2 rounded bg-red-950/40 border border-red-500/40 space-y-1.5 text-[11px]">
          <p className="text-red-200">
            Delete {confirmDelete.is_dir ? 'folder' : 'file'}{' '}
            <span className="font-mono font-semibold">{confirmDelete.name}</span>?
          </p>
          <div className="flex justify-end gap-1">
            <button
              type="button"
              onClick={() => setConfirmDelete(null)}
              className="px-2 py-0.5 text-gray-300 hover:text-white rounded"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => void commitDelete()}
              className="px-2 py-0.5 bg-red-600 hover:bg-red-500 text-white rounded"
            >
              Delete
            </button>
          </div>
        </div>
      )}

      {/* Expandable tree body */}
      <div role="tree" aria-label="Workspace file tree" className="flex-1 min-h-0 overflow-y-auto space-y-0.5">
        {renderDirectoryEntries(focusedDir, 0)}
      </div>

      {/* Context menu */}
      {contextMenu &&
        createPortal(
        <div
          role="menu"
          style={{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }}
          onClick={(e) => e.stopPropagation()}
          className="fixed z-50 min-w-[160px] rounded-lg border border-gray-700 bg-gray-900/95 p-1 shadow-xl text-xs text-gray-200 backdrop-blur-sm"
        >
          {contextMenu.entry.is_dir && (
            <>
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  const p = contextMenu.entry.path;
                  setContextMenu(null);
                  navigateToDir(p);
                }}
                className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
              >
                <FolderOpen className="w-3.5 h-3.5 text-amber-400" />
                Open folder
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => beginCreate('file', contextMenu.entry.path)}
                className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
              >
                <FilePlus className="w-3.5 h-3.5 text-blue-400" />
                New file here
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => beginCreate('folder', contextMenu.entry.path)}
                className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
              >
                <FolderPlus className="w-3.5 h-3.5 text-amber-400" />
                New folder here
              </button>
              <div className="my-1 border-t border-gray-800" />
            </>
          )}
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              const entry = contextMenu.entry;
              setContextMenu(null);
              setRenaming({ entry, name: entry.name });
            }}
            className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
          >
            <Pencil className="w-3.5 h-3.5 text-gray-400" />
            Rename
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              const entry = contextMenu.entry;
              setContextMenu(null);
              const curParent = parentDir(entry.path, normRoot);
              const rel = curParent ? relativeToRoot(curParent, normRoot) : '';
              setMoving({ entry, targetRelDir: rel });
            }}
            className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
          >
            <MoveRight className="w-3.5 h-3.5 text-gray-400" />
            Move to…
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => void handleDuplicate(contextMenu.entry)}
            className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
          >
            <Copy className="w-3.5 h-3.5 text-gray-400" />
            Duplicate
          </button>
          {!contextMenu.entry.is_dir && (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                const p = contextMenu.entry.path;
                setContextMenu(null);
                toggleInChat(p);
              }}
              className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
            >
              <MessageSquarePlus className="w-3.5 h-3.5 text-blue-400" />
              {isMentioned(composerDraft, contextMenu.entry.path) ? 'Remove from Chat' : 'Add to Chat'}
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            onClick={() => handleCopyRelativePath(contextMenu.entry)}
            className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-gray-800 text-left"
          >
            <FileText className="w-3.5 h-3.5 text-gray-400" />
            Copy relative path
          </button>
          <div className="my-1 border-t border-gray-800" />
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              const entry = contextMenu.entry;
              setContextMenu(null);
              setConfirmDelete(entry);
            }}
            className="w-full flex items-center gap-2 px-2 py-1 rounded hover:bg-red-500/20 text-red-300 text-left"
          >
            <Trash2 className="w-3.5 h-3.5" />
            Delete
          </button>
        </div>,
        document.body
      )}
    </div>
  );
}

export { baseName };
