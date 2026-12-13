import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMockTauriEnv } from './mock_tauri.ts';

createMockTauriEnv();
// zustand 5 renders getInitialState() during SSR; read live state instead so
// the checkbox reflects the config the test sets.
(React as any).useSyncExternalStore = (_sub: unknown, getSnapshot: () => unknown) => getSnapshot();
const { SettingsModal } = await import('../../src/components/SettingsModal.tsx');
const { useAppStore } = await import('../../src/stores/appStore.ts');
const { DEFAULT_APP_CONFIG } = await import('../../src/types/config.ts');

function renderSettingsWithCompact(compact: boolean) {
  useAppStore.setState({
    settingsOpen: true,
    settingsTab: 'preferences' as any,
    config: { ...DEFAULT_APP_CONFIG, ui: { ...DEFAULT_APP_CONFIG.ui, compact_mode: compact } },
  });
  const html = renderToStaticMarkup(React.createElement(SettingsModal));
  const match = html.match(/<input[^>]*aria-label="Compact mode"[^>]*\/?>/);
  assert.ok(match, 'Settings must expose a Compact mode checkbox bound to ui.compact_mode');
  return match[0];
}

describe('settings compact mode toggle', () => {
  it('renders the checkbox checked when the saved config has compact_mode true', () => {
    assert.match(renderSettingsWithCompact(true), /checked/);
  });

  it('renders the checkbox unchecked when the saved config has compact_mode false', () => {
    assert.equal(renderSettingsWithCompact(false).includes('checked'), false);
  });
});