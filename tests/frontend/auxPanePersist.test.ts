import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';

const store = fs.readFileSync(new URL('../../src/stores/appStore.ts', import.meta.url), 'utf8');

describe('aux pane state survives a page reload', () => {
  it('reads initial open/tab from sessionStorage and writes changes back', () => {
    assert.match(store, /artifactPaneOpen: savedPane\?\.open \?\? false/);
    assert.match(store, /sessionStorage\.setItem\(PANE_KEY/);
    assert.doesNotMatch(store, /localStorage\.setItem\(PANE_KEY/);
  });
});
