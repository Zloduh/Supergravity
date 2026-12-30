import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { rankWorkspaceFiles } from '../../src/utils/chatContext.ts';

const root = '/ws';
const e = (path: string, is_dir = false) =>
  ({ name: path.split('/').pop()!, path, is_dir }) as never;
const entries = [
  e('/ws/src', true),
  e('/ws/src/components', true),
  e('/ws/src/components/MainContent.tsx'),
  e('/ws/src/components/MainContentHeader.tsx'),
  e('/ws/docs/main.md'),
  e('/ws/README.md'),
];

describe('rankWorkspaceFiles', () => {
  it('finds nested files by basename prefix, case-insensitive', () => {
    const r = rankWorkspaceFiles(entries, 'MainCon', root);
    assert.equal(r[0].rel, 'src/components/MainContent.tsx');
    assert.equal(r.length, 2);
  });

  it('ranks basename prefix above substring above path-only match', () => {
    const r = rankWorkspaceFiles(entries, 'main', root).map((x) => x.rel);
    assert.equal(r[0], 'docs/main.md');
    assert.ok(r.includes('src/components/MainContent.tsx'));
    const p = rankWorkspaceFiles(entries, 'components/', root).map((x) => x.rel);
    assert.deepEqual(p, ['src/components/MainContent.tsx', 'src/components/MainContentHeader.tsx']);
  });

  it('does not match on the workspace root path itself', () => {
    assert.equal(rankWorkspaceFiles(entries, 'ws', root).length, 0);
  });

  it('prefers files over folders on ties and respects the limit', () => {
    const r = rankWorkspaceFiles(entries, '', root, 3);
    assert.equal(r.length, 3);
    assert.equal(r[0].is_dir, false);
  });
});

import { isMentioned, toggleMention } from '../../src/utils/chatContext.ts';

describe('toggleMention / isMentioned', () => {
  it('adds a mention with spacing and detects it', () => {
    const d = toggleMention('look at', '/ws/a.ts');
    assert.equal(d, 'look at @/ws/a.ts ');
    assert.ok(isMentioned(d, '/ws/a.ts'));
  });
  it('does not treat a prefix path as mentioned', () => {
    assert.equal(isMentioned('@/ws/a.tsx ', '/ws/a.ts'), false);
  });
  it('removes an existing mention', () => {
    const d = toggleMention('see @/ws/a.ts and @/ws/b.ts', '/ws/a.ts');
    assert.equal(isMentioned(d, '/ws/a.ts'), false);
    assert.ok(isMentioned(d, '/ws/b.ts'));
  });
});
