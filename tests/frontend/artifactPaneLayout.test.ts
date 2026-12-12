import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';

const source = fs.readFileSync(
  new URL('../../src/components/ArtifactPane.tsx', import.meta.url),
  'utf8'
);

describe('auxiliary pane split layout', () => {
  it('shows the full-height workspace navigator only on files and artifacts', () => {
    const gate = source.match(/const showWorkspaceNavigator = ([^;]+);/);
    assert.ok(gate, 'expected a workspace navigator visibility condition');
    assert.deepEqual(
      [...gate[1].matchAll(/tab === '([^']+)'/g)].map((match) => match[1]),
      ['files', 'artifacts'],
      'the navigator should be absent on changes and all other tabs'
    );

    const navigatorMatch = source.match(/<nav\s+aria-label="Workspace file navigator"/);
    const navigatorStart = navigatorMatch?.index ?? -1;
    const mainContentStart = source.indexOf('{/* Main Content Area by Tab */}', navigatorStart);
    assert.ok(navigatorStart >= 0, 'expected the workspace navigator markup');
    assert.ok(mainContentStart > navigatorStart, 'expected the preview after the navigator');
    const splitMarkup = source.slice(source.indexOf('const showWorkspaceNavigator'), mainContentStart);
    const navigatorMarkup = source.slice(navigatorStart, mainContentStart);

    assert.match(splitMarkup, /flex flex-1 min-h-0 min-w-0/);
    assert.match(navigatorMarkup, /overflow-y-auto/);
    assert.match(navigatorMarkup, /width: FILE_NAVIGATOR_WIDTH, minWidth: MIN_FILE_NAVIGATOR_WIDTH/);
    const navigatorClasses = navigatorMarkup.match(/className="([^"]+)"/)?.[1];
    assert.ok(navigatorClasses, 'expected workspace navigator styling');
    assert.doesNotMatch(navigatorClasses, /max-h-44|flex-shrink-0/);
  });

  it('removes the redundant artifact pill strip', () => {
    assert.doesNotMatch(source, /Horizontal pill list for quick switching in Artifacts tab/);
    assert.doesNotMatch(source, /artifacts\.map\(\(a, idx\) =>/);
  });
});
