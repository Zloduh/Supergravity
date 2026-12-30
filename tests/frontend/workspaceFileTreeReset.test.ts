import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';

const source = fs.readFileSync(
  new URL('../../src/components/WorkspaceFileTree.tsx', import.meta.url),
  'utf8'
);

describe('workspace tree keeps state across parent re-renders', () => {
  it('loadDirectory has no unstable dependencies', () => {
    const m = source.match(/const loadDirectory = useCallback\([\s\S]*?\n {4}\[([^\]]*)\]\n {2}\);/);
    assert.ok(m, 'expected loadDirectory useCallback');
    assert.equal(m[1].trim(), '', 'loadDirectory must not depend on props like onError');
    assert.match(source, /onErrorRef\.current = onError;/);
  });

  it('root reset effect only depends on the root and stable callbacks', () => {
    const start = source.indexOf('// Reset navigation state');
    const deps = source.slice(start).match(/\}, \[([^\]]*)\]\);/);
    assert.ok(deps, 'expected reset effect deps');
    const names = deps[1].split(',').map((d) => d.trim());
    assert.ok(names.includes('normRoot'));
    for (const n of names) assert.ok(['normRoot', 'loadDirectory'].includes(n), `unexpected dep ${n}`);
  });
});
