import type { DirEntry } from '../types';

export const DEFAULT_IGNORED_NAMES = new Set([
  '.git',
  'node_modules',
  'target',
  'dist',
  '.DS_Store',
  '__pycache__',
]);

export function pathSeparatorFor(p: string): '/' | '\\' {
  return p.includes('\\') && !p.includes('/') ? '\\' : '/';
}

export function normalizePath(p: string): string {
  const trimmed = p.trim();
  if (!trimmed) return '';
  if (trimmed === '/' || /^[A-Za-z]:\\?$/.test(trimmed)) {
    return trimmed;
  }
  return trimmed.replace(/[\\/]+$/, '');
}

export function joinPath(base: string, ...segments: string[]): string {
  const cleanBase = normalizePath(base);
  const sep = pathSeparatorFor(cleanBase);
  const cleaned = segments
    .map((s) => s.trim().replace(/^[\\/]+|[\\/]+$/g, ''))
    .filter(Boolean);
  if (!cleanBase) return cleaned.join(sep);
  if (cleaned.length === 0) return cleanBase;
  if (cleanBase === '/' || cleanBase.endsWith('\\') || cleanBase.endsWith('/')) {
    return `${cleanBase}${cleaned.join(sep)}`;
  }
  return `${cleanBase}${sep}${cleaned.join(sep)}`;
}

export function baseName(p: string): string {
  const norm = normalizePath(p);
  if (!norm || norm === '/') return norm;
  const parts = norm.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? norm;
}

export function isSameOrDescendantPath(target: string, root: string): boolean {
  const normTarget = normalizePath(target);
  const normRoot = normalizePath(root);
  if (!normTarget || !normRoot) return false;
  if (normTarget === normRoot) return true;
  const sep = pathSeparatorFor(normRoot);
  const prefix = normRoot.endsWith(sep) ? normRoot : `${normRoot}${sep}`;
  return normTarget.startsWith(prefix);
}

export function parentDir(p: string, clampRoot?: string | null): string | null {
  const norm = normalizePath(p);
  if (!norm || norm === '/') return null;
  if (clampRoot) {
    const normRoot = normalizePath(clampRoot);
    if (norm === normRoot || !isSameOrDescendantPath(norm, normRoot)) {
      return null;
    }
  }
  const idx = Math.max(norm.lastIndexOf('/'), norm.lastIndexOf('\\'));
  if (idx < 0) return null;
  const parent = idx === 0 ? '/' : norm.slice(0, idx);
  if (clampRoot && !isSameOrDescendantPath(parent, clampRoot)) {
    return normalizePath(clampRoot);
  }
  return parent;
}

export function relativeToRoot(target: string, root: string): string {
  const normTarget = normalizePath(target);
  const normRoot = normalizePath(root);
  if (!normRoot || normTarget === normRoot) return '';
  const sep = pathSeparatorFor(normRoot);
  const prefix = normRoot.endsWith(sep) ? normRoot : `${normRoot}${sep}`;
  if (normTarget.startsWith(prefix)) {
    return normTarget.slice(prefix.length).replace(/\\/g, '/');
  }
  return normTarget;
}

export interface BreadcrumbSegment {
  label: string;
  path: string;
}

export function buildBreadcrumbs(currentDir: string, root: string): BreadcrumbSegment[] {
  const normRoot = normalizePath(root);
  const normCur = normalizePath(currentDir);
  if (!normRoot) return [];
  const rootLabel = baseName(normRoot) || normRoot;
  const crumbs: BreadcrumbSegment[] = [{ label: rootLabel, path: normRoot }];
  if (!normCur || normCur === normRoot || !isSameOrDescendantPath(normCur, normRoot)) {
    return crumbs;
  }
  const rel = relativeToRoot(normCur, normRoot);
  const parts = rel.split('/').filter(Boolean);
  let acc = normRoot;
  for (const part of parts) {
    acc = joinPath(acc, part);
    crumbs.push({ label: part, path: acc });
  }
  return crumbs;
}

export interface NavHistoryState {
  stack: string[];
  index: number;
}

export function createNavHistory(initialPath: string): NavHistoryState {
  const norm = normalizePath(initialPath);
  return { stack: norm ? [norm] : [], index: norm ? 0 : -1 };
}

export function pushNavHistory(state: NavHistoryState, nextPath: string): NavHistoryState {
  const norm = normalizePath(nextPath);
  if (!norm) return state;
  if (state.index >= 0 && state.stack[state.index] === norm) {
    return state;
  }
  const nextStack = state.stack.slice(0, state.index + 1);
  nextStack.push(norm);
  return { stack: nextStack, index: nextStack.length - 1 };
}

export function goBackHistory(state: NavHistoryState): NavHistoryState {
  if (state.index <= 0) return state;
  return { ...state, index: state.index - 1 };
}

export function goForwardHistory(state: NavHistoryState): NavHistoryState {
  if (state.index < 0 || state.index >= state.stack.length - 1) return state;
  return { ...state, index: state.index + 1 };
}

export function sortTreeEntries(entries: readonly DirEntry[]): DirEntry[] {
  return [...entries].sort((a, b) => {
    if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
    return a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' });
  });
}

export function isHiddenOrIgnoredEntry(name: string): boolean {
  return name.startsWith('.') || DEFAULT_IGNORED_NAMES.has(name);
}

export function filterTreeEntries(
  entries: readonly DirEntry[],
  opts: { showHidden: boolean; query?: string }
): DirEntry[] {
  const q = (opts.query ?? '').trim().toLowerCase();
  return sortTreeEntries(entries).filter((entry) => {
    if (!opts.showHidden && isHiddenOrIgnoredEntry(entry.name)) {
      return false;
    }
    if (q && !entry.name.toLowerCase().includes(q)) {
      return false;
    }
    return true;
  });
}

export function validateEntryName(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return 'Name cannot be empty.';
  if (trimmed === '.' || trimmed === '..') return 'Invalid file or folder name.';
  if (trimmed.includes('/') || trimmed.includes('\\')) {
    return 'Name cannot contain path separators (/ or \\).';
  }
  return null;
}

export function buildDuplicatePath(entryPath: string, isDir: boolean): string {
  const norm = normalizePath(entryPath);
  const parent = parentDir(norm);
  const name = baseName(norm);
  let copyName = `${name}_copy`;
  if (!isDir) {
    const dot = name.lastIndexOf('.');
    if (dot > 0) {
      copyName = `${name.slice(0, dot)}_copy${name.slice(dot)}`;
    }
  }
  return parent ? joinPath(parent, copyName) : copyName;
}
