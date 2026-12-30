import type { DirEntry } from '../types';

function relativePath(path: string, root: string): string {
  const p = path.replace(/\\/g, '/');
  const r = root.replace(/\\/g, '/').replace(/\/+$/, '');
  return r && p.startsWith(`${r}/`) ? p.slice(r.length + 1) : p;
}

// Lower score is a better match; null means no match.
function score(name: string, rel: string, q: string): number | null {
  if (!q) return 0;
  if (name === q) return 0;
  if (name.startsWith(q)) return 1;
  if (name.includes(q)) return 2;
  if (rel.includes(q)) return 3;
  return null;
}

export function rankWorkspaceFiles(
  entries: DirEntry[],
  query: string,
  root: string,
  limit = 8
): Array<DirEntry & { rel: string }> {
  const q = query.toLowerCase();
  const scored: Array<{ e: DirEntry & { rel: string }; s: number }> = [];
  for (const e of entries) {
    const rel = relativePath(e.path, root);
    const s = score(e.name.toLowerCase(), rel.toLowerCase(), q);
    if (s !== null) scored.push({ e: { ...e, rel }, s });
  }
  scored.sort(
    (a, b) =>
      a.s - b.s ||
      Number(a.e.is_dir) - Number(b.e.is_dir) ||
      a.e.rel.split('/').length - b.e.rel.split('/').length ||
      a.e.rel.localeCompare(b.e.rel)
  );
  return scored.slice(0, limit).map((x) => x.e);
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

export function isMentioned(draft: string, path: string): boolean {
  return new RegExp(`(^|\\s)@${escapeRe(path)}(?=\\s|$)`).test(draft);
}

export function toggleMention(draft: string, path: string): string {
  if (isMentioned(draft, path)) {
    return draft
      .replace(new RegExp(`(^|\\s)@${escapeRe(path)}(?=\\s|$)`, 'g'), '$1')
      .replace(/ {2,}/g, ' ')
      .trimStart();
  }
  const sep = draft && !/\s$/.test(draft) ? ' ' : '';
  return `${draft}${sep}@${path} `;
}
