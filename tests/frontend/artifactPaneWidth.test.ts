import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { createMockTauriEnv } from './mock_tauri.ts';

const env = createMockTauriEnv();

// The pane width policy lives in ArtifactPane.tsx as module constants plus a
// clamp closure. Rather than mount the component, this test re-derives the
// policy from the same constants the component uses, so a regression in the
// ratio, the floor, or the snap target fails here.
const source = await import('node:fs').then((fs) =>
  fs.readFileSync(new URL('../../src/components/ArtifactPane.tsx', import.meta.url), 'utf8')
);

function readConst(name: string): number {
  const match = source.match(new RegExp(`const ${name} = ([0-9.]+);`));
  assert.ok(match, `expected constant ${name} to be defined in ArtifactPane.tsx`);
  return Number(match[1]);
}

const MIN_PANE_WIDTH = readConst('MIN_PANE_WIDTH');
const MAX_PANE_RATIO = readConst('MAX_PANE_RATIO');
const DEFAULT_PANE_WIDTH = readConst('DEFAULT_PANE_WIDTH');

/** Mirror of the component's clamp so the policy is exercised directly. */
function clampPaneWidth(w: number, innerWidth: number): number {
  const maxW = Math.max(MIN_PANE_WIDTH, Math.floor(innerWidth * MAX_PANE_RATIO));
  return Math.max(MIN_PANE_WIDTH, Math.min(maxW, w));
}

describe('auxiliary pane width policy', () => {
  beforeEach(() => {
    env.reset();
  });

  it('declares a half-window maximum ratio', () => {
    assert.equal(MAX_PANE_RATIO, 0.5);
  });

  it('keeps the CSS maximum aligned with the JS ratio', () => {
    // If these disagree the tighter clamp silently wins and the pane cannot
    // reach half the window.
    assert.match(source, /max-w-\[50vw\]/, 'CSS max width must match the 50% ratio');
    assert.doesNotMatch(source, /max-w-\[75vw\]/, 'stale 75vw CSS clamp must be gone');
  });

  it('reaches half the window on a wide monitor', () => {
    const innerWidth = 2560;
    const dragged = clampPaneWidth(5000, innerWidth);
    assert.equal(dragged, 1280);
  });

  it('reaches half the window on a laptop-width screen', () => {
    const innerWidth = 1156;
    const dragged = clampPaneWidth(5000, innerWidth);
    assert.equal(dragged, 578);
  });

  it('does not exceed half the window when dragged past it', () => {
    for (const innerWidth of [1024, 1280, 1440, 1920, 2560, 3440]) {
      const width = clampPaneWidth(99999, innerWidth);
      assert.ok(
        width <= Math.floor(innerWidth * 0.5),
        `pane exceeded half the window at ${innerWidth}px wide`
      );
    }
  });

  it('never collapses below the minimum width', () => {
    for (const innerWidth of [320, 640, 1024, 2560]) {
      const width = clampPaneWidth(0, innerWidth);
      assert.ok(width >= MIN_PANE_WIDTH, `pane collapsed below minimum at ${innerWidth}px`);
    }
    assert.equal(clampPaneWidth(0, 2560), MIN_PANE_WIDTH);
  });

  it('re-clamps a wide pane when the window shrinks', () => {
    // Widened on a 2560px monitor, then the window is moved to a 1200px screen.
    const widened = clampPaneWidth(99999, 2560);
    assert.equal(widened, 1280);
    const reclamped = clampPaneWidth(widened, 1200);
    assert.equal(reclamped, 600);
  });

  it('snaps to half the window on double-click', () => {
    const innerWidth = 1920;
    const snapped = clampPaneWidth(Math.floor(innerWidth * MAX_PANE_RATIO), innerWidth);
    assert.equal(snapped, 960);
    assert.match(source, /onDoubleClick=\{snapToHalfWidth\}/);
  });

  it('persists the width under the existing storage key', () => {
    assert.match(
      source,
      /supergravity\.artifactPaneWidth/,
      'pane width must persist under the established key'
    );
  });

  it('defaults to the declared default width', () => {
    assert.equal(DEFAULT_PANE_WIDTH, 420);
    assert.ok(DEFAULT_PANE_WIDTH >= MIN_PANE_WIDTH);
    assert.ok(DEFAULT_PANE_WIDTH < Math.floor(1156 * MAX_PANE_RATIO));
  });
});