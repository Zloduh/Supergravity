import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  buildBreadcrumbs,
  buildDuplicatePath,
  createNavHistory,
  filterTreeEntries,
  goBackHistory,
  goForwardHistory,
  joinPath,
  parentDir,
  pushNavHistory,
  relativeToRoot,
  validateEntryName,
} from '../../src/utils/workspaceTree.ts';

describe('workspaceTree helpers', () => {
  it('tracks Back/Forward navigation history and truncates forward branch on new visit', () => {
    let hist = createNavHistory('/proj');
    hist = pushNavHistory(hist, '/proj/src');
    hist = pushNavHistory(hist, '/proj/src/components');
    assert.equal(hist.stack[hist.index], '/proj/src/components');

    // Duplicate push is a no-op.
    assert.deepEqual(pushNavHistory(hist, '/proj/src/components/'), hist);

    hist = goBackHistory(hist);
    assert.equal(hist.stack[hist.index], '/proj/src');
    hist = goBackHistory(hist);
    assert.equal(hist.stack[hist.index], '/proj');
    // Going back past start stays at index 0.
    assert.equal(goBackHistory(hist).index, 0);

    hist = goForwardHistory(hist);
    assert.equal(hist.stack[hist.index], '/proj/src');

    // Navigating to a new folder drops the old forward entry.
    hist = pushNavHistory(hist, '/proj/docs');
    assert.deepEqual(hist.stack, ['/proj', '/proj/src', '/proj/docs']);
    assert.equal(hist.index, 2);
  });

  it('builds clickable breadcrumbs and clamps parentDir at workspace root', () => {
    const crumbs = buildBreadcrumbs('/Users/dev/app/src/terminal', '/Users/dev/app');
    assert.deepEqual(crumbs, [
      { label: 'app', path: '/Users/dev/app' },
      { label: 'src', path: '/Users/dev/app/src' },
      { label: 'terminal', path: '/Users/dev/app/src/terminal' },
    ]);

    assert.equal(parentDir('/Users/dev/app/src/terminal', '/Users/dev/app'), '/Users/dev/app/src');
    assert.equal(parentDir('/Users/dev/app/src', '/Users/dev/app'), '/Users/dev/app');
    assert.equal(parentDir('/Users/dev/app', '/Users/dev/app'), null);
    assert.equal(relativeToRoot('/Users/dev/app/src/mod.rs', '/Users/dev/app'), 'src/mod.rs');
  });

  it('sorts directories before files and filters hidden/ignored items and queries', () => {
    const entries = [
      { name: 'zeta.ts', path: '/p/zeta.ts', is_dir: false, size: 10 },
      { name: '.git', path: '/p/.git', is_dir: true, size: 0 },
      { name: 'node_modules', path: '/p/node_modules', is_dir: true, size: 0 },
      { name: 'src', path: '/p/src', is_dir: true, size: 0 },
      { name: 'README.md', path: '/p/README.md', is_dir: false, size: 50 },
      { name: '.env', path: '/p/.env', is_dir: false, size: 12 },
    ];

    const defaultVisible = filterTreeEntries(entries, { showHidden: false });
    assert.deepEqual(
      defaultVisible.map((e) => e.name),
      ['src', 'README.md', 'zeta.ts']
    );

    const allVisible = filterTreeEntries(entries, { showHidden: true });
    assert.deepEqual(
      allVisible.map((e) => e.name),
      ['.git', 'node_modules', 'src', '.env', 'README.md', 'zeta.ts']
    );

    const filtered = filterTreeEntries(entries, { showHidden: false, query: 'read' });
    assert.deepEqual(
      filtered.map((e) => e.name),
      ['README.md']
    );
  });

  it('validates entry names and generates clean duplicate paths', () => {
    assert.equal(validateEntryName('notes.md'), null);
    assert.ok(validateEntryName(''));
    assert.ok(validateEntryName('..'));
    assert.ok(validateEntryName('a/b.txt'));
    assert.ok(validateEntryName('a\\b.txt'));

    assert.equal(buildDuplicatePath('/proj/src/app.ts', false), '/proj/src/app_copy.ts');
    assert.equal(buildDuplicatePath('/proj/Makefile', false), '/proj/Makefile_copy');
    assert.equal(buildDuplicatePath('/proj/src', true), '/proj/src_copy');
    assert.equal(joinPath('/proj/', 'docs', 'plan.md'), '/proj/docs/plan.md');
  });
});
