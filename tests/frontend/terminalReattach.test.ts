import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';

const read = (p: string) => fs.readFileSync(new URL(`../../${p}`, import.meta.url), 'utf8');

describe('terminals survive a page reload', () => {
  it('app startup reattaches running terminals after listeners are ready', () => {
    const app = read('src/App.tsx');
    const listeners = app.indexOf('useTerminalStore.getState().initListeners()');
    const fetch = app.indexOf('useTerminalStore.getState().fetchTerminals()');
    assert.ok(listeners >= 0 && fetch > listeners);
  });

  it('fetchTerminals replays backend output history', () => {
    const store = read('src/stores/terminalStore.ts');
    assert.match(store, /terminalIpc\.getTerminalOutput\(t\.id\)/);
    assert.match(read('src/main.rs'), /commands::terminal::get_terminal_output,/);
  });
});
