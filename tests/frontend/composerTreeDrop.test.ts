import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';

const read = (p: string) => fs.readFileSync(new URL(`../../src/components/${p}`, import.meta.url), 'utf8');
const TYPE = 'application/x-supergravity-path';

describe('workspace tree to composer drag', () => {
  it('tree drag start sets the custom path type alongside text/plain', () => {
    const tree = read('WorkspaceFileTree.tsx');
    assert.match(tree, new RegExp(`setData\\('${TYPE}', entry\\.path\\)`));
    assert.match(tree, /setData\('text\/plain', entry\.path\)/);
  });

  it('composer drop reads the custom type before falling back to OS files', () => {
    const main = read('MainContent.tsx');
    const drop = main.slice(main.indexOf('onDrop={(e) => {'), main.indexOf('onDrop={(e) => {') + 1200);
    const custom = drop.indexOf(`getData('${TYPE}')`);
    const files = drop.indexOf('handleFilesAttached(');
    assert.ok(custom >= 0, 'composer should read the tree path type');
    assert.ok(files > custom, 'custom path must be handled before OS files');
  });

  it('OS drops go through the Tauri event on all platforms and must land on the composer', () => {
    const main = read('MainContent.tsx');
    const handler = main.slice(main.indexOf('const handleDroppedPaths'), main.indexOf('const droppedPathsRef'));
    assert.doesNotMatch(handler, /isLinux\(\)/);
    assert.match(main, /composerFormRef\.current\?\.contains\(hit\)/);
    assert.match(main, /droppedPathsRef\.current\(paths\)/);
  });

  it('Rust no longer re-emits drag events Tauri already sends', () => {
    const rs = fs.readFileSync(new URL('../../src/main.rs', import.meta.url), 'utf8');
    assert.doesNotMatch(rs, /emit_to\("main", "tauri:\/\/drag-drop"/);
  });

  it('native drag handler is off on macOS/Windows and on for Linux', () => {
    const conf = JSON.parse(fs.readFileSync(new URL('../../tauri.conf.json', import.meta.url), 'utf8'));
    const linux = JSON.parse(fs.readFileSync(new URL('../../tauri.linux.conf.json', import.meta.url), 'utf8'));
    assert.equal(conf.app.windows[0].dragDropEnabled, false);
    assert.equal(linux.app.windows[0].dragDropEnabled, true);
    assert.equal(linux.app.windows[0].label, 'main');
  });

  it('window blocks stray drops so the webview never navigates to a dropped file', () => {
    const main = read('MainContent.tsx');
    assert.match(main, /addEventListener\('drop', blockStrayDrop\)/);
    assert.match(main, /addEventListener\('dragover', blockStrayDrop\)/);
  });
});
